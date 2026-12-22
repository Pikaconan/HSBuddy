use crate::hearthpilot::build_active_deck_payload;
use crate::{overlay_win32, AppState};
use std::time::Duration;
use tauri::{AppHandle, Manager};

pub(super) fn spawn(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        loop {
            let state = app.state::<AppState>();
            let should_poll = {
                let enabled = state.settings.lock().unwrap().hearthpilot_enabled;
                enabled || state.hearthpilot.lock().unwrap().is_running()
            };
            if !should_poll {
                tokio::time::sleep(Duration::from_millis(1200)).await;
                continue;
            }

            let settings = state.settings.lock().unwrap().clone();
            let (in_game, is_standard, active_deck_opt) = {
                let gs = state.game_state.lock().unwrap();
                (
                    gs.in_game,
                    gs.game_format.eq_ignore_ascii_case("STANDARD"),
                    gs.active_deck.clone(),
                )
            };
            let hs_running = overlay_win32::find_hearthstone_window().is_some()
                || overlay_win32::find_hearthstone_hwnd_and_pid().is_some();
            let active_deck_payload = {
                let db = state.card_db.read().await;
                build_active_deck_payload(active_deck_opt.as_ref(), &db)
            };

            state.hearthpilot.lock().unwrap().sync_lifecycle(
                &app,
                &settings,
                hs_running,
                in_game,
                is_standard,
                active_deck_payload,
            );

            tokio::time::sleep(Duration::from_millis(600)).await;
        }
    });
}
