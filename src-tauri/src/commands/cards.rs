use crate::card_browser::{
    CardDetailResult, CardFacetOptions, CardPageResult, CardQueryFilter,
};
use crate::card_db::CardDb;
use crate::models::{CardDbStatus, CardInfo, DiscoverPoolPreview};
use crate::{card_browser, discover_pool, meta_browser, related_cards, AppState};
use tauri::{AppHandle, Emitter, State};

#[tauri::command]
pub(crate) async fn copy_to_clipboard(text: String) -> Result<(), String> {
    tokio::task::spawn_blocking(move || {
        let mut cb = arboard::Clipboard::new().map_err(|e| e.to_string())?;
        cb.set_text(text).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub(crate) async fn get_card_db_status(state: State<'_, AppState>) -> Result<CardDbStatus, String> {
    Ok(state.card_db.read().await.status())
}

#[tauri::command]
pub(crate) async fn sync_card_db(
    locale: Option<String>,
    state: State<'_, AppState>,
    app: AppHandle,
) -> Result<CardDbStatus, String> {
    let target_locale = locale.unwrap_or_else(|| state.settings.lock().unwrap().locale.clone());
    let cache_dir = state.card_db.read().await.cache_dir().to_path_buf();
    let mut fresh = CardDb::new(cache_dir, &target_locale);
    let status = fresh.sync_from_hearthstonejson(&target_locale).await?;
    let _ = fresh.ensure_en_to_zh_name_map(true).await;
    *state.card_db.write().await = fresh;
    let _ = app.emit("card-db-updated", &status);
    let _ = app.emit("decks-updated", ());
    state.publish_game(&app, &*state.card_db.read().await);
    meta_browser::push_card_dict_if_open(&app).await;
    Ok(status)
}

#[tauri::command]
pub(crate) async fn get_card_art_path(
    card_id: String,
    kind: String,
    state: State<'_, AppState>,
) -> Result<String, String> {
    let db = state.card_db.read().await;
    db.ensure_card_art(&card_id, &kind).await
}

#[tauri::command]
pub(crate) async fn get_related_cards(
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
pub(crate) async fn query_discover_pool_cmd(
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
        Some("WILD") | Some("FT_WILD") | Some("TWIST") | Some("FT_TWIST") | Some("CLASSIC") => {
            false
        }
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
pub(crate) async fn query_cards(
    filter: CardQueryFilter,
    state: State<'_, AppState>,
) -> Result<CardPageResult, String> {
    let db = state.card_db.read().await;
    Ok(card_browser::query_cards(&db, &filter))
}

#[tauri::command]
pub(crate) async fn get_card_facets(
    format: Option<String>,
    include_uncollectible: Option<bool>,
    state: State<'_, AppState>,
) -> Result<CardFacetOptions, String> {
    let db = state.card_db.read().await;
    Ok(card_browser::get_card_facets(
        &db,
        format.as_deref(),
        include_uncollectible.unwrap_or(false),
    ))
}

#[tauri::command]
pub(crate) async fn get_card_detail(
    card_id: String,
    game_format: Option<String>,
    state: State<'_, AppState>,
) -> Result<CardDetailResult, String> {
    let db = state.card_db.read().await;
    card_browser::get_card_detail(&db, &card_id, game_format.as_deref())
}
