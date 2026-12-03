//! The CLI hands a request to the desktop instance and waits for its commit receipt.
//! Only an opaque ticket travels through the single-instance plugin.
use crate::store::{error, now, Change, Result};
use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};
use tauri::{AppHandle, Manager};
use uuid::Uuid;

pub const DISPATCH: &str = "--mytip-add-ticket";
const TIMEOUT: Duration = Duration::from_secs(30);
const MAX_INPUT: u64 = 8192;

#[derive(Default, Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum Repeat {
    #[default]
    Once,
    Hourly,
    Daily,
    Weekly,
    Monthly,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Request {
    request_id: Uuid,
    title: String,
    at: String,
    #[serde(default)]
    repeat: Repeat,
}

impl Request {
    fn action(&self) -> Result<(Change, String)> {
        let date = DateTime::parse_from_rfc3339(&self.at)
            .map_err(|_| "at 需要带时区的 RFC 3339 时间")?
            .with_timezone(&Local);
        let due = date.timestamp_millis();
        let title = self.title.trim();
        if due <= now() || !(1..=120).contains(&title.chars().count()) {
            return Err("请输入 1–120 字的提醒内容，并选择未来的时间".into());
        }
        let action = Change::Create {
            id: self.request_id.to_string(),
            title: title.into(),
            due,
            repeat_days: match self.repeat {
                Repeat::Daily => 1,
                Repeat::Weekly => 7,
                _ => 0,
            },
            hourly: matches!(self.repeat, Repeat::Hourly),
            monthly: matches!(self.repeat, Repeat::Monthly),
            centered: None,
            manual: None,
        };
        Ok((
            action,
            date.to_rfc3339_opts(chrono::SecondsFormat::Millis, false),
        ))
    }
}

fn tickets(identifier: &str) -> Result<PathBuf> {
    Ok(dirs::cache_dir()
        .ok_or("无法定位本机缓存目录")?
        .join(identifier)
        .join("reminder-cli"))
}

fn read_request(reader: impl Read) -> Result<Request> {
    let mut bytes = Vec::new();
    reader
        .take(MAX_INPUT + 1)
        .read_to_end(&mut bytes)
        .map_err(error)?;
    if bytes.len() as u64 > MAX_INPUT {
        return Err("提醒请求过长".into());
    }
    serde_json::from_slice(&bytes).map_err(error)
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

fn submit(identifier: &str) -> Result<serde_json::Value> {
    let request = read_request(io::stdin().lock())?;
    request.action()?;
    let root = tickets(identifier)?;
    fs::create_dir_all(&root).map_err(error)?;
    let mut builder = tempfile::Builder::new();
    builder.prefix("add-").rand_bytes(24);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(fs::Permissions::from_mode(0o700));
    }
    let dir = builder.tempdir_in(root).map_err(error)?;
    let ticket = dir.path().file_name().ok_or("无效请求编号")?;
    fs::write(
        dir.path().join("request"),
        serde_json::to_vec(&request).map_err(error)?,
    )
    .map_err(error)?;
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
            return Err(format!(
                "未收到保存回执，请用相同 requestId 重试或在 MyTip 核对：{}",
                request.request_id
            ));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

pub fn run(identifier: &str, args: &[String]) -> i32 {
    let result = if args == ["reminder", "add"] {
        submit(identifier)
    } else {
        Err("用法：mytip reminder add，从标准输入读取 UTF-8 JSON".into())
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

fn process(app: &AppHandle, dir: &Path) -> Result<serde_json::Value> {
    let request = read_request(fs::File::open(dir.join("request")).map_err(error)?)?;
    let (action, at) = request.action()?;
    crate::apply_change(app, action)?;
    Ok(
        serde_json::json!({"ok":true, "id":request.request_id, "title":request.title.trim(), "at":at, "repeat":request.repeat}),
    )
}

pub fn dispatch(app: &AppHandle, ticket: &str) {
    if ticket.len() != 28
        || !ticket.starts_with("add-")
        || !ticket[4..].bytes().all(|c| c.is_ascii_alphanumeric())
    {
        return;
    }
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
        let result = process(&app, &dir);
        let Ok(mut file) = tempfile::NamedTempFile::new_in(&dir) else {
            return;
        };
        if serde_json::to_writer(&mut file, &result).is_ok() && file.flush().is_ok() {
            let _ = file.persist(dir.join("reply"));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Store;

    #[test]
    fn retries_create_one_scheduled_reminder_and_reject_id_reuse() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(&dir.path().join("test.db")).unwrap();
        let due = now() + 3_600_000;
        let request = serde_json::json!({
            "requestId": "cc59d1f2-c4fe-486b-b6f8-d0d8af504819",
            "title": "给客户回电话",
            "at": DateTime::from_timestamp_millis(due).unwrap().to_rfc3339(),
            "repeat": "daily"
        });
        let mut input = read_request(&serde_json::to_vec(&request).unwrap()[..]).unwrap();
        for _ in 0..2 {
            store.change(input.action().unwrap().0, now()).unwrap();
        }
        input.title = "不同事项".into();
        assert!(store.change(input.action().unwrap().0, now()).is_err());
        assert_eq!(store.next_alarm().unwrap(), Some(due));
        let batch = store.take_due(due).unwrap().center.unwrap();
        assert_eq!(batch.count, 1);
        assert_eq!(batch.message(), "给客户回电话 · 每天");
    }

    #[test]
    fn vague_or_unsupported_inputs_are_rejected() {
        let mut request = serde_json::json!({
            "requestId": "2b1d9e55-fc96-4afa-bd89-21eb9ee2d30d",
            "title": "打卡", "at": "明天下午"
        });
        assert!(serde_json::from_value::<Request>(request.clone())
            .unwrap()
            .action()
            .is_err());
        request["repeat"] = "weekdays".into();
        assert!(serde_json::from_value::<Request>(request).is_err());
    }
}
