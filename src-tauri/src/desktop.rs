use crate::{
    store::{error, Result},
    Core,
};
use tauri::menu::{CheckMenuItem, Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, Monitor, PhysicalPosition, PhysicalSize, WebviewWindow};

#[cfg(target_os = "macos")]
pub fn follow_macos_appearance(webview: &tauri::Webview) {
    extern "C" {
        fn mytip_follow_appearance(view: *mut std::ffi::c_void, opaque_card: bool);
    }
    let card = webview.label() == "welcome" || webview.label().starts_with("center-");
    if let Err(error) = webview.with_webview(move |native| {
        // Tauri supplies a live WKWebView on the main thread. The observer keeps a weak reference.
        unsafe { mytip_follow_appearance(native.inner(), card) };
    }) {
        eprintln!("无法同步 macOS 外观: {error}");
    }
}

#[cfg(not(target_os = "macos"))]
pub fn update_background(window: &WebviewWindow, theme: tauri::Theme) {
    use tauri::window::Color;
    let color = match theme {
        tauri::Theme::Dark => Color(36, 35, 31, 255),
        _ => Color(250, 248, 243, 255),
    };
    let _ = window.set_background_color(Some(color));
}

fn dimensions(view: &str, card_height: i32) -> Result<(i32, i32)> {
    match view {
        "card" => Ok((240, card_height)),
        "today" => Ok((336, 400)),
        "calendar" => Ok((336, 520)),
        "overdue" => Ok((336, 370)),
        "editor" => Ok((320, 470)),
        "update" => Ok((320, 250)),
        "detail" => Ok((320, 290)),
        _ => Err("未知窗口布局".into()),
    }
}
fn contains(m: &Monitor, x: i32, y: i32) -> bool {
    let a = m.work_area();
    x >= a.position.x
        && y >= a.position.y
        && x < a.position.x + a.size.width as i32
        && y < a.position.y + a.size.height as i32
}
#[tauri::command]
pub async fn layout(
    window: WebviewWindow,
    state: tauri::State<'_, Core>,
    view: String,
    moved: bool,
) -> Result<()> {
    place(&window, &state, &view, moved)
}
fn card_height(state: &Core) -> Result<i32> {
    let db = state.db()?;
    let limit = crate::settings::card_rows(&db)?;
    let rows: u8 =
        db.0.query_row(
            "SELECT count(*) FROM (SELECT 1 FROM reminders WHERE done IS NULL AND due>? LIMIT ?)",
            rusqlite::params![crate::store::now(), limit],
            |r| r.get(0),
        )
        .map_err(error)?;
    Ok(match rows {
        0 | 1 => 140,
        2 => 188,
        _ => 224,
    })
}
pub fn place(window: &WebviewWindow, state: &Core, view: &str, moved: bool) -> Result<()> {
    let card_height = card_height(state)?;
    let (width, height) = dimensions(view, card_height)?;
    let saved = state
        .db()?
        .pref("anchor")?
        .and_then(|s| serde_json::from_str::<(i32, i32)>(&s).ok());
    let monitors = window.available_monitors().map_err(error)?;
    let current = window.outer_position().map_err(error)?;
    let position = if moved && view == "card" {
        Some((current.x, current.y))
    } else {
        saved
    };
    let selected = position
        .and_then(|(x, y)| {
            monitors
                .iter()
                .find(|m| contains(m, x.saturating_add(8), y.saturating_add(8)))
        })
        .cloned();
    let restore = selected.is_some();
    let monitor = selected
        .or(window.primary_monitor().map_err(error)?)
        .ok_or("找不到显示器")?;
    let area = monitor.work_area();
    let px = |v: i32| (v as f64 * monitor.scale_factor()).round() as i32;
    let (left, top) = (area.position.x, area.position.y);
    let (right, bottom) = (left + area.size.width as i32, top + area.size.height as i32);
    let (cw, ch) = (px(240).min(right - left), px(card_height).min(bottom - top));
    let (mut x, mut y) = position
        .filter(|_| restore)
        .unwrap_or((right - cw - px(16), top + px(16)));
    if moved {
        if (x - left).abs() <= px(12) {
            x = left + px(16)
        } else if (right - x - cw).abs() <= px(12) {
            x = right - cw - px(16)
        }
        if (y - top).abs() <= px(12) {
            y = top + px(16)
        } else if (bottom - y - ch).abs() <= px(12) {
            y = bottom - ch - px(16)
        }
    }
    x = x.clamp(left, right - cw);
    y = y.clamp(top, bottom - ch);
    if Some((x, y)) != saved {
        state
            .db()?
            .set_pref("anchor", &serde_json::to_string(&(x, y)).map_err(error)?)?;
    }
    let w = px(width).min(right - left);
    let h = px(height).min(bottom - top);
    if x - left > right - x - cw {
        x += cw - w
    }
    if y - top > bottom - y - ch {
        y += ch - h
    }
    let dest = PhysicalPosition::new(x.clamp(left, right - w), y.clamp(top, bottom - h));
    let size = PhysicalSize::new(w as u32, h as u32);
    if window.inner_size().map_err(error)? != size {
        window.set_size(size).map_err(error)?;
    }
    if current != dest {
        window.set_position(dest).map_err(error)?;
    }
    Ok(())
}

