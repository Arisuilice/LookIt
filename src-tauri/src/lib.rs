mod models;
mod window_win;

use models::{AgentTask, HitRect, LookItSettings, Snapshot, SubscriptionQuota, TaskStatus};
use std::sync::{Arc, Mutex};
use tauri::{
    menu::{Menu, MenuItem},
    tray::TrayIconBuilder,
    AppHandle, Emitter, Manager, State, WebviewWindow,
};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};

#[derive(Default, Clone, Copy)]
pub(crate) struct Region {
    rect: HitRect,
    expanded: bool,
}
struct AppState {
    data: Mutex<Snapshot>,
    region: Arc<Mutex<Region>>,
}

type Response = Result<Snapshot, String>;

fn change(state: &AppState, apply: impl FnOnce(&mut Snapshot) -> Result<(), String>) -> Response {
    let mut data = state.data.lock().map_err(|e| e.to_string())?;
    data.rollover(chrono::Utc::now());
    apply(&mut data)?;
    Ok(data.clone())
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

#[tauri::command]
fn set_island_position(
    state: State<'_, AppState>,
    window: WebviewWindow,
    anchor: models::Anchor,
    offset_y: i32,
    monitor: Option<String>,
) -> Response {
    change(&state, |data| {
        let mut settings = data.settings.clone();
        settings.anchor = anchor;
        settings.offset_y = offset_y.clamp(0, 200);
        settings.monitor = monitor.unwrap_or_else(|| "primary".into());
        apply_position(&window, &settings)?;
        data.settings = settings;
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
    settings: LookItSettings,
) -> Response {
    change(&state, |data| {
        if !(0..=200).contains(&settings.offset_y) {
            return Err("垂直偏移须在 0–200 px 之间".into());
        }
        if settings.anchor != data.settings.anchor
            || settings.monitor != data.settings.monitor
            || settings.offset_y != data.settings.offset_y
        {
            apply_position(&window, &settings)?;
        }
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
            task.finished_at = Some(chrono::Utc::now());
        }
        Ok(())
    })
}

#[tauri::command]
fn dismiss_task(state: State<'_, AppState>, id: String) -> Response {
    change(&state, |data| {
        data.tasks.retain(|t| t.id != id);
        Ok(())
    })
}

#[tauri::command]
fn reset_demo_data(state: State<'_, AppState>, window: WebviewWindow) -> Response {
    change(&state, |data| {
        let seed = Snapshot::demo(chrono::Utc::now());
        apply_position(&window, &seed.settings)?;
        *data = seed;
        Ok(())
    })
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
    let region = Arc::new(Mutex::new(Region::default()));
    tauri::Builder::default()
        .manage(AppState {
            data: Mutex::new(Snapshot::demo(chrono::Utc::now())),
            region: region.clone(),
        })
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .setup(move |app| {
            let window = app
                .get_webview_window("main")
                .ok_or("Missing main window")?;
            window_win::apply_island_window_styles(&window)?;
            window_win::position_window(&window, "center", 8)?;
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
            app.global_shortcut().on_shortcut(
                Shortcut::new(Some(Modifiers::ALT), Code::KeyL),
                |app, _, event| {
                    if event.state == ShortcutState::Pressed {
                        tray_action(app, "expand");
                    }
                },
            )?;
            window_win::start_hit_test_and_fullscreen_loop(app.handle().clone(), region);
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
            reset_demo_data
        ])
        .run(tauri::generate_context!())
        .expect("LookIt desktop runtime failed");
}
