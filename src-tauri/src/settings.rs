use crate::{
    backup_ui, desktop,
    store::{error, Result},
    Core,
};
use serde::{Deserialize, Serialize};
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

pub struct Opening(pub Mutex<()>);

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    transparency: u8,
    card_rows: u8,
    show_lunar: bool,
    pinned: bool,
    default_centered: bool,
    default_manual: bool,
    autostart: Option<bool>,
}

#[derive(Deserialize)]
#[serde(tag = "key", content = "value", rename_all = "camelCase")]
pub enum Setting {
    Transparency(u8),
    CardRows(u8),
    ShowLunar(bool),
    Pinned(bool),
    Autostart(bool),
    DefaultCentered(bool),
    DefaultManual(bool),
}

pub fn card_rows(db: &crate::store::Store) -> Result<u8> {
    Ok(db
        .pref("cardRows")?
        .and_then(|v| v.parse().ok())
        .filter(|n| (1..=3).contains(n))
        .unwrap_or(2))
}

#[tauri::command]
pub fn read_settings(app: AppHandle) -> Result<Settings> {
    let core = app.state::<Core>();
    let db = core.db()?;
    Ok(Settings {
        transparency: db
            .pref("transparency")?
            .and_then(|v| v.parse().ok())
            .unwrap_or(0),
        card_rows: card_rows(&db)?,
        show_lunar: db.pref("showLunar")?.as_deref() != Some("false"),
        pinned: db.pref("pinned")?.as_deref() == Some("true"),
        default_centered: crate::store::delivery_preference(&db.0, "defaultCentered", None)?,
        default_manual: crate::store::delivery_preference(&db.0, "defaultManual", None)?,
        #[cfg(windows)]
        autostart: crate::autostart::enabled(desktop::autostart_name(&app)).ok(),
        #[cfg(not(windows))]
        autostart: None,
    })
}

pub fn broadcast(app: &AppHandle) -> Result<()> {
    app.emit("settings-changed", read_settings(app.clone())?)
        .map_err(error)
}

pub fn apply(app: &AppHandle, setting: Setting) -> Result<()> {
    let core = app.state::<Core>();
    match setting {
        Setting::Transparency(value) => {
            if value > 100 {
                return Err("透明度范围为 0–100%".into());
            }
            core.db()?.set_pref("transparency", &value.to_string())?;
        }
        Setting::CardRows(value) => {
            if !(1..=3).contains(&value) {
                return Err("首页条数范围为 1–3".into());
            }
            core.db()?.set_pref("cardRows", &value.to_string())?;
        }
        Setting::ShowLunar(value) => core.db()?.set_pref("showLunar", &value.to_string())?,
        Setting::Pinned(value) => desktop::set_pinned(app, value)?,
        #[cfg(windows)]
        Setting::Autostart(value) => desktop::set_autostart(app, value)?,
        #[cfg(not(windows))]
        Setting::Autostart(_) => return Err("此平台未提供登录启动设置".into()),
        Setting::DefaultCentered(value) => {
            core.db()?.set_pref("defaultCentered", &value.to_string())?
        }
        Setting::DefaultManual(value) => {
            core.db()?.set_pref("defaultManual", &value.to_string())?
        }
    }
    broadcast(app)
}

#[tauri::command]
pub fn write_setting(window: WebviewWindow, setting: Setting) -> Result<()> {
    if window.label() != "settings" {
        return Err("请从设置窗口操作".into());
    }
    apply(window.app_handle(), setting)
}

#[tauri::command]
pub fn preview_transparency(window: WebviewWindow, value: u8) -> Result<()> {
    if window.label() != "settings" || value > 100 {
        return Err("透明度无效".into());
    }
    window
        .emit_to("main", "transparency-preview", value)
        .map_err(error)
}

#[tauri::command]
pub fn settings_backup(window: WebviewWindow, importing: bool) -> Result<()> {
    if window.label() != "settings" {
        return Err("请从设置窗口操作".into());
    }
    backup_ui::open(window.app_handle(), window.clone(), importing);
    Ok(())
}

#[tauri::command]
pub async fn open_settings(app: AppHandle) -> Result<()> {
    let opening = app.state::<Opening>();
    let _guard = opening.0.lock().map_err(error)?;
    let main = app.get_webview_window("main").ok_or("窗口未就绪")?;
    if !main.is_visible().map_err(error)? {
        desktop::show(&app);
    }
    let window = if let Some(window) = app.get_webview_window("settings") {
        window.unminimize().map_err(error)?;
        window
    } else {
        let new_window = WebviewWindowBuilder::new(
            &app,
            "settings",
            WebviewUrl::App("index.html?settings".into()),
        )
        .title("桌角日历设置")
        .inner_size(436., 530.)
        .min_inner_size(340., 320.)
        .visible(false)
        .build()
        .map_err(error)?;
        if desktop::place_settings(&main, &new_window).is_err() {
            let _ = new_window.center();
        }
        new_window
    };
    window.show().map_err(error)?;
    window.set_focus().map_err(error)?;
    main.emit_to("main", "settings-preview-card", ())
        .map_err(error)
}
