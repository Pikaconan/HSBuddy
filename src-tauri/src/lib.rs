pub mod app_log;
mod background;
pub mod bnet_account;
pub mod card_browser;
pub mod card_db;
mod commands;
pub mod counters;
mod data_migration;
pub mod deck_code;
mod deck_support;
pub mod discover_pool;
pub mod external_url;
pub mod game_state;
pub mod game_updates;
pub mod hearthpilot;
pub mod log_config;
pub mod log_watcher;
pub mod meta_browser;
pub mod meta_script;
pub mod models;
pub mod news_browser;
mod overlay_profiles;
pub mod overlay_win32;
pub mod parser;
mod pending;
pub mod recorder;
mod recording_files;
mod recording_session;
pub mod related_cards;
mod replay;
pub mod secret_engine;
pub mod storage;

use crate::background::spawn_background_tasks;
use crate::card_db::CardDb;
use crate::commands::settings::apply_main_window_theme;
use crate::game_state::GameState;
use crate::game_updates::GameSummary;
use crate::hearthpilot::HearthPilotManager;
use crate::models::{AppSettings, Deck, MetaDecksSnapshot, MetaTierSnapshot};
use crate::pending::{flush_pending_matches, PendingQueue};
use crate::recorder::{FpsMonitorManager, RecorderManager};
use crate::recording_session::finalize_active_recording_sync;
use crate::replay::serve_recording_protocol;
use crate::storage::Storage;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter, Manager, RunEvent};

pub struct AppState {
    pub storage: Arc<Mutex<Storage>>,
    pub card_db: Arc<tokio::sync::RwLock<CardDb>>,
    pub game_state: Arc<Mutex<GameState>>,
    published_summary: Mutex<GameSummary>,
    pub settings: Arc<Mutex<AppSettings>>,
    pub recorder: Arc<Mutex<RecorderManager>>,
    pub fps_monitor: Arc<Mutex<FpsMonitorManager>>,
    pub pending_stop_match: Arc<Mutex<Option<(Option<String>, Instant)>>>,
    pub(crate) pending: Mutex<PendingQueue>,
    pub last_meta_copied_code: Arc<Mutex<Option<(String, Instant)>>>,
    pub meta_decks: Arc<Mutex<MetaDecksSnapshot>>,
    pub meta_tiers: Arc<Mutex<MetaTierSnapshot>>,
    pub hearthpilot: Arc<Mutex<HearthPilotManager>>,
}

impl AppState {
    fn try_track(&self, app: &AppHandle, db: &CardDb, id: Option<&str>) -> Result<bool, String> {
        let updated = {
            // Keep the match check and the mutation atomic with respect to CREATE_GAME.
            let mut settings = self.settings.lock().unwrap();
            let mut gs = self.game_state.lock().unwrap();
            let storage = self.storage.lock().unwrap();
            if !game_updates::switch_tracking(&mut gs, &mut settings, &storage, id)? {
                return Ok(false);
            }
            settings.clone()
        };
        let _ = app.emit("overlay-settings-updated", &updated);
        self.publish_game(app, db);
        Ok(true)
    }

    // Serialize snapshot creation and delivery across commands, log polling and
    // card DB refreshes. Never hold the game-state mutex across IPC.
    fn publish_game(&self, app: &AppHandle, db: &CardDb) {
        let mut last = self.published_summary.lock().unwrap();
        let snap = self.game_state.lock().unwrap().snapshot(db);
        let _ = app.emit_to("overlay", "game-state-updated", &snap);
        if last
            .publish_change(&snap, |summary| {
                app.emit_to("main", "game-summary-updated", summary)
            })
            .is_err()
        {
            app_log::warn(
                "game_state",
                "Game summary delivery failed. Will retry on next update.",
            );
        }
    }
}

pub(crate) fn app_data_root(app: &AppHandle) -> PathBuf {
    app.path().app_local_data_dir().unwrap_or_else(|_| {
        dirs::data_local_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join(data_migration::NEW_APP_DATA_DIR)
    })
}

fn default_app_data_root() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(data_migration::NEW_APP_DATA_DIR)
}

fn legacy_app_data_root() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(data_migration::LEGACY_APP_DATA_DIR)
}

