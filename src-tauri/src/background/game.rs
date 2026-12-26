use super::capture::CaptureSchedule;
use crate::card_db::CardDb;
use crate::deck_code::decode_deck_string;
use crate::deck_support::resolve_deck_hero_class;
use crate::log_watcher;
use crate::log_watcher::{
    find_latest_session_dir, DecksLogEntry, DecksLogTailer, LoadingScreenTailer, PowerLogTailer,
};
use crate::models::Deck;
use crate::parser::{parse_log_timestamp_secs, parse_power_line, PowerEvent};
use crate::pending::{flush_pending_matches, submit_match};
use crate::recording_session::finalize_active_recording;
use crate::{app_log, AppState};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter, Manager};
use uuid::Uuid;

pub(super) fn spawn(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let mut tailer = PowerLogTailer::default();
        let mut decks_tailer = DecksLogTailer::default();
        let mut loading_tailer = LoadingScreenTailer::default();
        let mut last_timer_tick = std::time::Instant::now();
        let mut capture = CaptureSchedule::new();

        loop {
            let state = app.state::<AppState>();

            // B2: Retry any previously failed match DB writes
            flush_pending_matches(&state, Some(&app));

            // C1: Resolve newest Hearthstone session directory ONCE per poll tick for all 3 tailers
            let (_, latest_session) = find_latest_session_dir();
            if let Some(ref session_dir) = latest_session {
                // D2: Process ALL Hearthstone LoadingScreen.log scene transitions in order so
                // same-poll HUB -> GAMEPLAY never drops the lobby-exit boundary (coalesce UI emit).
                let scene_transitions = loading_tailer.poll_scene_transitions_in(session_dir);
                if !scene_transitions.is_empty() {
                    let db = state.card_db.read().await;
                    {
                        let mut gs = state.game_state.lock().unwrap();
                        for tr in scene_transitions {
                            gs.apply_scene_transition(tr.prev_scene.as_deref(), tr.curr_scene);
                        }
                    }
                    state.publish_game(&app, &db);
                }

                // Sync Hearthstone Decks.log (auto-import/dedup collection & auto-select chosen deck)
                let deck_entries = decks_tailer.poll_entries_in(session_dir);
                if !deck_entries.is_empty() {
                    let db = state.card_db.read().await;
                    sync_decks_from_log(deck_entries, &state, &db, &app);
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
                            finalize_active_recording(&app, mid).await;
                        } else if state.recorder.lock().unwrap().is_recording() {
                            let prev_closed = {
                                let gs = state.game_state.lock().unwrap();
                                gs.match_recorded || gs.left_match_for_lobby
                            };
                            if prev_closed {
                                finalize_active_recording(&app, None).await;
                            } else if let Ok(rec_mgr) = state.recorder.lock() {
                                rec_mgr.push_marker(0, "PLAYING", true, "断线重连".to_string());
                            }
                        }
                    }
                    if process_log_line(&line, &state, &db, &mut saved_decks_cache, &app) {
                        any_event = true;
                    }
                }
                // C1: Emit a single coalesced UI snapshot after processing the batch
                if any_event {
                    state.publish_game(&app, &db);
                }
            } else if last_timer_tick.elapsed() >= Duration::from_secs(1) {
                last_timer_tick = std::time::Instant::now();
                let in_game = state.game_state.lock().unwrap().in_game;
                if in_game {
                    let db = state.card_db.read().await;
                    state.publish_game(&app, &db);
                }
                let rec_status = state.recorder.lock().unwrap().status();
                if rec_status.recording {
                    let _ = app.emit("recorder-status-updated", &rec_status);
                }
            }

            let _in_game = capture.tick(&state, &app).await;

            tokio::time::sleep(Duration::from_millis(120)).await;
        }
    });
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
    let is_create_game = line.contains("CREATE_GAME");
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
    let ai_enabled = state.settings.lock().unwrap().ai_advisor_enabled;
    let (in_game, turn, is_player_turn, finished_match, ai_played, ai_sequence) = {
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
        let ai_played = if ai_enabled {
            Some(gs.ai_compact_played(card_db))
        } else {
            None
        };
        (
            gs.in_game,
            (gs.turn + 1) / 2,
            gs.current_player_id == gs.local_player_id,
            rec,
            ai_played,
            gs.match_sequence,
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
                    rec_mgr.push_marker(
                        turn,
                        "PLAYING",
                        is_player_turn,
                        format!("T{} {}", turn, side),
                    );
                }
            }
        }
    }

    if ai_enabled {
        let mut mgr = state.ai_advisor.lock().unwrap();
        mgr.timeline.sync_match(ai_sequence);
        if let Some(played) = ai_played {
            mgr.timeline.observe_plays(played);
        }
    }

    if let Some(rec) = finished_match {
        let is_rec = state.recorder.lock().unwrap().is_recording();
        if is_rec {
            // Keep recording 4 more seconds after COMPLETE so victory/explosion animation is captured
            let deadline = Instant::now() + Duration::from_secs(4);
            *state.pending_stop_match.lock().unwrap() = Some((Some(rec.id.clone()), deadline));
        }
        if ai_enabled {
            let snap = {
                let gs = state.game_state.lock().unwrap();
                gs.ai_compact_snapshot(card_db)
            };
            let doc = {
                let mut mgr = state.ai_advisor.lock().unwrap();
                mgr.timeline.finish(snap, &rec)
            };
            crate::ai_advisor::persist_timeline(state, &rec, doc);
        }
        submit_match(state, app, rec);
    }

    if ai_enabled {
        if matches!(step_milestone, Some("BEGIN_MULLIGAN") | Some("MAIN_READY")) {
            let snap = {
                let gs = state.game_state.lock().unwrap();
                gs.ai_compact_snapshot(card_db)
            };
            let mut mgr = state.ai_advisor.lock().unwrap();
            mgr.timeline.observe_step(step_milestone.unwrap(), snap);
        }
    } else if is_create_game {
        state.ai_advisor.lock().unwrap().clear_timeline();
    }

    true
}

