#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#[cfg(windows)]
mod autostart;
mod backup;
mod backup_ui;
mod center;
mod desktop;
mod recurrence;
mod reminder_cli;
mod scenes;
mod settings;
mod skill_export;
mod stage;
mod store;
mod updates;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{
    mpsc::{sync_channel, Receiver, SyncSender},
    Mutex, MutexGuard,
};
use std::time::Duration;
use store::{error, now, Change, ReminderPage, Result, Store, Summary};
use tauri::{AppHandle, Emitter, Manager, State};
#[cfg(not(windows))]
use tauri_plugin_notification::NotificationExt;

struct StartHidden(AtomicBool);

struct Core {
    store: Mutex<Store>,
    signal: SyncSender<()>,
    rebase: AtomicBool,
}
impl Core {
    fn db(&self) -> Result<MutexGuard<'_, Store>> {
        self.store.lock().map_err(|_| "提醒数据库不可用".into())
    }
    fn wake(&self) {
        let _ = self.signal.try_send(());
    }
    fn reminders_changed(&self, app: &AppHandle) {
        self.wake();
        let _ = app.emit("reminders-changed", ());
    }
}
#[tauri::command]
async fn summary(state: State<'_, Core>, day: Option<[i64; 2]>) -> Result<Summary> {
    state.db()?.summary(now(), day.unwrap_or([0, 0]))
}
#[tauri::command]
async fn repeat_rule(state: State<'_, Core>, id: String) -> Result<String> {
    state.db()?.repeat_rule(&id)
}
#[tauri::command]
async fn counts(state: State<'_, Core>, boundaries: Vec<i64>) -> Result<Vec<i64>> {
    state.db()?.counts(&boundaries)
}
#[tauri::command]
async fn page(
    state: State<'_, Core>,
    start: i64,
    end: i64,
    completed: bool,
    index: u32,
) -> Result<ReminderPage> {
    state.db()?.page(start, end, completed, index)
}
#[tauri::command]
async fn overdue_page(
    state: State<'_, Core>,
    token: Option<String>,
    series: Option<String>,
    index: u32,
) -> Result<store::overdue::Page> {
    state
        .db()?
        .overdue_page(now(), token.as_deref(), series.as_deref(), index)
}
#[tauri::command]
async fn overdue_select(
    app: AppHandle,
    state: State<'_, Core>,
    token: String,
    action: store::overdue::Selection,
) -> Result<usize> {
    let changed = state.db()?.overdue_select(&token, action, now())?;
    if changed > 0 {
        state.wake();
        let _ = app.emit("reminders-changed", ());
    }
    Ok(changed)
}
#[tauri::command]
async fn change(app: AppHandle, action: Change) -> Result<()> {
    let state = app.state::<Core>();
    let mut db = state.db()?;
    apply_change(&mut db, &app.state::<updates::UpdatePolicy>(), action)?;
    drop(db);
    state.reminders_changed(&app);
    Ok(())
}
fn apply_change(db: &mut Store, policy: &updates::UpdatePolicy, action: Change) -> Result<()> {
    policy.allow_change(&action)?;
    db.change(action, now())
}

#[tauri::command]
fn ready(app: AppHandle) {
    if app.state::<StartHidden>().0.load(Ordering::Relaxed) {
        desktop::hide(&app);
    } else {
        desktop::show(&app);
    }
}

#[cfg(windows)]
fn notify(app: &AppHandle, body: &str) -> Result<()> {
    tauri_winrt_notification::Toast::new(&app.config().identifier)
        .title("桌角日历")
        .text1(body)
        .show()
        .map_err(error)
}

#[cfg(not(windows))]
fn notify(app: &AppHandle, body: &str) -> Result<()> {
    app.notification()
        .builder()
        .title("桌角日历")
        .body(body)
        .show()
        .map_err(error)
}

fn send_system(app: &AppHandle, body: &str, at: i64, centered: bool) -> Result<()> {
    if let Err(e) = notify(app, body) {
        eprintln!("系统通知发送失败: {e}");
        app.state::<Core>()
            .db()?
            .0
            .execute(
                "UPDATE reminders SET notification_failed=1 WHERE notified=?1 AND centered=?2",
                rusqlite::params![at, centered],
            )
            .map_err(error)?;
        let _ = app.emit_to("main", "reminders-changed", ());
    }
    Ok(())
}