// Position the settings window next to the saved compact card, even when
// the user opens it from an expanded view anchored on another monitor.
pub fn place_settings(main: &WebviewWindow, settings: &WebviewWindow) -> Result<()> {
    let monitor = main
        .current_monitor()
        .map_err(error)?
        .ok_or("找不到显示器")?;
    let area = monitor.work_area();
    settings.set_position(area.position).map_err(error)?;
    let size = settings.outer_size().map_err(error)?;
    let px = |n: f64| (n * monitor.scale_factor()).round() as i32;
    let left = area.position.x;
    let top = area.position.y;
    let right = left + area.size.width as i32;
    let bottom = top + area.size.height as i32;
    let w = size.width as i32;
    let h = size.height as i32;
    let (cx, cy) = main
        .state::<Core>()
        .db()?
        .pref("anchor")?
        .and_then(|s| serde_json::from_str::<(i32, i32)>(&s).ok())
        .unwrap_or((right - px(256.), top + px(16.)));
    let card_height = card_height(&main.state::<Core>())?;
    let gap = px(12.);
    let max_x = (right - w).max(left);
    let max_y = (bottom - h).max(top);
    let y = cy.clamp(top, max_y);
    let x = cx.clamp(left, max_x);
    let candidates = [
        (cx - w - gap, y),
        (cx + px(240.) + gap, y),
        (x, cy + px(f64::from(card_height)) + gap),
        (x, cy - h - gap),
    ];
    let (x, y) = candidates
        .into_iter()
        .find(|&(x, y)| (left..=max_x).contains(&x) && (top..=max_y).contains(&y))
        .unwrap_or((x, y));
    settings
        .set_position(PhysicalPosition::new(x, y))
        .map_err(error)
}

pub struct TrayMenu {
    toggle: MenuItem<tauri::Wry>,
    pin: CheckMenuItem<tauri::Wry>,
    #[cfg(windows)]
    startup: CheckMenuItem<tauri::Wry>,
}

#[cfg(windows)]
pub fn autostart_name(app: &AppHandle) -> &str {
    app.config()
        .product_name
        .as_deref()
        .unwrap_or(&app.config().identifier)
}

pub fn set_pinned(app: &AppHandle, value: bool) -> Result<()> {
    let core = app.state::<Core>();
    let old = core.db()?.pref("pinned")?.as_deref() == Some("true");
    let window = app.get_webview_window("main").ok_or("窗口未就绪")?;
    let menu = app.state::<TrayMenu>();
    let change = || -> Result<()> {
        window.set_always_on_top(value).map_err(error)?;
        menu.pin.set_checked(value).map_err(error)?;
        core.db()?.set_pref("pinned", &value.to_string())
    };
    if let Err(e) = change() {
        let _ = window.set_always_on_top(old);
        let _ = menu.pin.set_checked(old);
        return Err(e);
    }
    Ok(())
}

