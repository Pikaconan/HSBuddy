//! One lock covers retries, queue checkpoints and match deletion. Take it before
//! storage, never while holding storage, recorder or settings locks.
use crate::models::{MatchRecord, RecordingInfo};
use crate::recording_files::{prune_unpinned_recordings_safe, remove_file_idempotent};
use crate::storage::Storage;
use crate::{app_log, AppState};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct PersistedPendingQueue {
    #[serde(default)]
    matches: Vec<MatchRecord>,
    #[serde(default)]
    timelines: std::collections::HashMap<String, crate::models::MatchTimelineRecord>,
    #[serde(default)]
    recordings: Vec<RecordingInfo>,
}

fn read_queue(path: &Path, quarantined: &mut bool) -> io::Result<Option<PersistedPendingQueue>> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    // Accept either legacy collection, but never treat arbitrary JSON as an empty queue.
    let parsed = serde_json::from_slice::<serde_json::Value>(&bytes)
        .ok()
        .filter(|v| v.get("matches").is_some() || v.get("recordings").is_some())
        .and_then(|v| serde_json::from_value(v).ok());
    if parsed.is_none() {
        fs::rename(
            path,
            path.with_extension(format!("invalid-{}", uuid::Uuid::new_v4())),
        )?;
        *quarantined = true;
    }
    Ok(parsed)
}

