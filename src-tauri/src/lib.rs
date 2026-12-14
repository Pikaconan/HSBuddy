pub mod app_log;
pub mod bnet_account;
pub mod card_db;
pub mod counters;
pub mod deck_code;
pub mod discover_pool;
pub mod game_state;
pub mod log_config;
pub mod log_watcher;
pub mod meta_browser;
pub mod meta_script;
pub mod models;
pub mod news_browser;
pub mod overlay_win32;
pub mod parser;
pub mod recorder;
pub mod related_cards;
pub mod secret_engine;
pub mod storage;

use crate::card_db::CardDb;
use crate::deck_code::{decode_deck_string, extract_deck_code, extract_deck_name_from_text};
use crate::game_state::GameState;
use crate::log_watcher::{
    find_latest_session_dir, DecksLogEntry, DecksLogTailer, LoadingScreenTailer, PowerLogTailer,
};
use crate::models::{
    class_display_zh, hero_dbf_to_class, AppSettings, BnetAccount, BnetPathDetectResult,
    BnetRegionInfo, BnetStatusSnapshot, BnetSwitchResult, CardDbStatus, CardInfo, CursorPosEvent,
    DailyReportOverview, Deck, DecodedDeckPreview, DiscoverPoolPreview, FfmpegDetectResult,
    FpsMetrics, GameStateSnapshot, LogConfigStatus, MatchPageResult, MatchQueryFilter, MatchRecord,
    MatchStatsOverview, MetaActionToast, MetaBrowserStatus, MetaDecksSnapshot, MetaTierSnapshot,
    MouseWheelEvent, MulliganGuide, MulliganLookupResult, NewsBrowserStatus, NewsFeedSnapshot,
    RecorderStatus, RecordingInfo,
    RecordingListItem, RecordingStorageSummary, ResolvedDeckCard,
};
use crate::parser::{parse_log_timestamp_secs, parse_power_line, PowerEvent};
use crate::recorder::{
    compress_with_ffmpeg, detect_ffmpeg, effective_recording_dir, parse_http_range,
    FpsMonitorManager, RecorderManager,
};
use crate::storage::Storage;
use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, RunEvent, State};
use uuid::Uuid;

pub struct AppState {
    pub storage: Arc<Mutex<Storage>>,
    pub card_db: Arc<tokio::sync::RwLock<CardDb>>,
    pub game_state: Arc<Mutex<GameState>>,
    pub settings: Arc<Mutex<AppSettings>>,
    pub recorder: Arc<Mutex<RecorderManager>>,
    pub fps_monitor: Arc<Mutex<FpsMonitorManager>>,
    pub pending_stop_match: Arc<Mutex<Option<(Option<String>, Instant)>>>,
    pub pending_matches: Arc<Mutex<Vec<MatchRecord>>>,
    pub pending_recordings: Arc<Mutex<Vec<RecordingInfo>>>,
    pub pending_queue_path: PathBuf,
    pub match_rec_coord: Arc<Mutex<()>>,
    pub last_meta_copied_code: Arc<Mutex<Option<(String, Instant)>>>,
    pub meta_decks: Arc<Mutex<MetaDecksSnapshot>>,
    pub meta_tiers: Arc<Mutex<MetaTierSnapshot>>,
}

pub(crate) fn app_data_root(app: &AppHandle) -> PathBuf {
    app.path()
        .app_local_data_dir()
        .unwrap_or_else(|_| {
            dirs::data_local_dir()
                .unwrap_or_else(|| PathBuf::from("."))
                .join("HSBuddy")
        })
}

pub(crate) fn resolve_deck_hero_class(
    hero_dbf_id: u32,
    cards: &[models::DeckCardEntry],
    card_db: &CardDb,
) -> String {
    if let Some(info) = card_db.get_by_dbf(hero_dbf_id) {
        if !info.card_class.is_empty() && !info.card_class.eq_ignore_ascii_case("NEUTRAL") {
            return info.card_class.to_uppercase();
        }
    }
    let mapped = hero_dbf_to_class(hero_dbf_id);
    if mapped != "NEUTRAL" {
        return mapped.to_string();
    }
    for entry in cards {
        if let Some(info) = card_db.get_by_dbf(entry.dbf_id) {
            if !info.card_class.is_empty() && !info.card_class.eq_ignore_ascii_case("NEUTRAL") {
                return info.card_class.to_uppercase();
            }
        }
    }
    "NEUTRAL".to_string()
}

fn build_decoded_preview(raw_text: &str, card_db: &CardDb) -> Result<DecodedDeckPreview, String> {
    let code = extract_deck_code(raw_text)
        .ok_or_else(|| "未检测到有效的炉石卡组代码（需以 AAE 开头）".to_string())?;
    let decoded = decode_deck_string(&code)?;
    let hero_dbf_id = decoded.heroes.first().copied().unwrap_or(637);
    let hero_class = resolve_deck_hero_class(hero_dbf_id, &decoded.cards, card_db);

    let mut resolved_cards: Vec<ResolvedDeckCard> = decoded
        .cards
        .iter()
        .filter(|c| c.sideboard_owner.is_none())
        .map(|entry| {
            let info = card_db.get_by_dbf(entry.dbf_id);
            let card_id = info
                .map(|c| c.card_id.clone())
                .unwrap_or_else(|| format!("DBF_{}", entry.dbf_id));
            ResolvedDeckCard::from_card_info(
                entry.dbf_id,
                card_id,
                format!("卡牌 #{}", entry.dbf_id),
                info,
                entry.count,
                entry.count as i32,
                false,
            )
        })
        .collect();
    resolved_cards.sort_by(|a, b| a.cost.cmp(&b.cost).then_with(|| a.name.cmp(&b.name)));

    let total_cards: u32 = resolved_cards.iter().map(|c| c.count).sum();
    let suggested_name = extract_deck_name_from_text(raw_text).unwrap_or_else(|| {
        let mode = if decoded.format == 2 { "标准" } else { "狂野" };
        format!("{}{}", mode, class_display_zh(&hero_class))
    });

    Ok(DecodedDeckPreview {
        format: decoded.format,
        hero_dbf_id,
        hero_class,
        deck_code: code,
        cards: decoded.cards,
        resolved_cards,
        total_cards,
        suggested_name,
    })
}

fn sync_decks_from_log(entries: Vec<DecksLogEntry>, state: &AppState, card_db: &CardDb, app: &AppHandle) {
    if entries.is_empty() {
        return;
    }
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);

    let mut any_saved = false;
    let mut selected_deck: Option<Deck> = None;

    {
        let storage = state.storage.lock().unwrap();
        let mut existing = storage.list_decks().unwrap_or_default();

        for entry in entries {
            let Ok(decoded) = decode_deck_string(&entry.deck_code) else {
                continue;
            };
            let hero_dbf_id = decoded.heroes.first().copied().unwrap_or(637);
            let hero_class = resolve_deck_hero_class(hero_dbf_id, &decoded.cards, card_db);

            // Deduplicate by Blizzard Deck ID first, then by exact deck_code
            let deterministic_id = entry
                .hs_deck_id
                .as_ref()
                .map(|hid| format!("hs-{}", hid));
            let matched_existing = if let Some(ref did) = deterministic_id {
                existing.iter().find(|d| &d.id == did)
            } else {
                None
            }
            .or_else(|| existing.iter().find(|d| d.deck_code == entry.deck_code));

            let (id, created_at) = if let Some(old) = matched_existing {
                (old.id.clone(), old.created_at)
            } else {
                (
                    deterministic_id.unwrap_or_else(|| Uuid::new_v4().to_string()),
                    now,
                )
            };

            let deck = Deck {
                id,
                name: entry.name,
                hero_class,
                format: decoded.format,
                deck_code: entry.deck_code,
                cards: decoded.cards,
                created_at,
                updated_at: now,
                hsguru_deck_id: None,
                hsguru_archetype: None,
            };

            if storage.upsert_deck(&deck).is_ok() {
                any_saved = true;
                let saved_deck = storage
                    .get_deck(&deck.id)
                    .ok()
                    .flatten()
                    .unwrap_or(deck);
                if let Some(pos) = existing.iter().position(|d| d.id == saved_deck.id) {
                    existing[pos] = saved_deck.clone();
                } else {
                    existing.push(saved_deck.clone());
                }
                // Keep in-memory active_deck synced if its build/bindings changed in SQLite
                if let Ok(mut gs) = state.game_state.lock() {
                    if !gs.in_game
                        && gs.active_deck.as_ref().map(|d| d.id.as_str())
                            == Some(saved_deck.id.as_str())
                    {
                        gs.active_deck = Some(saved_deck.clone());
                    }
                }
                if entry.is_selected && entry.is_live_event {
                    selected_deck = Some(saved_deck);
                }
            }
        }
    }

    if any_saved {
        let _ = app.emit("decks-updated", ());
    }

    if let Some(deck) = selected_deck {
        // Respect B3: never switch tracked deck mid-game via log sync
        let in_game = state.game_state.lock().unwrap().in_game;
        if !in_game {
            let deck_id = deck.id.clone();
            let updated_settings = {
                let mut s = state.settings.lock().unwrap();
                s.active_deck_id = Some(deck_id);
                if let Ok(storage) = state.storage.lock() {
                    let _ = storage.save_settings(&s);
                }
                s.clone()
            };
            let snap = {
                let mut gs = state.game_state.lock().unwrap();
                gs.set_active_deck(Some(deck));
                gs.snapshot(card_db)
            };
            let _ = app.emit("overlay-settings-updated", &updated_settings);
            let _ = app.emit("game-state-updated", &snap);
        }
    }
}

fn format_recording_filename() -> String {
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let short_id = Uuid::new_v4().to_string();
    let suffix = &short_id[..6];
    format!("HSBuddy_{}_{}.mp4", ts, suffix)
}

/// Safely remove a recording file from disk first (treating NotFound as idempotent success).
fn remove_file_idempotent(path: &str) -> Result<(), String> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(format!("无法删除录像文件（可能正在播放或被占用）：{}", e)),
    }
}

