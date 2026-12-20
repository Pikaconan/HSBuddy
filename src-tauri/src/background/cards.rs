use crate::card_db::CardDb;
use crate::{meta_browser, AppState};
use tauri::{AppHandle, Emitter, Manager};

pub(super) fn spawn(app_db: AppHandle) {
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
            *state.card_db.write().await = full_db;
            let _ = app_db.emit("card-db-updated", &status);
            let _ = app_db.emit("decks-updated", ());
            state.publish_game(&app_db, &*state.card_db.read().await);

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
                    *state.card_db.write().await = fresh;
                    let _ = app_db.emit("card-db-updated", &status);
                    let _ = app_db.emit("decks-updated", ());
                    state.publish_game(&app_db, &*state.card_db.read().await);
                    meta_browser::push_card_dict_if_open(&app_db).await;
                }
            }
        }
    });
}