fn remove_if_present(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

fn save_persisted_pending_queue(path: &Path, data: &PersistedPendingQueue) -> io::Result<()> {
    let tmp = path.with_extension("json.tmp");
    if data.matches.is_empty() && data.recordings.is_empty() {
        // Do not allow a discarded staging file to be promoted on next launch.
        remove_if_present(&tmp)?;
        return remove_if_present(path);
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let bytes = serde_json::to_vec(data)?;
    {
        let mut file = fs::File::create(&tmp)?;
        file.write_all(&bytes)?;
        file.sync_all()?;
    }
    // Same directory. Never unlink or truncate the last committed file on failure.
    fs::rename(tmp, path)
}

const DAMAGED: &str =
    "检测到损坏的待写入队列，原文件已保留在应用数据目录中（invalid 文件）。请检查战绩和录像。";
const WRITE_FAILED: &str = "待写入队列保存失败，正在重试。请检查磁盘空间和写入权限，暂勿退出。";
const RETRYING: &str = "部分战绩或录像操作尚未完成，正在重试。请检查数据库和录像文件是否被占用。";

pub(crate) struct PendingQueue {
    path: PathBuf,
    data: PersistedPendingQueue,
    dirty: bool,
    quarantined: bool,
    retry_at: Option<Instant>,
}

impl PendingQueue {
    pub(crate) fn open(path: PathBuf) -> io::Result<Self> {
        let mut quarantined = false;
        let tmp = path.with_extension("json.tmp");
        let committed = read_queue(&path, &mut quarantined)?;
        let data = if let Some(data) = committed {
            // The committed snapshot wins over a never-committed write.
            if read_queue(&tmp, &mut quarantined)?.is_some() {
                remove_if_present(&tmp)?;
            }
            data
        } else if let Some(recovered) = read_queue(&tmp, &mut quarantined)? {
            fs::rename(tmp, &path)?;
            recovered
        } else {
            PersistedPendingQueue::default()
        };
        if quarantined {
            app_log::warn("storage", DAMAGED);
        }
        Ok(Self {
            path,
            data,
            dirty: false,
            quarantined,
            retry_at: None,
        })
    }

    pub(crate) fn warning(&self) -> Option<&'static str> {
        if self.dirty {
            Some(WRITE_FAILED)
        } else if !self.data.matches.is_empty() || !self.data.recordings.is_empty() {
            Some(RETRYING)
        } else if self.quarantined {
            Some(DAMAGED)
        } else {
            None
        }
    }

    #[cfg(test)]
    pub(crate) fn pending_counts(&self) -> (usize, usize) {
        (self.data.matches.len(), self.data.recordings.len())
    }

    fn checkpoint(&mut self) -> Result<(), &'static str> {
        let failed = save_persisted_pending_queue(&self.path, &self.data).is_err();
        if failed && !self.dirty {
            app_log::error("storage", WRITE_FAILED);
        }
        self.dirty = failed;
        if failed {
            Err(WRITE_FAILED)
        } else {
            Ok(())
        }
    }

    fn retry(&mut self, storage: &Storage) -> (bool, bool) {
        let before = (self.data.matches.len(), self.data.recordings.len());
        self.data.matches.retain(|rec| {
            storage
                .insert_with_timeline(rec, self.data.timelines.get(&rec.id))
                .is_err()
        });
        self.data
            .timelines
            .retain(|id, _| self.data.matches.iter().any(|r| &r.id == id));
        let mut recorded = false;
        self.data.recordings.retain(|info| {
            // A checkpoint may lag behind SQLite after a crash. Do not overwrite
            // an already registered recording (e.g. its pin/compression state).
            match storage.get_recording(&info.id) {
                Ok(Some(_)) => return false,
                Err(_) => return true,
                Ok(None) => {}
            }
            match storage.insert_recording(info) {
                Ok(()) => {
                    recorded = true;
                    false
                }
                Err(e) if e == "MATCH_DELETED_WITH_RECORDING" => {
                    remove_file_idempotent(&info.file_path).is_err()
                }
                Err(_) => true,
            }
        });
        let changed = before != (self.data.matches.len(), self.data.recordings.len());
        if changed || self.dirty {
            let _ = self.checkpoint();
        }
        (changed, recorded)
    }

    // Stage file cleanup before committing deletion. If SQLite rolls back,
    // existing rows are recognized above and their files are left untouched.
    pub(crate) fn delete_match(
        &mut self,
        storage: &Storage,
        id: &str,
        delete_files: bool,
        compressing: Option<&str>,
    ) -> Result<(), String> {
        // Preserve the first successful deletion on repeated commands, but allow
        // a new choice if an older version left an intent without deleting the row.
        let delete_files = if storage.match_exists(id)? {
            delete_files
        } else {
            storage
                .get_deleted_match_intent(id)?
                .unwrap_or(delete_files)
        };
        let original_len = self.data.recordings.len();
        if delete_files {
            let attached = storage.get_recordings_for_match(id)?;
            if attached.iter().any(|r| Some(r.id.as_str()) == compressing) {
                return Err("该局关联的录像正在压缩中，请等待压缩完成后再删除".into());
            }
            for info in attached {
                if !self.data.recordings.iter().any(|r| r.id == info.id) {
                    self.data.recordings.push(info);
                }
            }
            if self.data.recordings.len() != original_len || self.dirty {
                if let Err(msg) = self.checkpoint() {
                    self.data.recordings.truncate(original_len);
                    return Err(msg.into());
                }
            }
        }
        if let Err(err) = storage.delete_match_with_intent(id, delete_files) {
            self.data.recordings.truncate(original_len);
            let _ = self.checkpoint();
            return Err(err);
        }
        self.data.matches.retain(|m| m.id != id);
        self.data.timelines.remove(id);
        self.data.recordings.retain_mut(|r| {
            if r.match_id.as_deref() != Some(id) {
                return true;
            }
            if delete_files {
                remove_file_idempotent(&r.file_path).is_err()
            } else {
                r.match_id = None;
                true
            }
        });
        let _ = self.checkpoint();
        self.retry_at = None;
        Ok(())
    }
}

fn notify(app: Option<&AppHandle>, before: Option<&str>, queue: &PendingQueue) {
    if before != queue.warning() {
        if let Some(app) = app {
            let _ = app.emit_to("main", "pending-warning", queue.warning());
        }
    }
}

pub(crate) fn delete_match(
    state: &AppState,
    app: &AppHandle,
    id: &str,
    files: bool,
) -> Result<(), String> {
    let mut queue = state.pending.lock().unwrap();
    let before = queue.warning();
    let compressing = state.recorder.lock().unwrap().status().compressing_id;
    let result = queue.delete_match(
        &state.storage.lock().unwrap(),
        id,
        files,
        compressing.as_deref(),
    );
    notify(Some(app), before, &queue);
    result
}

