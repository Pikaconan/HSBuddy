use crate::models::{CursorPosEvent, MouseWheelEvent};
use crate::{overlay_win32, AppState};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize};

pub(super) fn spawn(app_win: AppHandle) {
    let (wheel_tx, wheel_rx) = std::sync::mpsc::channel::<(i32, i32, i32)>();
    overlay_win32::start_mouse_wheel_observer(wheel_tx);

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
                            // Always restore click-through, even if persistence is temporarily unavailable.
                            let mut next = s.clone();
                            next.overlay_locked = true;
                            if state
                                .storage
                                .lock()
                                .unwrap()
                                .commit_settings(&mut s, next)
                                .is_err()
                            {
                                s.overlay_locked = true;
                                s.revision = s.revision.saturating_add(1);
                                crate::app_log::warn(
                                    "overlay",
                                    "Could not persist automatic overlay lock",
                                );
                            }
                            s.clone()
                        };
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
                                        && (in_game
                                            || scene == "GAMEPLAY"
                                            || show_fps_standalone)));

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
}
