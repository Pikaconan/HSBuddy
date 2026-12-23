//! One-time, copy-only migration from the legacy HSBuddy data directory.
//!
//! The migration never deletes or modifies anything inside the legacy directory.
//! It stages the SQLite database under a temporary name, folds any uncheckpointed
//! WAL frames into the copy, validates the copy with `PRAGMA quick_check` and the
//! expected core application tables, copies critical queue files atomically, and
//! only then promotes the staged database to `hearthlens.db`. Any failure cleans
//! up staging files and any files created in this run, and returns an error so
//! the caller can abort startup instead of silently creating an empty database.

use crate::app_log;
use rusqlite::Connection;
use std::fs;
use std::path::{Path, PathBuf};

pub const NEW_APP_DATA_DIR: &str = "com.hearthlens.tracker";
pub const LEGACY_APP_DATA_DIR: &str = "com.hsbuddy.tracker";
pub const NEW_DB_NAME: &str = "hearthlens.db";
pub const LEGACY_DB_NAME: &str = "hsbuddy.db";
const PENDING_QUEUE_NAME: &str = "pending_persist_queue.json";
const PENDING_QUEUE_TMP_NAME: &str = "pending_persist_queue.json.tmp";
const CACHE_DIR_NAME: &str = "cache";
/// Core tables that every valid HearthLens/HSBuddy database must contain
/// (see `storage/schema_v1.sql`).
const CORE_TABLES: [&str; 3] = ["decks", "matches", "settings"];

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct MigrationReport {
    pub db_migrated: bool,
    pub queue_copied: bool,
    pub cache_files_copied: usize,
    pub cache_copy_failures: usize,
}

fn appended_path(base: &Path, suffix: &str) -> PathBuf {
    let mut name = base
        .file_name()
        .map(|n| n.to_os_string())
        .unwrap_or_default();
    name.push(suffix);
    base.with_file_name(name)
}

fn staging_path(target: &Path) -> PathBuf {
    appended_path(target, ".migrating")
}

fn cleanup_staging(staging: &Path) {
    let _ = fs::remove_file(staging);
    let _ = fs::remove_file(appended_path(staging, "-wal"));
    let _ = fs::remove_file(appended_path(staging, "-shm"));
    let _ = fs::remove_file(appended_path(staging, "-journal"));
}

/// Explicitly distinguish a missing path from a regular file, a non-regular
/// path (e.g. a directory) and an IO/permission failure. Swallowing the latter
/// two would let startup silently fall back to an empty database.
fn inspect_regular_file(path: &Path, label: &str) -> Result<Option<u64>, String> {
    match fs::metadata(path) {
        Ok(meta) if meta.is_file() => Ok(Some(meta.len())),
        Ok(_) => Err(format!("{label}不是普通文件（可能是目录或特殊文件）")),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("无法访问{label}: {error}")),
    }
}

/// Copy `src` into a sibling temporary file, fsync it, then atomically rename it to `target`.
fn copy_file_atomic(src: &Path, target: &Path) -> Result<(), String> {
    let tmp = staging_path(target);
    let _ = fs::remove_file(&tmp);
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("创建目录失败: {e}"))?;
    }
    let copy_result = (|| -> Result<(), String> {
        fs::copy(src, &tmp).map_err(|e| format!("复制失败: {e}"))?;
        fs::OpenOptions::new()
            .write(true)
            .open(&tmp)
            .and_then(|file| file.sync_all())
            .map_err(|e| format!("刷新临时文件失败: {e}"))?;
        fs::rename(&tmp, target).map_err(|e| format!("原子重命名失败: {e}"))?;
        Ok(())
    })();
    if copy_result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    copy_result
}

fn validate_core_schema(conn: &Connection) -> Result<(), String> {
    let mut stmt = conn
        .prepare("SELECT name FROM sqlite_master WHERE type = 'table'")
        .map_err(|e| format!("读取旧数据库表结构失败: {e}"))?;
    let names = stmt
        .query_map([], |row| row.get::<_, String>(0))
        .map_err(|e| format!("读取旧数据库表结构失败: {e}"))?
        .collect::<rusqlite::Result<Vec<String>>>()
        .map_err(|e| format!("读取旧数据库表结构失败: {e}"))?;
    for required in CORE_TABLES {
        if !names.iter().any(|name| name == required) {
            return Err(format!("旧数据库缺少核心业务表 {required}"));
        }
    }
    Ok(())
}

