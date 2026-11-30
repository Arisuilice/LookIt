mod adapters;
mod db;
mod models;
mod telemetry_server;
mod window_win;

use chrono::Utc;
use db::{Database, Error};
use models::{AgentTask, HitRect, LookItSettings, Snapshot, SubscriptionQuota, TaskStatus};
use rusqlite::Transaction;
use std::sync::{Arc, Mutex};
use tauri::{
    menu::{Menu, MenuItem},
    tray::TrayIconBuilder,
    AppHandle, Emitter, Manager, State, WebviewWindow,
};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};
use telemetry_server::TelemetryStatus;

#[derive(Default, Clone, Copy)]
pub(crate) struct Region {
    rect: HitRect,
    expanded: bool,
}
#[derive(Clone)]
struct AppState {
    data: Arc<Mutex<Database>>,
    region: Arc<Mutex<Region>>,
    status: Arc<Mutex<TelemetryStatus>>,
    scan_gate: Arc<tokio::sync::Mutex<()>>,
    app: Option<AppHandle>,
}

type Response = Result<Snapshot, String>;

impl AppState {
    fn new(db: Database, app: Option<AppHandle>) -> Self {
        Self {
            data: Arc::new(Mutex::new(db)),
            app,
            region: Default::default(),
            status: Default::default(),
            scan_gate: Default::default(),
        }
    }

    fn change(
        &self,
        edit: impl FnOnce(&mut Snapshot, &Transaction) -> db::Result<()>,
    ) -> db::Result<Snapshot> {
        let mut db = self
            .data
            .lock()
            .map_err(|e| Error::Internal(e.to_string()))?;
        let changed = db.change(Utc::now(), edit)?;
        let snapshot = db.snapshot.clone();
        drop(db);
        if changed {
            if let Some(app) = &self.app {
                let _ = app.emit("lookit://state-updated", &snapshot);
            }
        }
        Ok(snapshot)
    }

    fn update_status(&self, edit: impl FnOnce(&mut TelemetryStatus)) {
        let mut status = self.status.lock().unwrap_or_else(|e| e.into_inner());
        edit(&mut status);
        if let Some(app) = &self.app {
            let _ = app.emit("lookit://telemetry-status", &*status);
        }
    }
}

