use crate::models::{
    AppSettings, Deck, MetaActionToast, MetaManifestResponse, MetaSliceResponse, MulliganGuide,
    MulliganLookupResult,
};
use crate::{meta_browser, models, AppState};
use tauri::{AppHandle, Emitter, State};

#[tauri::command]
pub(crate) async fn get_meta_cloud_manifest(app: AppHandle) -> Result<MetaManifestResponse, String> {
    Ok(meta_browser::get_meta_cloud_manifest(&app).await)
}

#[tauri::command]
pub(crate) async fn refresh_meta_cloud_manifest(
    app: AppHandle,
) -> Result<MetaManifestResponse, String> {
    Ok(meta_browser::refresh_meta_cloud_manifest(&app).await)
}

#[tauri::command]
pub(crate) async fn get_meta_cloud_slice(
    slice_key: String,
    app: AppHandle,
) -> Result<MetaSliceResponse, String> {
    Ok(meta_browser::get_meta_cloud_slice(&app, &slice_key).await)
}

#[tauri::command]
pub(crate) async fn refresh_meta_cloud_slice(
    slice_key: String,
    app: AppHandle,
) -> Result<MetaSliceResponse, String> {
    Ok(meta_browser::refresh_meta_cloud_slice(&app, &slice_key).await)
}

#[tauri::command]
pub(crate) async fn meta_copy_deck(
    deck_code: String,
    name: Option<String>,
    app: AppHandle,
) -> Result<MetaActionToast, String> {
    meta_browser::copy_meta_deck(&app, &deck_code, name).await
}

#[tauri::command]
pub(crate) async fn meta_import_deck(
    deck_code: String,
    name: Option<String>,
    set_active: Option<bool>,
    app: AppHandle,
) -> Result<MetaActionToast, String> {
    meta_browser::import_meta_deck(&app, &deck_code, name, set_active.unwrap_or(false)).await
}

#[tauri::command]
pub(crate) async fn link_deck_hsguru(
    deck_id: String,
    raw_input: String,
    app: AppHandle,
) -> Result<Deck, String> {
    meta_browser::link_deck_hsguru(&app, &deck_id, &raw_input).await
}

#[tauri::command]
pub(crate) async fn sync_deck_mulligan(
    deck_id: String,
    include_coin_splits: Option<bool>,
    rank_bracket: Option<String>,
    app: AppHandle,
) -> Result<Vec<MulliganGuide>, String> {
    meta_browser::sync_deck_mulligan(
        &app,
        &deck_id,
        include_coin_splits.unwrap_or(true),
        rank_bracket,
    )
    .await
}

#[tauri::command]
pub(crate) async fn set_mulligan_rank(
    rank_bracket: String,
    state: State<'_, AppState>,
    app: AppHandle,
) -> Result<AppSettings, String> {
    let normalized = meta_browser::normalize_mulligan_rank(&rank_bracket).to_string();
    let updated = {
        let mut s = state.settings.lock().unwrap();
        let mut next = s.clone();
        next.mulligan_rank = normalized;
        state
            .storage
            .lock()
            .unwrap()
            .commit_settings(&mut s, next)?
    };
    let _ = app.emit("overlay-settings-updated", &updated);
    Ok(updated)
}

#[tauri::command]
pub(crate) async fn lookup_mulligan_guide(
    deck_id: String,
    format_override: Option<u32>,
    rank_bracket: Option<String>,
    coin_mode: Option<String>,
    opponent_class: Option<String>,
    app: AppHandle,
) -> Result<MulliganLookupResult, String> {
    meta_browser::lookup_mulligan_guide_for_deck(
        &app,
        &deck_id,
        format_override,
        rank_bracket,
        coin_mode.as_deref().unwrap_or("all"),
        opponent_class.as_deref().unwrap_or("ALL"),
    )
    .await
}

#[tauri::command]
pub(crate) async fn list_deck_mulligan_guides(
    deck_id: String,
    rank_bracket: Option<String>,
    state: State<'_, AppState>,
) -> Result<Vec<MulliganGuide>, String> {
    let cards = state.card_db.read().await;
    let storage = state.storage.lock().unwrap();
    let Some(deck) = storage.get_deck(&deck_id)? else {
        return Ok(Vec::new());
    };
    let rank_filter = rank_bracket
        .as_deref()
        .map(meta_browser::normalize_mulligan_rank);
    let mut out = Vec::new();
    if let Some(ref did) = deck.hsguru_deck_id {
        out.extend(storage.list_mulligan_guides_for_source(
            &format!("deck:{}", did),
            deck.format,
            rank_filter,
        )?);
    }
    if out.is_empty() {
        if let Some(ref arch) = deck.hsguru_archetype {
            out.extend(storage.list_mulligan_guides_for_source(
                &format!("arch:{}", arch),
                deck.format,
                rank_filter,
            )?);
        }
    }
    for guide in &mut out {
        guide.cards.retain(|row| {
            let info = cards.get_by_dbf(row.dbf_id);
            !models::is_coin_card(info.map_or(row.card_id.as_str(), |c| &c.card_id), info)
        });
    }
    Ok(out)
}
