//! The CLI hands a request to the desktop instance and waits for its commit receipt.
//! Only an opaque ticket travels through the single-instance plugin.
mod request;

use self::request::Request;
use crate::store::{error, Result};
use std::{
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};
use tauri::{AppHandle, Manager};

pub const DISPATCH: &str = "--mytip-add-ticket";
const TIMEOUT: Duration = Duration::from_secs(30);
const MAX_INPUT: u64 = 8192;

fn tickets(identifier: &str) -> Result<PathBuf> {
    Ok(dirs::cache_dir()
        .ok_or("无法定位本机缓存目录")?
        .join(identifier)
        .join("reminder-cli"))
}

fn read_body(reader: impl Read) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    reader
        .take(MAX_INPUT + 1)
        .read_to_end(&mut bytes)
        .map_err(error)?;
    if bytes.len() as u64 > MAX_INPUT {
        return Err("提醒请求过长".into());
    }
    Ok(bytes)
}

// Windows may inherit the caller's pipes even when the child's stdio is
// redirected. A resident desktop must not keep an assistant waiting for EOF.
#[cfg(windows)]
fn keep_cli_pipes_private() {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Foundation::{SetHandleInformation, HANDLE_FLAG_INHERIT};
    for handle in [
        io::stdin().as_raw_handle(),
        io::stdout().as_raw_handle(),
        io::stderr().as_raw_handle(),
    ] {
        // A GUI-subsystem process may have no handle for an unredirected stream.
        unsafe {
            SetHandleInformation(handle, HANDLE_FLAG_INHERIT, 0);
        }
    }
}

fn submit(identifier: &str, verb: &str) -> Result<serde_json::Value> {
    let body = read_body(io::stdin().lock())?;
    Request::decode(verb, &body)?.validate_for_submit()?;
    let root = tickets(identifier)?;
    fs::create_dir_all(&root).map_err(error)?;
    let mut builder = tempfile::Builder::new();
    let prefix = format!("{verb}-");
    builder.prefix(&prefix).rand_bytes(24);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(fs::Permissions::from_mode(0o700));
    }
    let dir = builder.tempdir_in(root).map_err(error)?;
    let ticket = dir.path().file_name().ok_or("无效请求编号")?;
    fs::write(dir.path().join("request"), body).map_err(error)?;
    #[cfg(windows)]
    keep_cli_pipes_private();
    let mut desktop = Command::new(std::env::current_exe().map_err(error)?)
        .arg(DISPATCH)
        .arg(ticket)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(error)?;
    let start = Instant::now();
    loop {
        match fs::read(dir.path().join("reply")) {
            Ok(bytes) => {
                return serde_json::from_slice::<Result<serde_json::Value>>(&bytes)
                    .map_err(error)?
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(error(e)),
        }
        if let Some(status) = desktop.try_wait().map_err(error)? {
            if !status.success() {
                return Err("桌角日历启动失败，请检查桌面会话".into());
            }
        }
        if start.elapsed() >= TIMEOUT {
            return Err("未收到操作回执，请在 MyTip 核对结果".into());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

pub fn run(identifier: &str, args: &[String]) -> i32 {
    let result = match args {
        [command, verb] if command == "reminder" && supported(verb) => submit(identifier, verb),
        _ => Err("用法：mytip reminder add|find|edit|delete，从标准输入读取 UTF-8 JSON".into()),
    };
    match result {
        Ok(receipt) => {
            println!("{receipt}");
            0
        }
        Err(e) => {
            println!("{}", serde_json::json!({"ok":false,"error":e}));
            1
        }
    }
}

fn supported(verb: &str) -> bool {
    matches!(verb, "add" | "find" | "edit" | "delete")
}

fn process(app: &AppHandle, dir: &Path, verb: &str) -> Result<serde_json::Value> {
    let body = read_body(fs::File::open(dir.join("request")).map_err(error)?)?;
    let request = Request::decode(verb, &body)?;
    let core = app.state::<crate::Core>();
    let mut db = core.db()?;
    let (receipt, changed) =
        request.execute(&mut db, &app.state::<crate::updates::UpdatePolicy>())?;
    drop(db);
    if changed {
        core.reminders_changed(app);
    }
    Ok(receipt)
}

pub fn dispatch(app: &AppHandle, ticket: &str) {
    let Some((verb, suffix)) = ticket.split_once('-') else {
        return;
    };
    if !supported(verb) || suffix.len() != 24 || !suffix.bytes().all(|c| c.is_ascii_alphanumeric())
    {
        return;
    }
    let verb = verb.to_owned();
    let Ok(root) = tickets(&app.config().identifier) else {
        return;
    };
    let dir = root.join(ticket);
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        // A second launch can reach the plugin while the first is still in setup.
        let start = Instant::now();
        while app.try_state::<crate::Core>().is_none() {
            if start.elapsed() >= TIMEOUT {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let result = process(&app, &dir, &verb);
        let Ok(mut file) = tempfile::NamedTempFile::new_in(&dir) else {
            return;
        };
        if serde_json::to_writer(&mut file, &result).is_ok() && file.flush().is_ok() {
            let _ = file.persist(dir.join("reply"));
        }
    });
}
