use crate::models::{
    AppSettings, MetaActionToast, MetaArchetypesResponse, MetaManifestResponse, MetaSliceResponse,
    MulliganLookupResult,
};
use crate::{meta_browser, AppState};
use tauri::{AppHandle, Emitter, State};

// Mask only fixed endpoint fragments in structured data. Error masking would
// also rewrite legitimate links, punctuation and long card descriptions.
fn mask_endpoint(value: &mut String) {
    if let std::borrow::Cow::Owned(clean) =
        meta_browser::META_ENDPOINT.replace_all(value, "云端数据服务")
    {
        *value = clean;
    }
}

fn mask_cards(cards: &mut [crate::models::ResolvedDeckCard]) {
    for card in cards {
        for field in [
            &mut card.card_id,
            &mut card.name,
            &mut card.rarity,
            &mut card.card_class,
            &mut card.text,
        ] {
            mask_endpoint(field);
        }
        for field in card
            .spell_school
            .iter_mut()
            .chain(&mut card.races)
            .chain(&mut card.mechanics)
        {
            mask_endpoint(field);
        }
    }
}

// The UI compares source identity to discard stale responses. Keep the actual
// service endpoint in Rust, including when a developer override is active.
fn public_manifest(mut response: MetaManifestResponse) -> MetaManifestResponse {
    response.base_url = meta_browser::source_cache_key(&response.base_url);
    response.default_api_base_url.clear();
    response.error = response
        .error
        .as_deref()
        .map(meta_browser::sanitize_meta_error_message);
    mask_endpoint(&mut response.logical_day_key);
    if let Some(manifest) = &mut response.manifest {
        mask_endpoint(&mut manifest.source);
        mask_endpoint(&mut manifest.day_key);
        if let Some(etag) = &mut manifest.archetypes_etag {
            mask_endpoint(etag);
        }
        // Drop unsafe identifiers instead of changing the key used for requests.
        manifest
            .slices
            .retain(|s| !meta_browser::META_ENDPOINT.is_match(&s.key));
        for slice in &mut manifest.slices {
            for field in [
                &mut slice.kind,
                &mut slice.rank,
                &mut slice.period,
                &mut slice.path,
            ] {
                mask_endpoint(field);
            }
            for field in slice.period_label.iter_mut().chain(&mut slice.etag) {
                mask_endpoint(field);
            }
        }
    }
    response
}

fn public_slice(mut response: MetaSliceResponse) -> MetaSliceResponse {
    response.base_url = meta_browser::source_cache_key(&response.base_url);
    response.source_url = None;
    response.error = response
        .error
        .as_deref()
        .map(meta_browser::sanitize_meta_error_message);
    for field in [
        &mut response.slice_key,
        &mut response.kind,
        &mut response.rank,
        &mut response.period,
        &mut response.logical_day_key,
    ] {
        mask_endpoint(field);
    }
    for field in response
        .period_label
        .iter_mut()
        .chain(&mut response.day_key)
    {
        mask_endpoint(field);
    }
    if let Some(decks) = &mut response.decks {
        decks.source_url.clear();
        decks
            .decks
            .retain(|deck| !meta_browser::META_ENDPOINT.is_match(&deck.deck_code));
        for deck in &mut decks.decks {
            for field in [
                &mut deck.id,
                &mut deck.name_zh,
                &mut deck.raw_name,
                &mut deck.hero_class,
            ] {
                mask_endpoint(field);
            }
            for field in deck
                .hsguru_archetype
                .iter_mut()
                .chain(&mut deck.hsguru_deck_id)
            {
                mask_endpoint(field);
            }
            // Never rewrite a navigation target or a deck code into a different one.
            if deck
                .deck_url
                .as_deref()
                .is_some_and(|url| meta_browser::META_ENDPOINT.is_match(url))
            {
                deck.deck_url = None;
            }
            mask_cards(&mut deck.cards);
            for group in &mut deck.sideboards {
                mask_endpoint(&mut group.owner_card_id);
                mask_endpoint(&mut group.owner_name);
                mask_cards(&mut group.cards);
            }
        }
    }
    response
}

