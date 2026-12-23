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

        let (mut in_game, phase, turn, is_player_turn) = {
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
        let hs_window = overlay_win32::find_hearthstone_hwnd_and_pid();
        let window_present = hs_window.is_some();

        // Window-vanished detection is independent of the recording-start path:
        // even when recording start is due/retried, a vanished Hearthstone window
        // must still finalize the recording and clear stale in_game state.
        let window_relevant = !window_present && (in_game || is_recording);
        let mut window_timeout_expired = false;
        if window_relevant {
            let started_missing = *self.hs_missing_since.get_or_insert_with(Instant::now);
            if started_missing.elapsed() >= HEARTHSTONE_WINDOW_MISSING_GRACE {
                self.hs_missing_since = None;
                window_timeout_expired = true;
            }
        } else {
            self.hs_missing_since = None;
        }

        let mut left_gameplay_timeout = false;
        if is_recording && !in_game && !has_pending_stop {
            let left_at = *self.non_gameplay_rec_since.get_or_insert_with(Instant::now);
            if left_at.elapsed() >= NON_GAMEPLAY_REC_GRACE {
                self.non_gameplay_rec_since = None;
                left_gameplay_timeout = true;
            }
        } else {
            self.non_gameplay_rec_since = None;
        }

        let rec_start_due = self.last_rec_start_attempt.elapsed() >= REC_START_INTERVAL;
        let plan = plan_capture_tick(
            in_game,
            rec_enabled,
            is_recording,
            is_rec_busy,
            has_pending_stop,
            rec_start_due,
            window_present,
            window_timeout_expired,
            left_gameplay_timeout,
        );

        if plan.finalize_recording {
            self.non_gameplay_rec_since = None;
            self.hs_missing_since = None;
            let pending = state.pending_stop_match.lock().unwrap().take();
            finalize_active_recording(app, pending.and_then(|(m, _)| m)).await;
        }

        if plan.reset_to_hub {
            let db = state.card_db.read().await;
            state
                .game_state
                .lock()
                .unwrap()
                .set_scene("HUB".to_string());
            state.publish_game(app, &db);
            in_game = false;
        }

        if plan.start_recording {
            if let Some((hwnd, pid)) = hs_window {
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
        }

        // Manage lightweight count-only FPS monitor when NOT recording (allows A/B comparison)
        let is_recording_now = state.recorder.lock().unwrap().is_recording();
        if !is_recording_now {
            if fps_mon_enabled && (in_game || fps_mon_always) {
                if let Some((hwnd, _)) = hs_window {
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

const REC_START_INTERVAL: Duration = Duration::from_secs(3);
const HEARTHSTONE_WINDOW_MISSING_GRACE: Duration = Duration::from_secs(2);
const NON_GAMEPLAY_REC_GRACE: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct CaptureTickPlan {
    finalize_recording: bool,
    reset_to_hub: bool,
    start_recording: bool,
}

#[allow(clippy::too_many_arguments)]
fn plan_capture_tick(
    in_game: bool,
    rec_enabled: bool,
    is_recording: bool,
    is_rec_busy: bool,
    has_pending_stop: bool,
    rec_start_due: bool,
    window_present: bool,
    window_missing_expired: bool,
    left_gameplay_timeout: bool,
) -> CaptureTickPlan {
    let window_relevant = !window_present && (in_game || is_recording);
    if window_relevant && window_missing_expired {
        return CaptureTickPlan {
            finalize_recording: is_recording || has_pending_stop,
            reset_to_hub: in_game,
            start_recording: false,
        };
    }
    if is_recording {
        if !rec_enabled {
            return CaptureTickPlan {
                finalize_recording: true,
                ..Default::default()
            };
        }
        if !window_present {
            // Still inside the 2s window-missing grace: never start a new
            // recording and keep waiting for the window-vanished timeout.
            return CaptureTickPlan::default();
        }
        if !in_game && !has_pending_stop && left_gameplay_timeout {
            return CaptureTickPlan {
                finalize_recording: true,
                ..Default::default()
            };
        }
        return CaptureTickPlan::default();
    }
    if in_game
        && window_present
        && rec_enabled
        && !is_rec_busy
        && !has_pending_stop
        && rec_start_due
    {
        return CaptureTickPlan {
            start_recording: true,
            ..Default::default()
        };
    }
    CaptureTickPlan::default()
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
    fn vanished_window_after_recording_start_finalizes_and_resets_in_game() {
        // Regression: recording started (>3s ago => rec_start_due=true), then
        // Hearthstone is killed mid-match. The tick must still finalize the
        // recording and reset in_game to HUB even though start conditions match.
        let plan = plan_capture_tick(
            true,  // in_game
            true,  // rec_enabled
            true,  // is_recording
            false, // is_rec_busy
            false, // has_pending_stop
            true,  // rec_start_due (recording started >3s ago)
            false, // window_present
            true,  // window_missing_expired (>2s missing)
            false, // left_gameplay_timeout
        );
        assert!(plan.finalize_recording, "recording must be finalized");
        assert!(plan.reset_to_hub, "stale in_game must be cleared via HUB");
        assert!(!plan.start_recording, "must not attempt to start while window is gone");

        // Before the 2s grace expires the plan neither starts nor clears yet.
        let grace_plan = plan_capture_tick(
            true, true, true, false, false, true, false, false, false,
        );
        assert_eq!(grace_plan, CaptureTickPlan::default());
    }

    #[test]
    fn window_missing_without_active_recording_resets_in_game() {
        let plan = plan_capture_tick(
            true, true, false, false, false, true, false, true, false,
        );
        assert!(plan.reset_to_hub);
        assert!(!plan.finalize_recording);
        assert!(!plan.start_recording);
    }

    #[test]
    fn recording_starts_normally_only_when_window_present_and_due() {
        let plan = plan_capture_tick(
            true, true, false, false, false, true, true, false, false,
        );
        assert!(plan.start_recording);
        assert!(!plan.finalize_recording && !plan.reset_to_hub);

        let not_due = plan_capture_tick(
            true, true, false, false, false, false, true, false, false,
        );
        assert!(!not_due.start_recording);
    }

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
