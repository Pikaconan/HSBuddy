//! Recording and FPS scheduling share the log poller's clock. Run after each
//! batch so a game transition and its recording cannot race on separate tasks.
use crate::recorder::effective_recording_dir;
use crate::recording_session::{finalize_active_recording, format_recording_filename};
use crate::{app_log, overlay_win32, AppState};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};

pub(super) struct CaptureSchedule {
    last_fps_emit: Instant,
    last_rec_start_attempt: Instant,
    last_fps_start_attempt: Instant,
    hs_missing_since: Option<Instant>,
    non_gameplay_rec_since: Option<Instant>,
}

impl CaptureSchedule {
    pub(super) fn new() -> Self {
        let now = Instant::now();
        Self {
            last_fps_emit: now,
            last_rec_start_attempt: now - Duration::from_secs(10),
            last_fps_start_attempt: now - Duration::from_secs(10),
            hs_missing_since: None,
            non_gameplay_rec_since: None,
        }
    }

    /// Return the in-game flag sampled for this tick, also used for idle WebView release.
    pub(super) async fn tick(&mut self, state: &AppState, app: &AppHandle) -> bool {
        let due_stop = {
            let mut pending = state.pending_stop_match.lock().unwrap();
            take_due_stop(&mut pending, Instant::now())
        };
        if let Some(mid) = due_stop {
            finalize_active_recording(app, mid).await;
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
            && self.last_rec_start_attempt.elapsed() >= Duration::from_secs(3)
        {
            if let Some((hwnd, pid)) = overlay_win32::find_hearthstone_hwnd_and_pid() {
                self.last_rec_start_attempt = Instant::now();
                // Stop standalone count-only FPS WGC session before starting recording WGC session
                {
                    let mon_arc = state.fps_monitor.clone();
                    let _ = tokio::task::spawn_blocking(move || {
                        mon_arc.lock().unwrap().stop();
                    })
                    .await;
                }
                let out_path = effective_recording_dir(&rec_dir).join(format_recording_filename());
                let recorder_arc = state.recorder.clone();
                let initial_phase = phase.clone();
                let start_res = tokio::task::spawn_blocking(move || {
                    let mut rec = recorder_arc.lock().unwrap();
                    rec.start(
                        hwnd,
                        pid,
                        out_path,
                        &rec_quality,
                        &rec_codec,
                        &initial_phase,
                    )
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
                    let _ = app.emit("recorder-status-updated", &status);
                } else {
                    let status = state.recorder.lock().unwrap().status();
                    if let Some(ref err) = status.last_error {
                        app_log::error("recorder", format!("Recording start failed: {}", err));
                    }
                    let _ = app.emit("recorder-status-updated", &status);
                }
            }
        } else if is_recording {
            // If user disabled recording mid-game, or left gameplay continuously for > 10s without STATE=COMPLETE
            // (10s grace prevents brief disconnect/reconnect screens from splitting the MP4),
            // or Hearthstone window vanished for > 2s, finalize safely.
            if !rec_enabled {
                self.non_gameplay_rec_since = None;
                let pending = state.pending_stop_match.lock().unwrap().take();
                finalize_active_recording(app, pending.and_then(|(m, _)| m)).await;
            } else if !in_game && !has_pending_stop {
                let left_at = *self.non_gameplay_rec_since.get_or_insert_with(Instant::now);
                if left_at.elapsed() >= Duration::from_secs(10) {
                    self.non_gameplay_rec_since = None;
                    let pending = state.pending_stop_match.lock().unwrap().take();
                    finalize_active_recording(app, pending.and_then(|(m, _)| m)).await;
                }
            } else if overlay_win32::find_hearthstone_hwnd_and_pid().is_none() {
                self.non_gameplay_rec_since = None;
                let started_missing = *self.hs_missing_since.get_or_insert_with(Instant::now);
                if started_missing.elapsed() >= Duration::from_secs(2) {
                    self.hs_missing_since = None;
                    let pending = state.pending_stop_match.lock().unwrap().take();
                    finalize_active_recording(app, pending.and_then(|(m, _)| m)).await;
                }
            } else {
                self.non_gameplay_rec_since = None;
                self.hs_missing_since = None;
            }
        } else {
            self.non_gameplay_rec_since = None;
            // If Hearthstone closed while in_game was still true (e.g. Alt+F4 mid-match), clear stale in_game
            if in_game && overlay_win32::find_hearthstone_hwnd_and_pid().is_none() {
                let started_missing = *self.hs_missing_since.get_or_insert_with(Instant::now);
                if started_missing.elapsed() >= Duration::from_secs(2) {
                    self.hs_missing_since = None;
                    let db = state.card_db.read().await;
                    state
                        .game_state
                        .lock()
                        .unwrap()
                        .set_scene("HUB".to_string());
                    state.publish_game(app, &db);
                }
            } else {
                self.hs_missing_since = None;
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
                    if need_start
                        && self.last_fps_start_attempt.elapsed() >= Duration::from_millis(1500)
                    {
                        self.last_fps_start_attempt = Instant::now();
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
        if self.last_fps_emit.elapsed() >= Duration::from_millis(500) {
            self.last_fps_emit = Instant::now();
            let metrics = state
                .recorder
                .lock()
                .unwrap()
                .fps_metrics()
                .unwrap_or_else(|| state.fps_monitor.lock().unwrap().metrics());
            if metrics.monitoring || metrics.recording {
                let _ = app.emit("fps-metrics-updated", &metrics);
            }
        }
        in_game
    }
}

// A recording can be due even if the match has no database ID.
fn take_due_stop(
    pending: &mut Option<(Option<String>, Instant)>,
    now: Instant,
) -> Option<Option<String>> {
    if pending
        .as_ref()
        .is_some_and(|(_, deadline)| now >= *deadline)
    {
        pending.take().map(|(mid, _)| mid)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tail_recording_is_claimed_once_at_deadline_with_or_without_match_id() {
        let now = Instant::now();
        let deadline = now + Duration::from_secs(4);
        for id in [None, Some("match".to_string())] {
            let mut pending = Some((id.clone(), deadline));
            assert_eq!(
                take_due_stop(&mut pending, deadline - Duration::from_millis(1)),
                None
            );
            assert_eq!(take_due_stop(&mut pending, deadline), Some(id));
            assert_eq!(
                take_due_stop(&mut pending, deadline + Duration::from_secs(1)),
                None
            );
        }
    }
}