pub(crate) fn submit_match(
    state: &AppState,
    app: &AppHandle,
    rec: MatchRecord,
    timeline: Option<crate::models::MatchTimelineRecord>,
) {
    let mut queue = state.pending.lock().unwrap();
    let before = queue.warning();
    if let Some(t) = timeline {
        queue.data.timelines.insert(rec.id.clone(), t);
    }
    let result = state
        .storage
        .lock()
        .unwrap()
        .insert_with_timeline(&rec, queue.data.timelines.get(&rec.id));
    if result.is_ok() {
        queue.data.timelines.remove(&rec.id);
        let _ = app.emit("matches-updated", &rec);
    } else {
        queue.data.matches.retain(|m| m.id != rec.id);
        queue.data.matches.push(rec);
        let _ = queue.checkpoint();
        notify(Some(app), before, &queue);
    }
}

pub(crate) fn submit_recording(state: &AppState, app: Option<&AppHandle>, info: RecordingInfo) {
    let mut queue = state.pending.lock().unwrap();
    let before = queue.warning();
    queue.data.recordings.push(info);
    queue.dirty = true;
    flush_locked(&mut queue, state, app, before);
}

pub(crate) fn flush_pending_matches(state: &AppState, app: Option<&AppHandle>) {
    let mut queue = state.pending.lock().unwrap();
    if !queue.dirty && queue.data.matches.is_empty() && queue.data.recordings.is_empty() {
        return;
    }
    if app.is_some() && queue.retry_at.is_some_and(|t| Instant::now() < t) {
        return;
    }
    let before = queue.warning();
    flush_locked(&mut queue, state, app, before);
}

