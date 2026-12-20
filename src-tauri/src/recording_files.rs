use crate::{app_log, AppState};

/// Safely remove a recording file from disk first (treating NotFound as idempotent success).
pub(crate) fn remove_file_idempotent(path: &str) -> Result<(), String> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(format!("无法删除录像文件（可能正在播放或被占用）：{}", e)),
    }
}

/// Safe retention pruning: re-checks pinned/compressing status, removes file on disk FIRST,
/// and only deletes the SQLite row once the file is gone so no orphan files or stale rows occur.
pub(crate) fn prune_unpinned_recordings_safe(state: &AppState, max_keep: usize) {
    let compressing_id = state
        .recorder
        .lock()
        .ok()
        .and_then(|r| r.status().compressing_id);
    let candidates = state
        .storage
        .lock()
        .ok()
        .and_then(|s| {
            s.list_prunable_unpinned_recordings(max_keep, compressing_id.as_deref())
                .ok()
        })
        .unwrap_or_default();

    for cand in candidates {
        // Re-check compressing & pinned status immediately before deleting
        let is_compressing = state
            .recorder
            .lock()
            .ok()
            .and_then(|r| r.status().compressing_id)
            .as_deref()
            == Some(cand.id.as_str());
        if is_compressing {
            continue;
        }
        let still_unpinned = state
            .storage
            .lock()
            .ok()
            .and_then(|s| s.get_recording(&cand.id).ok().flatten())
            .map(|r| !r.pinned)
            .unwrap_or(false);
        if !still_unpinned {
            continue;
        }
        if let Err(e) = remove_file_idempotent(&cand.file_path) {
            app_log::warn(
                "recorder",
                format!("Skip pruning locked recording {}: {}", cand.id, e),
            );
            continue;
        }
        if let Ok(storage) = state.storage.lock() {
            if let Err(e) = storage.delete_recording_record(&cand.id) {
                app_log::error(
                    "storage",
                    format!("Failed to delete pruned DB row {}: {}", cand.id, e),
                );
            }
        }
    }
}
