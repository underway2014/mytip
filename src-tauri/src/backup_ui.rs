use crate::{
    backup, desktop,
    store::{error, Result},
    Core,
};
use chrono::{DateTime, Local};
use rfd::{FileDialog, MessageButtons, MessageDialog, MessageDialogResult, MessageLevel};
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager, WebviewWindow};

pub struct DialogLock(pub Mutex<()>);

pub fn open(app: &AppHandle, window: WebviewWindow, importing: bool) {
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<DialogLock>();
        let Ok(_dialog) = state.0.try_lock() else {
            return;
        };
        if let Err(message) = run(&app, &window, importing) {
            MessageDialog::new()
                .set_parent(&window)
                .set_level(MessageLevel::Error)
                .set_title(if importing {
                    "导入备份失败"
                } else {
                    "导出失败"
                })
                .set_description(message)
                .show();
        }
    });
}

fn run(app: &AppHandle, window: &WebviewWindow, importing: bool) -> Result<()> {
    let directory = app.path().app_data_dir().map_err(error)?;
    let picker = FileDialog::new()
        .set_parent(window)
        .add_filter("桌角日历 JSON 备份", &["json"]);
    let message = if importing {
        let Some(source) = picker.set_title("导入备份").pick_file() else {
            return Ok(());
        };
        let preview = backup::preview(&source)?;
        let date = DateTime::from_timestamp_millis(preview.exported_at)
            .ok_or("备份时间无效")?
            .with_timezone(&Local)
            .format("%Y-%m-%d %H:%M")
            .to_string();
        let details = format!("文件：{}\n备份时间：{date}\n待办 {} 条，已完成 {} 条，重复组 {} 个。\n\n恢复将替换本机全部提醒和应用设置，并关闭当前编辑。替换前会自动保存本机数据。确定恢复？",
            source.display(), preview.pending, preview.completed, preview.series);
        if MessageDialog::new()
            .set_parent(window)
            .set_title("确认替换本机数据")
            .set_level(MessageLevel::Warning)
            .set_buttons(MessageButtons::OkCancel)
            .set_description(details)
            .show()
            != MessageDialogResult::Ok
        {
            return Ok(());
        }
        let core = app.state::<Core>();
        let main = app.get_webview_window("main").ok_or("日历窗口未就绪")?;
        main.set_enabled(false).map_err(error)?;
        let restored = core
            .db()
            .and_then(|mut store| preview.restore(&mut store, &directory.join("backups")));
        if restored.is_ok() {
            core.wake();
            let _ = app.emit("backup-restored", ());
            let _ = crate::settings::broadcast(app);
        }
        let enabled = main.set_enabled(true);
        let recovery = restored?;
        let mut message = format!(
            "数据已恢复。恢复前的本机备份保存在：\n{}",
            recovery.display()
        );
        if let Err(e) = enabled
            .map_err(error)
            .and_then(|_| desktop::restore_preferences(app, &main))
        {
            message.push_str(&format!("\n窗口设置未能立即应用：{e}"));
        }
        message
    } else {
        let filename = format!("桌角日历-{}.json", Local::now().format("%Y-%m-%d"));
        let Some(path) = picker
            .set_title("导出全部数据（提醒正文以明文保存）")
            .set_file_name(filename)
            .save_file()
        else {
            return Ok(());
        };
        backup::export(&directory.join("calendar.sqlite3"), &path)?;
        format!("全部数据已导出到：\n{}", path.display())
    };
    MessageDialog::new()
        .set_parent(window)
        .set_title("备份与恢复")
        .set_description(message)
        .show();
    Ok(())
}