fn change(state: &AppState, apply: impl FnOnce(&mut Snapshot) -> Result<(), String>) -> Response {
    state
        .change(|data, _| apply(data).map_err(Error::Invalid))
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn get_initial_state(state: State<'_, AppState>) -> Response {
    change(&state, |_| Ok(()))
}

#[tauri::command]
fn set_island_hit_rect(
    state: State<'_, AppState>,
    rect: HitRect,
    expanded: Option<bool>,
) -> Result<(), String> {
    let mut region = state.region.lock().map_err(|e| e.to_string())?;
    region.rect = rect;
    if let Some(expanded) = expanded {
        region.expanded = expanded;
    }
    Ok(())
}

#[tauri::command]
fn set_window_focusable(window: WebviewWindow, focusable: bool) -> Result<(), String> {
    window_win::set_focusable(&window, focusable)
}

#[tauri::command]
fn list_monitors(window: WebviewWindow) -> Result<Vec<String>, String> {
    Ok(window
        .available_monitors()
        .map_err(|e| e.to_string())?
        .into_iter()
        .filter_map(|m| m.name().cloned())
        .collect())
}

fn apply_position(window: &WebviewWindow, settings: &LookItSettings) -> Result<(), String> {
    if settings.monitor == "primary" {
        window_win::position_window(window, settings.anchor.as_str(), settings.offset_y)
    } else {
        window_win::position_on_monitor(
            window,
            settings.anchor.as_str(),
            settings.offset_y,
            &settings.monitor,
        )
    }
}

fn change_window_settings(
    state: &AppState,
    window: &WebviewWindow,
    reposition: bool,
    edit: impl FnOnce(&mut Snapshot, &Transaction) -> db::Result<()>,
) -> Response {
    let mut previous_position = None;
    let result = state.change(|snapshot, tx| {
        let previous = snapshot.settings.clone();
        edit(snapshot, tx)?;
        let next = &snapshot.settings;
        if reposition
            || (next.anchor != previous.anchor
                || next.monitor != previous.monitor
                || next.offset_y != previous.offset_y)
        {
            previous_position = Some(previous);
            apply_position(window, next).map_err(Error::Internal)?;
        }
        Ok(())
    });
    if result.is_err() {
        if let Some(previous) = previous_position {
            apply_position(window, &previous)?;
        }
    }
    result.map_err(|e| e.to_string())
}

#[tauri::command]
fn set_island_position(
    state: State<'_, AppState>,
    window: WebviewWindow,
    anchor: models::Anchor,
    offset_y: i32,
    monitor: Option<String>,
) -> Response {
    change_window_settings(&state, &window, true, |data, _| {
        data.settings.anchor = anchor;
        data.settings.offset_y = offset_y.clamp(0, 200);
        data.settings.monitor = monitor.unwrap_or_else(|| "primary".into());
        Ok(())
    })
}

#[tauri::command]
fn upsert_quota(state: State<'_, AppState>, mut quota: SubscriptionQuota) -> Response {
    quota.validate()?;
    quota.rollover(chrono::Utc::now());
    change(&state, |data| {
        if let Some(old) = data
            .quotas
            .iter_mut()
            .find(|q| q.provider_id == quota.provider_id)
        {
            *old = quota;
        } else {
            data.quotas.push(quota);
        }
        Ok(())
    })
}

#[tauri::command]
fn delete_quota(state: State<'_, AppState>, provider_id: String) -> Response {
    change(&state, |data| {
        data.quotas.retain(|q| q.provider_id != provider_id);
        Ok(())
    })
}

#[tauri::command]
fn use_reset_card(state: State<'_, AppState>, provider_id: String, window_id: String) -> Response {
    change(&state, |data| {
        data.quotas
            .iter_mut()
            .find(|q| q.provider_id == provider_id)
            .ok_or("找不到订阅工具")?
            .use_reset_card(&window_id, chrono::Utc::now())
    })
}

#[tauri::command]
fn update_settings(
    state: State<'_, AppState>,
    window: WebviewWindow,
    mut settings: LookItSettings,
) -> Response {
    change_window_settings(&state, &window, false, |data, _| {
        if !(0..=200).contains(&settings.offset_y) {
            return Err(Error::Invalid("垂直偏移须在 0–200 px 之间".into()));
        }
        settings.auth_token.clone_from(&data.settings.auth_token);
        data.settings = settings;
        Ok(())
    })
}

#[tauri::command]
fn acknowledge_task(state: State<'_, AppState>, id: String) -> Response {
    change(&state, |data| {
        let task: &mut AgentTask = data
            .tasks
            .iter_mut()
            .find(|t| t.id == id)
            .ok_or("找不到任务")?;
        if matches!(task.status, TaskStatus::NeedsApproval | TaskStatus::Failed) {
            task.status = TaskStatus::Completed;
            task.current_step = "已手动解决".into();
            task.step = task.total_steps;
            task.progress = Some(1.0);
            task.updated_at = Utc::now();
            task.finished_at = Some(task.updated_at);
        }
        Ok(())
    })
}

#[tauri::command]
fn dismiss_task(state: State<'_, AppState>, id: String) -> Response {
    state
        .change(|data, tx| db::dismiss(data, tx, &id, Utc::now()))
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn reset_demo_data(state: State<'_, AppState>, window: WebviewWindow) -> Response {
    change_window_settings(&state, &window, true, |data, tx| {
        let mut seed = Snapshot::demo(Utc::now());
        seed.settings
            .auth_token
            .clone_from(&data.settings.auth_token);
        tx.execute("DELETE FROM dismissed_tasks", [])?;
        *data = seed;
        Ok(())
    })
}

#[tauri::command]
fn get_telemetry_status(state: State<'_, AppState>) -> TelemetryStatus {
    state
        .status
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
}

#[tauri::command]
async fn scan_local_agents_now(state: State<'_, AppState>) -> Result<TelemetryStatus, String> {
    adapters::scan(state.inner().clone(), true)
        .await
        .map_err(|e| e.to_string())?;
    Ok(get_telemetry_status(state))
}

#[tauri::command]
async fn send_test_telemetry_task(state: State<'_, AppState>) -> Result<(), String> {
    telemetry_server::send_test(&state).await
}

fn tray_action(app: &AppHandle, id: &str) {
    let result = match id {
        "expand" => app.emit("lookit://toggle-expand", ()),
        "privacy" => app.emit("lookit://toggle-privacy", ()),
        "position" => app.emit("lookit://reset-position", ()),
        "quit" => {
            app.exit(0);
            return;
        }
        _ => return,
    };
    if let Err(e) = result {
        eprintln!("Tray event: {e}");
    }
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .setup(move |app| {
            let window = app
                .get_webview_window("main")
                .ok_or("Missing main window")?;
            window_win::apply_island_window_styles(&window)?;
            let fallback = std::path::Path::new(".lookit/lookit.db");
            let db = match app.path().app_data_dir() {
                Ok(dir) => match Database::open(&dir.join("lookit.db")) {
                    Err(Error::Io(_)) => Database::open(fallback),
                    Err(Error::Storage(ref e))
                        if matches!(
                            e.sqlite_error_code(),
                            Some(
                                rusqlite::ErrorCode::CannotOpen
                                    | rusqlite::ErrorCode::ReadOnly
                                    | rusqlite::ErrorCode::PermissionDenied
                            )
                        ) =>
                    {
                        Database::open(fallback)
                    }
                    result => result,
                },
                Err(_) => Database::open(fallback),
            }?;
            apply_position(&window, &db.snapshot.settings)?;
            let state = AppState::new(db, Some(app.handle().clone()));
            app.manage(state.clone());
            let toggle = MenuItem::with_id(app, "expand", "展开/收起 (Alt+L)", true, None::<&str>)?;
            let privacy = MenuItem::with_id(app, "privacy", "隐私模式", true, None::<&str>)?;
            let position = MenuItem::with_id(app, "position", "重置位置", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "退出", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&toggle, &privacy, &position, &quit])?;
            TrayIconBuilder::new()
                .icon(app.default_window_icon().ok_or("Missing app icon")?.clone())
                .tooltip("LookIt")
                .menu(&menu)
                .on_menu_event(|app, event| tray_action(app, event.id.as_ref()))
                .build(app)?;
            if let Err(error) = app.global_shortcut().on_shortcut(
                Shortcut::new(Some(Modifiers::ALT), Code::KeyL),
                |app, _, event| {
                    if event.state == ShortcutState::Pressed {
                        tray_action(app, "expand");
                    }
                },
            ) {
                eprintln!("Alt+L unavailable: {error}");
            }
            window_win::start_hit_test_and_fullscreen_loop(
                app.handle().clone(),
                state.region.clone(),
            );
            tauri::async_runtime::spawn(telemetry_server::serve(state.clone()));
            tauri::async_runtime::spawn(adapters::run(state));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_initial_state,
            set_island_hit_rect,
            set_window_focusable,
            set_island_position,
            list_monitors,
            upsert_quota,
            delete_quota,
            use_reset_card,
            update_settings,
            acknowledge_task,
            dismiss_task,
            reset_demo_data,
            get_telemetry_status,
            scan_local_agents_now,
            send_test_telemetry_task
        ])
        .run(tauri::generate_context!())
        .expect("LookIt desktop runtime failed");
}