/// Safe retention pruning: re-checks pinned/compressing status, removes file on disk FIRST,
/// and only deletes the SQLite row once the file is gone so no orphan files or stale rows occur.
fn prune_unpinned_recordings_safe(state: &AppState, max_keep: usize) {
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

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
struct PersistedPendingQueue {
    #[serde(default)]
    matches: Vec<MatchRecord>,
    #[serde(default)]
    recordings: Vec<RecordingInfo>,
}

fn load_persisted_pending_queue(path: &std::path::Path) -> PersistedPendingQueue {
    let Ok(raw) = std::fs::read_to_string(path) else {
        return PersistedPendingQueue::default();
    };
    match serde_json::from_str::<PersistedPendingQueue>(&raw) {
        Ok(q) => q,
        Err(e) => {
            app_log::warn(
                "storage",
                format!("Failed to parse persisted pending queue {:?}: {}", path, e),
            );
            PersistedPendingQueue::default()
        }
    }
}

fn save_persisted_pending_queue(
    path: &std::path::Path,
    matches: &[MatchRecord],
    recordings: &[RecordingInfo],
) {
    if matches.is_empty() && recordings.is_empty() {
        let _ = std::fs::remove_file(path);
        return;
    }
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let payload = PersistedPendingQueue {
        matches: matches.to_vec(),
        recordings: recordings.to_vec(),
    };
    let Ok(json) = serde_json::to_string_pretty(&payload) else {
        return;
    };
    let tmp = path.with_extension("json.tmp");
    if std::fs::write(&tmp, &json).is_ok() {
        let _ = std::fs::remove_file(path);
        if std::fs::rename(&tmp, path).is_err() {
            let _ = std::fs::write(path, &json);
            let _ = std::fs::remove_file(&tmp);
        }
    } else {
        let _ = std::fs::write(path, &json);
    }
}

fn sync_pending_queue_disk(state: &AppState) {
    let matches_snap = state.pending_matches.lock().unwrap().clone();
    let recordings_snap = state.pending_recordings.lock().unwrap().clone();
    save_persisted_pending_queue(&state.pending_queue_path, &matches_snap, &recordings_snap);
}

/// Retry persisting any match records & recording metadata whose initial SQLite insert failed.
fn flush_pending_matches(state: &AppState, app: Option<&AppHandle>) {
    let batch: Vec<MatchRecord> = {
        let mut q = state.pending_matches.lock().unwrap();
        std::mem::take(&mut *q)
    };
    let mut still_failed = Vec::new();
    let mut any_saved = false;
    let had_matches = !batch.is_empty();
    for rec in batch {
        let res = state
            .storage
            .lock()
            .map_err(|e| e.to_string())
            .and_then(|s| s.insert_match(&rec));
        match res {
            Ok(()) => {
                any_saved = true;
            }
            Err(e) => {
                app_log::error(
                    "storage",
                    format!("Retry save match {} failed: {}", rec.id, e),
                );
                still_failed.push(rec);
            }
        }
    }
    if !still_failed.is_empty() {
        let mut q = state.pending_matches.lock().unwrap();
        q.extend(still_failed);
    }

    // D3 / B2: Also retry any recordings whose registration was deferred (e.g. while parent match
    // insert was recovering) so they re-link cleanly as soon as the parent row succeeds.
    let rec_batch: Vec<RecordingInfo> = {
        let mut rq = state.pending_recordings.lock().unwrap();
        std::mem::take(&mut *rq)
    };
    let had_recs = !rec_batch.is_empty();
    let mut rec_still_failed = Vec::new();
    let mut any_rec_saved = false;
    for info in rec_batch {
        let res = state
            .storage
            .lock()
            .map_err(|e| e.to_string())
            .and_then(|s| s.insert_recording(&info));
        match res {
            Ok(()) => {
                any_rec_saved = true;
            }
            Err(e) if e == "MATCH_DELETED_WITH_RECORDING" => {
                let _ = remove_file_idempotent(&info.file_path);
                any_rec_saved = true;
            }
            Err(e) => {
                app_log::error(
                    "storage",
                    format!("Retry save recording {} failed: {}", info.id, e),
                );
                rec_still_failed.push(info);
            }
        }
    }
    if !rec_still_failed.is_empty() {
        let mut rq = state.pending_recordings.lock().unwrap();
        rq.extend(rec_still_failed);
    }
    if had_matches || had_recs {
        sync_pending_queue_disk(state);
    }
    if any_rec_saved {
        let max_keep = state
            .settings
            .lock()
            .map(|s| s.recording_max_count as usize)
            .unwrap_or(5);
        prune_unpinned_recordings_safe(state, max_keep);
    }
    if any_saved || any_rec_saved {
        if let Some(app) = app {
            let _ = app.emit("matches-updated", ());
        }
    }
}

/// Shared one-shot recording finalizer used by both normal match completion and `RunEvent::Exit`.
/// Atomically claims `pending_stop_match` so immediate exit after match settlement still binds
/// the recording to its match and runs retention cleanup, serialized with `delete_match`.
fn finalize_active_recording_sync(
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
            // D3: Serialize DB registration against concurrent `delete_match` for the same match_id.
            let _coord = state.match_rec_coord.lock().unwrap();
            // Flush any transiently failed parent match writes BEFORE registering this recording
            // so a recoverable match row is present for FK linking.
            flush_pending_matches(state, app);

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

            let max_keep = state
                .settings
                .lock()
                .map(|s| s.recording_max_count as usize)
                .unwrap_or(5);
            let insert_res = state
                .storage
                .lock()
                .map_err(|e| e.to_string())
                .and_then(|s| s.insert_recording(&info));
            match insert_res {
                Ok(()) => {
                    // Only run retention pruning AFTER the new recording is safely persisted!
                    prune_unpinned_recordings_safe(state, max_keep);
                    if let Some(app) = app {
                        let _ = app.emit("matches-updated", ());
                    }
                }
                Err(e) if e == "MATCH_DELETED_WITH_RECORDING" => {
                    // User deleted the match with "also delete recording" while the 4s tail was finalizing
                    let _ = remove_file_idempotent(&info.file_path);
                    if let Some(app) = app {
                        let _ = app.emit("matches-updated", ());
                    }
                }
                Err(e) => {
                    app_log::error(
                        "storage",
                        format!("Failed to persist recording {} (queued for retry): {}", info.id, e),
                    );
                    state.pending_recordings.lock().unwrap().push(info);
                    sync_pending_queue_disk(state);
                    if let Ok(mut rec) = state.recorder.lock() {
                        rec.set_error(Some(format!("录像元数据写入失败，将自动重试: {}", e)));
                    }
                }
            }
        }
    }

    if let Some(app) = app {
        if let Ok(rec) = state.recorder.lock() {
            let status = rec.status();
            let _ = app.emit("recorder-status-updated", &status);
        }
    }
}

async fn finalize_active_recording(app: &AppHandle, match_id: Option<String>) {
    let app_clone = app.clone();
    let _ = tokio::task::spawn_blocking(move || {
        let state = app_clone.state::<AppState>();
        finalize_active_recording_sync(&state, match_id, Some(&app_clone));
    })
    .await;
}

/// Process a single parsed Power.log line.
/// Returns `true` if the line produced a recognized PowerEvent (so callers can batch UI snapshots).
fn process_log_line(
    line: &str,
    state: &AppState,
    card_db: &CardDb,
    saved_decks_cache: &mut Option<Vec<Deck>>,
    app: &AppHandle,
) -> bool {
    let Some(event) = parse_power_line(line) else {
        return false;
    };
    let step_milestone = match &event {
        PowerEvent::TagChange { tag, value, .. } if tag == "STEP" => {
            if value == "BEGIN_MULLIGAN" {
                Some("BEGIN_MULLIGAN")
            } else if value == "MAIN_READY" {
                Some("MAIN_READY")
            } else {
                None
            }
        }
        _ => None,
    };

    let log_ts_secs = parse_log_timestamp_secs(line);
    let (in_game, turn, is_player_turn, finished_match) = {
        let mut gs = state.game_state.lock().unwrap();
        if let Some(tod) = log_ts_secs {
            gs.observe_log_timestamp(tod);
        }
        // C1 optimization: only query decks from SQLite when active_deck is unbound
        let decks_slice: &[Deck] = if gs.active_deck.is_some() {
            &[]
        } else {
            let cached = saved_decks_cache.get_or_insert_with(|| {
                state
                    .storage
                    .lock()
                    .ok()
                    .and_then(|s| s.list_decks().ok())
                    .unwrap_or_default()
            });
            cached.as_slice()
        };
        let rec = gs.apply_event(event, card_db, decks_slice);
        (
            gs.in_game,
            (gs.turn + 1) / 2,
            gs.current_player_id == gs.local_player_id,
            rec,
        )
    };

    // Only emit turn markers on authoritative STEP milestones (`BEGIN_MULLIGAN` / `MAIN_READY`)
    // where both TURN and CURRENT_PLAYER have already finished updating, avoiding same-timestamp duplicates.
    if let Some(step) = step_milestone {
        if let Ok(rec_mgr) = state.recorder.lock() {
            if rec_mgr.is_recording() && in_game {
                if step == "BEGIN_MULLIGAN" {
                    rec_mgr.push_marker(0, "MULLIGAN", true, "换牌阶段".to_string());
                } else if step == "MAIN_READY" && turn > 0 {
                    let side = if is_player_turn { "我方" } else { "对手" };
                    rec_mgr.push_marker(turn, "PLAYING", is_player_turn, format!("T{} {}", turn, side));
                }
            }
        }
    }

    if let Some(rec) = finished_match {
        let save_res = state
            .storage
            .lock()
            .map_err(|e| e.to_string())
            .and_then(|s| s.insert_match(&rec));
        let is_rec = state.recorder.lock().unwrap().is_recording();
        if is_rec {
            // Keep recording 4 more seconds after COMPLETE so victory/explosion animation is captured
            let deadline = Instant::now() + Duration::from_secs(4);
            *state.pending_stop_match.lock().unwrap() = Some((Some(rec.id.clone()), deadline));
        }
        match save_res {
            Ok(()) => {
                let _ = app.emit("matches-updated", &rec);
            }
            Err(e) => {
                app_log::error(
                    "storage",
                    format!("Failed to save match {}: {}", rec.id, e),
                );
                state.pending_matches.lock().unwrap().push(rec);
                sync_pending_queue_disk(state);
            }
        }
    }

    true
}

// ==================== Tauri Commands ====================

#[tauri::command]
async fn decode_deck_preview(
    raw_text: String,
    state: State<'_, AppState>,
) -> Result<DecodedDeckPreview, String> {
    let db = state.card_db.read().await;
    build_decoded_preview(&raw_text, &db)
}

#[tauri::command]
async fn import_deck(
    raw_text: String,
    custom_name: Option<String>,
    state: State<'_, AppState>,
    app: AppHandle,
) -> Result<Deck, String> {
    let preview = {
        let db = state.card_db.read().await;
        build_decoded_preview(&raw_text, &db)?
    };
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let name = custom_name
        .map(|n| n.trim().to_string())
        .filter(|n| !n.is_empty())
        .unwrap_or(preview.suggested_name);

    let deck = Deck {
        id: Uuid::new_v4().to_string(),
        name,
        hero_class: preview.hero_class,
        format: preview.format,
        deck_code: preview.deck_code,
        cards: preview.cards,
        created_at: now,
        updated_at: now,
        hsguru_deck_id: None,
        hsguru_archetype: None,
    };

    state.storage.lock().unwrap().upsert_deck(&deck)?;
    let _ = app.emit("decks-updated", ());
    Ok(deck)
}

#[tauri::command]
async fn list_decks(state: State<'_, AppState>) -> Result<Vec<Deck>, String> {
    state.storage.lock().unwrap().list_decks()
}

#[tauri::command]
async fn resolve_deck_cards(
    deck_id: String,
    state: State<'_, AppState>,
) -> Result<Vec<ResolvedDeckCard>, String> {
    let deck = state
        .storage
        .lock()
        .unwrap()
        .get_deck(&deck_id)?
        .ok_or_else(|| "卡组不存在".to_string())?;
    let db = state.card_db.read().await;
    let mut cards: Vec<ResolvedDeckCard> = deck
        .cards
        .iter()
        .filter(|c| c.sideboard_owner.is_none())
        .map(|entry| {
            let info = db.get_by_dbf(entry.dbf_id);
            let card_id = info
                .map(|c| c.card_id.clone())
                .unwrap_or_else(|| format!("DBF_{}", entry.dbf_id));
            ResolvedDeckCard::from_card_info(
                entry.dbf_id,
                card_id,
                format!("卡牌 #{}", entry.dbf_id),
                info,
                entry.count,
                entry.count as i32,
                false,
            )
        })
        .collect();
    cards.sort_by(|a, b| a.cost.cmp(&b.cost).then_with(|| a.name.cmp(&b.name)));
    Ok(cards)
}

#[tauri::command]
async fn delete_deck(
    id: String,
    state: State<'_, AppState>,
    app: AppHandle,
) -> Result<(), String> {
    {
        let gs = state.game_state.lock().unwrap();
        if gs.in_game && gs.active_deck.as_ref().map(|d| d.id.as_str()) == Some(&id) {
            return Err("对局进行中不可删除当前正在追踪的卡组".to_string());
        }
    }
    state.storage.lock().unwrap().delete_deck(&id)?;
    let cleared_active = {
        let mut gs = state.game_state.lock().unwrap();
        if gs.active_deck.as_ref().map(|d| d.id.as_str()) == Some(&id) {
            gs.set_active_deck(None);
            true
        } else {
            false
        }
    };
    let updated_settings = {
        let mut s = state.settings.lock().unwrap();
        if s.active_deck_id.as_deref() == Some(&id) || cleared_active {
            s.active_deck_id = None;
            let _ = state.storage.lock().unwrap().save_settings(&s);
            Some(s.clone())
        } else {
            None
        }
    };
    if let Some(s) = updated_settings {
        let _ = app.emit("overlay-settings-updated", &s);
    }
    if cleared_active {
        let db = state.card_db.read().await;
        let snap = state.game_state.lock().unwrap().snapshot(&db);
        let _ = app.emit("game-state-updated", &snap);
    }
    let _ = app.emit("decks-updated", ());
    Ok(())
}

#[tauri::command]
async fn set_active_deck(
    deck_id: Option<String>,
    state: State<'_, AppState>,
    app: AppHandle,
) -> Result<GameStateSnapshot, String> {
    if state.game_state.lock().unwrap().in_game {
        return Err("对局进行中不可修改追踪卡组，请等待本局结束后再切换".to_string());
    }
    let deck = match &deck_id {
        Some(id) => state.storage.lock().unwrap().get_deck(id)?,
        None => None,
    };
    let updated_settings = {
        let mut s = state.settings.lock().unwrap();
        s.active_deck_id = deck.as_ref().map(|d| d.id.clone());
        state.storage.lock().unwrap().save_settings(&s)?;
        s.clone()
    };
    let db = state.card_db.read().await;
    let snap = {
        let mut gs = state.game_state.lock().unwrap();
        gs.set_active_deck(deck);
        gs.snapshot(&db)
    };
    let _ = app.emit("overlay-settings-updated", &updated_settings);
    let _ = app.emit("game-state-updated", &snap);
    Ok(snap)
}

#[tauri::command]
async fn get_game_state(state: State<'_, AppState>) -> Result<GameStateSnapshot, String> {
    let db = state.card_db.read().await;
    let gs = state.game_state.lock().unwrap();
    Ok(gs.snapshot(&db))
}

#[tauri::command]
async fn list_matches(
    limit: Option<usize>,
    state: State<'_, AppState>,
) -> Result<Vec<MatchRecord>, String> {
    state.storage.lock().unwrap().list_matches(limit.unwrap_or(100))
}

#[tauri::command]
async fn query_matches(
    filter: MatchQueryFilter,
    state: State<'_, AppState>,
) -> Result<MatchPageResult, String> {
    state.storage.lock().unwrap().query_matches(&filter)
}

#[tauri::command]
async fn list_recordings_with_match(
    state: State<'_, AppState>,
) -> Result<Vec<RecordingListItem>, String> {
    state.storage.lock().unwrap().list_recordings_with_match()
}