fn copy_db_with_wal(legacy_db: &Path, staging: &Path) -> Result<(), String> {
    fs::copy(legacy_db, staging).map_err(|e| format!("复制旧数据库失败: {e}"))?;
    for (suffix, label) in [("-wal", "旧数据库 WAL 文件"), ("-shm", "旧数据库 SHM 文件")] {
        let src = appended_path(legacy_db, suffix);
        if inspect_regular_file(&src, label)?.is_some() {
            fs::copy(&src, appended_path(staging, suffix))
                .map_err(|e| format!("复制旧数据库 {} 失败: {e}", suffix))?;
        }
    }

    let conn = Connection::open(staging).map_err(|e| format!("打开迁移副本失败: {e}"))?;
    conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")
        .map_err(|e| format!("合并旧数据库 WAL 失败: {e}"))?;
    let check: String = conn
        .query_row("PRAGMA quick_check;", [], |row| row.get(0))
        .map_err(|e| format!("校验迁移副本失败: {e}"))?;
    if !check.eq_ignore_ascii_case("ok") {
        return Err(format!("旧数据库完整性校验未通过: {check}"));
    }
    validate_core_schema(&conn)?;
    drop(conn);

    let len = fs::metadata(staging)
        .map_err(|e| format!("读取迁移副本信息失败: {e}"))?
        .len();
    if len == 0 {
        return Err("旧数据库文件为空，未包含任何有效数据".to_string());
    }

    // Closing the connection normally removes sidecars; remove any leftovers
    // before promoting the main database file so no stale WAL/SHM is carried over.
    let _ = fs::remove_file(appended_path(staging, "-wal"));
    let _ = fs::remove_file(appended_path(staging, "-shm"));
    Ok(())
}

fn copy_cache_tree(legacy_cache: &Path, new_cache: &Path, report: &mut MigrationReport) {
    let mut pending_dirs: Vec<(PathBuf, PathBuf)> = vec![(
        legacy_cache.to_path_buf(),
        new_cache.to_path_buf(),
    )];

    while let Some((src_dir, dst_dir)) = pending_dirs.pop() {
        let entries = match fs::read_dir(&src_dir) {
            Ok(entries) => entries,
            Err(error) => {
                report.cache_copy_failures += 1;
                let rel = src_dir.strip_prefix(legacy_cache).unwrap_or(&src_dir);
                app_log::warn(
                    "migration",
                    format!(
                        "缓存目录迁移跳过（不影响启动）: {} ({error})",
                        rel.display()
                    ),
                );
                continue;
            }
        };

        for entry in entries.flatten() {
            let Ok(file_type) = entry.file_type() else {
                report.cache_copy_failures += 1;
                continue;
            };
            let src = entry.path();
            let dst = dst_dir.join(entry.file_name());
            if file_type.is_dir() {
                pending_dirs.push((src, dst));
            } else if file_type.is_file() {
                if dst.exists() {
                    continue;
                }
                match copy_file_atomic(&src, &dst) {
                    Ok(()) => report.cache_files_copied += 1,
                    Err(error) => {
                        report.cache_copy_failures += 1;
                        let rel = src.strip_prefix(legacy_cache).unwrap_or(&src);
                        app_log::warn(
                            "migration",
                            format!(
                                "缓存文件迁移跳过（不影响启动）: {} ({error})",
                                rel.display()
                            ),
                        );
                    }
                }
            }
        }
    }
}