fn flush_locked(
    queue: &mut PendingQueue,
    state: &AppState,
    app: Option<&AppHandle>,
    before: Option<&str>,
) {
    queue.retry_at = Some(Instant::now() + Duration::from_secs(2));
    let (changed, recorded) = queue.retry(&state.storage.lock().unwrap());
    notify(app, before, queue);
    if recorded {
        let max_keep = state.settings.lock().unwrap().recording_max_count as usize;
        prune_unpinned_recordings_safe(state, max_keep);
    }
    if changed {
        if let Some(app) = app {
            let _ = app.emit("matches-updated", ());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::Storage;
    use uuid::Uuid;

    fn fixture() -> (MatchRecord, RecordingInfo) {
        let match_rec = MatchRecord {
            id: "b2-match-1".into(),
            deck_id: None,
            deck_name: Some("节奏法".into()),
            player_class: "MAGE".into(),
            opponent_class: "HUNTER".into(),
            opponent_name: Some("Foe#1234".into()),
            game_format: "STANDARD".into(),
            result: "WIN".into(),
            went_first: true,
            turns: 9,
            duration_sec: 240,
            played_at: 1_700_000_010,
            recording: None,
        };
        let rec_info = RecordingInfo {
            id: "b2-rec-1".into(),
            match_id: Some("b2-match-1".into()),
            file_path: "b2-rec-1.mp4".into(),
            file_size_bytes: 4096,
            duration_sec: 244.0,
            width: 1280,
            height: 720,
            fps: 60,
            has_audio: true,
            pinned: false,
            compressed: false,
            markers: vec![],
            created_at: 1_700_000_014,
        };

        (match_rec, rec_info)
    }

    #[test]
    fn pin_and_prune_interleavings_preserve_row_file_consistency() {
        use std::sync::{Barrier, Mutex};
        for pin_first in [true, false] {
            let path = test_path();
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            let pending = Mutex::new(PendingQueue::open(path.clone()).unwrap());
            let db = Storage::open_in_memory().unwrap();
            let (m, mut rec) = fixture();
            let file = path.with_extension("mp4");
            fs::write(&file, b"video").unwrap();
            rec.file_path = file.to_string_lossy().into_owned();
            db.insert_match(&m).unwrap();
            db.insert_recording(&rec).unwrap();
            let storage = Mutex::new(db);
            let barrier = Barrier::new(2);
            std::thread::scope(|s| {
                s.spawn(|| {
                    if !pin_first {
                        barrier.wait();
                    }
                    let _q = pending.lock().unwrap();
                    if pin_first {
                        barrier.wait();
                    }
                    let result = storage
                        .lock()
                        .unwrap()
                        .set_recording_pinned(&rec.id, true)
                        .unwrap();
                    assert_eq!(result.is_some(), pin_first);
                });
                s.spawn(|| {
                    if pin_first {
                        barrier.wait();
                    }
                    let _q = pending.lock().unwrap();
                    if !pin_first {
                        barrier.wait();
                    }
                    crate::recording_files::prune_candidate(&storage.lock().unwrap(), &rec.id)
                        .unwrap();
                });
            });
            let row = storage.lock().unwrap().get_recording(&rec.id).unwrap();
            assert_eq!(row.map(|r| r.pinned), pin_first.then_some(true));
            assert_eq!(file.exists(), pin_first);
            fs::remove_dir_all(path.parent().unwrap()).unwrap();
        }
    }

    fn test_path() -> PathBuf {
        std::env::temp_dir()
            .join(format!("hearthlens-queue-{}", Uuid::new_v4()))
            .join("pending.json")
    }

    #[test]
    fn test_b2_persisted_pending_queue_roundtrip_and_cleanup() {
        let (match_rec, rec_info) = fixture();
        let queue_path = test_path();
        let dir = queue_path.parent().unwrap();
        save_persisted_pending_queue(
            &queue_path,
            &PersistedPendingQueue {
                matches: vec![match_rec],
                recordings: vec![rec_info],
                timelines: Default::default(),
            },
        )
        .unwrap();
        assert!(queue_path.exists());

        // Legacy crash between removing the destination and renaming the staging file.
        std::fs::rename(&queue_path, queue_path.with_extension("json.tmp")).unwrap();
        // Simulate app restart loading from disk
        let first = PendingQueue::open(queue_path.clone()).unwrap();
        assert_eq!(first.data.matches.len(), 1);
        let restored = PendingQueue::open(queue_path.clone()).unwrap().data;
        assert_eq!(restored.matches.len(), 1);
        assert_eq!(restored.recordings.len(), 1);
        assert_eq!(restored.matches[0].id, "b2-match-1");
        assert_eq!(
            restored.recordings[0].match_id.as_deref(),
            Some("b2-match-1")
        );

        // Flushing into recovered SQLite succeeds for both match and linked recording
        let storage = Storage::open_in_memory().unwrap();
        storage.insert_match(&restored.matches[0]).unwrap();
        storage.insert_recording(&restored.recordings[0]).unwrap();
        assert_eq!(
            storage.list_recordings().unwrap()[0].match_id.as_deref(),
            Some("b2-match-1")
        );

        // Empty save deletes the disk file cleanly
        save_persisted_pending_queue(&queue_path, &PersistedPendingQueue::default()).unwrap();
        assert!(!queue_path.exists());

        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn corrupt_primary_is_preserved_and_legacy_staging_is_recovered() {
        let path = test_path();
        let dir = path.parent().unwrap();
        fs::create_dir_all(dir).unwrap();
        fs::write(&path, b"{bad").unwrap();
        let legacy = serde_json::json!({"matches": [fixture().0]});
        fs::write(path.with_extension("json.tmp"), legacy.to_string()).unwrap();
        let queue = PendingQueue::open(path.clone()).unwrap();
        assert!(queue.quarantined);
        assert_eq!(queue.data.matches.len(), 1);
        let backup = fs::read_dir(dir)
            .unwrap()
            .flatten()
            .find(|f| f.file_name().to_string_lossy().contains("invalid-"))
            .unwrap();
        assert_eq!(fs::read(backup.path()).unwrap(), b"{bad");
        assert!(PendingQueue::open(path.clone())
            .unwrap()
            .data
            .recordings
            .is_empty());
        fs::write(&path, b"{}").unwrap();
        assert_eq!(
            PendingQueue::open(path.clone()).unwrap().warning(),
            Some(DAMAGED)
        );
        fs::create_dir(&path).unwrap();
        assert!(PendingQueue::open(path.clone()).is_err());
        assert!(path.is_dir());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn failed_checkpoint_keeps_old_data_and_retries_after_access_returns() {
        let path = test_path();
        let mut queue = PendingQueue::open(path.clone()).unwrap();
        queue.data.matches.push(fixture().0);
        queue.checkpoint().unwrap();
        let committed = fs::read(&path).unwrap();
        let tmp = path.with_extension("json.tmp");
        fs::create_dir(&tmp).unwrap();
        queue.data.recordings.push(fixture().1);
        assert_eq!(queue.checkpoint(), Err(WRITE_FAILED));
        assert_eq!(queue.warning(), Some(WRITE_FAILED));
        assert_eq!(fs::read(&path).unwrap(), committed);
        fs::remove_dir(&tmp).unwrap();
        queue.checkpoint().unwrap();
        fs::write(&tmp, br#"{"matches":[]}"#).unwrap();
        let recovered = PendingQueue::open(path.clone()).unwrap();
        assert_eq!(recovered.data.recordings.len(), 1);
        assert_eq!(recovered.data.matches.len(), 1);
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn deletion_survives_stale_batches_tail_completion_and_two_restarts() {
        for delete_files in [false, true] {
            for linked in [false, true] {
                let path = test_path();
                let dir = path.parent().unwrap();
                fs::create_dir_all(dir).unwrap();
                let db = dir.join("db");
                let mut queue = PendingQueue::open(path.clone()).unwrap();
                let (m, mut video) = fixture();
                let file = dir.join("fixture.mp4");
                fs::write(&file, b"sample").unwrap();
                video.file_path = file.to_string_lossy().into_owned();
                {
                    let storage = Storage::open(&db).unwrap();
                    storage.insert_match(&m).unwrap();
                    if linked {
                        storage.insert_recording(&video).unwrap();
                        assert!(queue
                            .delete_match(&storage, &m.id, true, Some(&video.id))
                            .is_err());
                        assert_eq!(storage.get_deleted_match_intent(&m.id).unwrap(), None);
                    }
                    queue
                        .delete_match(&storage, &m.id, delete_files, None)
                        .unwrap();
                    // Simulate a stale copy on disk or a newly finished four-second tail.
                    queue.data.matches.push(m.clone());
                    queue.data.recordings.push(video.clone());
                    queue.checkpoint().unwrap();
                }
                for _ in 0..2 {
                    let mut recovered = PendingQueue::open(path.clone()).unwrap();
                    let storage = Storage::open(&db).unwrap();
                    recovered.retry(&storage);
                    assert!(storage.list_matches(20).unwrap().is_empty());
                    assert_eq!(
                        storage.get_deleted_match_intent(&m.id).unwrap(),
                        Some(delete_files)
                    );
                    let recordings = storage.list_recordings_with_match().unwrap();
                    assert_eq!(recordings.len(), usize::from(!delete_files));
                    assert_eq!(file.exists(), !delete_files);
                    if !delete_files {
                        assert_eq!(
                            storage.get_recording(&video.id).unwrap().unwrap().match_id,
                            None
                        );
                    }
                    assert!(recovered.warning().is_none());
                }
                fs::remove_dir_all(dir).unwrap();
            }
        }
    }

    #[test]
    fn failed_file_cleanup_remains_pending_until_the_file_is_removable() {
        let path = test_path();
        let dir = path.parent().unwrap();
        let file = dir.join("locked.mp4");
        fs::create_dir_all(&file).unwrap(); // remove_file fails deterministically, even as admin.
        let storage = Storage::open_in_memory().unwrap();
        let (m, mut rec) = fixture();
        rec.file_path = file.to_string_lossy().into_owned();
        storage.insert_match(&m).unwrap();
        storage.insert_recording(&rec).unwrap();
        let mut queue = PendingQueue::open(path.clone()).unwrap();
        queue.delete_match(&storage, &m.id, true, None).unwrap();
        assert_eq!(queue.warning(), Some(RETRYING));
        let mut queue = PendingQueue::open(path.clone()).unwrap();
        queue.retry(&storage);
        assert!(path.exists());
        fs::remove_dir(&file).unwrap();
        fs::write(&file, b"unlocked").unwrap();
        queue.retry(&storage);
        assert!(!file.exists() && !path.exists());
        assert!(queue.warning().is_none());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn locked_sqlite_retries_parent_before_recording() {
        let path = test_path();
        let dir = path.parent().unwrap();
        fs::create_dir_all(dir).unwrap();
        let db = dir.join("db");
        let storage = Storage::open(&db).unwrap();
        let other = rusqlite::Connection::open(&db).unwrap();
        let mut queue = PendingQueue::open(path.clone()).unwrap();
        let (m, rec) = fixture();
        queue.data.matches.push(m.clone());
        queue.data.timelines.insert(
            m.id.clone(),
            crate::ai_advisor::timeline_record(&m, Default::default()),
        );
        queue.data.recordings.push(rec.clone());
        queue.checkpoint().unwrap();
        other.execute_batch("BEGIN IMMEDIATE").unwrap();
        queue.retry(&storage);
        assert_eq!(queue.data.matches.len(), 1);
        assert_eq!(queue.data.recordings.len(), 1);
        other.execute_batch("ROLLBACK").unwrap();
        let mut recovered = PendingQueue::open(path.clone()).unwrap();
        recovered.retry(&storage);
        assert!(storage.get_match_timeline(&m.id).unwrap().is_some());
        assert!(recovered.data.timelines.is_empty());
        assert_eq!(
            storage.get_recording(&rec.id).unwrap().unwrap().match_id,
            Some(m.id)
        );
        assert!(recovered.warning().is_none());
        drop(other);
        drop(storage);
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn aborted_delete_rolls_back_file_plan_intent_and_rows() {
        let path = test_path();
        let dir = path.parent().unwrap();
        fs::create_dir_all(dir).unwrap();
        let db = dir.join("db");
        let storage = Storage::open(&db).unwrap();
        let other = rusqlite::Connection::open(&db).unwrap();
        let mut queue = PendingQueue::open(path.clone()).unwrap();
        let (m, mut rec) = fixture();
        let file = dir.join("fixture.mp4");
        fs::write(&file, b"sample").unwrap();
        rec.file_path = file.to_string_lossy().into_owned();
        storage.insert_match(&m).unwrap();
        storage.insert_recording(&rec).unwrap();
        other.execute_batch("CREATE TRIGGER fail_delete BEFORE DELETE ON matches BEGIN SELECT RAISE(ABORT, 'fixture'); END;").unwrap();
        for delete_files in [false, true] {
            assert!(queue
                .delete_match(&storage, &m.id, delete_files, None)
                .is_err());
            assert!(storage.match_exists(&m.id).unwrap());
            assert_eq!(storage.get_deleted_match_intent(&m.id).unwrap(), None);
            assert_eq!(
                storage
                    .get_recording(&rec.id)
                    .unwrap()
                    .unwrap()
                    .match_id
                    .as_deref(),
                Some(m.id.as_str())
            );
            assert!(file.exists());
            assert!(PendingQueue::open(path.clone())
                .unwrap()
                .warning()
                .is_none());
        }
        drop(other);
        drop(storage);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn delayed_tail_and_replay_after_delete_do_not_restore_the_match() {
        use std::sync::{Barrier, Mutex};
        let path = test_path();
        let queue = Mutex::new(PendingQueue::open(path.clone()).unwrap());
        let storage = Mutex::new(Storage::open_in_memory().unwrap());
        let (m, video) = fixture();
        storage.lock().unwrap().insert_match(&m).unwrap();
        let paused = Barrier::new(2);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                let stale = m.clone();
                paused.wait();
                paused.wait();
                let mut q = queue.lock().unwrap();
                q.data.matches.push(stale);
                q.data.recordings.push(video.clone());
                q.retry(&storage.lock().unwrap());
            });
            paused.wait();
            queue
                .lock()
                .unwrap()
                .delete_match(&storage.lock().unwrap(), &m.id, false, None)
                .unwrap();
            paused.wait();
        });
        let db = storage.lock().unwrap();
        assert!(!db.match_exists(&m.id).unwrap());
        assert_eq!(db.get_recording(&video.id).unwrap().unwrap().match_id, None);
        let mut next = m;
        next.id = "next".into();
        db.insert_match(&next).unwrap();
        assert_eq!(db.list_matches(10).unwrap().len(), 1);
    }
}
