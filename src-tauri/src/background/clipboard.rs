use crate::deck_code::extract_deck_code;
use crate::deck_support::build_decoded_preview;
use crate::AppState;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

pub(super) fn spawn(app_clip: AppHandle) {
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
