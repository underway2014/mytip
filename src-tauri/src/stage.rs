use crate::{
    center, scenes,
    store::{error, Result},
    Core,
};
use serde::Serialize;
use tauri::{Emitter, Manager, PhysicalPosition, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

fn batch(window: &WebviewWindow, prefix: &str) -> Result<i64> {
    window
        .label()
        .strip_prefix(prefix)
        .and_then(|s| s.parse().ok())
        .ok_or("无效的场景窗口".into())
}
fn bubble(stage: &WebviewWindow) -> Result<WebviewWindow> {
    let id = batch(stage, "stage-")?;
    stage
        .app_handle()
        .get_webview_window(&format!("center-{id}"))
        .ok_or("提醒已关闭".into())
}
fn fit(stage: &WebviewWindow, bubble: &WebviewWindow) -> Result<()> {
    let monitor = bubble
        .current_monitor()
        .map_err(error)?
        .or(bubble.primary_monitor().map_err(error)?)
        .ok_or("无可用显示器")?;
    let area = monitor.work_area();
    stage.set_position(area.position).map_err(error)?;
    stage.set_size(area.size).map_err(error)
}
#[tauri::command]
pub async fn scene_start(window: WebviewWindow) -> Result<()> {
    let id = batch(&window, "center-")?;
    let app = window.app_handle();
    let key = scenes::active(app)?;
    if key.is_empty() {
        return Ok(());
    }
    let label = format!("stage-{id}");
    if app.get_webview_window(&label).is_some() {
        return Ok(());
    }
    let stage = WebviewWindowBuilder::new(
        app,
        &label,
        WebviewUrl::App(format!("index.html?stage={key}").into()),
    )
    .title("桌角日历角色动画")
    .transparent(true)
    .shadow(false)
    .decorations(false)
    .resizable(false)
    .skip_taskbar(true)
    .focused(false)
    .focusable(false)
    .always_on_top(true)
    .visible(false)
    .build()
    .map_err(error)?;
    let result = (|| {
        stage.set_ignore_cursor_events(true).map_err(error)?;
        fit(&stage, &bubble(&stage)?)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = stage.destroy();
    }
    result
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Info {
    corner_x: f64,
    corner_y: f64,
    count: usize,
    extra: usize,
}
#[tauri::command]
pub async fn scene_environment(window: WebviewWindow) -> Result<Info> {
    let card = bubble(&window)?;
    fit(&window, &card)?;
    let origin = window.inner_position().map_err(error)?;
    let size = window.inner_size().map_err(error)?;
    let scale = window.scale_factor().map_err(error)?;
    let main = window
        .app_handle()
        .get_webview_window("main")
        .and_then(|w| w.outer_position().ok())
        .unwrap_or(origin);
    let id = batch(&window, "stage-")?;
    let page = window
        .state::<Core>()
        .db()?
        .center_page()?
        .filter(|p| p.batch == id)
        .ok_or("提醒已关闭")?;
    Ok(Info {
        corner_x: ((f64::from(main.x) - f64::from(origin.x)) / scale)
            .clamp(0., size.width as f64 / scale),
        corner_y: ((f64::from(main.y) - f64::from(origin.y)) / scale)
            .clamp(0., size.height as f64 / scale),
        count: page.group.count,
        extra: page.extra,
    })
}
#[tauri::command]
pub async fn scene_anchor(window: WebviewWindow, x: f64, y: f64) -> Result<()> {
    if !x.is_finite() || !y.is_finite() {
        return Err("坐标无效".into());
    }
    let card = bubble(&window)?;
    let origin = window.inner_position().map_err(error)?;
    let area = window.inner_size().map_err(error)?;
    let size = card.outer_size().map_err(error)?;
    let scale = window.scale_factor().map_err(error)?;
    let px = (x * scale - f64::from(size.width) / 2.)
        .clamp(0., area.width.saturating_sub(size.width) as f64);
    let py = (y * scale - f64::from(size.height))
        .clamp(0., area.height.saturating_sub(size.height) as f64);
    card.set_position(PhysicalPosition::new(
        origin.x.saturating_add(px.round() as i32),
        origin.y.saturating_add(py.round() as i32),
    ))
    .map_err(error)
}
#[tauri::command]
pub async fn scene_stop(window: WebviewWindow) -> Result<()> {
    batch(&window, "stage-")?;
    window.destroy().map_err(error)
}
pub fn retire(app: &tauri::AppHandle, id: &str) {
    if let Some(stage) = app.get_webview_window(&format!("stage-{id}")) {
        let _ = stage.emit_to(stage.label(), "stage-retire", ());
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(800));
            let _ = stage.destroy();
        });
    }
}

#[tauri::command]
pub async fn scene_reveal(window: WebviewWindow) -> Result<()> {
    bubble(&window)?;
    center::show_passive(&window)
}