fn public_archetypes(mut response: MetaArchetypesResponse) -> MetaArchetypesResponse {
    response.base_url = meta_browser::source_cache_key(&response.base_url);
    response.error = response
        .error
        .as_deref()
        .map(meta_browser::sanitize_meta_error_message);
    if let Some(etag) = &mut response.etag {
        mask_endpoint(etag);
    }
    response
        .names
        .retain(|key, _| !meta_browser::META_ENDPOINT.is_match(key));
    for value in response.names.values_mut() {
        mask_endpoint(value);
    }
    response
}

#[tauri::command]
pub(crate) async fn get_meta_cloud_manifest(
    app: AppHandle,
) -> Result<MetaManifestResponse, String> {
    Ok(public_manifest(
        meta_browser::get_meta_cloud_manifest(&app).await,
    ))
}

#[tauri::command]
pub(crate) async fn refresh_meta_cloud_manifest(
    app: AppHandle,
) -> Result<MetaManifestResponse, String> {
    Ok(public_manifest(
        meta_browser::refresh_meta_cloud_manifest(&app).await,
    ))
}

#[tauri::command]
pub(crate) async fn get_meta_cloud_slice(
    slice_key: String,
    app: AppHandle,
) -> Result<MetaSliceResponse, String> {
    Ok(public_slice(
        meta_browser::get_meta_cloud_slice(&app, &slice_key).await,
    ))
}

#[tauri::command]
pub(crate) async fn refresh_meta_cloud_slice(
    slice_key: String,
    app: AppHandle,
) -> Result<MetaSliceResponse, String> {
    Ok(public_slice(
        meta_browser::refresh_meta_cloud_slice(&app, &slice_key).await,
    ))
}

#[tauri::command]
pub(crate) async fn get_meta_cloud_archetypes(
    app: AppHandle,
) -> Result<MetaArchetypesResponse, String> {
    Ok(public_archetypes(
        meta_browser::get_meta_cloud_archetypes(&app).await,
    ))
}

