use crate::game_updates::GameSummary;
use crate::models::GameStateSnapshot;
use crate::AppState;
use tauri::State;

#[tauri::command]
pub(crate) async fn get_game_summary(state: State<'_, AppState>) -> Result<GameSummary, String> {
    // Return the last complete batch, never a partially applied Power.log.
    Ok(state.published_summary.lock().unwrap().clone())
}

#[tauri::command]
pub(crate) async fn get_game_state(
    state: State<'_, AppState>,
) -> Result<GameStateSnapshot, String> {
    let db = state.card_db.read().await;
    let gs = state.game_state.lock().unwrap();
    Ok(gs.snapshot(&db))
}
