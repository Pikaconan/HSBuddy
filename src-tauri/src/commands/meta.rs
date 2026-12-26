use crate::models::{
    AppSettings, MetaActionToast, MetaManifestResponse, MetaSliceResponse,
    MulliganLookupResult,
};
use crate::{meta_browser, AppState};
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