#[tauri::command]
pub(crate) async fn refresh_meta_cloud_archetypes(
    app: AppHandle,
) -> Result<MetaArchetypesResponse, String> {
    Ok(public_archetypes(
        meta_browser::refresh_meta_cloud_archetypes(&app).await,
    ))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nested_cloud_fields_are_masked_without_changing_patch_names_or_deck_links() {
        use crate::models::{MetaCloudManifest, MetaCloudSlice, MetaDeckItem, MetaDecksSnapshot};
        let bad = "ERR_DATA.HEARTHLENS.CN";
        let link = "https://www.hsguru.com/deck/43673340";
        let mut manifest = MetaManifestResponse {
            manifest: Some(MetaCloudManifest {
                source: bad.into(),
                archetypes_etag: Some("ERR_DATA.HEARTHLENS.CN_ARCH".into()),
                slices: vec![MetaCloudSlice {
                    key: "standard_d5l_patch_decks".into(),
                    period_label: Some("ERR_HeArThLeNs-DaTa_X".into()),
                    etag: Some("ERR_DaTa.HeArThLeNs.Cn_X".into()),
                    ..Default::default()
                }],
                ..Default::default()
            }),
            error: Some(bad.into()),
            ..Default::default()
        };
        let mut deck: MetaDeckItem = serde_json::from_value(serde_json::json!({
            "id": bad, "deckCode": "AAE", "nameZh": bad, "rawName": "ERR_workers.dev_X",
            "heroClass": "MAGE", "format": 2, "dustCost": 0, "totalCards": 30,
            "manaCurve": [0,0,0,0,0,0,0,0], "hsguruArchetype": bad, "hsguruDeckId": bad,
            "deckUrl": "https://data.hearthlens.cn/deck",
            "cards": [{"dbfId": 1, "cardId": "a", "name": bad, "cost": 4, "rarity": "",
              "cardClass": "MAGE", "count": 2, "remaining": 2, "generated": false, "text": bad}]
        }))
        .unwrap();
        let mut decks = vec![deck.clone()];
        deck.deck_url = Some(link.into());
        decks.push(deck);
        let mut slice = MetaSliceResponse {
            period_label: Some(bad.into()),
            decks: Some(MetaDecksSnapshot {
                decks,
                ..Default::default()
            }),
            error: Some(bad.into()),
            ..Default::default()
        };
        let json = serde_json::json!([
            public_manifest(manifest.clone()),
            public_slice(slice.clone())
        ]);
        let serialized = json.to_string().to_ascii_lowercase();
        for token in ["data.hearthlens.cn", "hearthlens-data", "workers.dev"] {
            assert!(!serialized.contains(token));
        }
        assert!(json[1]["decks"]["decks"][0]["deckUrl"].is_null());
        assert_eq!(json[1]["decks"]["decks"][1]["deckUrl"], link);
        let clean = manifest.manifest.as_mut().unwrap();
        clean.source = "hsguru".into();
        clean.slices[0].period_label = Some("37.2.2".into());
        slice.period_label = Some("Arcane Seal Nerf".into());
        let json = serde_json::json!([public_manifest(manifest), public_slice(slice)]);
        assert_eq!(json[0]["manifest"]["source"], "hsguru");
        assert_eq!(json[0]["manifest"]["slices"][0]["periodLabel"], "37.2.2");
        assert_eq!(json[1]["periodLabel"], "Arcane Seal Nerf");
    }

    #[test]
    fn public_archetypes_hashes_source_and_masks_sensitive_tokens() {
        let mut names = std::collections::HashMap::new();
        names.insert("imbuemage".to_string(), "灌注法".to_string());
        names.insert(
            "bad_data.hearthlens.cn_key".to_string(),
            "敏感键应被移除".to_string(),
        );
        names.insert(
            "leak_value".to_string(),
            "来自 https://data.hearthlens.cn/v1/archetypes.json 与 workers.dev".to_string(),
        );
        let resp = public_archetypes(MetaArchetypesResponse {
            configured: true,
            base_url: "https://data.hearthlens.cn".into(),
            etag: Some("ERR_DATA.HEARTHLENS.CN_ETAG".into()),
            updated_at: Some(1_700_000_000),
            names,
            from_cache: true,
            not_modified: false,
            has_cache: true,
            error: Some("请求 https://hearthlens-data.example/v1/archetypes.json 失败".into()),
        });
        assert_eq!(resp.base_url, meta_browser::source_cache_key("https://data.hearthlens.cn"));
        assert!(!resp.names.contains_key("bad_data.hearthlens.cn_key"));
        assert_eq!(resp.names.get("imbuemage").map(String::as_str), Some("灌注法"));
        let serialized = serde_json::json!(resp).to_string().to_ascii_lowercase();
        for token in ["data.hearthlens.cn", "hearthlens-data", "workers.dev"] {
            assert!(!serialized.contains(token), "leaked {token}: {serialized}");
        }
    }

    #[test]
    fn cloud_ipc_preserves_source_identity_without_exposing_endpoints() {
        let base = "https://private.example.org";
        let manifest = public_manifest(MetaManifestResponse {
            base_url: base.into(),
            default_api_base_url: meta_browser::DEFAULT_META_API_BASE_URL.into(),
            ..Default::default()
        });
        let slice = public_slice(MetaSliceResponse {
            base_url: base.into(),
            source_url: Some(base.into()),
            decks: Some(crate::models::MetaDecksSnapshot {
                source_url: base.into(),
                ..Default::default()
            }),
            ..Default::default()
        });
        assert_eq!(slice.base_url, manifest.base_url);
        assert_ne!(
            slice.base_url,
            meta_browser::source_cache_key("https://other.example.org")
        );
        assert!(!serde_json::json!([manifest, slice])
            .to_string()
            .contains("https://"));
    }
}