#[cfg(windows)]
pub fn set_autostart(app: &AppHandle, value: bool) -> Result<()> {
    let name = autostart_name(app);
    let menu = app.state::<TrayMenu>();
    let old = crate::autostart::enabled(name)?;
    if let Err(e) = crate::autostart::set(name, value) {
        let _ = menu.startup.set_checked(old);
        return Err(e);
    }
    if let Err(e) = menu.startup.set_checked(value) {
        crate::autostart::set(name, old)?;
        let _ = menu.startup.set_checked(old);
        return Err(error(e));
    }
    Ok(())
}

pub fn restore_preferences(app: &AppHandle, window: &WebviewWindow) -> Result<()> {
    let core = app.state::<Core>();
    let pinned = core.db()?.pref("pinned")?.as_deref() == Some("true");
    window.set_always_on_top(pinned).map_err(error)?;
    app.state::<TrayMenu>()
        .pin
        .set_checked(pinned)
        .map_err(error)?;
    place(window, &core, "card", false)
}

fn visibility(app: &AppHandle, visible: bool) -> Result<()> {
    let w = app.get_webview_window("main").ok_or("窗口未就绪")?;
    app.state::<crate::StartHidden>()
        .0
        .store(!visible, std::sync::atomic::Ordering::Relaxed);
    if visible {
        w.show().map_err(error)?;
        w.set_focus().map_err(error)?;
    } else {
        w.hide().map_err(error)?;
    }
    #[cfg(windows)]
    w.with_webview(move |platform| {
        use webview2_com::Microsoft::Web::WebView2::Win32::{
            ICoreWebView2_19, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW,
            COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
        };
        use windows_core::Interface;
        // WebView2 COM interfaces are accessed on their owning UI thread.
        unsafe {
            if let Ok(webview) = platform
                .controller()
                .CoreWebView2()
                .and_then(|v| v.cast::<ICoreWebView2_19>())
            {
                let level = if visible {
                    COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
                } else {
                    COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
                };
                let _ = webview.SetMemoryUsageTargetLevel(level);
            }
        }
    })
    .map_err(error)?;
    if let Some(menu) = app.try_state::<TrayMenu>() {
        menu.toggle
            .set_text(if visible {
                "隐藏日历"
            } else {
                "显示日历"
            })
            .map_err(error)?;
    }
    w.emit("calendar-visible", visible).map_err(error)
}
pub fn show(app: &AppHandle) {
    if let Err(e) = visibility(app, true) {
        eprintln!("{e}");
    }
}
pub fn hide(app: &AppHandle) {
    if let Err(e) = visibility(app, false) {
        eprintln!("{e}");
    }
}
pub fn tray(app: &AppHandle) -> Result<()> {
    let pinned = app.state::<Core>().db()?.pref("pinned")?.as_deref() == Some("true");
    let w = app.get_webview_window("main").ok_or("窗口未就绪")?;
    w.set_always_on_top(pinned).map_err(error)?;
    let toggle = MenuItem::with_id(app, "toggle", "隐藏日历", true, None::<&str>).map_err(error)?;
    let add = MenuItem::with_id(app, "add", "添加提醒", true, None::<&str>).map_err(error)?;
    let pin = CheckMenuItem::with_id(app, "pin", "窗口置顶", true, pinned, None::<&str>)
        .map_err(error)?;
    let exit = MenuItem::with_id(app, "exit", "退出", true, None::<&str>).map_err(error)?;
    let menu = Menu::with_items(app, &[&toggle, &add, &pin]).map_err(error)?;
    #[cfg(windows)]
    let startup = CheckMenuItem::with_id(
        app,
        "autostart",
        "登录 Windows 时启动",
        true,
        crate::autostart::enabled(autostart_name(app)).unwrap_or(false),
        None::<&str>,
    )
    .map_err(error)?;
    #[cfg(windows)]
    menu.append(&startup).map_err(error)?;
    for (id, label) in [
        ("settings", "设置…"),
        ("backup-export", "导出全部数据…"),
        ("backup-import", "导入备份…"),
    ] {
        let item = MenuItem::with_id(app, id, label, true, None::<&str>).map_err(error)?;
        menu.append(&item).map_err(error)?;
    }
    menu.append(&exit).map_err(error)?;
    app.manage(TrayMenu {
        toggle,
        pin: pin.clone(),
        #[cfg(windows)]
        startup: startup.clone(),
    });
    let icon = app.default_window_icon().ok_or("应用图标缺失")?.clone();
    TrayIconBuilder::new()
        .icon(icon)
        .tooltip("桌角日历")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show(tray.app_handle());
            }
        })
        .on_menu_event(move |app, event| {
            let Some(w) = app.get_webview_window("main") else {
                return;
            };
            let result: Result<()> = (|| {
                match event.id().as_ref() {
                    "toggle" => visibility(app, !w.is_visible().map_err(error)?)?,
                    "add" => {
                        visibility(app, true)?;
                        w.emit("open-editor", ()).map_err(error)?;
                    }
                    "pin" => crate::settings::apply(
                        app,
                        crate::settings::Setting::Pinned(pin.is_checked().map_err(error)?),
                    )?,
                    #[cfg(windows)]
                    "autostart" => crate::settings::apply(
                        app,
                        crate::settings::Setting::Autostart(startup.is_checked().map_err(error)?),
                    )?,
                    "settings" => {
                        let app = app.clone();
                        tauri::async_runtime::spawn(async move {
                            if let Err(e) = crate::settings::open_settings(app.clone()).await {
                                let _ = app.emit_to("main", "desktop-error", e);
                            }
                        });
                    }
                    id @ ("backup-export" | "backup-import") => {
                        visibility(app, true)?;
                        crate::backup_ui::open(app, w.clone(), id == "backup-import");
                    }
                    "exit" => app.exit(0),
                    _ => (),
                }
                Ok(())
            })();
            if let Err(e) = result {
                eprintln!("托盘操作失败: {e}");
                let _ = w.emit("desktop-error", e);
            }
        })
        .build(app)
        .map_err(error)?;
    Ok(())
}