fn startup_error(message: &str) {
    app_log::error("storage", message);
    #[cfg(windows)]
    {
        use windows::core::{w, PCWSTR};
        use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};
        let wide: Vec<u16> = message.encode_utf16().chain(Some(0)).collect();
        // SAFETY: the nul-terminated buffer outlives this synchronous dialog.
        unsafe {
            MessageBoxW(
                None,
                PCWSTR(wide.as_ptr()),
                w!("HearthLens"),
                MB_OK | MB_ICONERROR,
            );
        }
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // Enforce single-instance: if HearthLens is already running, focus its main window and exit immediately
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
            "HearthLens v{} starting (data_root={:?}, log={:?})",
            env!("CARGO_PKG_VERSION"),
            root,
            log_path
        ),
    );
    let legacy_root = legacy_app_data_root();
    if let Err(error) = data_migration::migrate_legacy_data(&root, &legacy_root) {
        startup_error(&format!(
            "无法迁移旧版 HSBuddy 数据，HearthLens 将退出。\n{error}\n\n旧目录与旧数据库均保持原样未修改，请检查磁盘空间与文件访问权限后重试。"
        ));
        return;
    }
    let db_path = root.join("hearthlens.db");
    let cache_dir = root.join("cache");

    let storage = match Storage::open(&db_path) {
        Ok(storage) => storage,
        Err(error) => {
            startup_error(&format!("无法打开本地数据库，HearthLens 将退出。\n{error}\n\n请保留原数据库，检查应用版本和文件访问权限后重试。"));
            return;
        }
    };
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
                    models::DeckCardEntry {
                        dbf_id: 405,
                        count: 2,
                        sideboard_owner: None,
                    },
                    models::DeckCardEntry {
                        dbf_id: 69603,
                        count: 2,
                        sideboard_owner: None,
                    },
                    models::DeckCardEntry {
                        dbf_id: 662,
                        count: 2,
                        sideboard_owner: None,
                    },
                    models::DeckCardEntry {
                        dbf_id: 69620,
                        count: 1,
                        sideboard_owner: None,
                    },
                    models::DeckCardEntry {
                        dbf_id: 555,
                        count: 2,
                        sideboard_owner: None,
                    },
                    models::DeckCardEntry {
                        dbf_id: 69607,
                        count: 2,
                        sideboard_owner: None,
                    },
                    models::DeckCardEntry {
                        dbf_id: 315,
                        count: 2,
                        sideboard_owner: None,
                    },
                    models::DeckCardEntry {
                        dbf_id: 77,
                        count: 2,
                        sideboard_owner: None,
                    },
                    models::DeckCardEntry {
                        dbf_id: 1004,
                        count: 1,
                        sideboard_owner: None,
                    },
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

    let pending = match PendingQueue::open(root.join("pending_persist_queue.json")) {
        Ok(queue) => queue,
        Err(_) => {
            startup_error("无法读取待写入队列。请保留原文件，检查应用数据目录的访问权限后重试。");
            return;
        }
    };

    let startup_theme_mode = settings.theme_mode.clone();
    let state = AppState {
        storage: Arc::new(Mutex::new(storage)),
        card_db: Arc::new(tokio::sync::RwLock::new(card_db)),
        published_summary: Mutex::new(gs.summary()),
        game_state: Arc::new(Mutex::new(gs)),
        settings: Arc::new(Mutex::new(settings)),
        recorder: Arc::new(Mutex::new(RecorderManager::default())),
        fps_monitor: Arc::new(Mutex::new(FpsMonitorManager::default())),
        pending_stop_match: Arc::new(Mutex::new(None)),
        pending: Mutex::new(pending),
        last_meta_copied_code: Arc::new(Mutex::new(None)),
        meta_decks: Arc::new(Mutex::new(MetaDecksSnapshot::default())),
        meta_tiers: Arc::new(Mutex::new(MetaTierSnapshot::default())),
        hearthpilot: Arc::new(Mutex::new(HearthPilotManager::default())),
    };
    // Immediately flush any persisted pending writes from a previous crashed/locked exit
    flush_pending_matches(&state, None);

    let app = tauri::Builder::default()
        .manage(state)
        .register_asynchronous_uri_scheme_protocol("hsreplay", |ctx, request, responder| {
            let app = ctx.app_handle().clone();
            tauri::async_runtime::spawn_blocking(move || {
                responder.respond(serve_recording_protocol(&app, request));
            });
        })
        .on_window_event(|window, event| {
            if window.label() == "main" {
                if let tauri::WindowEvent::CloseRequested { .. } = event {
                    let app = window.app_handle();
                    if let Ok(mut hp) = app.state::<AppState>().hearthpilot.lock() {
                        hp.stop(None);
                    }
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

            spawn_background_tasks(app.handle().clone());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::decks::decode_deck_preview,
            commands::decks::import_deck,
            commands::decks::list_decks,
            commands::decks::resolve_deck_cards,
            commands::decks::delete_deck,
            commands::decks::set_active_deck,
            commands::game::get_game_state,
            commands::game::get_game_summary,
            commands::matches::get_pending_warning,
            commands::matches::list_matches,
            commands::matches::query_matches,
            commands::matches::list_recordings_with_match,
            commands::matches::delete_match,
            commands::matches::get_match_stats,
            commands::matches::get_daily_report,
            commands::settings::get_settings,
            commands::settings::patch_settings,
            commands::settings::manage_overlay_profile,
            commands::settings::save_settings,
            commands::overlay::get_overlay_visible,
            commands::overlay::set_overlay_visible,
            commands::overlay::is_hearthstone_running,
            commands::overlay::set_overlay_locked,
            commands::overlay::set_overlay_interactive,
            commands::overlay::open_main_tab,
            commands::cards::copy_to_clipboard,
            commands::cards::get_card_db_status,
            commands::cards::sync_card_db,
            commands::cards::get_card_art_path,
            commands::cards::get_related_cards,
            commands::cards::query_discover_pool_cmd,
            commands::cards::query_cards,
            commands::cards::get_card_facets,
            commands::cards::get_card_detail,
            commands::diagnostics::get_log_config_status,
            commands::diagnostics::apply_log_config,
            commands::meta::meta_browser_sync,
            commands::meta::get_meta_decks,
            commands::meta::get_meta_tiers,
            commands::meta::meta_copy_deck,
            commands::meta::meta_import_deck,
            commands::meta::meta_browser_navigate,
            commands::meta::meta_browser_eval_action,
            commands::meta::meta_browser_destroy,
            commands::meta::meta_browser_open_external,
            commands::meta::meta_browser_status,
            commands::news::get_news_feed,
            commands::news::news_browser_sync,
            commands::news::news_browser_navigate,
            commands::news::news_browser_eval_action,
            commands::news::news_browser_destroy,
            commands::news::news_browser_open_external,
            commands::news::news_browser_status,
            commands::meta::link_deck_hsguru,
            commands::meta::sync_deck_mulligan,
            commands::meta::set_mulligan_rank,
            commands::meta::lookup_mulligan_guide,
            commands::meta::list_deck_mulligan_guides,
            commands::accounts::get_bnet_status,
            commands::accounts::list_bnet_accounts,
            commands::accounts::save_current_bnet_account,
            commands::accounts::switch_bnet_account,
            commands::accounts::login_new_bnet_account,
            commands::accounts::update_bnet_account,
            commands::accounts::delete_bnet_account,
            commands::accounts::detect_bnet_path,
            commands::accounts::launch_bnet_client,
            commands::recordings::get_recorder_status,
            commands::recordings::get_fps_metrics,
            commands::recordings::get_recording_storage_summary,
            commands::recordings::toggle_recording_pin,
            commands::recordings::delete_recording,
            commands::recordings::open_recording_folder,
            commands::recordings::open_recordings_root,
            commands::diagnostics::write_frontend_log,
            commands::diagnostics::get_app_log_path,
            commands::diagnostics::open_logs_folder,
            commands::recordings::compress_recording,
            commands::recordings::detect_ffmpeg_path,
            commands::plugins::get_hearthpilot_state,
            commands::plugins::check_hearthpilot_env,
            commands::plugins::hearthpilot_action,
            commands::plugins::pick_local_path_cmd,
            commands::plugins::open_plugin_url_cmd,
        ])
        .build(tauri::generate_context!())
        .expect("error while building HearthLens Tauri application");

    app.run(|app_handle, event| {
        if let RunEvent::Exit = event {
            app_log::info("shutdown", "HearthLens exiting cleanly");
            let state = app_handle.state::<AppState>();
            if let Ok(mut hp) = state.hearthpilot.lock() {
                hp.stop(None);
            }
            if let Ok(mut mon) = state.fps_monitor.lock() {
                mon.stop();
            }
            // B2/B4: Flush any pending match writes and finalize recording using the shared
            // one-shot path so `pending_stop_match` links cleanly even on immediate app exit.
            flush_pending_matches(&state, None);
            finalize_active_recording_sync(&state, None, None);
            flush_pending_matches(&state, None);
        }
    });
}
