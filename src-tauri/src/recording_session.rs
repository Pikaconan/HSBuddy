use crate::models::RecordingInfo;
use crate::pending::submit_recording;
use crate::AppState;
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter, Manager};
use uuid::Uuid;

pub(crate) fn format_recording_filename() -> String {
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let short_id = Uuid::new_v4().to_string();
    let suffix = &short_id[..6];
    format!("HearthLens_{}_{}.mp4", ts, suffix)
}

/// Shared one-shot recording finalizer used by both normal match completion and `RunEvent::Exit`.
/// Atomically claims `pending_stop_match` so immediate exit after match settlement still binds
/// the recording to its match and runs retention cleanup, serialized with `delete_match`.
pub(crate) fn finalize_active_recording_sync(
    state: &AppState,
    explicit_match_id: Option<String>,
    app: Option<&AppHandle>,
) {
    let pending_mid = state
        .pending_stop_match
        .lock()
        .ok()
        .and_then(|mut g| g.take())
        .and_then(|(m, _)| m);
    let match_id = explicit_match_id.or(pending_mid);

    let stop_res = state.recorder.lock().ok().and_then(|mut r| r.stop());
    if let Some(Ok(finished)) = stop_res {
        // Auto-discard very short/invalid matches (< 15s) so they don't consume quota
        if finished.duration_sec < 15.0 {
            let _ = std::fs::remove_file(&finished.file_path);
        } else {
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0);
            let info = RecordingInfo {
                id: Uuid::new_v4().to_string(),
                match_id,
                file_path: finished.file_path.to_string_lossy().to_string(),
                file_size_bytes: finished.file_size_bytes,
                duration_sec: finished.duration_sec,
                width: finished.width,
                height: finished.height,
                fps: finished.fps,
                has_audio: finished.has_audio,
                pinned: false,
                compressed: false,
                markers: finished.markers,
                created_at: now,
            };

            submit_recording(state, app, info);
        }
    }

    if let Some(app) = app {
        if let Ok(rec) = state.recorder.lock() {
            let status = rec.status();
            let _ = app.emit("recorder-status-updated", &status);
        }
    }
}

pub(crate) async fn finalize_active_recording(app: &AppHandle, match_id: Option<String>) {
    let app_clone = app.clone();
    let _ = tokio::task::spawn_blocking(move || {
        let state = app_clone.state::<AppState>();
        finalize_active_recording_sync(&state, match_id, Some(&app_clone));
    })
    .await;
}