#[tauri::command]
async fn delete_match(
    id: String,
    delete_recording: Option<bool>,
    state: State<'_, AppState>,
    app: AppHandle,
) -> Result<(), String> {
    let del_rec = delete_recording.unwrap_or(false);
    // D3: Serialize against in-flight 4s post-game recording finalization and persist user's
    // keep/delete intent so a recording finalizing right after delete is either cleanly
    // registered with match_id = NULL or deleted from disk as requested.
    {
        let _coord = state.match_rec_coord.lock().unwrap();
        if del_rec {
            let attached = state.storage.lock().unwrap().get_recordings_for_match(&id)?;
            let compressing_id = state.recorder.lock().unwrap().status().compressing_id;
            for rec in &attached {
                if compressing_id.as_deref() == Some(rec.id.as_str()) {
                    return Err("该局关联的录像正在压缩中，请等待压缩完成后再删除".to_string());
                }
            }
            state
                .storage
                .lock()
                .unwrap()
                .record_deleted_match_intent(&id, true)?;
            for rec in &attached {
                remove_file_idempotent(&rec.file_path)?;
                state
                    .storage
                    .lock()
                    .unwrap()
                    .delete_recording_record(&rec.id)?;
            }
            // Also drop any pending retry recordings for this match and delete their files
            let dropped: Vec<RecordingInfo> = {
                let mut rq = state.pending_recordings.lock().unwrap();
                let mut kept = Vec::new();
                let mut removed = Vec::new();
                for item in rq.drain(..) {
                    if item.match_id.as_deref() == Some(id.as_str()) {
                        removed.push(item);
                    } else {
                        kept.push(item);
                    }
                }
                *rq = kept;
                removed
            };
            for item in dropped {
                let _ = remove_file_idempotent(&item.file_path);
            }
        } else {
            // Keep the recording file and make it explicitly visible as unlinked in Recording Manager.
            // `unlink_recordings_for_match` also persists `delete_recording = false` intent for any
            // recording still finalizing its 4s post-game tail.
            state
                .storage
                .lock()
                .unwrap()
                .unlink_recordings_for_match(&id)?;
            let mut rq = state.pending_recordings.lock().unwrap();
            for item in rq.iter_mut() {
                if item.match_id.as_deref() == Some(id.as_str()) {
                    item.match_id = None;
                }
            }
        }
        state
            .pending_matches
            .lock()
            .unwrap()
            .retain(|m| m.id != id);
        sync_pending_queue_disk(&state);
        state.storage.lock().unwrap().delete_match(&id)?;
    }
    let _ = app.emit("matches-updated", ());
    Ok(())
}