fn sync_decks_from_log(
    entries: Vec<DecksLogEntry>,
    state: &AppState,
    card_db: &CardDb,
    app: &AppHandle,
) {
    if entries.is_empty() {
        return;
    }
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);

    let mut any_saved = false;
    let mut selected_id = None;

    let refreshed_decks = {
        let storage = state.storage.lock().unwrap();
        let mut existing = storage.list_decks().unwrap_or_default();

        for entry in entries {
            let Ok(decoded) = decode_deck_string(&entry.deck_code) else {
                continue;
            };
            let hero_dbf_id = decoded.heroes.first().copied().unwrap_or(637);
            let hero_class = resolve_deck_hero_class(hero_dbf_id, &decoded.cards, card_db);

            // Deduplicate by Blizzard Deck ID first, then by exact deck_code
            let deterministic_id = entry.hs_deck_id.as_ref().map(|hid| format!("hs-{}", hid));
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
                let saved_deck = storage.get_deck(&deck.id).ok().flatten().unwrap_or(deck);
                if let Some(pos) = existing.iter().position(|d| d.id == saved_deck.id) {
                    existing[pos] = saved_deck.clone();
                } else {
                    existing.push(saved_deck.clone());
                }
                if entry.is_selected && entry.is_live_event {
                    selected_id = Some(saved_deck.id);
                }
            }
        }
        existing
    };

    if any_saved {
        // Release storage before locking GameState, as log processing uses the reverse order.
        {
            let mut gs = state.game_state.lock().unwrap();
            if !gs.in_game {
                if let Some(active) = &mut gs.active_deck {
                    if let Some(saved) = refreshed_decks.into_iter().find(|d| d.id == active.id) {
                        *active = saved;
                    }
                }
            }
        }
        let _ = app.emit("decks-updated", ());
    }

    if let Some(id) = selected_id {
        if state.try_track(app, card_db, Some(&id)).is_err() {
            app_log::warn("decks", "Could not persist tracked deck from log");
        }
    }
}
