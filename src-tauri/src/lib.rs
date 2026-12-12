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
pub mod overlay_win32;
pub mod parser;
pub mod recorder;
pub mod related_cards;
pub mod secret_engine;
pub mod storage;

use crate::card_db::CardDb;
use crate::deck_code::{decode_deck_string, extract_deck_code, extract_deck_name_from_text};
use crate::game_state::GameState;
use crate::log_watcher::{DecksLogEntry, DecksLogTailer, LoadingScreenTailer, PowerLogTailer};
use crate::models::{
    class_display_zh, hero_dbf_to_class, AppSettings, CardDbStatus, CardInfo, CursorPosEvent,
    DailyReportOverview, Deck, DecodedDeckPreview, DiscoverPoolPreview, FfmpegDetectResult,
    FpsMetrics, GameStateSnapshot, LogConfigStatus, MatchRecord, MatchStatsOverview,
    MetaActionToast, MetaBrowserStatus, MetaDecksSnapshot, MetaTierSnapshot, MouseWheelEvent,
    RecorderStatus, RecordingInfo, RecordingStorageSummary, ResolvedDeckCard,
};
use crate::parser::{parse_power_line, PowerEvent};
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
            };

            if storage.upsert_deck(&deck).is_ok() {
                any_saved = true;
                if let Some(pos) = existing.iter().position(|d| d.id == deck.id) {
                    existing[pos] = deck.clone();
                } else {
                    existing.push(deck.clone());
                }
                if entry.is_selected {
                    selected_deck = Some(deck);
                }
            }
        }
    }

    if any_saved {
        let _ = app.emit("decks-updated", ());
    }

    if let Some(deck) = selected_deck {
        let deck_id = deck.id.clone();
        {
            let mut s = state.settings.lock().unwrap();
            s.active_deck_id = Some(deck_id);
            if let Ok(storage) = state.storage.lock() {
                let _ = storage.save_settings(&s);
            }
        }
        let snap = {
            let mut gs = state.game_state.lock().unwrap();
            gs.set_active_deck(Some(deck));
            gs.snapshot(card_db)
        };
        let _ = app.emit("game-state-updated", &snap);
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

async fn finalize_active_recording(
    app: &AppHandle,
    match_id: Option<String>,
) {
    let state = app.state::<AppState>();
    let recorder_arc = state.recorder.clone();
    let stop_res = tokio::task::spawn_blocking(move || {
        let mut rec = recorder_arc.lock().unwrap();
        rec.stop()
    })
    .await
    .ok()
    .flatten();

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

            let max_keep = state.settings.lock().unwrap().recording_max_count as usize;
            let pruned = {
                if let Ok(storage) = state.storage.lock() {
                    let _ = storage.insert_recording(&info);
                    storage.prune_unpinned_recordings(max_keep).unwrap_or_default()
                } else {
                    Vec::new()
                }
            };
            // Only remove pruned video files on disk; text match records are preserved
            for old in pruned {
                let _ = std::fs::remove_file(&old.file_path);
            }
            let _ = app.emit("matches-updated", ());
        }
    }

    let status = state.recorder.lock().unwrap().status();
    let _ = app.emit("recorder-status-updated", &status);
}

