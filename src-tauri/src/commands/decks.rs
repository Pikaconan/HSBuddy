use crate::deck_support::build_decoded_preview;
use crate::models::{Deck, DecodedDeckPreview, ResolvedDeckCard};
use crate::AppState;
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter, State};
use uuid::Uuid;

#[tauri::command]
pub(crate) async fn decode_deck_preview(
    raw_text: String,
    state: State<'_, AppState>,
) -> Result<DecodedDeckPreview, String> {
    let db = state.card_db.read().await;
    build_decoded_preview(&raw_text, &db)
}

#[tauri::command]
pub(crate) async fn import_deck(
    raw_text: String,
    custom_name: Option<String>,
    state: State<'_, AppState>,
    app: AppHandle,
) -> Result<Deck, String> {
    let preview = {
        let db = state.card_db.read().await;
        build_decoded_preview(&raw_text, &db)?
    };
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let name = custom_name
        .map(|n| n.trim().to_string())
        .filter(|n| !n.is_empty())
        .unwrap_or(preview.suggested_name);

    let deck = Deck {
        id: Uuid::new_v4().to_string(),
        name,
        hero_class: preview.hero_class,
        format: preview.format,
        deck_code: preview.deck_code,
        cards: preview.cards,
        created_at: now,
        updated_at: now,
        hsguru_deck_id: None,
        hsguru_archetype: None,
    };

    state.storage.lock().unwrap().upsert_deck(&deck)?;
    let _ = app.emit("decks-updated", ());
    Ok(deck)
}

#[tauri::command]
pub(crate) async fn list_decks(state: State<'_, AppState>) -> Result<Vec<Deck>, String> {
    state.storage.lock().unwrap().list_decks()
}

#[tauri::command]
pub(crate) async fn resolve_deck_cards(
    deck_id: String,
    state: State<'_, AppState>,
) -> Result<Vec<ResolvedDeckCard>, String> {
    let deck = state
        .storage
        .lock()
        .unwrap()
        .get_deck(&deck_id)?
        .ok_or_else(|| "卡组不存在".to_string())?;
    let db = state.card_db.read().await;
    let mut cards: Vec<ResolvedDeckCard> = deck
        .cards
        .iter()
        .filter(|c| c.sideboard_owner.is_none())
        .map(|entry| {
            let info = db.get_by_dbf(entry.dbf_id);
            let card_id = info
                .map(|c| c.card_id.clone())
                .unwrap_or_else(|| format!("DBF_{}", entry.dbf_id));
            ResolvedDeckCard::from_card_info(
                entry.dbf_id,
                card_id,
                format!("卡牌 #{}", entry.dbf_id),
                info,
                entry.count,
                entry.count as i32,
                false,
            )
        })
        .collect();
    cards.sort_by(|a, b| a.cost.cmp(&b.cost).then_with(|| a.name.cmp(&b.name)));
    Ok(cards)
}

#[tauri::command]
pub(crate) async fn delete_deck(
    id: String,
    state: State<'_, AppState>,
    app: AppHandle,
) -> Result<(), String> {
    let (cleared_active, updated_settings) = {
        let mut settings = state.settings.lock().unwrap();
        let mut gs = state.game_state.lock().unwrap();
        let cleared = gs.active_deck.as_ref().map(|d| d.id.as_str()) == Some(&id);
        if gs.in_game && cleared {
            return Err("对局进行中不可删除当前正在追踪的卡组".to_string());
        }
        let storage = state.storage.lock().unwrap();
        let clear_active = settings.active_deck_id.as_deref() == Some(&id) || cleared;
        let updated = if clear_active || settings.favorite_deck_ids.contains(&id) {
            storage.delete_deck_with_preferences(&id, &mut settings, clear_active)?;
            Some(settings.clone())
        } else {
            storage.delete_deck(&id)?;
            None
        };
        if cleared {
            gs.set_active_deck(None);
        }
        (cleared, updated)
    };
    if let Some(s) = updated_settings {
        let _ = app.emit("overlay-settings-updated", &s);
    }
    if cleared_active {
        let db = state.card_db.read().await;
        state.publish_game(&app, &db);
    }
    let _ = app.emit("decks-updated", ());
    // The foreign key moves historical matches to the unbound group on deletion.
    let _ = app.emit("matches-updated", ());
    Ok(())
}

#[tauri::command]
pub(crate) async fn set_active_deck(
    deck_id: Option<String>,
    state: State<'_, AppState>,
    app: AppHandle,
) -> Result<(), String> {
    let db = state.card_db.read().await;
    if !state.try_track(&app, &db, deck_id.as_deref())? {
        return Err("对局进行中不可修改追踪卡组，请等待本局结束后再切换".to_string());
    }
    Ok(())
}
