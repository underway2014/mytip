use crate::{
    desktop,
    store::{error, now, CenterPage, Change, Result},
    Core,
};
use serde::Serialize;
use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder,
};

const PREFIX: &str = "center-";

#[derive(Clone, Serialize)]
struct Counts {
    current: usize,
    extra: usize,
}

// The scheduler alone creates and retires windows. Arrivals behind the current
// batch only change a counter in the existing window.
pub fn sync(app: &AppHandle) -> Result<()> {
    let core = app.state::<Core>();
    let page = core.db()?.center_page()?;
    let wanted = page.as_ref().map(|p| format!("{PREFIX}{}", p.batch));
    for (label, window) in app.webview_windows() {
        if label.starts_with(PREFIX) && Some(&label) != wanted.as_ref() {
            window.destroy().map_err(error)?;
        }
    }
    if let (Some(page), Some(label)) = (page, wanted) {
        if let Some(window) = app.get_webview_window(&label) {
            let stage_label = format!("stage-{}", page.batch);
            if let Some(stage) = app.get_webview_window(&stage_label) {
                let _ = stage.emit_to(
                    stage.label(),
                    "stage-counts",
                    Counts {
                        current: page.group.count,
                        extra: page.extra,
                    },
                );
            }
            window
                .emit_to(
                    window.label(),
                    "center-counts",
                    Counts {
                        current: page.group.count,
                        extra: page.extra,
                    },
                )
                .map_err(error)?;
        } else if let Err(e) = present(app, &label, &page) {
            eprintln!("无法打开中央提醒: {e}");
            core.db()?.dismiss_batch(page.batch)?;
            core.wake();
            crate::send_system(app, &page.group.message(), page.stamp, true)?;
        }
    }
    Ok(())
}
fn present(app: &AppHandle, label: &str, page: &CenterPage) -> Result<()> {
    let data = serde_json::to_string(page).map_err(error)?;
    card_window(app, label, "index.html?center", "桌角日历提醒")
        .initialization_script(format!("window.__MYTIP_CENTER__={data};"))
        .build()
        .map_err(error)?;
    Ok(())
}

fn card_window<'a>(
    app: &'a AppHandle,
    label: &str,
    url: &str,
    title: &str,
) -> WebviewWindowBuilder<'a, tauri::Wry, AppHandle> {
    WebviewWindowBuilder::new(app, label, WebviewUrl::App(url.into()))
        .title(title)
        .inner_size(340., 202.)
        .decorations(false)
        .resizable(false)
        .skip_taskbar(true)
        .always_on_top(true)
        .visible(false)
        .focused(false)
}

#[tauri::command]
pub async fn open_welcome(window: WebviewWindow) -> Result<()> {
    let app = window.app_handle();
    if window.label() != "main" || !window.is_visible().map_err(error)? {
        return Ok(());
    }
    if app.get_webview_window("welcome").is_none()
        && app.state::<Core>().db()?.pref("welcomePending")?.is_some()
    {
        card_window(app, "welcome", "index.html?welcome", "欢迎使用桌角日历")
            .build()
            .map_err(error)?;
    }
    Ok(())
}

#[tauri::command]
pub async fn finish_welcome(window: WebviewWindow, add: bool) -> Result<()> {
    if window.label() != "welcome" {
        return Err("无效的欢迎窗口".into());
    }
    if add {
        let app = window.app_handle();
        desktop::show(app);
        app.emit_to("main", "open-editor", ()).map_err(error)?;
    }
    window.destroy().map_err(error)
}
fn window_batch(window: &WebviewWindow) -> Result<i64> {
    window
        .label()
        .strip_prefix(PREFIX)
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| "无效的提醒窗口".into())
}
#[tauri::command]
pub async fn center_ready(window: WebviewWindow) -> Result<()> {
    if window.label() == "welcome" {
        let main = window.get_webview_window("main").ok_or("窗口未就绪")?;
        if !main.is_visible().map_err(error)? {
            return window.destroy().map_err(error);
        }
        if let Err(e) = reveal(&window) {
            window.destroy().map_err(error)?;
            return Err(e);
        }
        window.state::<Core>().db()?.clear_welcome()?;
        if main.is_focused().map_err(error)? {
            window.set_focus().map_err(error)?;
        }
        return Ok(());
    }
    let batch = window_batch(&window)?;
    let app = window.app_handle();
    let core = app.state::<Core>();
    let page = core.db()?.center_page()?;
    if let Some(page) = page.filter(|p| p.batch == batch) {
        if let Err(e) = reveal(&window) {
            eprintln!("无法显示中央提醒: {e}");
            core.db()?.dismiss_batch(batch)?;
            core.wake();
            return crate::send_system(app, &page.group.message(), page.stamp, true);
        }
    }
    // The listener is now installed, including when another batch arrived during load.
    core.wake();
    Ok(())
}

