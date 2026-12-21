use crate::models::AppSettings;
use crate::{overlay_win32, AppState};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, State};

#[tauri::command]
pub(crate) async fn get_overlay_visible(app: AppHandle) -> Result<bool, String> {
    if let Some(overlay) = app.get_webview_window("overlay") {
        return Ok(overlay.is_visible().unwrap_or(false));
    }
    Ok(false)
}

#[tauri::command]
pub(crate) async fn set_overlay_visible(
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
pub(crate) async fn is_hearthstone_running() -> Result<bool, String> {
    Ok(overlay_win32::find_hearthstone_hwnd_and_pid().is_some())
}

#[tauri::command]
pub(crate) async fn set_overlay_locked(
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
        let mut next = s.clone();
        next.overlay_locked = locked;
        state
            .storage
            .lock()
            .unwrap()
            .commit_settings(&mut s, next)?
    };
    if let Some(overlay) = app.get_webview_window("overlay") {
        let _ = overlay.set_ignore_cursor_events(locked);
        if !locked {
            if let Some(rect) = target_rect {
                if !rect.is_minimized && rect.width > 0 && rect.height > 0 {
                    let _ = overlay.set_position(PhysicalPosition::new(rect.x, rect.y));
                    let _ =
                        overlay.set_size(PhysicalSize::new(rect.width as u32, rect.height as u32));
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
pub(crate) async fn set_overlay_interactive(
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
        if !interactive {
            #[cfg(target_os = "windows")]
            if let Ok(hwnd) = overlay.hwnd() {
                if overlay_win32::is_window_foreground(hwnd.0 as isize) {
                    let _ = overlay_win32::focus_hearthstone_window();
                }
            }
        }
    }
    Ok(())
}

#[tauri::command]
pub(crate) async fn open_main_tab(tab: String, app: AppHandle) -> Result<(), String> {
    if let Some(main_win) = app.get_webview_window("main") {
        let _ = main_win.show();
        let _ = main_win.unminimize();
        let _ = main_win.set_focus();
    }
    let _ = app.emit_to("main", "navigate-main-tab", &tab);
    Ok(())
}
