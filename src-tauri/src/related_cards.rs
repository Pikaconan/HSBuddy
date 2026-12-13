use crate::card_db::CardDb;
use crate::models::{CardInfo, Deck};
use std::collections::HashSet;

/// Curated explicit related-card mappings for cards whose tokens/choices
/// do not share the same card_id prefix (e.g. Class Gifts, Ysera Dream cards, iconic Legendaries).
fn explicit_related_ids(card_id: &str) -> &'static [&'static str] {
    match card_id {
        // Class Gift cards (Whizbang's Workshop anniversary Gifts)
        "GIFT_01" => &["CS2_023", "CS2_024", "CS2_029"], // Jaina's Gift -> Frostbolt, Arcane Intellect, Fireball
        "GIFT_02" => &["EX1_259", "EX1_246", "CS2_046"], // Thrall's Gift -> Lightning Storm, Hex, Bloodlust
        "GIFT_03" => &["CS2_108", "EX1_407", "EX1_400"], // Garrosh's Gift -> Execute, Brawl, Shield Block
        "GIFT_04" => &["CS2_009", "EX1_169", "CS2_012"], // Malfurion's Gift -> Wild Growth, Feral Rage, Swipe
        "GIFT_05" => &["EX1_539", "DS1_184", "EX1_538"], // Rexxar's Gift -> Quick Shot / Kill Command / Deadly Shot
        "GIFT_06" => &["CS2_093", "EX1_619", "CS2_092"], // Uther's Gift -> Consecration, Equality, Blessing of Kings
        "GIFT_07" => &["CS1_130", "EX1_622", "CS1_112"], // Anduin's Gift -> Power Word: Shield, Shadow Word: Death, Mind Control
        "GIFT_08" => &["CS2_074", "CS2_073", "EX1_129"], // Valeera's Gift -> Deadly Poison, Fan of Knives, Backstab
        "GIFT_09" => &["CS2_062", "EX1_302", "EX1_312"], // Gul'dan's Gift -> Mortal Coil, Hellfire, Twisting Nether
        "GIFT_10" => &["BT_490", "BT_351", "BT_801"],    // Illidan's Gift -> Fel Barrage / Chaos Strike / Eye Beam
        "GIFT_11" => &["RLK_042", "RLK_025", "RLK_015"], // Arthas's Gift -> Howling Blast, Frost Strike, Death Strike
        // Ysera (Classic / Core) -> 5 Dream Cards
        "EX1_572" | "CORE_EX1_572" => &["DREAM_01", "DREAM_02", "DREAM_03", "DREAM_04", "DREAM_05"],
        // The Lich King -> Death Knight cards (subset)
        "ICC_314" => &["ICC_314t1", "ICC_314t2", "ICC_314t3", "ICC_314t4"],
        // Headless Horseman -> Head token
        "TOY_829" => &["TOY_829t", "TOY_829t2"],
        // Gorgonzormu -> Delicious Cheese
        "VAC_955" => &["VAC_955t"],
        // Marin the Manager -> 4 Fantastic Treasures
        "VAC_702" => &["LOOTA_842", "LOOTA_822", "LOOTA_833", "LOOTA_820"],
        // Ignis, the Eternal Flame -> 1/5/10-cost weapons
        "TTN_751" => &["TTN_751t", "TTN_751t2", "TTN_751t3"],
        // Symphony of Sins -> Movements
        "ETC_085" => &["ETC_085t", "ETC_085t2", "ETC_085t3", "ETC_085t4"],
        // Savannah Highmane -> Hyena
        "EX1_534" | "CORE_EX1_534" => &["EX1_534t"],
        _ => &[],
    }
}