/// Migrate legacy app data into `new_root` on first launch.
///
/// Triggered only when `new_root/hearthlens.db` does not exist and
/// `legacy_root/hsbuddy.db` exists. Legacy files are only read, never modified.
pub fn migrate_legacy_data(new_root: &Path, legacy_root: &Path) -> Result<MigrationReport, String> {
    let target_db = new_root.join(NEW_DB_NAME);
    let legacy_db = legacy_root.join(LEGACY_DB_NAME);
    let mut report = MigrationReport::default();

    if inspect_regular_file(&target_db, "新数据库文件")?.is_some() {
        return Ok(report);
    }
    if inspect_regular_file(&legacy_db, "旧数据库文件")?.is_none() {
        return Ok(report);
    }

    app_log::info(
        "migration",
        "检测到旧版数据目录，开始首次启动平滑迁移（仅拷贝，不修改旧目录）",
    );

    fs::create_dir_all(new_root).map_err(|e| format!("创建新应用数据目录失败: {e}"))?;

    let staging = staging_path(&target_db);
    cleanup_staging(&staging);

    if let Err(error) = copy_db_with_wal(&legacy_db, &staging) {
        cleanup_staging(&staging);
        app_log::error("migration", format!("旧数据库迁移失败: {error}"));
        return Err(format!(
            "迁移旧版数据库失败，已中止启动以保护数据：{error}"
        ));
    }

    // Pending match/recording queue (primary + crash-recovery `.json.tmp`):
    // read-only copy preserving PendingQueue::open semantics. Failures are critical
    // because they could silently drop unsaved match results, so roll back everything
    // created in this run and abort before publishing the database.
    let mut created_queue_files: Vec<PathBuf> = Vec::new();
    let queue_result = (|| -> Result<bool, String> {
        let mut copied = false;
        for (name, label) in [
            (PENDING_QUEUE_NAME, "待写入队列文件"),
            (PENDING_QUEUE_TMP_NAME, "待写入队列临时文件"),
        ] {
            let src = legacy_root.join(name);
            let dst = new_root.join(name);
            if inspect_regular_file(&src, label)?.is_none() {
                continue;
            }
            if inspect_regular_file(&dst, label)?.is_some() {
                continue;
            }
            copy_file_atomic(&src, &dst)?;
            created_queue_files.push(dst);
            copied = true;
        }
        Ok(copied)
    })();
    match queue_result {
        Ok(copied) => report.queue_copied = copied,
        Err(error) => {
            for path in created_queue_files.drain(..) {
                let _ = fs::remove_file(path);
            }
            cleanup_staging(&staging);
            app_log::error("migration", format!("待写入队列迁移失败: {error}"));
            return Err(format!(
                "迁移旧版待写入队列失败，已中止启动以保护数据：{error}"
            ));
        }
    }

    // Publish the database last, only after all critical files are safely in place.
    if let Err(error) = fs::rename(&staging, &target_db) {
        for path in created_queue_files.drain(..) {
            let _ = fs::remove_file(path);
        }
        cleanup_staging(&staging);
        app_log::error("migration", format!("落盘新数据库失败: {error}"));
        return Err(format!(
            "迁移旧版数据库失败，已中止启动以保护数据：落盘新数据库失败: {error}"
        ));
    }
    report.db_migrated = true;

    // Cache files are best-effort: failures are logged and never block startup.
    let legacy_cache = legacy_root.join(CACHE_DIR_NAME);
    if legacy_cache.is_dir() {
        let new_cache = new_root.join(CACHE_DIR_NAME);
        copy_cache_tree(&legacy_cache, &new_cache, &mut report);
    }

    app_log::info(
        "migration",
        format!(
            "旧版数据迁移完成: db={} queue={} cache_files={} cache_failures={}",
            report.db_migrated,
            report.queue_copied,
            report.cache_files_copied,
            report.cache_copy_failures
        ),
    );
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static COUNTER: AtomicUsize = AtomicUsize::new(1);

    struct TempRoots {
        base: PathBuf,
        new_root: PathBuf,
        legacy_root: PathBuf,
    }

    impl TempRoots {
        fn new(tag: &str) -> Self {
            let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
            let base = std::env::temp_dir().join(format!(
                "hearthlens-migration-test-{}-{}-{}",
                tag,
                std::process::id(),
                seq
            ));
            let _ = fs::remove_dir_all(&base);
            let new_root = base.join("new");
            let legacy_root = base.join("legacy");
            fs::create_dir_all(&new_root).unwrap();
            fs::create_dir_all(&legacy_root).unwrap();
            Self {
                base,
                new_root,
                legacy_root,
            }
        }
    }

    impl Drop for TempRoots {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.base);
        }
    }

    fn create_simple_db(path: &Path, value: &str) {
        let conn = Connection::open(path).unwrap();
        conn.execute_batch(include_str!("storage/schema_v1.sql"))
            .unwrap();
        conn.execute_batch(&format!(
            "CREATE TABLE marker (value TEXT NOT NULL); INSERT INTO marker (value) VALUES ('{value}');"
        ))
        .unwrap();
    }

    fn read_marker(path: &Path) -> String {
        let conn = Connection::open(path).unwrap();
        conn.query_row("SELECT value FROM marker", [], |row| row.get(0))
            .unwrap()
    }

    fn staging_leftovers(dir: &Path) -> Vec<String> {
        fs::read_dir(dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().to_string())
            .filter(|name| name.contains(".migrating"))
            .collect()
    }

    fn db_staging_leftovers(dir: &Path) -> Vec<String> {
        fs::read_dir(dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().to_string())
            .filter(|name| name.starts_with("hearthlens.db.migrating"))
            .collect()
    }

    fn queue_payload(match_id: &str, rec_id: &str) -> String {
        let match_rec = crate::models::MatchRecord {
            id: match_id.to_string(),
            deck_id: None,
            deck_name: Some("节奏法".to_string()),
            player_class: "MAGE".to_string(),
            opponent_class: "HUNTER".to_string(),
            opponent_name: None,
            game_format: "STANDARD".to_string(),
            result: "WIN".to_string(),
            went_first: true,
            turns: 9,
            duration_sec: 240,
            played_at: 1_700_000_010,
            recording: None,
        };
        let rec_info = crate::models::RecordingInfo {
            id: rec_id.to_string(),
            match_id: Some(match_id.to_string()),
            file_path: "rec.mp4".to_string(),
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
        serde_json::json!({ "matches": [match_rec], "recordings": [rec_info] }).to_string()
    }

    #[test]
    fn skips_when_no_legacy_database_exists() {
        let roots = TempRoots::new("skip_no_legacy");
        let report = migrate_legacy_data(&roots.new_root, &roots.legacy_root).unwrap();
        assert_eq!(report, MigrationReport::default());
        assert!(!roots.new_root.join(NEW_DB_NAME).exists());
    }

    #[test]
    fn skips_when_new_database_already_exists() {
        let roots = TempRoots::new("skip_existing_new");
        let target = roots.new_root.join(NEW_DB_NAME);
        fs::write(&target, b"existing-new-db").unwrap();
        create_simple_db(&roots.legacy_root.join(LEGACY_DB_NAME), "legacy");
        let legacy_before = fs::read(roots.legacy_root.join(LEGACY_DB_NAME)).unwrap();

        let report = migrate_legacy_data(&roots.new_root, &roots.legacy_root).unwrap();
        assert!(!report.db_migrated);
        assert_eq!(fs::read(&target).unwrap(), b"existing-new-db");
        assert_eq!(
            fs::read(roots.legacy_root.join(LEGACY_DB_NAME)).unwrap(),
            legacy_before
        );
    }

    #[test]
    fn migrates_uncheckpointed_wal_and_keeps_legacy_intact() {
        let roots = TempRoots::new("wal_migration");
        let legacy_db = roots.legacy_root.join(LEGACY_DB_NAME);

        // Keep the legacy connection open so the WAL is not checkpointed away.
        let legacy_conn = Connection::open(&legacy_db).unwrap();
        legacy_conn
            .execute_batch("PRAGMA journal_mode=WAL; PRAGMA wal_autocheckpoint=0;")
            .unwrap();
        legacy_conn
            .execute_batch(include_str!("storage/schema_v1.sql"))
            .unwrap();
        legacy_conn
            .execute_batch(
                "CREATE TABLE marker (value TEXT NOT NULL);\
                 INSERT INTO marker (value) VALUES ('from-wal');",
            )
            .unwrap();

        let legacy_wal = appended_path(&legacy_db, "-wal");
        assert!(
            legacy_wal.is_file() && fs::metadata(&legacy_wal).unwrap().len() > 0,
            "fixture must have an uncheckpointed WAL"
        );
        let legacy_db_bytes = fs::read(&legacy_db).unwrap();
        let legacy_wal_bytes = fs::read(&legacy_wal).unwrap();

        let report = migrate_legacy_data(&roots.new_root, &roots.legacy_root).unwrap();
        assert!(report.db_migrated);

        let target = roots.new_root.join(NEW_DB_NAME);
        assert!(target.is_file());
        assert!(staging_leftovers(&roots.new_root).is_empty());
        assert_eq!(read_marker(&target), "from-wal");

        // Legacy directory must remain untouched (db + WAL still intact).
        assert_eq!(fs::read(&legacy_db).unwrap(), legacy_db_bytes);
        assert_eq!(fs::read(&legacy_wal).unwrap(), legacy_wal_bytes);
        drop(legacy_conn);
    }

    #[test]
    fn copies_pending_queue_and_cache_files() {
        let roots = TempRoots::new("queue_cache");
        create_simple_db(&roots.legacy_root.join(LEGACY_DB_NAME), "legacy");
        let legacy_queue = roots.legacy_root.join(PENDING_QUEUE_NAME);
        fs::write(&legacy_queue, br#"{"matches":[],"recordings":[]}"#).unwrap();

        let legacy_cache = roots.legacy_root.join(CACHE_DIR_NAME);
        fs::create_dir_all(legacy_cache.join("art").join("cards")).unwrap();
        fs::write(legacy_cache.join("cards_zhCN.json"), b"[{\"id\":1}]").unwrap();
        fs::write(
            legacy_cache.join("card_names_en_to_zh.json"),
            "{\"Fireball\":\"火球术\"}".as_bytes(),
        )
        .unwrap();
        fs::write(
            legacy_cache.join("art").join("cards").join("1.png"),
            b"png-bytes",
        )
        .unwrap();

        let report = migrate_legacy_data(&roots.new_root, &roots.legacy_root).unwrap();
        assert!(report.db_migrated);
        assert!(report.queue_copied);
        assert_eq!(report.cache_files_copied, 3);
        assert_eq!(report.cache_copy_failures, 0);

        let new_queue = roots.new_root.join(PENDING_QUEUE_NAME);
        assert_eq!(fs::read(&new_queue).unwrap(), br#"{"matches":[],"recordings":[]}"#);
        let new_cache = roots.new_root.join(CACHE_DIR_NAME);
        assert_eq!(fs::read(new_cache.join("cards_zhCN.json")).unwrap(), b"[{\"id\":1}]");
        assert_eq!(
            fs::read(new_cache.join("art").join("cards").join("1.png")).unwrap(),
            b"png-bytes"
        );
        assert!(staging_leftovers(&new_cache).is_empty());

        // Legacy queue/cache remain intact.
        assert!(legacy_queue.is_file());
        assert!(legacy_cache.join("cards_zhCN.json").is_file());
    }

    #[test]
    fn cache_copy_failure_is_logged_and_does_not_block_migration() {
        let roots = TempRoots::new("cache_failure");
        create_simple_db(&roots.legacy_root.join(LEGACY_DB_NAME), "legacy");
        let legacy_cache = roots.legacy_root.join(CACHE_DIR_NAME);
        fs::create_dir_all(&legacy_cache).unwrap();
        fs::write(legacy_cache.join("cards_zhCN.json"), b"[]").unwrap();

        // A regular file at `new/cache` forces every cache copy to fail.
        fs::write(roots.new_root.join(CACHE_DIR_NAME), b"blocker").unwrap();

        let report = migrate_legacy_data(&roots.new_root, &roots.legacy_root).unwrap();
        assert!(report.db_migrated);
        assert_eq!(report.cache_files_copied, 0);
        assert!(report.cache_copy_failures > 0);
        assert_eq!(read_marker(&roots.new_root.join(NEW_DB_NAME)), "legacy");
    }

    #[test]
    fn corrupt_legacy_database_returns_error_without_partial_db() {
        let roots = TempRoots::new("corrupt_legacy");
        fs::write(
            roots.legacy_root.join(LEGACY_DB_NAME),
            b"this is definitely not a sqlite database",
        )
        .unwrap();

        let error = migrate_legacy_data(&roots.new_root, &roots.legacy_root).unwrap_err();
        assert!(error.contains("迁移旧版数据库失败"), "unexpected error: {error}");
        assert!(!roots.new_root.join(NEW_DB_NAME).exists());
        assert!(staging_leftovers(&roots.new_root).is_empty());
        assert!(roots.legacy_root.join(LEGACY_DB_NAME).is_file());
    }

    #[test]
    fn empty_legacy_database_returns_error_without_publishing_db() {
        let roots = TempRoots::new("empty_legacy");
        let legacy_db = roots.legacy_root.join(LEGACY_DB_NAME);
        fs::write(&legacy_db, b"").unwrap();

        let error = migrate_legacy_data(&roots.new_root, &roots.legacy_root).unwrap_err();
        assert!(error.contains("迁移旧版数据库失败"), "unexpected error: {error}");
        assert!(!roots.new_root.join(NEW_DB_NAME).exists());
        assert!(staging_leftovers(&roots.new_root).is_empty());
        assert_eq!(fs::metadata(&legacy_db).unwrap().len(), 0);
    }

    #[test]
    fn database_without_core_tables_returns_error_without_publishing_db() {
        let roots = TempRoots::new("no_core_tables");
        let legacy_db = roots.legacy_root.join(LEGACY_DB_NAME);
        {
            let conn = Connection::open(&legacy_db).unwrap();
            conn.execute_batch("CREATE TABLE unrelated (id INTEGER);")
                .unwrap();
        }

        let error = migrate_legacy_data(&roots.new_root, &roots.legacy_root).unwrap_err();
        assert!(error.contains("核心业务表"), "unexpected error: {error}");
        assert!(!roots.new_root.join(NEW_DB_NAME).exists());
        assert!(staging_leftovers(&roots.new_root).is_empty());
    }

    #[test]
    fn legacy_database_path_is_directory_returns_error() {
        let roots = TempRoots::new("legacy_is_dir");
        fs::create_dir(roots.legacy_root.join(LEGACY_DB_NAME)).unwrap();

        let error = migrate_legacy_data(&roots.new_root, &roots.legacy_root).unwrap_err();
        assert!(error.contains("旧数据库文件不是普通文件"), "unexpected error: {error}");
        assert!(!roots.new_root.join(NEW_DB_NAME).exists());
        assert!(staging_leftovers(&roots.new_root).is_empty());
    }

    #[test]
    fn new_database_path_is_directory_returns_error() {
        let roots = TempRoots::new("new_is_dir");
        fs::create_dir(roots.new_root.join(NEW_DB_NAME)).unwrap();
        create_simple_db(&roots.legacy_root.join(LEGACY_DB_NAME), "legacy");

        let error = migrate_legacy_data(&roots.new_root, &roots.legacy_root).unwrap_err();
        assert!(error.contains("新数据库文件不是普通文件"), "unexpected error: {error}");
        assert!(roots.new_root.join(NEW_DB_NAME).is_dir());
    }

    #[test]
    fn cleans_stale_staging_files_before_migrating() {
        let roots = TempRoots::new("stale_staging");
        create_simple_db(&roots.legacy_root.join(LEGACY_DB_NAME), "legacy");
        let staging = roots.new_root.join("hearthlens.db.migrating");
        fs::write(&staging, b"garbage").unwrap();
        fs::write(appended_path(&staging, "-wal"), b"garbage-wal").unwrap();
        fs::write(appended_path(&staging, "-shm"), b"garbage-shm").unwrap();

        let report = migrate_legacy_data(&roots.new_root, &roots.legacy_root).unwrap();
        assert!(report.db_migrated);
        assert!(staging_leftovers(&roots.new_root).is_empty());
        assert_eq!(read_marker(&roots.new_root.join(NEW_DB_NAME)), "legacy");
    }

    #[test]
    fn migrates_tmp_pending_queue_when_primary_missing() {
        let roots = TempRoots::new("queue_tmp_only");
        create_simple_db(&roots.legacy_root.join(LEGACY_DB_NAME), "legacy");
        let legacy_tmp = roots.legacy_root.join(PENDING_QUEUE_TMP_NAME);
        let payload = queue_payload("m-tmp", "r-tmp");
        fs::write(&legacy_tmp, &payload).unwrap();

        let report = migrate_legacy_data(&roots.new_root, &roots.legacy_root).unwrap();
        assert!(report.db_migrated);
        assert!(report.queue_copied);

        let new_primary = roots.new_root.join(PENDING_QUEUE_NAME);
        assert!(!new_primary.exists(), "only the .tmp file should be copied initially");
        assert!(roots.new_root.join(PENDING_QUEUE_TMP_NAME).is_file());

        let queue = crate::pending::PendingQueue::open(new_primary.clone()).unwrap();
        assert_eq!(queue.pending_counts(), (1, 1));
        assert!(new_primary.is_file());
        assert!(!roots.new_root.join(PENDING_QUEUE_TMP_NAME).exists());

        // Legacy queue files must remain byte-for-byte untouched.
        assert_eq!(fs::read(&legacy_tmp).unwrap(), payload.as_bytes());
        assert!(!roots.legacy_root.join(PENDING_QUEUE_NAME).exists());
    }

    #[test]
    fn migrates_corrupt_primary_with_valid_tmp_pending_queue() {
        let roots = TempRoots::new("queue_corrupt_primary");
        create_simple_db(&roots.legacy_root.join(LEGACY_DB_NAME), "legacy");
        let legacy_primary = roots.legacy_root.join(PENDING_QUEUE_NAME);
        let legacy_tmp = roots.legacy_root.join(PENDING_QUEUE_TMP_NAME);
        let payload = queue_payload("m-recover", "r-recover");
        fs::write(&legacy_primary, b"{bad").unwrap();
        fs::write(&legacy_tmp, &payload).unwrap();

        let report = migrate_legacy_data(&roots.new_root, &roots.legacy_root).unwrap();
        assert!(report.db_migrated);
        assert!(report.queue_copied);

        let new_primary = roots.new_root.join(PENDING_QUEUE_NAME);
        let queue = crate::pending::PendingQueue::open(new_primary.clone()).unwrap();
        assert_eq!(queue.pending_counts(), (1, 1));

        // Legacy files remain untouched; corrupt primary in the new root is quarantined.
        assert_eq!(fs::read(&legacy_primary).unwrap(), b"{bad");
        assert_eq!(fs::read(&legacy_tmp).unwrap(), payload.as_bytes());
        assert!(fs::read_dir(&roots.new_root)
            .unwrap()
            .flatten()
            .any(|entry| entry.file_name().to_string_lossy().contains("invalid-")));
    }

    #[test]
    fn queue_copy_failure_returns_error_and_rolls_back_new_db() {
        let roots = TempRoots::new("queue_failure");
        create_simple_db(&roots.legacy_root.join(LEGACY_DB_NAME), "legacy");
        fs::write(
            roots.legacy_root.join(PENDING_QUEUE_NAME),
            br#"{"matches":[],"recordings":[]}"#,
        )
        .unwrap();
        // A directory at the staging path makes the atomic queue copy fail.
        fs::create_dir_all(roots.new_root.join("pending_persist_queue.json.migrating")).unwrap();

        let error = migrate_legacy_data(&roots.new_root, &roots.legacy_root).unwrap_err();
        assert!(error.contains("待写入队列"), "unexpected error: {error}");
        assert!(!roots.new_root.join(NEW_DB_NAME).exists());
        assert!(!roots.new_root.join(PENDING_QUEUE_NAME).exists());
        assert!(db_staging_leftovers(&roots.new_root).is_empty());
        assert!(roots.legacy_root.join(PENDING_QUEUE_NAME).is_file());
    }

    #[test]
    fn tmp_queue_copy_failure_rolls_back_primary_and_staging() {
        let roots = TempRoots::new("tmp_queue_failure");
        create_simple_db(&roots.legacy_root.join(LEGACY_DB_NAME), "legacy");
        fs::write(
            roots.legacy_root.join(PENDING_QUEUE_NAME),
            br#"{"matches":[],"recordings":[]}"#,
        )
        .unwrap();
        fs::write(
            roots.legacy_root.join(PENDING_QUEUE_TMP_NAME),
            queue_payload("m-tmp-fail", "r-tmp-fail"),
        )
        .unwrap();
        fs::create_dir_all(roots.new_root.join("pending_persist_queue.json.tmp.migrating")).unwrap();

        let error = migrate_legacy_data(&roots.new_root, &roots.legacy_root).unwrap_err();
        assert!(error.contains("待写入队列"), "unexpected error: {error}");
        assert!(!roots.new_root.join(NEW_DB_NAME).exists());
        assert!(
            !roots.new_root.join(PENDING_QUEUE_NAME).exists(),
            "primary copied earlier in the run must be rolled back"
        );
        assert!(db_staging_leftovers(&roots.new_root).is_empty());
        assert!(roots.legacy_root.join(PENDING_QUEUE_NAME).is_file());
        assert!(roots.legacy_root.join(PENDING_QUEUE_TMP_NAME).is_file());
    }

    #[test]
    fn queue_path_is_directory_returns_error_and_rolls_back_staging() {
        let roots = TempRoots::new("queue_path_dir");
        create_simple_db(&roots.legacy_root.join(LEGACY_DB_NAME), "legacy");
        fs::create_dir(roots.legacy_root.join(PENDING_QUEUE_NAME)).unwrap();

        let error = migrate_legacy_data(&roots.new_root, &roots.legacy_root).unwrap_err();
        assert!(error.contains("待写入队列文件不是普通文件"), "unexpected error: {error}");
        assert!(!roots.new_root.join(NEW_DB_NAME).exists());
        assert!(staging_leftovers(&roots.new_root).is_empty());
    }
}
