use crate::card_db::CardDb;
use crate::deck_code::{decode_deck_string, extract_deck_code, extract_deck_name_from_text};
use crate::models;
use crate::models::{class_display_zh, hero_dbf_to_class, DecodedDeckPreview, ResolvedDeckCard};

pub(crate) fn resolve_deck_hero_class(
    hero_dbf_id: u32,
    cards: &[models::DeckCardEntry],
    card_db: &CardDb,
) -> String {
    if let Some(info) = card_db.get_by_dbf(hero_dbf_id) {
        if !info.card_class.is_empty() && !info.card_class.eq_ignore_ascii_case("NEUTRAL") {
            return info.card_class.to_uppercase();
        }
    }
    let mapped = hero_dbf_to_class(hero_dbf_id);
    if mapped != "NEUTRAL" {
        return mapped.to_string();
    }
    for entry in cards {
        if let Some(info) = card_db.get_by_dbf(entry.dbf_id) {
            if !info.card_class.is_empty() && !info.card_class.eq_ignore_ascii_case("NEUTRAL") {
                return info.card_class.to_uppercase();
            }
        }
    }
    "NEUTRAL".to_string()
}

pub(crate) fn build_decoded_preview(
    raw_text: &str,
    card_db: &CardDb,
) -> Result<DecodedDeckPreview, String> {
    let code = extract_deck_code(raw_text)
        .ok_or_else(|| "未检测到有效的炉石卡组代码（需以 AAE 开头）".to_string())?;
    let decoded = decode_deck_string(&code)?;
    let hero_dbf_id = decoded.heroes.first().copied().unwrap_or(637);
    let hero_class = resolve_deck_hero_class(hero_dbf_id, &decoded.cards, card_db);

    let mut resolved_cards: Vec<ResolvedDeckCard> = decoded
        .cards
        .iter()
        .filter(|c| c.sideboard_owner.is_none())
        .map(|entry| {
            let info = card_db.get_by_dbf(entry.dbf_id);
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
    resolved_cards.sort_by(|a, b| a.cost.cmp(&b.cost).then_with(|| a.name.cmp(&b.name)));

    let total_cards: u32 = resolved_cards.iter().map(|c| c.count).sum();
    let suggested_name = extract_deck_name_from_text(raw_text).unwrap_or_else(|| {
        let mode = if decoded.format == 2 {
            "标准"
        } else {
            "狂野"
        };
        format!("{}{}", mode, class_display_zh(&hero_class))
    });

    Ok(DecodedDeckPreview {
        format: decoded.format,
        hero_dbf_id,
        hero_class,
        deck_code: code,
        cards: decoded.cards,
        resolved_cards,
        total_cards,
        suggested_name,
    })
}