fn process_log_line(
    line: &str,
    state: &AppState,
    card_db: &CardDb,
    app: &AppHandle,
) -> Option<String> {
    let event = parse_power_line(line)?;
    let event_desc = format!("{:?}", event);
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
    let saved_decks = state
        .storage
        .lock()
        .ok()
        .and_then(|s| s.list_decks().ok())
        .unwrap_or_default();

    let (snapshot, finished_match) = {
        let mut gs = state.game_state.lock().unwrap();
        let rec = gs.apply_event(event, card_db, &saved_decks);
        let snap = gs.snapshot(card_db);
        (snap, rec)
    };

    // Only emit turn markers on authoritative STEP milestones (`BEGIN_MULLIGAN` / `MAIN_READY`)
    // where both TURN and CURRENT_PLAYER have already finished updating, avoiding same-timestamp duplicates.
    if let Some(step) = step_milestone {
        if let Ok(rec_mgr) = state.recorder.lock() {
            if rec_mgr.is_recording() && snapshot.in_game {
                if step == "BEGIN_MULLIGAN" {
                    rec_mgr.push_marker(0, "MULLIGAN", true, "换牌阶段".to_string());
                } else if step == "MAIN_READY" && snapshot.turn > 0 {
                    let side = if snapshot.is_player_turn {
                        "我方"
                    } else {
                        "对手"
                    };
                    rec_mgr.push_marker(
                        snapshot.turn,
                        "PLAYING",
                        snapshot.is_player_turn,
                        format!("T{} {}", snapshot.turn, side),
                    );
                }
            }
        }
    }

    if let Some(rec) = finished_match {
        if let Ok(storage) = state.storage.lock() {
            let _ = storage.insert_match(&rec);
        }
        let is_rec = state.recorder.lock().unwrap().is_recording();
        if is_rec {
            // Keep recording 4 more seconds after COMPLETE so victory/explosion animation is captured
            let deadline = Instant::now() + Duration::from_secs(4);
            *state.pending_stop_match.lock().unwrap() = Some((Some(rec.id.clone()), deadline));
        }
        let _ = app.emit("matches-updated", &rec);
    }

    let _ = app.emit("game-state-updated", &snapshot);
    Some(event_desc)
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
    state.storage.lock().unwrap().delete_deck(&id)?;
    let mut gs = state.game_state.lock().unwrap();
    if gs.active_deck.as_ref().map(|d| d.id.as_str()) == Some(&id) {
        gs.set_active_deck(None);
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
    let deck = match &deck_id {
        Some(id) => state.storage.lock().unwrap().get_deck(id)?,
        None => None,
    };
    {
        let mut s = state.settings.lock().unwrap();
        s.active_deck_id = deck.as_ref().map(|d| d.id.clone());
        let _ = state.storage.lock().unwrap().save_settings(&s);
    }
    let db = state.card_db.read().await;
    let snap = {
        let mut gs = state.game_state.lock().unwrap();
        gs.set_active_deck(deck);
        gs.snapshot(&db)
    };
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
async fn delete_match(
    id: String,
    state: State<'_, AppState>,
    app: AppHandle,
) -> Result<(), String> {
    state.storage.lock().unwrap().delete_match(&id)?;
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

#[tauri::command]
async fn save_settings(
    settings: AppSettings,
    state: State<'_, AppState>,
    app: AppHandle,
) -> Result<AppSettings, String> {
    state.storage.lock().unwrap().save_settings(&settings)?;
    *state.settings.lock().unwrap() = settings.clone();

    apply_main_window_theme(&app, &settings.theme_mode);
    if let Some(overlay) = app.get_webview_window("overlay") {
        let _ = overlay.set_ignore_cursor_events(settings.overlay_locked);
    }
    let _ = meta_browser::eval_meta_action(&app, "sync_config").await;
    let _ = app.emit("overlay-settings-updated", &settings);
    Ok(settings)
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
    let removed = state
        .storage
        .lock()
        .unwrap()
        .delete_recording_record(&recording_id)?;
    if let Some(rec) = removed {
        let _ = std::fs::remove_file(&rec.file_path);
    }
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

    let rec_info = state
        .storage
        .lock()
        .unwrap()
        .get_recording(&recording_id)?
        .ok_or_else(|| {
            let mut r = state.recorder.lock().unwrap();
            r.set_compressing_id(None);
            "未找到该录像记录".to_string()
        })?;

    let ffmpeg_path = state.settings.lock().unwrap().ffmpeg_path.clone();
    let input_path = PathBuf::from(&rec_info.file_path);

    let compress_res = tokio::task::spawn_blocking(move || {
        compress_with_ffmpeg(&ffmpeg_path, &input_path)
    })
    .await
    .map_err(|e| e.to_string())?;

    {
        let mut rec = state.recorder.lock().unwrap();
        rec.set_compressing_id(None);
        let status = rec.status();
        let _ = app.emit("recorder-status-updated", &status);
    }

    let new_size = compress_res?;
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

            // Sync Hearthstone LoadingScreen.log scene transitions (HUB / TOURNAMENT / GAMEPLAY)
            if let Some(scene) = loading_tailer.poll_latest_scene() {
                let db = state.card_db.read().await;
                let snap = {
                    let mut gs = state.game_state.lock().unwrap();
                    gs.set_scene(scene);
                    gs.snapshot(&db)
                };
                let _ = app_log.emit("game-state-updated", &snap);
            }

            // Sync Hearthstone Decks.log (auto-import/dedup collection & auto-select chosen deck)
            let deck_entries = decks_tailer.poll_entries();
            if !deck_entries.is_empty() {
                let db = state.card_db.read().await;
                sync_decks_from_log(deck_entries, &state, &db, &app_log);
            }

            // Live Power.log polling
            let new_lines = tailer.poll_new_lines();
            if !new_lines.is_empty() {
                let db = state.card_db.read().await;
                for line in new_lines {
                    // If a new CREATE_GAME arrives while a previous match is still in its 4s post-game tail
                    // (or already recorded), finalize the previous recording before starting the next match.
                    // If the previous match has NOT ended (`!match_recorded`), this CREATE_GAME is an in-game
                    // disconnect/reconnect — keep the current recording rolling seamlessly in the same MP4!
                    if line.contains("GameState.DebugPrintPower() - CREATE_GAME") {
                        let pending = state.pending_stop_match.lock().unwrap().take();
                        if let Some((mid, _)) = pending {
                            finalize_active_recording(&app_log, mid).await;
                        } else if state.recorder.lock().unwrap().is_recording() {
                            let prev_ended = state.game_state.lock().unwrap().match_recorded;
                            if prev_ended {
                                finalize_active_recording(&app_log, None).await;
                            } else if let Ok(rec_mgr) = state.recorder.lock() {
                                rec_mgr.push_marker(0, "PLAYING", true, "断线重连".to_string());
                            }
                        }
                    }
                    let _ = process_log_line(&line, &state, &db, &app_log);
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
            let (rec_enabled, rec_quality, rec_dir, fps_mon_enabled, fps_mon_always) = {
                let s = state.settings.lock().unwrap();
                (
                    s.recording_enabled,
                    s.recording_quality.clone(),
                    s.recording_dir.clone(),
                    s.fps_monitor_enabled,
                    s.fps_monitor_always_visible,
                )
            };
            let is_recording = state.recorder.lock().unwrap().is_recording();
            let has_pending_stop = state.pending_stop_match.lock().unwrap().is_some();

            if in_game
                && rec_enabled
                && !is_recording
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
                        rec.start(hwnd, pid, out_path, &rec_quality, &initial_phase)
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

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let app = tauri::Builder::default()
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
                    if let Some(overlay) = app.get_webview_window("overlay") {
                        let _ = overlay.destroy();
                    }
                    app.exit(0);
                }
            }
        })
        .setup(|app| {
            let root = app_data_root(app.handle());
            let db_path = root.join("hsbuddy.db");
            let cache_dir = root.join("cache");

            let storage = Storage::open(&db_path)
                .expect("Failed to open HSBuddy SQLite database");
            let mut settings = storage.load_settings();
            // Always start in safe click-through locked mode so overlay never blocks desktop on startup
            settings.overlay_locked = true;
            let card_db = CardDb::new(cache_dir, &settings.locale);

            // Seed a default demo Mage deck on first run if deck library is empty
            if storage.list_decks().map(|d| d.is_empty()).unwrap_or(false) {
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
                });
            }

            let mut gs = GameState::default();
            // Restore previously selected deck (persisted in SQLite settings), falling back to latest deck
            let initial_deck = settings
                .active_deck_id
                .as_deref()
                .and_then(|id| storage.get_deck(id).ok().flatten())
                .or_else(|| storage.list_decks().ok().and_then(|mut v| v.drain(..).next()));
            if let Some(deck) = initial_deck {
                settings.active_deck_id = Some(deck.id.clone());
                gs.set_active_deck(Some(deck));
            }

            let state = AppState {
                storage: Arc::new(Mutex::new(storage)),
                card_db: Arc::new(tokio::sync::RwLock::new(card_db)),
                game_state: Arc::new(Mutex::new(gs)),
                settings: Arc::new(Mutex::new(settings)),
                recorder: Arc::new(Mutex::new(RecorderManager::default())),
                fps_monitor: Arc::new(Mutex::new(FpsMonitorManager::default())),
                pending_stop_match: Arc::new(Mutex::new(None)),
                last_meta_copied_code: Arc::new(Mutex::new(None)),
                meta_decks: Arc::new(Mutex::new(MetaDecksSnapshot::default())),
                meta_tiers: Arc::new(Mutex::new(MetaTierSnapshot::default())),
            };

            let startup_theme_mode = state.settings.lock().unwrap().theme_mode.clone();
            app.manage(state);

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
            delete_match,
            get_match_stats,
            get_daily_report,
            get_settings,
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
            get_recorder_status,
            get_fps_metrics,
            get_recording_storage_summary,
            toggle_recording_pin,
            delete_recording,
            open_recording_folder,
            open_recordings_root,
            compress_recording,
            detect_ffmpeg_path,
        ])
        .build(tauri::generate_context!())
        .expect("error while building HSBuddy Tauri application");

    app.run(|app_handle, event| {
        if let RunEvent::Exit = event {
            let state = app_handle.state::<AppState>();
            if let Ok(mut mon) = state.fps_monitor.lock() {
                mon.stop();
            }
            let stop_res = state.recorder.lock().ok().and_then(|mut r| r.stop());
            if let Some(Ok(finished)) = stop_res {
                if finished.duration_sec < 15.0 {
                    let _ = std::fs::remove_file(&finished.file_path);
                } else if let Ok(storage) = state.storage.lock() {
                    let now = SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .map(|d| d.as_secs() as i64)
                        .unwrap_or(0);
                    let info = RecordingInfo {
                        id: Uuid::new_v4().to_string(),
                        match_id: None,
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
                    let _ = storage.insert_recording(&info);
                }
            }
        }
    });
}