// Observe Windows broadcasts on the existing window, including while hidden in the tray.
#[cfg(target_os = "windows")]
pub mod broadcasts {
    use super::*;
    use std::sync::OnceLock;
    static APP: OnceLock<AppHandle> = OnceLock::new();
    const WM_TIMECHANGE: u32 = 0x001e;
    const WM_DISPLAYCHANGE: u32 = 0x007e;
    const WM_POWERBROADCAST: u32 = 0x0218;
    const WM_EXITSIZEMOVE: u32 = 0x0232;
    const PBT_APMRESUMESUSPEND: usize = 7;
    const PBT_APMRESUMEAUTOMATIC: usize = 18;
    type Subclass = unsafe extern "system" fn(isize, u32, usize, isize, usize, usize) -> isize;
    #[link(name = "comctl32")]
    extern "system" {
        fn SetWindowSubclass(hwnd: isize, proc: Subclass, id: usize, data: usize) -> i32;
        fn DefSubclassProc(hwnd: isize, msg: u32, w: usize, l: isize) -> isize;
    }
    unsafe extern "system" fn receive(
        hwnd: isize,
        msg: u32,
        w: usize,
        l: isize,
        _id: usize,
        _data: usize,
    ) -> isize {
        if let Some(app) = APP.get() {
            match msg {
                WM_TIMECHANGE | WM_POWERBROADCAST
                    if msg == WM_TIMECHANGE
                        || matches!(w, PBT_APMRESUMESUSPEND | PBT_APMRESUMEAUTOMATIC) =>
                {
                    let core = app.state::<Core>();
                    core.rebase
                        .store(true, std::sync::atomic::Ordering::Release);
                    core.wake();
                }
                WM_DISPLAYCHANGE => {
                    let _ = app.emit("screen-changed", ());
                }
                WM_EXITSIZEMOVE => {
                    let _ = app.emit("drag-ended", ());
                }
                _ => (),
            }
        }
        DefSubclassProc(hwnd, msg, w, l)
    }
    pub fn install(w: &WebviewWindow) -> Result<()> {
        let _ = APP.set(w.app_handle().clone());
        let hwnd = w.hwnd().map_err(error)?.0 as isize;
        // Tauri setup runs on the owning event-loop thread.
        if unsafe { SetWindowSubclass(hwnd, receive, 1, 0) } == 0 {
            return Err(error(std::io::Error::last_os_error()));
        }
        Ok(())
    }
}
