use crate::hearthpilot::{
    build_active_deck_payload, check_environment, open_plugin_url, pick_local_path,
    HearthPilotEnvCheck, HearthPilotState,
};
use crate::{overlay_win32, AppState};
use std::time::Duration;
use tauri::{AppHandle, State};

#[tauri::command]
pub(crate) async fn get_hearthpilot_state(
    state: State<'_, AppState>,
) -> Result<HearthPilotState, String> {
    Ok(state.hearthpilot.lock().unwrap().snapshot())
}

#[tauri::command]
pub(crate) async fn check_hearthpilot_env(
    root_dir: String,
    python_path: Option<String>,
    device: Option<String>,
) -> Result<HearthPilotEnvCheck, String> {
    let py = python_path.unwrap_or_default();
    let dev = device.unwrap_or_else(|| "auto".to_string());
    tauri::async_runtime::spawn_blocking(move || check_environment(&root_dir, &py, &dev))
        .await
        .map_err(|e| format!("环境检测任务失败: {e}"))
}

#[tauri::command]
pub(crate) async fn hearthpilot_action(
    action: String,
    value: Option<String>,
    state: State<'_, AppState>,
    app: AppHandle,
) -> Result<HearthPilotState, String> {
    let settings = state.settings.lock().unwrap().clone();
    let (in_game, is_standard, active_deck_opt) = {
        let gs = state.game_state.lock().unwrap();
        (
            gs.in_game,
            gs.game_format.eq_ignore_ascii_case("STANDARD"),
            gs.active_deck.clone(),
        )
    };
    let active_deck_payload = {
        let db = state.card_db.read().await;
        build_active_deck_payload(active_deck_opt.as_ref(), &db)
    };
    let hs_running = overlay_win32::find_hearthstone_window().is_some()
        || overlay_win32::find_hearthstone_hwnd_and_pid().is_some();

    let mut mgr = state.hearthpilot.lock().unwrap();
    match action.as_str() {
        "test_connection" => {
            if settings.hearthpilot_root.trim().is_empty() {
                return Err("请先填写 HearthPilot 根目录".to_string());
            }
            let mut test_settings = settings.clone();
            test_settings.hearthpilot_enabled = true;
            mgr.touch_manual_keepalive(Duration::from_secs(300));
            mgr.sync_lifecycle(
                &app,
                &test_settings,
                hs_running,
                in_game,
                is_standard,
                active_deck_payload,
            );
            let _ = mgr.send_json(&serde_json::json!({ "cmd": "ping" }));
        }
        "restart" => {
            mgr.stop(Some(&app));
            if settings.hearthpilot_enabled {
                if !hs_running {
                    mgr.touch_manual_keepalive(Duration::from_secs(300));
                }
                mgr.sync_lifecycle(
                    &app,
                    &settings,
                    hs_running,
                    in_game,
                    is_standard,
                    active_deck_payload,
                );
            }
        }
        "replay_file" => {
            let path = value
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "请先选择需要回放的 Power.log 文件".to_string())?;
            if !mgr.is_running() {
                if settings.hearthpilot_root.trim().is_empty() {
                    return Err("请先填写 HearthPilot 根目录".to_string());
                }
                let mut test_settings = settings.clone();
                test_settings.hearthpilot_enabled = true;
                mgr.touch_manual_keepalive(Duration::from_secs(300));
                mgr.sync_lifecycle(
                    &app,
                    &test_settings,
                    hs_running,
                    in_game,
                    is_standard,
                    active_deck_payload,
                );
            }
            mgr.send_json(&serde_json::json!({ "cmd": "replay_file", "path": path }))?;
        }
        "advise" => {
            mgr.send_json(&serde_json::json!({ "cmd": "manual_advise" }))?;
        }
        "winrate" => {
            mgr.send_json(&serde_json::json!({ "cmd": "manual_winrate" }))?;
        }
        "select_profile" => {
            let profile = value.unwrap_or_else(|| "__hsbuddy_active__".to_string());
            mgr.send_json(&serde_json::json!({ "cmd": "select_profile", "profile": profile }))?;
        }
        _ => return Err(format!("未知的 HearthPilot 操作: {action}")),
    }

    Ok(mgr.snapshot())
}

#[tauri::command]
pub(crate) async fn pick_local_path_cmd(
    mode: String,
    initial_dir: Option<String>,
) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || pick_local_path(&mode, initial_dir.as_deref()))
        .await
        .map_err(|e| format!("打开选择框失败: {e}"))?
}

#[tauri::command]
pub(crate) async fn open_plugin_url_cmd(url: String) -> Result<(), String> {
    open_plugin_url(&url)
}
