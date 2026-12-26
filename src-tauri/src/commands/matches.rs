use crate::models::{
    DailyReportOverview, MatchPageResult, MatchQueryFilter, MatchRecord, MatchStatsOverview,
    RecordingListItem,
};
use crate::pending;
use crate::AppState;
use tauri::{AppHandle, Emitter, State};

#[tauri::command]
pub(crate) async fn get_pending_warning(
    state: State<'_, AppState>,
) -> Result<Option<&'static str>, String> {
    Ok(state.pending.lock().unwrap().warning())
}

#[tauri::command]
pub(crate) async fn list_matches(
    limit: Option<usize>,
    state: State<'_, AppState>,
) -> Result<Vec<MatchRecord>, String> {
    state
        .storage
        .lock()
        .unwrap()
        .list_matches(limit.unwrap_or(100))
}

#[tauri::command]
pub(crate) async fn query_matches(
    filter: MatchQueryFilter,
    state: State<'_, AppState>,
) -> Result<MatchPageResult, String> {
    state.storage.lock().unwrap().query_matches(&filter)
}

#[tauri::command]
pub(crate) async fn list_recordings_with_match(
    state: State<'_, AppState>,
) -> Result<Vec<RecordingListItem>, String> {
    state.storage.lock().unwrap().list_recordings_with_match()
}

#[tauri::command]
pub(crate) async fn delete_match(
    id: String,
    delete_recording: Option<bool>,
    state: State<'_, AppState>,
    app: AppHandle,
) -> Result<(), String> {
    // Cancel any in-flight AI review for this match before deleting it.
    state.ai_advisor.lock().unwrap().cancel_review_for_match(&id);
    pending::delete_match(&state, &app, &id, delete_recording.unwrap_or(false))?;
    let _ = app.emit("matches-updated", ());
    Ok(())
}

#[tauri::command]
pub(crate) async fn get_match_stats(
    game_format: Option<String>,
    state: State<'_, AppState>,
) -> Result<MatchStatsOverview, String> {
    state
        .storage
        .lock()
        .unwrap()
        .compute_stats(game_format.as_deref())
}

#[tauri::command]
pub(crate) async fn get_daily_report(
    days: Option<u32>,
    game_format: Option<String>,
    state: State<'_, AppState>,
) -> Result<DailyReportOverview, String> {
    state
        .storage
        .lock()
        .unwrap()
        .compute_daily_report(days.unwrap_or(14), game_format.as_deref())
}
