use crate::models::{
    FfmpegDetectResult, FpsMetrics, RecorderStatus, RecordingInfo, RecordingStorageSummary,
};
use crate::recorder::{
    compress_with_ffmpeg, detect_ffmpeg, effective_recording_dir, RecorderManager,
};
use crate::recording_files::remove_file_idempotent;
use crate::AppState;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, State};

#[tauri::command]
pub(crate) async fn get_recorder_status(
    state: State<'_, AppState>,
) -> Result<RecorderStatus, String> {
    Ok(state.recorder.lock().unwrap().status())
}

#[tauri::command]
pub(crate) async fn get_fps_metrics(state: State<'_, AppState>) -> Result<FpsMetrics, String> {
    if let Some(m) = state.recorder.lock().unwrap().fps_metrics() {
        return Ok(m);
    }
    Ok(state.fps_monitor.lock().unwrap().metrics())
}

#[tauri::command]
pub(crate) async fn get_recording_storage_summary(
    state: State<'_, AppState>,
) -> Result<RecordingStorageSummary, String> {
    let custom_dir = state.settings.lock().unwrap().recording_dir.clone();
    let effective_dir = effective_recording_dir(&custom_dir);
    let recs = state.storage.lock().unwrap().list_recordings()?;
    let total_count = recs.len();
    let pinned_count = recs.iter().filter(|r| r.pinned).count();
    let total_bytes: u64 = recs.iter().map(|r| r.file_size_bytes).sum();
    Ok(RecordingStorageSummary {
        total_count,
        pinned_count,
        total_bytes,
        effective_dir: effective_dir.to_string_lossy().to_string(),
    })
}

#[tauri::command]
pub(crate) async fn toggle_recording_pin(
    recording_id: String,
    pinned: bool,
    state: State<'_, AppState>,
    app: AppHandle,
) -> Result<RecordingInfo, String> {
    // Pruning holds pending through file removal and row deletion.
    let _pending = state.pending.lock().unwrap();
    let updated = state
        .storage
        .lock()
        .unwrap()
        .set_recording_pinned(&recording_id, pinned)?
        .ok_or_else(|| "未找到该录像记录".to_string())?;
    let _ = app.emit("matches-updated", ());
    Ok(updated)
}

#[tauri::command]
pub(crate) async fn delete_recording(
    recording_id: String,
    state: State<'_, AppState>,
    app: AppHandle,
) -> Result<(), String> {
    let _queue = state.pending.lock().unwrap();
    if state
        .recorder
        .lock()
        .unwrap()
        .status()
        .compressing_id
        .as_deref()
        == Some(recording_id.as_str())
    {
        return Err("该录像正在压缩中，请等待压缩完成后再删除".to_string());
    }
    let existing = state.storage.lock().unwrap().get_recording(&recording_id)?;
    let Some(rec) = existing else {
        return Ok(());
    };
    // B5: Remove file on disk FIRST (NotFound treated as idempotent success).
    // If file is locked/unremovable, keep DB row intact and report the real error.
    remove_file_idempotent(&rec.file_path)?;
    state
        .storage
        .lock()
        .unwrap()
        .delete_recording_record(&recording_id)?;
    let _ = app.emit("matches-updated", ());
    Ok(())
}

#[tauri::command]
pub(crate) async fn open_recording_folder(
    recording_id: String,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let rec = state
        .storage
        .lock()
        .unwrap()
        .get_recording(&recording_id)?
        .ok_or_else(|| "未找到该录像记录".to_string())?;
    let path = PathBuf::from(&rec.file_path);
    #[cfg(target_os = "windows")]
    {
        if path.exists() {
            let arg = format!("/select,{}", path.to_string_lossy());
            std::process::Command::new("explorer")
                .arg(arg)
                .spawn()
                .map_err(|e| e.to_string())?;
        } else if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
            std::process::Command::new("explorer")
                .arg(parent)
                .spawn()
                .map_err(|e| e.to_string())?;
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = path;
    }
    Ok(())
}

#[tauri::command]
pub(crate) async fn open_recordings_root(state: State<'_, AppState>) -> Result<(), String> {
    let custom_dir = state.settings.lock().unwrap().recording_dir.clone();
    let dir = effective_recording_dir(&custom_dir);
    std::fs::create_dir_all(&dir).map_err(|e| format!("无法创建录像目录: {}", e))?;
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("explorer")
            .arg(&dir)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[tauri::command]
pub(crate) async fn detect_ffmpeg_path(
    custom_path: Option<String>,
    state: State<'_, AppState>,
) -> Result<FfmpegDetectResult, String> {
    let path_str = match custom_path {
        Some(p) => p,
        None => state.settings.lock().unwrap().ffmpeg_path.clone(),
    };
    tokio::task::spawn_blocking(move || detect_ffmpeg(&path_str))
        .await
        .map_err(|e| e.to_string())
}

struct CompressingGuard {
    recorder: Arc<Mutex<RecorderManager>>,
    app: AppHandle,
}

impl Drop for CompressingGuard {
    fn drop(&mut self) {
        if let Ok(mut rec) = self.recorder.lock() {
            rec.set_compressing_id(None);
            let status = rec.status();
            let _ = self.app.emit("recorder-status-updated", &status);
        }
    }
}

#[tauri::command]
pub(crate) async fn compress_recording(
    recording_id: String,
    state: State<'_, AppState>,
    app: AppHandle,
) -> Result<RecordingInfo, String> {
    {
        // Reserve before a match deletion inspects the compression status.
        let _queue = state.pending.lock().unwrap();
        let mut rec = state.recorder.lock().unwrap();
        if rec.status().compressing_id.is_some() {
            return Err("已有另一场录像正在压缩中，请稍候".to_string());
        }
        rec.set_compressing_id(Some(recording_id.clone()));
        let status = rec.status();
        let _ = app.emit("recorder-status-updated", &status);
    }
    // C8: Scope guard guarantees `compressing_id` is cleared & broadcast on EVERY exit path.
    let _compress_guard = CompressingGuard {
        recorder: state.recorder.clone(),
        app: app.clone(),
    };

    let rec_info = state
        .storage
        .lock()
        .unwrap()
        .get_recording(&recording_id)?
        .ok_or_else(|| "未找到该录像记录".to_string())?;

    let ffmpeg_path = state.settings.lock().unwrap().ffmpeg_path.clone();
    let input_path = PathBuf::from(&rec_info.file_path);

    let new_size =
        tokio::task::spawn_blocking(move || compress_with_ffmpeg(&ffmpeg_path, &input_path))
            .await
            .map_err(|e| format!("压缩任务异常中止: {}", e))??;

    let updated = state
        .storage
        .lock()
        .unwrap()
        .update_recording_compressed(&recording_id, new_size)?
        .ok_or_else(|| "更新录像元数据失败".to_string())?;
    let _ = app.emit("matches-updated", ());
    Ok(updated)
}