/// Resolve related / derivative / sideboard cards for a given `card_id`.
/// Priority:
/// 1. Active deck sideboard cards if this card is a sideboard owner (e.g. E.T.C., Zilliax Deluxe 3000)
/// 2. Curated explicit mapping table (Gifts, Ysera, Marin, etc.)
/// 3. Automatic HearthstoneJSON prefix matching (e.g. `XXX_001` -> `XXX_001t` / `XXX_001a` / `XXX_001b`)
pub fn resolve_related_cards(
    card_id: &str,
    card_db: &CardDb,
    active_deck: Option<&Deck>,
) -> Vec<CardInfo> {
    if card_id.is_empty() {
        return Vec::new();
    }

    let mut out: Vec<CardInfo> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    seen.insert(card_id.to_string());

    // Strategy C: Active deck sideboard entries owned by this card
    if let (Some(deck), Some(owner_info)) = (active_deck, card_db.get_by_id(card_id)) {
        for entry in &deck.cards {
            if entry.sideboard_owner == Some(owner_info.dbf_id) {
                if let Some(sb_card) = card_db.get_by_dbf(entry.dbf_id) {
                    if seen.insert(sb_card.card_id.clone()) {
                        out.push(sb_card.clone());
                    }
                }
            }
        }
        if !out.is_empty() {
            return out;
        }
    }

    // Strategy B: Explicit curated mapping table
    for &rel_id in explicit_related_ids(card_id) {
        if let Some(info) = card_db.get_by_id(rel_id) {
            if seen.insert(info.card_id.clone()) {
                out.push(info.clone());
            }
        } else if let Some(core_info) = card_db.get_by_id(&format!("CORE_{}", rel_id)) {
            if seen.insert(core_info.card_id.clone()) {
                out.push(core_info.clone());
            }
        }
    }

    // Strategy A: Automatic prefix lookup in CardDb
    // Also strip leading `CORE_` when looking up base tokens if needed
    let mut prefixes = vec![card_id];
    if let Some(stripped) = card_id.strip_prefix("CORE_") {
        prefixes.push(stripped);
    }
    for prefix in prefixes {
        for info in card_db.find_related_by_prefix(prefix) {
            // Avoid duplicate hero/dummy internal placeholders with empty names
            if info.name.trim().is_empty() {
                continue;
            }
            if seen.insert(info.card_id.clone()) {
                out.push(info.clone());
                if out.len() >= 6 {
                    break;
                }
            }
        }
        if out.len() >= 6 {
            break;
        }
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::DeckCardEntry;
    use std::path::PathBuf;

    #[test]
    fn test_related_cards_prefix_and_sideboard() {
        let db = CardDb::new(PathBuf::from("target/test_cache_rel"), "zhCN");

        // Prefix match: Fire Fly (UNG_020) -> Flame Elemental (UNG_020t1)
        let rel = resolve_related_cards("UNG_020", &db, None);
        assert!(rel.iter().any(|c| c.card_id == "UNG_020t1"));

        // Sideboard match: E.T.C. (ETC_080, dbf 90749) with Fireball (315) & Frostbolt (662) in sideboard
        let deck = Deck {
            id: "d-etc".to_string(),
            name: "ETC测试".to_string(),
            hero_class: "MAGE".to_string(),
            format: 2,
            deck_code: "AAEC".to_string(),
            cards: vec![
                DeckCardEntry { dbf_id: 90749, count: 1, sideboard_owner: None },
                DeckCardEntry { dbf_id: 315, count: 1, sideboard_owner: Some(90749) },
                DeckCardEntry { dbf_id: 662, count: 1, sideboard_owner: Some(90749) },
            ],
            created_at: 0,
            updated_at: 0,
            hsguru_deck_id: None,
            hsguru_archetype: None,
        };
        let etc_rel = resolve_related_cards("ETC_080", &db, Some(&deck));
        assert_eq!(etc_rel.len(), 2);
        assert!(etc_rel.iter().any(|c| c.card_id == "CORE_CS2_029"));
        assert!(etc_rel.iter().any(|c| c.card_id == "CORE_CS2_024"));
    }
}