pub fn close_requested(window: &tauri::Window) {
    if let Some(batch) = window
        .label()
        .strip_prefix(PREFIX)
        .and_then(|s| s.parse().ok())
    {
        let core = window.state::<Core>();
        if let Err(e) = core.db().and_then(|db| db.dismiss_batch(batch)) {
            eprintln!("{e}");
        }
        core.wake();
    }
}

fn reveal(window: &WebviewWindow) -> Result<()> {
    let monitor = window
        .cursor_position()
        .ok()
        .and_then(|p| window.monitor_from_point(p.x, p.y).ok().flatten())
        .or(window.primary_monitor().map_err(error)?)
        .ok_or("找不到显示器")?;
    let area = monitor.work_area();
    // Position on the target monitor before sizing so Windows applies that monitor's DPI.
    window.set_position(area.position).map_err(error)?;
    window
        .set_size(PhysicalSize::new(
            ((340.0 * monitor.scale_factor()).round() as u32).min(area.size.width),
            ((202.0 * monitor.scale_factor()).round() as u32).min(area.size.height),
        ))
        .map_err(error)?;
    let outer = window.outer_size().map_err(error)?;
    window
        .set_position(PhysicalPosition::new(
            area.position.x + (area.size.width as i32 - outer.width as i32) / 2,
            area.position.y + (area.size.height as i32 - outer.height as i32) / 2,
        ))
        .map_err(error)?;
    #[cfg(not(target_os = "macos"))]
    if let Ok(theme) = window.theme() {
        desktop::update_background(window, theme);
    }
    show_passive(window)
}
pub fn show_passive(window: &WebviewWindow) -> Result<()> {
    // Show without stealing the foreground application's keyboard focus.
    #[cfg(windows)]
    {
        #[link(name = "user32")]
        extern "system" {
            fn ShowWindow(hwnd: isize, cmd: i32) -> i32;
        }
        let hwnd = window.hwnd().map_err(error)?.0 as isize;
        unsafe {
            ShowWindow(hwnd, 4);
        } // SW_SHOWNOACTIVATE
        Ok(())
    }
    #[cfg(not(windows))]
    window.show().map_err(error)
}

#[tauri::command]
pub async fn center_action(
    window: WebviewWindow,
    app: AppHandle,
    action: String,
    id: Option<String>,
) -> Result<()> {
    let batch = window_batch(&window)?;
    let core = app.state::<Core>();
    {
        let mut db = core.db()?;
        let Some(page) = db.center_page()?.filter(|p| p.batch == batch) else {
            core.wake();
            return Ok(());
        };
        match action.as_str() {
            "complete" | "snooze" => {
                if page.group.count != 1 || id.as_deref() != Some(&page.group.first.id) {
                    return Err("提醒已变更，请重新查看".into());
                }
                let id = page.group.first.id;
                if db.popup_pending(&id, page.stamp)? {
                    let change = if action == "complete" {
                        Change::Complete { id }
                    } else {
                        Change::Snooze { id }
                    };
                    db.change(change, now())?;
                }
            }
            "view" | "dismiss" => (),
            _ => return Err("无效的提醒操作".into()),
        }
        db.dismiss_batch(batch)?;
        if let Some(stage) = app.get_webview_window(&format!("stage-{batch}")) {
            let _ = stage.emit_to(stage.label(), "stage-result", &action);
        }
    }
    core.wake();
    let _ = app.emit_to("main", "reminders-changed", ());
    if action == "view" {
        desktop::show(&app);
        app.emit_to("main", "view-due", ()).map_err(error)?;
    }
    Ok(())
}