#[tauri::command]
async fn get_match_stats(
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
async fn get_daily_report(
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

#[tauri::command]
async fn get_settings(state: State<'_, AppState>) -> Result<AppSettings, String> {
    Ok(state.settings.lock().unwrap().clone())
}

fn apply_main_window_theme(app: &AppHandle, theme_mode: &str) {
    if let Some(main_win) = app.get_webview_window("main") {
        let target = match theme_mode {
            "light" => Some(tauri::Theme::Light),
            "dark" => Some(tauri::Theme::Dark),
            _ => None, // Follow OS system theme
        };
        let _ = main_win.set_theme(target);
    }
}

/// B3: Deep-merge a partial JSON settings patch into the authoritative `AppSettings`.
/// Merges nested `layout` keys individually and strictly ignores `activeDeckId`
/// (exclusively owned by deck-selection commands) so concurrent window updates never clobber each other.
fn apply_settings_patch(
    current: &AppSettings,
    patch: &serde_json::Value,
) -> Result<AppSettings, String> {
    let mut base_val = serde_json::to_value(current).map_err(|e| e.to_string())?;
    let Some(base_obj) = base_val.as_object_mut() else {
        return Err("内部设置序列化异常".to_string());
    };
    let Some(patch_obj) = patch.as_object() else {
        return Err("设置更新必须是 JSON 对象".to_string());
    };
    for (k, v) in patch_obj {
        if k == "activeDeckId" || k == "active_deck_id" {
            continue;
        }
        if k == "layout" {
            if let Some(patch_layout) = v.as_object() {
                let base_layout = base_obj
                    .entry("layout".to_string())
                    .or_insert_with(|| serde_json::json!({}));
                if let Some(base_layout_obj) = base_layout.as_object_mut() {
                    for (lk, lv) in patch_layout {
                        base_layout_obj.insert(lk.clone(), lv.clone());
                    }
                } else {
                    *base_layout = v.clone();
                }
            }
            continue;
        }
        base_obj.insert(k.clone(), v.clone());
    }
    serde_json::from_value::<AppSettings>(base_val)
        .map_err(|e| format!("无效的设置字段: {}", e))
}

#[tauri::command]
async fn patch_settings(
    patch: serde_json::Value,
    state: State<'_, AppState>,
    app: AppHandle,
) -> Result<AppSettings, String> {
    let (merged, theme_changed, lock_changed, meta_sync_needed, news_sync_needed) = {
        let mut guard = state.settings.lock().unwrap();
        let next = apply_settings_patch(&guard, &patch)?;
        let theme_changed = next.theme_mode != guard.theme_mode;
        let lock_changed = next.overlay_locked != guard.overlay_locked;
        let meta_sync_needed = patch
            .as_object()
            .map(|o| o.contains_key("themeMode") || o.contains_key("locale"))
            .unwrap_or(false);
        let news_sync_needed = theme_changed
            || patch
                .as_object()
                .map(|o| o.contains_key("newsDarkWeb") || o.contains_key("themeMode"))
                .unwrap_or(false);
        state.storage.lock().unwrap().save_settings(&next)?;
        *guard = next.clone();
        (
            next,
            theme_changed,
            lock_changed,
            meta_sync_needed,
            news_sync_needed,
        )
    };

    if theme_changed {
        apply_main_window_theme(&app, &merged.theme_mode);
    }
    if lock_changed {
        if let Some(overlay) = app.get_webview_window("overlay") {
            let _ = overlay.set_ignore_cursor_events(merged.overlay_locked);
        }
    }
    if meta_sync_needed {
        let _ = meta_browser::eval_meta_action(&app, "sync_config").await;
    }
    if news_sync_needed {
        let _ = news_browser::eval_news_action(&app, "sync_config").await;
    }
    let _ = app.emit("overlay-settings-updated", &merged);
    Ok(merged)
}

#[tauri::command]
async fn save_settings(
    settings: AppSettings,
    state: State<'_, AppState>,
    app: AppHandle,
) -> Result<AppSettings, String> {
    // B3: `active_deck_id` is exclusively owned by deck-selection commands (`set_active_deck`,
    // `delete_deck`, `Decks.log`, `meta_import_deck`). Never let a stale theme/layout settings
    // snapshot overwrite the authoritative `active_deck_id`.
    let merged = {
        let mut guard = state.settings.lock().unwrap();
        let mut next = settings;
        next.active_deck_id = guard.active_deck_id.clone();
        state.storage.lock().unwrap().save_settings(&next)?;
        *guard = next.clone();
        next
    };

    apply_main_window_theme(&app, &merged.theme_mode);
    if let Some(overlay) = app.get_webview_window("overlay") {
        let _ = overlay.set_ignore_cursor_events(merged.overlay_locked);
    }
    let _ = meta_browser::eval_meta_action(&app, "sync_config").await;
    let _ = news_browser::eval_news_action(&app, "sync_config").await;
    let _ = app.emit("overlay-settings-updated", &merged);
    Ok(merged)
}

#[tauri::command]
async fn get_overlay_visible(app: AppHandle) -> Result<bool, String> {
    if let Some(overlay) = app.get_webview_window("overlay") {
        return Ok(overlay.is_visible().unwrap_or(false));
    }
    Ok(false)
}

#[tauri::command]
async fn set_overlay_visible(
    visible: bool,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<bool, String> {
    if let Some(overlay) = app.get_webview_window("overlay") {
        if visible {
            let mut rect = overlay_win32::focus_hearthstone_window();
            if rect.is_none() && overlay_win32::find_hearthstone_hwnd_and_pid().is_some() {
                tokio::time::sleep(Duration::from_millis(90)).await;
                rect = overlay_win32::focus_hearthstone_window();
            }
            let Some(mut r) = rect else {
                return Err("请先启动《炉石传说》后再显示透明浮窗".to_string());
            };
            if r.is_minimized {
                tokio::time::sleep(Duration::from_millis(90)).await;
                if let Some(fresh) = overlay_win32::find_hearthstone_window() {
                    r = fresh;
                }
            }
            if !r.is_minimized && r.width > 0 && r.height > 0 {
                let _ = overlay.set_position(PhysicalPosition::new(r.x, r.y));
                let _ = overlay.set_size(PhysicalSize::new(r.width as u32, r.height as u32));
            }
            let locked = state.settings.lock().unwrap().overlay_locked;
            let _ = overlay.set_ignore_cursor_events(locked);
            overlay.show().map_err(|e| e.to_string())?;
        } else {
            overlay.hide().map_err(|e| e.to_string())?;
        }
        let _ = app.emit("overlay-visibility-changed", visible);
        return Ok(visible);
    }
    Err("Overlay window not found".to_string())
}

#[tauri::command]
async fn is_hearthstone_running() -> Result<bool, String> {
    Ok(overlay_win32::find_hearthstone_hwnd_and_pid().is_some())
}

#[tauri::command]
async fn set_overlay_locked(
    locked: bool,
    state: State<'_, AppState>,
    app: AppHandle,
) -> Result<AppSettings, String> {
    // Only allow unlocking overlay dragging while Hearthstone is running,
    // and immediately bring Hearthstone to the foreground so no other window blocks the view.
    let target_rect = if !locked {
        let mut rect = overlay_win32::focus_hearthstone_window();
        if rect.is_none() {
            // If Hearthstone was just restored from minimized, give Win32 a brief moment to report its client rect
            if overlay_win32::find_hearthstone_hwnd_and_pid().is_some() {
                tokio::time::sleep(Duration::from_millis(90)).await;
                rect = overlay_win32::focus_hearthstone_window();
            }
        }
        let Some(r) = rect else {
            return Err("请先启动《炉石传说》后再解锁浮窗拖拽".to_string());
        };
        if r.is_minimized {
            tokio::time::sleep(Duration::from_millis(90)).await;
            overlay_win32::find_hearthstone_window().or(Some(r))
        } else {
            Some(r)
        }
    } else {
        None
    };

    let updated = {
        let mut s = state.settings.lock().unwrap();
        s.overlay_locked = locked;
        s.clone()
    };
    state.storage.lock().unwrap().save_settings(&updated)?;
    if let Some(overlay) = app.get_webview_window("overlay") {
        let _ = overlay.set_ignore_cursor_events(locked);
        if !locked {
            if let Some(rect) = target_rect {
                if !rect.is_minimized && rect.width > 0 && rect.height > 0 {
                    let _ = overlay.set_position(PhysicalPosition::new(rect.x, rect.y));
                    let _ = overlay.set_size(PhysicalSize::new(
                        rect.width as u32,
                        rect.height as u32,
                    ));
                }
            }
            let _ = overlay.show();
            let _ = overlay.set_focus();
            let _ = app.emit("overlay-visibility-changed", true);
        } else {
            // When locking back to click-through, return input focus to Hearthstone cleanly
            let _ = overlay_win32::focus_hearthstone_window();
        }
    }
    let _ = app.emit("overlay-settings-updated", &updated);
    Ok(updated)
}

#[tauri::command]
async fn set_overlay_interactive(
    interactive: bool,
    state: State<'_, AppState>,
    app: AppHandle,
) -> Result<(), String> {
    let locked = state.settings.lock().unwrap().overlay_locked;
    if !locked {
        return Ok(());
    }
    if let Some(overlay) = app.get_webview_window("overlay") {
        let _ = overlay.set_ignore_cursor_events(!interactive);
    }
    Ok(())
}

#[tauri::command]
async fn copy_to_clipboard(text: String) -> Result<(), String> {
    tokio::task::spawn_blocking(move || {
        let mut cb = arboard::Clipboard::new().map_err(|e| e.to_string())?;
        cb.set_text(text).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn get_card_db_status(state: State<'_, AppState>) -> Result<CardDbStatus, String> {
    Ok(state.card_db.read().await.status())
}

#[tauri::command]
async fn sync_card_db(
    locale: Option<String>,
    state: State<'_, AppState>,
    app: AppHandle,
) -> Result<CardDbStatus, String> {
    let target_locale = locale.unwrap_or_else(|| state.settings.lock().unwrap().locale.clone());
    let cache_dir = state.card_db.read().await.cache_dir().to_path_buf();
    let mut fresh = CardDb::new(cache_dir, &target_locale);
    let status = fresh.sync_from_hearthstonejson(&target_locale).await?;
    let _ = fresh.ensure_en_to_zh_name_map(true).await;
    let snap = {
        let mut db = state.card_db.write().await;
        *db = fresh;
        state.game_state.lock().unwrap().snapshot(&db)
    };
    let _ = app.emit("card-db-updated", &status);
    let _ = app.emit("decks-updated", ());
    let _ = app.emit("game-state-updated", &snap);
    meta_browser::push_card_dict_if_open(&app).await;
    Ok(status)
}

#[tauri::command]
async fn get_card_art_path(
    card_id: String,
    kind: String,
    state: State<'_, AppState>,
) -> Result<String, String> {
    let db = state.card_db.read().await;
    db.ensure_card_art(&card_id, &kind).await
}

#[tauri::command]
async fn get_related_cards(
    card_id: String,
    state: State<'_, AppState>,
) -> Result<Vec<CardInfo>, String> {
    let active_deck = state.game_state.lock().unwrap().active_deck.clone();
    let db = state.card_db.read().await;
    Ok(related_cards::resolve_related_cards(
        &card_id,
        &db,
        active_deck.as_ref(),
    ))
}

#[tauri::command]
async fn query_discover_pool_cmd(
    card_id: String,
    hero_class: Option<String>,
    game_format: Option<String>,
    state: State<'_, AppState>,
) -> Result<Option<DiscoverPoolPreview>, String> {
    let (live_class, live_is_standard) = {
        let gs = state.game_state.lock().unwrap();
        let cls = gs
            .player_classes
            .get(&gs.local_player_id)
            .cloned()
            .or_else(|| gs.active_deck.as_ref().map(|d| d.hero_class.clone()))
            .unwrap_or_else(|| "MAGE".to_string());
        (cls, gs.is_standard_card_pool())
    };
    let eff_class = hero_class
        .filter(|s| !s.trim().is_empty() && !s.eq_ignore_ascii_case("NEUTRAL"))
        .unwrap_or(live_class);
    let is_standard = match game_format.as_deref().map(|s| s.to_uppercase()).as_deref() {
        Some("STANDARD") | Some("FT_STANDARD") => true,
        Some("WILD") | Some("FT_WILD") | Some("TWIST") | Some("FT_TWIST") | Some("CLASSIC") => false,
        // For "CASUAL" or None, always defer to authoritative GameState.is_standard_card_pool()
        _ => live_is_standard,
    };
    let db = state.card_db.read().await;
    Ok(discover_pool::query_discover_pool(
        &card_id,
        &eff_class,
        is_standard,
        &db,
    ))
}

#[tauri::command]
async fn get_log_config_status() -> Result<LogConfigStatus, String> {
    Ok(log_config::check_log_config())
}

#[tauri::command]
async fn apply_log_config() -> Result<LogConfigStatus, String> {
    log_config::ensure_log_config()
}

// ==================== Embedded HSGuru Meta Browser Commands ====================

#[tauri::command]
async fn meta_browser_sync(
    visible: bool,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    ensure_loaded: Option<bool>,
    app: AppHandle,
) -> Result<MetaBrowserStatus, String> {
    meta_browser::sync_meta_webview(
        &app,
        visible,
        x,
        y,
        width,
        height,
        ensure_loaded.unwrap_or(false),
    )
    .await
}

#[tauri::command]
async fn get_meta_decks(state: State<'_, AppState>) -> Result<MetaDecksSnapshot, String> {
    Ok(state.meta_decks.lock().unwrap().clone())
}

#[tauri::command]
async fn get_meta_tiers(state: State<'_, AppState>) -> Result<MetaTierSnapshot, String> {
    Ok(state.meta_tiers.lock().unwrap().clone())
}

#[tauri::command]
async fn meta_copy_deck(
    deck_code: String,
    name: Option<String>,
    app: AppHandle,
) -> Result<MetaActionToast, String> {
    meta_browser::copy_meta_deck(&app, &deck_code, name).await
}

#[tauri::command]
async fn meta_import_deck(
    deck_code: String,
    name: Option<String>,
    set_active: Option<bool>,
    app: AppHandle,
) -> Result<MetaActionToast, String> {
    meta_browser::import_meta_deck(&app, &deck_code, name, set_active.unwrap_or(false)).await
}

#[tauri::command]
async fn meta_browser_navigate(
    url: String,
    app: AppHandle,
) -> Result<MetaBrowserStatus, String> {
    meta_browser::navigate_meta_webview(&app, &url).await
}

#[tauri::command]
async fn meta_browser_eval_action(
    action: String,
    app: AppHandle,
) -> Result<MetaBrowserStatus, String> {
    meta_browser::eval_meta_action(&app, &action).await
}

#[tauri::command]
async fn meta_browser_destroy(app: AppHandle) -> Result<MetaBrowserStatus, String> {
    meta_browser::destroy_meta_webview(&app).await
}

#[tauri::command]
async fn meta_browser_open_external(app: AppHandle) -> Result<(), String> {
    meta_browser::open_meta_external(&app).await
}

#[tauri::command]
async fn meta_browser_status(app: AppHandle) -> Result<MetaBrowserStatus, String> {
    meta_browser::get_status(&app).await
}

#[tauri::command]
async fn link_deck_hsguru(
    deck_id: String,
    raw_input: String,
    app: AppHandle,
) -> Result<Deck, String> {
    meta_browser::link_deck_hsguru(&app, &deck_id, &raw_input).await
}

#[tauri::command]
async fn sync_deck_mulligan(
    deck_id: String,
    include_coin_splits: Option<bool>,
    rank_bracket: Option<String>,
    app: AppHandle,
) -> Result<Vec<MulliganGuide>, String> {
    meta_browser::sync_deck_mulligan(
        &app,
        &deck_id,
        include_coin_splits.unwrap_or(true),
        rank_bracket,
    )
    .await
}

#[tauri::command]
async fn set_mulligan_rank(
    rank_bracket: String,
    state: State<'_, AppState>,
    app: AppHandle,
) -> Result<AppSettings, String> {
    let normalized = meta_browser::normalize_mulligan_rank(&rank_bracket).to_string();
    let updated = {
        let mut s = state.settings.lock().unwrap();
        s.mulligan_rank = normalized;
        let cloned = s.clone();
        if let Ok(storage) = state.storage.lock() {
            let _ = storage.save_settings(&cloned);
        }
        cloned
    };
    let _ = app.emit("overlay-settings-updated", &updated);
    Ok(updated)
}

#[tauri::command]
async fn lookup_mulligan_guide(
    deck_id: String,
    format_override: Option<u32>,
    rank_bracket: Option<String>,
    coin_mode: Option<String>,
    opponent_class: Option<String>,
    allow_live_fetch: Option<bool>,
    app: AppHandle,
) -> Result<MulliganLookupResult, String> {
    meta_browser::lookup_mulligan_guide_for_deck(
        &app,
        &deck_id,
        format_override,
        rank_bracket,
        coin_mode.as_deref().unwrap_or("all"),
        opponent_class.as_deref().unwrap_or("ALL"),
        allow_live_fetch.unwrap_or(false),
    )
    .await
}

#[tauri::command]
async fn list_deck_mulligan_guides(
    deck_id: String,
    rank_bracket: Option<String>,
    state: State<'_, AppState>,
) -> Result<Vec<MulliganGuide>, String> {
    let storage = state.storage.lock().unwrap();
    let Some(deck) = storage.get_deck(&deck_id)? else {
        return Ok(Vec::new());
    };
    let rank_filter = rank_bracket
        .as_deref()
        .map(meta_browser::normalize_mulligan_rank);
    let mut out = Vec::new();
    if let Some(ref did) = deck.hsguru_deck_id {
        out.extend(storage.list_mulligan_guides_for_source(
            &format!("deck:{}", did),
            deck.format,
            rank_filter,
        )?);
    }
    if out.is_empty() {
        if let Some(ref arch) = deck.hsguru_archetype {
            out.extend(storage.list_mulligan_guides_for_source(
                &format!("arch:{}", arch),
                deck.format,
                rank_filter,
            )?);
        }
    }
    Ok(out)
}

// ==================== Battle.net Account Switcher Commands ====================

#[tauri::command]
async fn get_bnet_status(state: State<'_, AppState>) -> Result<BnetStatusSnapshot, String> {
    let custom_path = state.settings.lock().unwrap().bnet_exe_path.clone();
    let in_game = state.game_state.lock().unwrap().in_game;
    let accounts = state.storage.lock().unwrap().list_bnet_accounts()?;

    tokio::task::spawn_blocking(move || {
        let path_detect = bnet_account::detect_bnet_exe_path(if custom_path.trim().is_empty() {
            None
        } else {
            Some(custom_path.as_str())
        });
        let install_dir = path_detect
            .resolved_path
            .as_deref()
            .and_then(|p| PathBuf::from(p).parent().map(|d| d.to_path_buf()));
        let config_path = bnet_account::battle_net_config_path();
        let live_state = bnet_account::read_live_bnet_state_at(&config_path, install_dir.as_deref())?;
        let bnet_running = bnet_account::is_bnet_running();
        let hearthstone_running = overlay_win32::find_hearthstone_hwnd_and_pid().is_some();
        let matched_account_id = bnet_account::match_saved_account_id(&accounts, &live_state);
        Ok(BnetStatusSnapshot {
            path_detect,
            live_state,
            bnet_running,
            hearthstone_running,
            in_game,
            matched_account_id,
        })
    })
    .await
    .map_err(|e| format!("读取战网状态任务失败: {}", e))?
}

#[tauri::command]
async fn list_bnet_accounts(state: State<'_, AppState>) -> Result<Vec<BnetAccount>, String> {
    let custom_path = state.settings.lock().unwrap().bnet_exe_path.clone();
    let mut accounts = state.storage.lock().unwrap().list_bnet_accounts()?;

    let matched_id = tokio::task::spawn_blocking({
        let accounts_clone = accounts.clone();
        move || {
            let path_detect =
                bnet_account::detect_bnet_exe_path(if custom_path.trim().is_empty() {
                    None
                } else {
                    Some(custom_path.as_str())
                });
            let install_dir = path_detect
                .resolved_path
                .as_deref()
                .and_then(|p| PathBuf::from(p).parent().map(|d| d.to_path_buf()));
            let config_path = bnet_account::battle_net_config_path();
            bnet_account::read_live_bnet_state_at(&config_path, install_dir.as_deref())
                .ok()
                .and_then(|live| bnet_account::match_saved_account_id(&accounts_clone, &live))
        }
    })
    .await
    .map_err(|e| format!("查询战网账号列表失败: {}", e))?;

    for acc in &mut accounts {
        acc.is_current = matched_id.as_deref() == Some(acc.id.as_str());
    }
    Ok(accounts)
}

#[tauri::command]
async fn save_current_bnet_account(
    display_name: Option<String>,
    remark: Option<String>,
    close_bnet_first: Option<bool>,
    state: State<'_, AppState>,
    app: AppHandle,
) -> Result<BnetAccount, String> {
    let custom_path = state.settings.lock().unwrap().bnet_exe_path.clone();
    let should_close = close_bnet_first.unwrap_or(true);

    let live_state = tokio::task::spawn_blocking(move || {
        if should_close && bnet_account::is_bnet_running() {
            bnet_account::close_bnet_processes()?;
        }
        let path_detect = bnet_account::detect_bnet_exe_path(if custom_path.trim().is_empty() {
            None
        } else {
            Some(custom_path.as_str())
        });
        let install_dir = path_detect
            .resolved_path
            .as_deref()
            .and_then(|p| PathBuf::from(p).parent().map(|d| d.to_path_buf()));
        let config_path = bnet_account::battle_net_config_path();
        bnet_account::read_live_bnet_state_at(&config_path, install_dir.as_deref())
    })
    .await
    .map_err(|e| format!("保存当前战网账号任务失败: {}", e))??;

    let Some(email) = live_state
        .current_email
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
    else {
        return Err(
            "未检测到已登录的战网账号：请先在战网客户端登录并勾选「保持登录状态」，再重试保存"
                .to_string(),
        );
    };

    let region = live_state
        .current_region
        .as_ref()
        .map(|r| r.region.clone())
        .unwrap_or_default();
    let login_address = live_state
        .current_region
        .as_ref()
        .and_then(|r| r.login_address.clone());
    let login_tassadar = live_state
        .current_region
        .as_ref()
        .and_then(|r| r.login_tassadar.clone());

    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);

    let mut saved = {
        let storage = state.storage.lock().unwrap();
        let existing = storage.find_bnet_account_by_email_region(&email, &region)?;
        let existing_count = storage.list_bnet_accounts().map(|v| v.len()).unwrap_or(0);
        let resolved_name = display_name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .or_else(|| existing.as_ref().map(|e| e.display_name.clone()))
            .unwrap_or_else(|| bnet_account::default_neutral_display_name(existing_count));
        let resolved_remark = match remark {
            Some(r) => {
                let t = r.trim();
                if t.is_empty() {
                    None
                } else {
                    Some(t.to_string())
                }
            }
            None => existing.as_ref().and_then(|e| e.remark.clone()),
        };

        let acc = BnetAccount {
            id: existing
                .as_ref()
                .map(|e| e.id.clone())
                .unwrap_or_else(|| Uuid::new_v4().to_string()),
            account_email: email.clone(),
            display_name: resolved_name,
            remark: resolved_remark,
            region: region.clone(),
            login_address,
            login_tassadar,
            sort_order: existing.as_ref().map(|e| e.sort_order).unwrap_or(0),
            last_switched_at: Some(now),
            created_at: existing.as_ref().map(|e| e.created_at).unwrap_or(now),
            updated_at: now,
            is_current: true,
        };
        storage.upsert_bnet_account(&acc)?
    };
    saved.is_current = true;

    app_log::info(
        "bnet",
        format!(
            "Saved Battle.net account id={} (region={})",
            saved.id,
            if saved.region.is_empty() { "-" } else { &saved.region }
        ),
    );
    let _ = app.emit("bnet-accounts-updated", ());
    Ok(saved)
}

#[tauri::command]
async fn switch_bnet_account(
    account_id: String,
    force_if_hs_running: Option<bool>,
    state: State<'_, AppState>,
    app: AppHandle,
) -> Result<BnetSwitchResult, String> {
    let target = state
        .storage
        .lock()
        .unwrap()
        .get_bnet_account(&account_id)?
        .ok_or_else(|| "目标战网账号不存在".to_string())?;
    let (custom_path, sync_region) = {
        let s = state.settings.lock().unwrap();
        (s.bnet_exe_path.clone(), s.bnet_sync_region)
    };
    let force = force_if_hs_running.unwrap_or(false);
    let all_accounts = state.storage.lock().unwrap().list_bnet_accounts()?;

    let target_clone = target.clone();
    let (result, backfill_info) = tokio::task::spawn_blocking(move || {
        let path_detect = bnet_account::detect_bnet_exe_path(if custom_path.trim().is_empty() {
            None
        } else {
            Some(custom_path.as_str())
        });
        let Some(exe_str) = path_detect.resolved_path else {
            return Err("未找到 Battle.net.exe，请先在「路径与切换设置」中指定战网客户端路径".to_string());
        };
        let exe_path = PathBuf::from(&exe_str);
        let install_dir = exe_path.parent().map(|d| d.to_path_buf());

        if !force && overlay_win32::find_hearthstone_hwnd_and_pid().is_some() {
            return Err("HEARTHSTONE_RUNNING:检测到《炉石传说》正在运行，此时重启战网不会强关炉石，但可能导致网络异常，确认继续切换吗？".to_string());
        }

        bnet_account::close_bnet_processes()?;

        let config_path = bnet_account::battle_net_config_path();
        let live_before =
            bnet_account::read_live_bnet_state_at(&config_path, install_dir.as_deref())?;

        // Check if we can opportunistically backfill missing region metadata on the previous account
        let mut backfill: Option<(String, BnetRegionInfo)> = None;
        if let Some(ref cur_reg) = live_before.current_region {
            if let Some(prev_id) = bnet_account::match_saved_account_id(&all_accounts, &live_before)
            {
                if prev_id != target_clone.id {
                    if let Some(prev_acc) = all_accounts.iter().find(|a| a.id == prev_id) {
                        if prev_acc.region.trim().is_empty()
                            || prev_acc.login_address.is_none()
                            || prev_acc.login_tassadar.is_none()
                        {
                            backfill = Some((prev_id, cur_reg.clone()));
                        }
                    }
                }
            }
        }

        let same_email = live_before
            .current_email
            .as_deref()
            .map(|e| e.eq_ignore_ascii_case(&target_clone.account_email))
            .unwrap_or(false);
        let same_region = !sync_region
            || target_clone.region.trim().is_empty()
            || live_before
                .current_region
                .as_ref()
                .map(|r| r.region.eq_ignore_ascii_case(&target_clone.region))
                .unwrap_or(false);

        if same_email && same_region {
            bnet_account::launch_bnet_exe(&exe_path)?;
            return Ok((
                BnetSwitchResult {
                    switched: false,
                    already_current: true,
                    launched: true,
                    message: format!("已是当前账号「{}」，已为你直接启动战网", target_clone.display_name),
                    cleared_cookie_files: Vec::new(),
                },
                backfill,
            ));
        }

        let region_patch = if sync_region && !target_clone.region.trim().is_empty() {
            Some(BnetRegionInfo {
                region: target_clone.region.clone(),
                login_address: target_clone.login_address.clone(),
                login_tassadar: target_clone.login_tassadar.clone(),
            })
        } else {
            None
        };

        bnet_account::patch_and_write_config(
            &config_path,
            &target_clone.account_email,
            region_patch.as_ref(),
            install_dir.as_deref(),
        )?;
        bnet_account::launch_bnet_exe(&exe_path)?;

        Ok((
            BnetSwitchResult {
                switched: true,
                already_current: false,
                launched: true,
                message: format!("已切换至「{}」并正在启动战网", target_clone.display_name),
                cleared_cookie_files: Vec::new(),
            },
            backfill,
        ))
    })
    .await
    .map_err(|e| format!("切换战网账号任务失败: {}", e))??;

    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    {
        let storage = state.storage.lock().unwrap();
        let _ = storage.touch_bnet_account_switched(&target.id, now);
        if let Some((prev_id, reg_info)) = backfill_info {
            let _ = storage.update_bnet_account_region_details(
                &prev_id,
                &reg_info.region,
                reg_info.login_address.as_deref(),
                reg_info.login_tassadar.as_deref(),
                now,
            );
        }
    }

    app_log::info(
        "bnet",
        format!(
            "Switch Battle.net account id={} result: switched={}, already_current={}",
            target.id, result.switched, result.already_current
        ),
    );
    let _ = app.emit("bnet-accounts-updated", ());
    Ok(result)
}

#[tauri::command]
async fn login_new_bnet_account(
    force_if_hs_running: Option<bool>,
    state: State<'_, AppState>,
    app: AppHandle,
) -> Result<BnetSwitchResult, String> {
    let custom_path = state.settings.lock().unwrap().bnet_exe_path.clone();
    let force = force_if_hs_running.unwrap_or(false);

    let result = tokio::task::spawn_blocking(move || {
        let path_detect = bnet_account::detect_bnet_exe_path(if custom_path.trim().is_empty() {
            None
        } else {
            Some(custom_path.as_str())
        });
        let Some(exe_str) = path_detect.resolved_path else {
            return Err("未找到 Battle.net.exe，请先在「路径与切换设置」中指定战网客户端路径".to_string());
        };
        let exe_path = PathBuf::from(&exe_str);
        let install_dir = exe_path.parent().map(|d| d.to_path_buf());

        if !force && overlay_win32::find_hearthstone_hwnd_and_pid().is_some() {
            return Err("HEARTHSTONE_RUNNING:检测到《炉石传说》正在运行，此时重启战网不会强关炉石，但可能导致网络异常，确认继续登录新账号吗？".to_string());
        }

        bnet_account::close_bnet_processes()?;

        let config_path = bnet_account::battle_net_config_path();
        if config_path.exists() {
            bnet_account::patch_and_write_config(&config_path, "", None, install_dir.as_deref())?;
        }
        let cleared_cookie_files = bnet_account::clear_new_login_browser_cookies();
        bnet_account::launch_bnet_exe(&exe_path)?;

        Ok(BnetSwitchResult {
            switched: true,
            already_current: false,
            launched: true,
            message: format!(
                "已清空当前自动登录态（清理 {} 个浏览器缓存文件）并重启战网，请登录新账号并勾选「保持登录状态」",
                cleared_cookie_files.len()
            ),
            cleared_cookie_files,
        })
    })
    .await
    .map_err(|e| format!("登录新战网账号任务失败: {}", e))??;

    app_log::info(
        "bnet",
        format!(
            "Prepared Battle.net for new account login (cleared {} cookie files)",
            result.cleared_cookie_files.len()
        ),
    );
    let _ = app.emit("bnet-accounts-updated", ());
    Ok(result)
}

#[tauri::command]
async fn update_bnet_account(
    account_id: String,
    display_name: String,
    remark: Option<String>,
    region: Option<String>,
    state: State<'_, AppState>,
    app: AppHandle,
) -> Result<BnetAccount, String> {
    if display_name.trim().is_empty() {
        return Err("账号昵称不能为空".to_string());
    }
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let updated = state.storage.lock().unwrap().update_bnet_account_meta(
        &account_id,
        &display_name,
        remark.as_deref(),
        region.as_deref(),
        now,
    )?;
    app_log::info("bnet", format!("Updated Battle.net account '{}'", updated.display_name));
    let _ = app.emit("bnet-accounts-updated", ());
    Ok(updated)
}

#[tauri::command]
async fn delete_bnet_account(
    account_id: String,
    state: State<'_, AppState>,
    app: AppHandle,
) -> Result<(), String> {
    state
        .storage
        .lock()
        .unwrap()
        .delete_bnet_account(&account_id)?;
    app_log::info("bnet", format!("Deleted Battle.net account id={}", account_id));
    let _ = app.emit("bnet-accounts-updated", ());
    Ok(())
}

#[tauri::command]
async fn detect_bnet_path(custom_path: Option<String>) -> Result<BnetPathDetectResult, String> {
    tokio::task::spawn_blocking(move || {
        bnet_account::detect_bnet_exe_path(custom_path.as_deref())
    })
    .await
    .map_err(|e| format!("探测战网路径失败: {}", e))
}

#[tauri::command]
async fn launch_bnet_client(state: State<'_, AppState>) -> Result<(), String> {
    let custom_path = state.settings.lock().unwrap().bnet_exe_path.clone();
    tokio::task::spawn_blocking(move || {
        let path_detect = bnet_account::detect_bnet_exe_path(if custom_path.trim().is_empty() {
            None
        } else {
            Some(custom_path.as_str())
        });
        let Some(exe_str) = path_detect.resolved_path else {
            return Err("未找到 Battle.net.exe，请先在「路径与切换设置」中指定战网客户端路径".to_string());
        };
        bnet_account::launch_bnet_exe(&PathBuf::from(exe_str))
    })
    .await
    .map_err(|e| format!("启动战网客户端失败: {}", e))?
}

// ==================== News Browser Commands ====================

#[tauri::command]
async fn get_news_feed(
    source: String,
    force_refresh: Option<bool>,
    app: AppHandle,
) -> Result<NewsFeedSnapshot, String> {
    news_browser::fetch_news_feed(&app, &source, force_refresh.unwrap_or(false)).await
}

#[tauri::command]
async fn news_browser_sync(
    visible: bool,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    url: Option<String>,
    app: AppHandle,
) -> Result<NewsBrowserStatus, String> {
    news_browser::sync_news_webview(&app, visible, x, y, width, height, url).await
}

#[tauri::command]
async fn news_browser_navigate(url: String, app: AppHandle) -> Result<NewsBrowserStatus, String> {
    news_browser::navigate_news_webview(&app, &url).await
}

#[tauri::command]
async fn news_browser_eval_action(
    action: String,
    app: AppHandle,
) -> Result<NewsBrowserStatus, String> {
    news_browser::eval_news_action(&app, &action).await
}

#[tauri::command]
async fn news_browser_destroy(app: AppHandle) -> Result<NewsBrowserStatus, String> {
    news_browser::destroy_news_webview(&app).await
}

#[tauri::command]
async fn news_browser_open_external(url: Option<String>, app: AppHandle) -> Result<(), String> {
    news_browser::open_news_external(&app, url).await
}

#[tauri::command]
async fn news_browser_status(app: AppHandle) -> Result<NewsBrowserStatus, String> {
    Ok(news_browser::get_news_status(&app).await)
}

// ==================== Video Recording & Replay Commands ====================

#[tauri::command]
async fn get_recorder_status(state: State<'_, AppState>) -> Result<RecorderStatus, String> {
    Ok(state.recorder.lock().unwrap().status())
}

#[tauri::command]
async fn get_fps_metrics(state: State<'_, AppState>) -> Result<FpsMetrics, String> {
    if let Some(m) = state.recorder.lock().unwrap().fps_metrics() {
        return Ok(m);
    }
    Ok(state.fps_monitor.lock().unwrap().metrics())
}

#[tauri::command]
async fn get_recording_storage_summary(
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
async fn toggle_recording_pin(
    recording_id: String,
    pinned: bool,
    state: State<'_, AppState>,
    app: AppHandle,
) -> Result<RecordingInfo, String> {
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
async fn delete_recording(
    recording_id: String,
    state: State<'_, AppState>,
    app: AppHandle,
) -> Result<(), String> {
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
    let existing = state
        .storage
        .lock()
        .unwrap()
        .get_recording(&recording_id)?;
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
async fn open_recording_folder(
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
async fn write_frontend_log(level: String, source: String, message: String) -> Result<(), String> {
    app_log::log(&level, &source, &message);
    Ok(())
}

#[tauri::command]
async fn get_app_log_path(app: AppHandle) -> Result<String, String> {
    if let Some(p) = app_log::current_log_path() {
        return Ok(p.to_string_lossy().to_string());
    }
    let fallback = app_data_root(&app).join("logs").join("hsbuddy.log");
    Ok(fallback.to_string_lossy().to_string())
}

#[tauri::command]
async fn open_logs_folder(app: AppHandle) -> Result<(), String> {
    let dir = app_log::current_log_path()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .unwrap_or_else(|| app_data_root(&app).join("logs"));
    std::fs::create_dir_all(&dir).map_err(|e| format!("无法创建日志目录: {}", e))?;
    #[cfg(target_os = "windows")]
    {
        let log_file = dir.join("hsbuddy.log");
        if log_file.exists() {
            let arg = format!("/select,{}", log_file.to_string_lossy());
            std::process::Command::new("explorer")
                .arg(arg)
                .spawn()
                .map_err(|e| e.to_string())?;
        } else {
            std::process::Command::new("explorer")
                .arg(&dir)
                .spawn()
                .map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

#[tauri::command]
async fn open_recordings_root(state: State<'_, AppState>) -> Result<(), String> {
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
async fn detect_ffmpeg_path(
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
async fn compress_recording(
    recording_id: String,
    state: State<'_, AppState>,
    app: AppHandle,
) -> Result<RecordingInfo, String> {
    {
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

    let new_size = tokio::task::spawn_blocking(move || compress_with_ffmpeg(&ffmpeg_path, &input_path))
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

// ==================== Background Loops ====================

fn spawn_background_tasks(app: AppHandle) {
    // 0. Load cached HearthstoneJSON off the UI thread so the window opens instantaneously
    let app_db = app.clone();
    tauri::async_runtime::spawn(async move {
        let state = app_db.state::<AppState>();
        let (cache_dir, locale) = {
            let db = state.card_db.read().await;
            (db.cache_dir().to_path_buf(), db.locale.clone())
        };
        let loaded = tokio::task::spawn_blocking(move || {
            let mut tmp = CardDb::new(cache_dir, &locale);
            if tmp.load_from_disk_cache().is_ok() {
                let _ = tmp.load_en_to_zh_cache();
                Some(tmp)
            } else {
                None
            }
        })
        .await
        .ok()
        .flatten();

        if let Some(full_db) = loaded {
            let status = full_db.status();
            let has_en_cache = full_db.en_to_zh_cache_path().exists();
            let snap = {
                let mut db_guard = state.card_db.write().await;
                *db_guard = full_db;
                state.game_state.lock().unwrap().snapshot(&db_guard)
            };
            let _ = app_db.emit("card-db-updated", &status);
            let _ = app_db.emit("decks-updated", ());
            let _ = app_db.emit("game-state-updated", &snap);

            // Lazily build slim enUS->zhCN official card-name cache in background if missing
            // IMPORTANT: fetch HTTP outside the card_db write lock so UI commands never block!
            if !has_en_cache {
                if let Ok(en_raw) = CardDb::fetch_en_us_cards_json().await {
                    let built = {
                        let mut db_guard = state.card_db.write().await;
                        db_guard.build_en_to_zh_from_en_json(&en_raw).is_ok()
                    };
                    if built {
                        meta_browser::push_card_dict_if_open(&app_db).await;
                    }
                }
            }
        } else {
            // No local cards_{locale}.json cache yet:
            // On first launch (!recording_prompted), let the interactive First-Launch Wizard guide the download
            // so we don't kick off a competing silent download; for returning users, auto-heal in background.
            let prompted = state.settings.lock().unwrap().recording_prompted;
            if prompted {
                let target_locale = state.card_db.read().await.locale.clone();
                let cache_dir = state.card_db.read().await.cache_dir().to_path_buf();
                let mut fresh = CardDb::new(cache_dir, &target_locale);
                if let Ok(status) = fresh.sync_from_hearthstonejson(&target_locale).await {
                    let _ = fresh.ensure_en_to_zh_name_map(false).await;
                    let snap = {
                        let mut db_guard = state.card_db.write().await;
                        *db_guard = fresh;
                        state.game_state.lock().unwrap().snapshot(&db_guard)
                    };
                    let _ = app_db.emit("card-db-updated", &status);
                    let _ = app_db.emit("decks-updated", ());
                    let _ = app_db.emit("game-state-updated", &snap);
                    meta_browser::push_card_dict_if_open(&app_db).await;
                }
            }
        }
    });

    // 1. Live Power.log + Decks.log + LoadingScreen.log + Replay Simulator runner
    let app_log = app.clone();
    tauri::async_runtime::spawn(async move {
        let mut tailer = PowerLogTailer::default();
        let mut decks_tailer = DecksLogTailer::default();
        let mut loading_tailer = LoadingScreenTailer::default();
        let mut last_timer_tick = std::time::Instant::now();
        let mut last_fps_emit = Instant::now();
        let mut last_rec_start_attempt = Instant::now() - Duration::from_secs(10);
        let mut last_fps_start_attempt = Instant::now() - Duration::from_secs(10);
        let mut hs_missing_since: Option<Instant> = None;
        let mut non_gameplay_rec_since: Option<Instant> = None;

        loop {
            let state = app_log.state::<AppState>();

            // B2: Retry any previously failed match DB writes
            flush_pending_matches(&state, Some(&app_log));

            // C1: Resolve newest Hearthstone session directory ONCE per poll tick for all 3 tailers
            let (_, latest_session) = find_latest_session_dir();
            if let Some(ref session_dir) = latest_session {
                // D2: Process ALL Hearthstone LoadingScreen.log scene transitions in order so
                // same-poll HUB -> GAMEPLAY never drops the lobby-exit boundary (coalesce UI emit).
                let scene_transitions = loading_tailer.poll_scene_transitions_in(session_dir);
                if !scene_transitions.is_empty() {
                    let db = state.card_db.read().await;
                    let snap = {
                        let mut gs = state.game_state.lock().unwrap();
                        for tr in scene_transitions {
                            gs.apply_scene_transition(tr.prev_scene.as_deref(), tr.curr_scene);
                        }
                        gs.snapshot(&db)
                    };
                    let _ = app_log.emit("game-state-updated", &snap);
                }

                // Sync Hearthstone Decks.log (auto-import/dedup collection & auto-select chosen deck)
                let deck_entries = decks_tailer.poll_entries_in(session_dir);
                if !deck_entries.is_empty() {
                    let db = state.card_db.read().await;
                    sync_decks_from_log(deck_entries, &state, &db, &app_log);
                }
            }

            // Live Power.log polling (D1: carry session_id & reset signal to GameState)
            let power_batch = if let Some(ref session_dir) = latest_session {
                tailer.poll_batch_in(session_dir)
            } else {
                log_watcher::PowerPollBatch::default()
            };
            if power_batch.session_id.is_some() || power_batch.was_reset {
                let mut gs = state.game_state.lock().unwrap();
                if power_batch.session_id.is_some() {
                    gs.set_log_session_id(power_batch.session_id.clone());
                }
                if power_batch.was_reset {
                    app_log::warn(
                        "log_watcher",
                        "Power.log truncated or replaced; reset signal delivered to GameState",
                    );
                    gs.note_power_log_reset();
                }
            }
            let new_lines = power_batch.lines;
            if !new_lines.is_empty() {
                let db = state.card_db.read().await;
                let mut saved_decks_cache: Option<Vec<Deck>> = None;
                let mut any_event = false;
                for line in new_lines {
                    // If a new CREATE_GAME arrives while a previous match is still in its 4s post-game tail,
                    // already recorded, or after returning to lobby (A3), finalize the previous recording
                    // before starting the next match. Only genuine in-game disconnect/reconnect keeps the
                    // current recording rolling seamlessly in the same MP4!
                    if line.contains("GameState.DebugPrintPower() - CREATE_GAME") {
                        let pending = state.pending_stop_match.lock().unwrap().take();
                        if let Some((mid, _)) = pending {
                            finalize_active_recording(&app_log, mid).await;
                        } else if state.recorder.lock().unwrap().is_recording() {
                            let prev_closed = {
                                let gs = state.game_state.lock().unwrap();
                                gs.match_recorded || gs.left_match_for_lobby
                            };
                            if prev_closed {
                                finalize_active_recording(&app_log, None).await;
                            } else if let Ok(rec_mgr) = state.recorder.lock() {
                                rec_mgr.push_marker(0, "PLAYING", true, "断线重连".to_string());
                            }
                        }
                    }
                    if process_log_line(&line, &state, &db, &mut saved_decks_cache, &app_log) {
                        any_event = true;
                    }
                }
                // C1: Emit a single coalesced UI snapshot after processing the batch
                if any_event {
                    let snap = state.game_state.lock().unwrap().snapshot(&db);
                    let _ = app_log.emit("game-state-updated", &snap);
                }
            } else if last_timer_tick.elapsed() >= Duration::from_secs(1) {
                last_timer_tick = std::time::Instant::now();
                let in_game = state.game_state.lock().unwrap().in_game;
                if in_game {
                    let db = state.card_db.read().await;
                    let snap = state.game_state.lock().unwrap().snapshot(&db);
                    let _ = app_log.emit("game-state-updated", &snap);
                }
                let rec_status = state.recorder.lock().unwrap().status();
                if rec_status.recording {
                    let _ = app_log.emit("recorder-status-updated", &rec_status);
                }
            }

            // Auto-recording lifecycle management (live gameplay only)
            let due_stop = {
                let mut guard = state.pending_stop_match.lock().unwrap();
                if let Some((_, deadline)) = *guard {
                    if Instant::now() >= deadline {
                        guard.take().map(|(mid, _)| mid)
                    } else {
                        None
                    }
                } else {
                    None
                }
            };
            if let Some(mid) = due_stop {
                finalize_active_recording(&app_log, mid).await;
            }

            let (in_game, phase, turn, is_player_turn) = {
                let gs = state.game_state.lock().unwrap();
                (
                    gs.in_game,
                    gs.phase.clone(),
                    gs.turn,
                    gs.current_player_id == gs.local_player_id,
                )
            };
            let (rec_enabled, rec_quality, rec_codec, rec_dir, fps_mon_enabled, fps_mon_always) = {
                let s = state.settings.lock().unwrap();
                (
                    s.recording_enabled,
                    s.recording_quality.clone(),
                    s.recording_codec.clone(),
                    s.recording_dir.clone(),
                    s.fps_monitor_enabled,
                    s.fps_monitor_always_visible,
                )
            };
            let (is_recording, is_rec_busy) = {
                let r = state.recorder.lock().unwrap();
                (r.is_recording(), r.is_busy())
            };
            let has_pending_stop = state.pending_stop_match.lock().unwrap().is_some();

            if in_game
                && rec_enabled
                && !is_rec_busy
                && !has_pending_stop
                && last_rec_start_attempt.elapsed() >= Duration::from_secs(3)
            {
                if let Some((hwnd, pid)) = overlay_win32::find_hearthstone_hwnd_and_pid() {
                    last_rec_start_attempt = Instant::now();
                    // Stop standalone count-only FPS WGC session before starting recording WGC session
                    {
                        let mon_arc = state.fps_monitor.clone();
                        let _ = tokio::task::spawn_blocking(move || {
                            mon_arc.lock().unwrap().stop();
                        })
                        .await;
                    }
                    let out_path =
                        effective_recording_dir(&rec_dir).join(format_recording_filename());
                    let recorder_arc = state.recorder.clone();
                    let initial_phase = phase.clone();
                    let start_res = tokio::task::spawn_blocking(move || {
                        let mut rec = recorder_arc.lock().unwrap();
                        rec.start(hwnd, pid, out_path, &rec_quality, &rec_codec, &initial_phase)
                    })
                    .await
                    .ok();

                    if let Some(Ok(status)) = start_res {
                        if let Ok(rec) = state.recorder.lock() {
                            if phase == "PLAYING" && turn > 0 {
                                let round = (turn + 1) / 2;
                                let side = if is_player_turn { "我方" } else { "对手" };
                                rec.push_marker(
                                    round,
                                    "PLAYING",
                                    is_player_turn,
                                    format!("T{} {}", round, side),
                                );
                            }
                        }
                        let _ = app_log.emit("recorder-status-updated", &status);
                    } else {
                        let status = state.recorder.lock().unwrap().status();
                        if let Some(ref err) = status.last_error {
                            app_log::error("recorder", format!("Recording start failed: {}", err));
                        }
                        let _ = app_log.emit("recorder-status-updated", &status);
                    }
                }
            } else if is_recording {
                // If user disabled recording mid-game, or left gameplay continuously for > 10s without STATE=COMPLETE
                // (10s grace prevents brief disconnect/reconnect screens from splitting the MP4),
                // or Hearthstone window vanished for > 2s, finalize safely.
                if !rec_enabled {
                    non_gameplay_rec_since = None;
                    let pending = state.pending_stop_match.lock().unwrap().take();
                    finalize_active_recording(&app_log, pending.and_then(|(m, _)| m)).await;
                } else if !in_game && !has_pending_stop {
                    let left_at = *non_gameplay_rec_since.get_or_insert_with(Instant::now);
                    if left_at.elapsed() >= Duration::from_secs(10) {
                        non_gameplay_rec_since = None;
                        let pending = state.pending_stop_match.lock().unwrap().take();
                        finalize_active_recording(&app_log, pending.and_then(|(m, _)| m)).await;
                    }
                } else if overlay_win32::find_hearthstone_hwnd_and_pid().is_none() {
                    non_gameplay_rec_since = None;
                    let started_missing = *hs_missing_since.get_or_insert_with(Instant::now);
                    if started_missing.elapsed() >= Duration::from_secs(2) {
                        hs_missing_since = None;
                        let pending = state.pending_stop_match.lock().unwrap().take();
                        finalize_active_recording(&app_log, pending.and_then(|(m, _)| m)).await;
                    }
                } else {
                    non_gameplay_rec_since = None;
                    hs_missing_since = None;
                }
            } else {
                non_gameplay_rec_since = None;
                // If Hearthstone closed while in_game was still true (e.g. Alt+F4 mid-match), clear stale in_game
                if in_game && overlay_win32::find_hearthstone_hwnd_and_pid().is_none() {
                    let started_missing = *hs_missing_since.get_or_insert_with(Instant::now);
                    if started_missing.elapsed() >= Duration::from_secs(2) {
                        hs_missing_since = None;
                        let db = state.card_db.read().await;
                        let snap = {
                            let mut gs = state.game_state.lock().unwrap();
                            gs.set_scene("HUB".to_string());
                            gs.snapshot(&db)
                        };
                        let _ = app_log.emit("game-state-updated", &snap);
                    }
                } else {
                    hs_missing_since = None;
                }
            }

            // Manage lightweight count-only FPS monitor when NOT recording (allows A/B comparison)
            let is_recording_now = state.recorder.lock().unwrap().is_recording();
            if !is_recording_now {
                if fps_mon_enabled && (in_game || fps_mon_always) {
                    if let Some((hwnd, _)) = overlay_win32::find_hearthstone_hwnd_and_pid() {
                        let need_start = {
                            let mon = state.fps_monitor.lock().unwrap();
                            !mon.is_running() || mon.target_hwnd() != Some(hwnd)
                        };
                        if need_start && last_fps_start_attempt.elapsed() >= Duration::from_millis(1500) {
                            last_fps_start_attempt = Instant::now();
                            let mon_arc = state.fps_monitor.clone();
                            let _ = tokio::task::spawn_blocking(move || {
                                mon_arc.lock().unwrap().start(hwnd);
                            })
                            .await;
                        }
                    } else if state.fps_monitor.lock().unwrap().is_running() {
                        let mon_arc = state.fps_monitor.clone();
                        let _ = tokio::task::spawn_blocking(move || {
                            mon_arc.lock().unwrap().stop();
                        })
                        .await;
                    }
                } else if state.fps_monitor.lock().unwrap().is_running() {
                    let mon_arc = state.fps_monitor.clone();
                    let _ = tokio::task::spawn_blocking(move || {
                        mon_arc.lock().unwrap().stop();
                    })
                    .await;
                }
            }

            // Broadcast FPS metrics every ~500ms while monitoring or recording
            if last_fps_emit.elapsed() >= Duration::from_millis(500) {
                last_fps_emit = Instant::now();
                let metrics = state
                    .recorder
                    .lock()
                    .unwrap()
                    .fps_metrics()
                    .unwrap_or_else(|| state.fps_monitor.lock().unwrap().metrics());
                if metrics.monitoring || metrics.recording {
                    let _ = app_log.emit("fps-metrics-updated", &metrics);
                }
            }

            // Auto-release idle news_browser WebView after 2 minutes when hidden or in-game
            news_browser::tick_idle_release(&app_log, in_game);

            tokio::time::sleep(Duration::from_millis(120)).await;
        }
    });

    // 2. Win32 Hearthstone window follower, 30Hz cursor hover forwarder & pass-through mouse wheel observer
    let (wheel_tx, wheel_rx) = std::sync::mpsc::channel::<(i32, i32, i32)>();
    overlay_win32::start_mouse_wheel_observer(wheel_tx);

    let app_win = app.clone();
    tauri::async_runtime::spawn(async move {
        let mut last_rect: Option<overlay_win32::WindowRect> = None;
        let mut last_auto_visible: Option<bool> = None;
        let mut last_hs_running: Option<bool> = None;
        let mut tick_count: u32 = 0;

        loop {
            tick_count = tick_count.wrapping_add(1);
            let state = app_win.state::<AppState>();
            let (auto_follow, locked, fps_mon_enabled, fps_mon_always) = {
                let s = state.settings.lock().unwrap();
                (
                    s.auto_follow_hearthstone,
                    s.overlay_locked,
                    s.fps_monitor_enabled,
                    s.fps_monitor_always_visible,
                )
            };

            if let Some(overlay) = app_win.get_webview_window("overlay") {
                // Drain pass-through Win32 mouse wheel events and forward relative coordinates to overlay
                while let Ok((wx, wy, delta)) = wheel_rx.try_recv() {
                    if locked && overlay.is_visible().unwrap_or(false) {
                        if let (Ok(pos), Ok(size), Ok(scale)) = (
                            overlay.outer_position(),
                            overlay.outer_size(),
                            overlay.scale_factor(),
                        ) {
                            if wx >= pos.x
                                && wx <= pos.x + size.width as i32
                                && wy >= pos.y
                                && wy <= pos.y + size.height as i32
                            {
                                let rel_x = (wx - pos.x) as f64 / scale;
                                let rel_y = (wy - pos.y) as f64 / scale;
                                let _ = app_win.emit(
                                    "overlay-mouse-wheel",
                                    MouseWheelEvent {
                                        x: rel_x,
                                        y: rel_y,
                                        delta,
                                    },
                                );
                            }
                        }
                    }
                }
                // Follow Hearthstone window & scene-aware auto-show/hide every ~200ms
                if tick_count % 6 == 0 {
                    let hs_rect_opt = overlay_win32::find_hearthstone_window();
                    let hs_running = hs_rect_opt.is_some()
                        || overlay_win32::find_hearthstone_hwnd_and_pid().is_some();
                    if last_hs_running != Some(hs_running) {
                        last_hs_running = Some(hs_running);
                        let _ = app_win.emit("hearthstone-running-changed", hs_running);
                    }

                    if !hs_running && !locked {
                        // Hearthstone closed while overlay was unlocked: auto-lock and hide
                        let relocked = {
                            let mut s = state.settings.lock().unwrap();
                            s.overlay_locked = true;
                            s.clone()
                        };
                        if let Ok(storage) = state.storage.lock() {
                            let _ = storage.save_settings(&relocked);
                        }
                        let _ = overlay.set_ignore_cursor_events(true);
                        let _ = overlay.hide();
                        last_auto_visible = Some(false);
                        let _ = app_win.emit("overlay-settings-updated", &relocked);
                        let _ = app_win.emit("overlay-visibility-changed", false);
                    }

                    if auto_follow {
                        let (in_game, scene) = {
                            let gs = state.game_state.lock().unwrap();
                            (gs.in_game, gs.scene.clone())
                        };

                        if let Some(rect) = hs_rect_opt {
                            #[cfg(target_os = "windows")]
                            let overlay_focused = overlay
                                .hwnd()
                                .ok()
                                .map(|h| overlay_win32::is_window_foreground(h.0 as isize))
                                .unwrap_or(false);
                            #[cfg(not(target_os = "windows"))]
                            let overlay_focused = false;

                            let hs_or_overlay_active = rect.is_foreground || overlay_focused;
                            let show_fps_standalone = fps_mon_enabled && fps_mon_always;
                            let should_show = !rect.is_minimized
                                && (!locked
                                    || (hs_or_overlay_active
                                        && (in_game || scene == "GAMEPLAY" || show_fps_standalone)));

                            if last_rect != Some(rect) && !rect.is_minimized {
                                let _ = overlay.set_position(PhysicalPosition::new(rect.x, rect.y));
                                let _ = overlay.set_size(PhysicalSize::new(
                                    rect.width as u32,
                                    rect.height as u32,
                                ));
                            }
                            last_rect = Some(rect);

                            if last_auto_visible != Some(should_show) {
                                last_auto_visible = Some(should_show);
                                if should_show {
                                    let _ = overlay.set_ignore_cursor_events(locked);
                                    let _ = overlay.show();
                                } else {
                                    let _ = overlay.hide();
                                }
                                let _ = app_win.emit("overlay-visibility-changed", should_show);
                            }
                        } else if last_rect.is_some() {
                            // Hearthstone closed
                            last_rect = None;
                            if locked && last_auto_visible != Some(false) {
                                last_auto_visible = Some(false);
                                let _ = overlay.hide();
                                let _ = app_win.emit("overlay-visibility-changed", false);
                            }
                        }
                    }
                }

                // Forward cursor coordinates at ~30Hz when overlay is visible & click-through locked
                if locked && overlay.is_visible().unwrap_or(false) {
                    if let (Some((cx, cy)), Ok(pos), Ok(size), Ok(scale)) = (
                        overlay_win32::get_cursor_pos(),
                        overlay.outer_position(),
                        overlay.outer_size(),
                        overlay.scale_factor(),
                    ) {
                        let rel_x = (cx - pos.x) as f64 / scale;
                        let rel_y = (cy - pos.y) as f64 / scale;
                        let inside = cx >= pos.x
                            && cx <= pos.x + size.width as i32
                            && cy >= pos.y
                            && cy <= pos.y + size.height as i32;
                        let _ = app_win.emit(
                            "overlay-cursor-pos",
                            CursorPosEvent {
                                x: rel_x,
                                y: rel_y,
                                inside,
                            },
                        );
                    }
                }
            }

            tokio::time::sleep(Duration::from_millis(33)).await;
        }
    });

    // 3. Clipboard Deck String watcher
    let app_clip = app.clone();
    tauri::async_runtime::spawn(async move {
        let mut last_seen_code = String::new();
        loop {
            tokio::time::sleep(Duration::from_millis(1500)).await;
            let state = app_clip.state::<AppState>();
            let watch_enabled = state.settings.lock().unwrap().clipboard_watch;
            if !watch_enabled {
                continue;
            }
            let clip_text = tokio::task::spawn_blocking(|| {
                arboard::Clipboard::new()
                    .ok()
                    .and_then(|mut cb| cb.get_text().ok())
            })
            .await
            .ok()
            .flatten();

            if let Some(text) = clip_text {
                if let Some(code) = extract_deck_code(&text) {
                    // Suppress auto-jump if this deck code was just copied from embedded HSGuru MetaBrowser (within 5s)
                    let suppressed_by_meta = {
                        let guard = state.last_meta_copied_code.lock().unwrap();
                        guard
                            .as_ref()
                            .map(|(c, ts)| c == &code && ts.elapsed() < Duration::from_secs(5))
                            .unwrap_or(false)
                    };
                    if suppressed_by_meta {
                        last_seen_code = code;
                        continue;
                    }
                    if code != last_seen_code {
                        last_seen_code = code;
                        let db = state.card_db.read().await;
                        if let Ok(preview) = build_decoded_preview(&text, &db) {
                            let _ = app_clip.emit("clipboard-deck-detected", &preview);
                        }
                    }
                }
            }
        }
    });
}

fn serve_recording_protocol(
    app: &AppHandle,
    request: tauri::http::Request<Vec<u8>>,
) -> tauri::http::Response<Vec<u8>> {
    let raw_path = request.uri().path().trim_start_matches('/');
    let rec_id = raw_path.split('/').next().unwrap_or("").trim();
    if rec_id.is_empty() {
        return tauri::http::Response::builder()
            .status(400)
            .body(b"Missing recording id".to_vec())
            .unwrap();
    }

    let state = app.state::<AppState>();
    let rec_opt = state
        .storage
        .lock()
        .ok()
        .and_then(|s| s.get_recording(rec_id).ok().flatten());
    let Some(rec) = rec_opt else {
        return tauri::http::Response::builder()
            .status(404)
            .body(b"Recording not found".to_vec())
            .unwrap();
    };

    let Ok(mut file) = std::fs::File::open(&rec.file_path) else {
        return tauri::http::Response::builder()
            .status(404)
            .body(b"Recording file missing on disk".to_vec())
            .unwrap();
    };
    let total_len = file.metadata().map(|m| m.len()).unwrap_or(0);
    if total_len == 0 {
        return tauri::http::Response::builder()
            .status(404)
            .body(b"Empty recording file".to_vec())
            .unwrap();
    }

    const MAX_CHUNK: u64 = 4 * 1024 * 1024; // 4 MiB per range slice for instant seek
    let range_hdr = request
        .headers()
        .get("range")
        .or_else(|| request.headers().get("Range"))
        .and_then(|v| v.to_str().ok());

    if let Some(range_str) = range_hdr {
        let Some((start, raw_end)) = parse_http_range(range_str, total_len) else {
            return tauri::http::Response::builder()
                .status(416)
                .header("Content-Range", format!("bytes */{}", total_len))
                .body(Vec::new())
                .unwrap();
        };
        let end = raw_end.min(start.saturating_add(MAX_CHUNK - 1)).min(total_len - 1);
        let len = (end - start + 1) as usize;
        let mut buf = vec![0u8; len];
        if file.seek(SeekFrom::Start(start)).is_err() || file.read_exact(&mut buf).is_err() {
            return tauri::http::Response::builder()
                .status(500)
                .body(b"Failed reading recording range".to_vec())
                .unwrap();
        }
        return tauri::http::Response::builder()
            .status(206)
            .header("Content-Type", "video/mp4")
            .header("Accept-Ranges", "bytes")
            .header("Content-Range", format!("bytes {}-{}/{}", start, end, total_len))
            .header("Content-Length", len.to_string())
            .header("Access-Control-Allow-Origin", "*")
            .header("Cache-Control", "no-store")
            .body(buf)
            .unwrap();
    }

    // No Range header: return full small file or first 4 MiB with Accept-Ranges
    let end = (total_len - 1).min(MAX_CHUNK - 1);
    let len = (end + 1) as usize;
    let mut buf = vec![0u8; len];
    if file.read_exact(&mut buf).is_err() {
        return tauri::http::Response::builder()
            .status(500)
            .body(b"Failed reading recording".to_vec())
            .unwrap();
    }
    let status_code = if end + 1 == total_len { 200 } else { 206 };
    let mut builder = tauri::http::Response::builder()
        .status(status_code)
        .header("Content-Type", "video/mp4")
        .header("Accept-Ranges", "bytes")
        .header("Content-Length", len.to_string())
        .header("Access-Control-Allow-Origin", "*")
        .header("Cache-Control", "no-store");
    if status_code == 206 {
        builder = builder.header("Content-Range", format!("bytes 0-{}/{}", end, total_len));
    }
    builder.body(buf).unwrap()
}

fn default_app_data_root() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("com.hsbuddy.tracker")
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // Enforce single-instance: if HSBuddy is already running, focus its main window and exit immediately
    // BEFORE initializing WebView2 or SQLite so concurrent instances never conflict.
    let Some(_single_instance_guard) = overlay_win32::acquire_single_instance() else {
        return;
    };

    // Initialize logger, SQLite, settings and AppState BEFORE `tauri::Builder::default().manage(state)`
    // so WebView2 windows created from tauri.conf.json can NEVER race ahead of `.manage(state)`!
    let root = default_app_data_root();
    let log_path = app_log::init(&root.join("logs"));
    app_log::install_panic_hook();
    app_log::info(
        "startup",
        format!(
            "HSBuddy v{} starting (data_root={:?}, log={:?})",
            env!("CARGO_PKG_VERSION"),
            root,
            log_path
        ),
    );
    let db_path = root.join("hsbuddy.db");
    let cache_dir = root.join("cache");

    let storage = Storage::open(&db_path).expect("Failed to open HSBuddy SQLite database");
    let mut settings = storage.load_settings();
    // Always start in safe click-through locked mode so overlay never blocks desktop on startup
    settings.overlay_locked = true;
    let card_db = CardDb::new(cache_dir, &settings.locale);

    // C10: Seed demo Mage deck ONLY ONCE on genuine first launch; never resurrect it
    // if the user cleared their library, and never auto-bind it as the active tracked deck.
    if !settings.starter_deck_seeded {
        let is_empty = storage.list_decks().map(|d| d.is_empty()).unwrap_or(false);
        if is_empty && !settings.recording_prompted {
            let sample_deck = crate::deck_code::DecodedDeck {
                format: 2,
                heroes: vec![637],
                cards: vec![
                    models::DeckCardEntry { dbf_id: 405, count: 2, sideboard_owner: None },
                    models::DeckCardEntry { dbf_id: 69603, count: 2, sideboard_owner: None },
                    models::DeckCardEntry { dbf_id: 662, count: 2, sideboard_owner: None },
                    models::DeckCardEntry { dbf_id: 69620, count: 1, sideboard_owner: None },
                    models::DeckCardEntry { dbf_id: 555, count: 2, sideboard_owner: None },
                    models::DeckCardEntry { dbf_id: 69607, count: 2, sideboard_owner: None },
                    models::DeckCardEntry { dbf_id: 315, count: 2, sideboard_owner: None },
                    models::DeckCardEntry { dbf_id: 77, count: 2, sideboard_owner: None },
                    models::DeckCardEntry { dbf_id: 1004, count: 1, sideboard_owner: None },
                ],
            };
            let code = crate::deck_code::encode_deck_string(&sample_deck);
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0);
            let _ = storage.upsert_deck(&Deck {
                id: "demo-tempo-mage".to_string(),
                name: "示例：标准节奏法".to_string(),
                hero_class: "MAGE".to_string(),
                format: 2,
                deck_code: code,
                cards: sample_deck.cards,
                created_at: now,
                updated_at: now,
                hsguru_deck_id: None,
                hsguru_archetype: None,
            });
        }
        settings.starter_deck_seeded = true;
        let _ = storage.save_settings(&settings);
    }

    let mut gs = GameState::default();
    // C10: Restore ONLY an explicitly selected persisted deck (never silently bind an arbitrary/demo deck)
    let initial_deck = settings
        .active_deck_id
        .as_deref()
        .and_then(|id| storage.get_deck(id).ok().flatten());
    if let Some(deck) = initial_deck {
        settings.active_deck_id = Some(deck.id.clone());
        gs.set_active_deck(Some(deck));
    } else if settings.active_deck_id.is_some() {
        settings.active_deck_id = None;
        let _ = storage.save_settings(&settings);
    }

    let pending_queue_path = root.join("pending_persist_queue.json");
    let restored_queue = load_persisted_pending_queue(&pending_queue_path);
    if !restored_queue.matches.is_empty() || !restored_queue.recordings.is_empty() {
        app_log::info(
            "storage",
            format!(
                "Restored {} pending match(es) and {} pending recording(s) from disk queue",
                restored_queue.matches.len(),
                restored_queue.recordings.len()
            ),
        );
    }

    let startup_theme_mode = settings.theme_mode.clone();
    let state = AppState {
        storage: Arc::new(Mutex::new(storage)),
        card_db: Arc::new(tokio::sync::RwLock::new(card_db)),
        game_state: Arc::new(Mutex::new(gs)),
        settings: Arc::new(Mutex::new(settings)),
        recorder: Arc::new(Mutex::new(RecorderManager::default())),
        fps_monitor: Arc::new(Mutex::new(FpsMonitorManager::default())),
        pending_stop_match: Arc::new(Mutex::new(None)),
        pending_matches: Arc::new(Mutex::new(restored_queue.matches)),
        pending_recordings: Arc::new(Mutex::new(restored_queue.recordings)),
        pending_queue_path,
        match_rec_coord: Arc::new(Mutex::new(())),
        last_meta_copied_code: Arc::new(Mutex::new(None)),
        meta_decks: Arc::new(Mutex::new(MetaDecksSnapshot::default())),
        meta_tiers: Arc::new(Mutex::new(MetaTierSnapshot::default())),
    };
    // Immediately flush any persisted pending writes from a previous crashed/locked exit
    flush_pending_matches(&state, None);

    let app = tauri::Builder::default()
        .manage(state)
        .register_uri_scheme_protocol("hsreplay", |ctx, request| {
            serve_recording_protocol(ctx.app_handle(), request)
        })
        .on_window_event(|window, event| {
            if window.label() == "main" {
                if let tauri::WindowEvent::CloseRequested { .. } = event {
                    let app = window.app_handle();
                    if let Some(wv) = app.get_webview(meta_browser::META_WEBVIEW_LABEL) {
                        let _ = wv.close();
                    }
                    if let Some(wv) = app.get_webview(news_browser::NEWS_WEBVIEW_LABEL) {
                        let _ = wv.close();
                    }
                    if let Some(overlay) = app.get_webview_window("overlay") {
                        let _ = overlay.destroy();
                    }
                    app.exit(0);
                }
            }
        })
        .setup(move |app| {
            apply_main_window_theme(app.handle(), &startup_theme_mode);
            if let Some(main_win) = app.get_webview_window("main") {
                let _ = main_win.show();
                let _ = main_win.unminimize();
                let _ = main_win.set_focus();
            }

            // Best-effort non-blocking check of log.config on startup (user can apply with 1 click)
            spawn_background_tasks(app.handle().clone());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            decode_deck_preview,
            import_deck,
            list_decks,
            resolve_deck_cards,
            delete_deck,
            set_active_deck,
            get_game_state,
            list_matches,
            query_matches,
            list_recordings_with_match,
            delete_match,
            get_match_stats,
            get_daily_report,
            get_settings,
            patch_settings,
            save_settings,
            get_overlay_visible,
            set_overlay_visible,
            is_hearthstone_running,
            set_overlay_locked,
            set_overlay_interactive,
            copy_to_clipboard,
            get_card_db_status,
            sync_card_db,
            get_card_art_path,
            get_related_cards,
            query_discover_pool_cmd,
            get_log_config_status,
            apply_log_config,
            meta_browser_sync,
            get_meta_decks,
            get_meta_tiers,
            meta_copy_deck,
            meta_import_deck,
            meta_browser_navigate,
            meta_browser_eval_action,
            meta_browser_destroy,
            meta_browser_open_external,
            meta_browser_status,
            get_news_feed,
            news_browser_sync,
            news_browser_navigate,
            news_browser_eval_action,
            news_browser_destroy,
            news_browser_open_external,
            news_browser_status,
            link_deck_hsguru,
            sync_deck_mulligan,
            set_mulligan_rank,
            lookup_mulligan_guide,
            list_deck_mulligan_guides,
            get_bnet_status,
            list_bnet_accounts,
            save_current_bnet_account,
            switch_bnet_account,
            login_new_bnet_account,
            update_bnet_account,
            delete_bnet_account,
            detect_bnet_path,
            launch_bnet_client,
            get_recorder_status,
            get_fps_metrics,
            get_recording_storage_summary,
            toggle_recording_pin,
            delete_recording,
            open_recording_folder,
            open_recordings_root,
            write_frontend_log,
            get_app_log_path,
            open_logs_folder,
            compress_recording,
            detect_ffmpeg_path,
        ])
        .build(tauri::generate_context!())
        .expect("error while building HSBuddy Tauri application");

    app.run(|app_handle, event| {
        if let RunEvent::Exit = event {
            app_log::info("shutdown", "HSBuddy exiting cleanly");
            let state = app_handle.state::<AppState>();
            if let Ok(mut mon) = state.fps_monitor.lock() {
                mon.stop();
            }
            // B2/B4: Flush any pending match writes and finalize recording using the shared
            // one-shot path so `pending_stop_match` links cleanly even on immediate app exit.
            flush_pending_matches(&state, None);
            finalize_active_recording_sync(&state, None, None);
            sync_pending_queue_disk(&state);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::PanelPosition;

    #[test]
    fn test_b2_persisted_pending_queue_roundtrip_and_cleanup() {
        let dir = std::env::temp_dir().join(format!("hsbuddy-b2-queue-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let queue_path = dir.join("pending_persist_queue.json");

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

        save_persisted_pending_queue(&queue_path, &[match_rec.clone()], &[rec_info.clone()]);
        assert!(queue_path.exists());

        // Simulate app restart loading from disk
        let restored = load_persisted_pending_queue(&queue_path);
        assert_eq!(restored.matches.len(), 1);
        assert_eq!(restored.recordings.len(), 1);
        assert_eq!(restored.matches[0].id, "b2-match-1");
        assert_eq!(restored.recordings[0].match_id.as_deref(), Some("b2-match-1"));

        // Flushing into recovered SQLite succeeds for both match and linked recording
        let storage = Storage::open_in_memory().unwrap();
        storage.insert_match(&restored.matches[0]).unwrap();
        storage.insert_recording(&restored.recordings[0]).unwrap();
        assert_eq!(storage.list_recordings().unwrap()[0].match_id.as_deref(), Some("b2-match-1"));

        // Empty save deletes the disk file cleanly
        save_persisted_pending_queue(&queue_path, &[], &[]);
        assert!(!queue_path.exists());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_b3_apply_settings_patch_merges_fields_and_layout_without_clobber() {
        let mut base = AppSettings::default();
        base.active_deck_id = Some("deck-authoritative".into());
        base.theme_mode = "light".into();
        base.overlay_opacity = 0.85;
        base.layout.player_deck = PanelPosition { x: 100.0, y: 200.0 };
        base.layout.opponent_panel = PanelPosition { x: 800.0, y: 120.0 };

        // Patch 1: Main window toggles theme & tries (maliciously/stalely) to overwrite activeDeckId
        let after_theme = apply_settings_patch(
            &base,
            &serde_json::json!({
                "themeMode": "dark",
                "activeDeckId": "stale-deck"
            }),
        )
        .unwrap();
        assert_eq!(after_theme.theme_mode, "dark");
        assert_eq!(
            after_theme.active_deck_id.as_deref(),
            Some("deck-authoritative"),
            "activeDeckId must NEVER be overwritten by settings patch"
        );
        assert_eq!(after_theme.overlay_opacity, 0.85);

        // Patch 2: Overlay drags ONLY playerDeck position -> preserves themeMode & opponentPanel
        let after_drag = apply_settings_patch(
            &after_theme,
            &serde_json::json!({
                "layout": {
                    "playerDeck": { "x": 350.0, "y": 420.0 }
                }
            }),
        )
        .unwrap();
        assert_eq!(after_drag.theme_mode, "dark");
        assert_eq!(after_drag.layout.player_deck.x, 350.0);
        assert_eq!(after_drag.layout.player_deck.y, 420.0);
        assert_eq!(after_drag.layout.opponent_panel.x, 800.0);
        assert_eq!(after_drag.layout.opponent_panel.y, 120.0);
    }
}