fn tick(app: &AppHandle) -> Result<Option<i64>> {
    let core = app.state::<Core>();
    let mut db = core.db()?;
    if core.rebase.swap(false, Ordering::AcqRel) {
        if let Err(e) = db.rebase_series() {
            core.rebase.store(true, Ordering::Release);
            return Err(e);
        }
        let _ = app.emit("clock-changed", ());
    }
    let at = now();
    let batch = db.take_due(at)?;
    let deadline = db.next_alarm()?;
    drop(db);
    if batch.center.is_some() || batch.system.is_some() {
        let _ = app.emit_to("main", "reminders-changed", ());
    }
    if let Some(body) = batch.system {
        send_system(app, &body, at, false)?;
    }
    center::sync(app)?;
    Ok(deadline)
}
fn scheduler(app: AppHandle, rx: Receiver<()>) {
    loop {
        let deadline = match tick(&app) {
            Ok(t) => t,
            Err(e) => {
                eprintln!("调度失败: {e}");
                Some(now() + 30_000)
            }
        };
        #[cfg(not(target_os = "windows"))]
        let deadline = deadline.map(|t| t.min(now() + 60_000));
        match deadline {
            Some(t) => {
                if matches!(
                    rx.recv_timeout(Duration::from_millis((t - now()).max(0) as u64)),
                    Err(std::sync::mpsc::RecvTimeoutError::Disconnected)
                ) {
                    break;
                }
            }
            None => {
                if rx.recv().is_err() {
                    break;
                }
            }
        }
    }
}
fn main() {
    let args: Vec<_> = std::env::args_os()
        .skip(1)
        .map(|s| s.to_string_lossy().into_owned())
        .collect();
    let context = tauri::generate_context!();
    if args.first().is_some_and(|a| a == "reminder") {
        std::process::exit(reminder_cli::run(&context.config().identifier, &args));
    }
    let builder =
        tauri::Builder::default().plugin(tauri_plugin_single_instance::init(|app, args, _| {
            if let [_, flag, ticket] = args.as_slice() {
                if flag == reminder_cli::DISPATCH {
                    reminder_cli::dispatch(app, ticket);
                    return;
                }
            }
            if !args.iter().any(|s| s == "--autostart") {
                desktop::show(app);
            }
        }));
    #[cfg(not(windows))]
    let builder = builder.plugin(tauri_plugin_notification::init());
    #[cfg(target_os = "macos")]
    let builder = builder.on_page_load(|webview, page| {
        if matches!(page.event(), tauri::webview::PageLoadEvent::Finished) {
            desktop::follow_macos_appearance(webview);
        }
    });
    builder
        .manage(updates::UpdatePolicy::default())
        .manage(settings::Opening(Mutex::new(())))
        .manage(backup_ui::DialogLock(Mutex::new(())))
        .manage(StartHidden(AtomicBool::new(
            std::env::args_os().any(|a| a == "--autostart"),
        )))
        .invoke_handler(tauri::generate_handler![
            summary,
            overdue_page,
            overdue_select,
            repeat_rule,
            counts,
            page,
            change,
            scenes::scene_library,
            scenes::scene_manage,
            scenes::scene_payload,
            stage::scene_start,
            stage::scene_stop,
            stage::scene_environment,
            stage::scene_anchor,
            stage::scene_reveal,
            settings::open_settings,
            settings::read_settings,
            settings::write_setting,
            settings::preview_transparency,
            settings::settings_backup,
            skill_export::export_reminder_skill,
            updates::check_update,
            updates::open_update_download,
            desktop::layout,
            center::open_welcome,
            center::finish_welcome,
            center::center_ready,
            center::center_action,
            ready
        ])
        .setup(move |app| {
            let dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&dir)?;
            let mut db = Store::open(&dir.join("calendar.sqlite3"))?;
            #[cfg(windows)]
            {
                let marker = dir.join("upgraded-before-launch");
                if marker.try_exists()? {
                    db.clear_welcome()?;
                    let _ = std::fs::remove_file(marker);
                }
            }
            db.rebase_series()?;
            db.recover_due(now())?; // Previously missed reminders are presented on the card at startup.
            let (signal, rx) = sync_channel(1);
            app.manage(Core {
                store: Mutex::new(db),
                signal,
                rebase: AtomicBool::new(false),
            });
            let w = app.get_webview_window("main").ok_or("窗口未就绪")?;
            desktop::place(&w, &app.state::<Core>(), "card", false)?;
            desktop::tray(app.handle())?;
            #[cfg(target_os = "windows")]
            desktop::broadcasts::install(&w)?;
            let handle = app.handle().clone();
            std::thread::Builder::new()
                .name("reminders".into())
                .spawn(move || scheduler(handle, rx))?;
            if let [flag, ticket] = args.as_slice() {
                if flag == reminder_cli::DISPATCH {
                    reminder_cli::dispatch(app.handle(), ticket);
                }
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if let Some(id) = window.label().strip_prefix("center-") {
                if matches!(event, tauri::WindowEvent::Destroyed) {
                    stage::retire(window.app_handle(), id);
                }
            }
            if window.label().starts_with("stage-") || window.label() == "welcome" {
                return;
            }
            if window.label() == "settings" {
                if matches!(event, tauri::WindowEvent::Destroyed) {
                    let _ = settings::broadcast(window.app_handle());
                    let _ = window.emit_to("main", "settings-closed", ());
                }
                return;
            }
            if window.label() != "main" {
                if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                    api.prevent_close();
                    center::close_requested(window);
                }
                return;
            }
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                desktop::hide(window.app_handle());
            }
        })
        .run(context)
        .expect("桌角日历启动失败");
}
