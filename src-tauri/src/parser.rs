use once_cell::sync::Lazy;
use regex::Regex;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PowerEvent {
    CreateGame {
        log_timestamp: Option<String>,
    },
    ResetGame,
    GameEntity {
        entity_id: i32,
    },
    PlayerEntity {
        entity_id: i32,
        player_id: i32,
    },
    PlayerNameMapping {
        player_id: i32,
        name: String,
    },
    GameType(String),
    FormatType(String),
    FullEntity {
        entity_id: i32,
        card_id: String,
    },
    ShowEntity {
        entity_id: i32,
        card_id: String,
    },
    HideEntity {
        entity_id: i32,
        tag: String,
        value: String,
    },
    EntityTag {
        tag: String,
        value: String,
    },
    TagChange {
        entity_raw: String,
        entity_id: Option<i32>,
        tag: String,
        value: String,
    },
    BlockStart {
        block_type: String,
        entity_id: Option<i32>,
        target_id: Option<i32>,
        effect_card_id: String,
    },
    BlockEnd,
    MetaData {
        meta: String,
        data: i32,
    },
    ShuffleDeck {
        player_id: i32,
    },
    ChangeEntity {
        entity_id: i32,
        card_id: String,
    },
    EntityChoicesStart {
        choice_id: i32,
        player_id: Option<i32>,
        player_name: Option<String>,
        choice_type: String,
        source_entity_id: Option<i32>,
        source_card_id: String,
    },
    EntityChoicesSource {
        entity_id: Option<i32>,
        card_id: String,
    },
    EntityChoiceOption {
        index: usize,
        entity_id: i32,
        card_id: String,
    },
    EntitiesChosen {
        choice_id: i32,
        player_id: Option<i32>,
    },
    EntityChosenItem {
        entity_id: i32,
        card_id: String,
        player_id: Option<i32>,
    },
    SubSpellStart {
        source_entity_id: Option<i32>,
    },
}

static RE_GAME_ENTITY: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"GameEntity EntityID=(\d+)").unwrap());
static RE_PLAYER_ENTITY: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"Player EntityID=(\d+) PlayerID=(\d+)").unwrap());
static RE_PLAYER_NAME: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"PlayerID=(\d+),\s*PlayerName=(.+)").unwrap());
static RE_GAME_TYPE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"\bGameType=([A-Za-z0-9_]+)").unwrap());
static RE_FORMAT_TYPE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"\bFormatType=([A-Za-z0-9_]+)").unwrap());
static RE_FULL_ENTITY_CREATING: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"FULL_ENTITY - Creating ID=(\d+) CardID=([^\s]*)").unwrap());
static RE_FULL_ENTITY_UPDATING: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"FULL_ENTITY - Updating \[.*?id=(\d+).*?\] CardID=([^\s]*)").unwrap());
static RE_SHOW_ENTITY_BRACKET: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"SHOW_ENTITY - Updating Entity=\[.*?id=(\d+).*?\] CardID=([^\s]*)").unwrap());
static RE_SHOW_ENTITY_ID: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"SHOW_ENTITY - Updating Entity=(\d+) CardID=([^\s]*)").unwrap());
static RE_HIDE_ENTITY_BRACKET: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"HIDE_ENTITY - Entity=\[.*?id=(\d+).*?\] tag=(\S+) value=(\S+)").unwrap());
static RE_HIDE_ENTITY_ID: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"HIDE_ENTITY - Entity=(\d+) tag=(\S+) value=(\S+)").unwrap());
static RE_TAG_CHANGE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"TAG_CHANGE Entity=(.+?) tag=(\S+) value=(\S+)").unwrap());
static RE_BRACKET_ID: Lazy<Regex> = Lazy::new(|| Regex::new(r"\bid=(\d+)\b").unwrap());
static RE_ENTITY_TAG: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"^\s*tag=(\S+)\s+value=(\S+)").unwrap());
static RE_BLOCK_START: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"BLOCK_START BlockType=(\S+)\s+Entity=(.+?)\s+EffectCardId=([^\s]*)").unwrap()
});
static RE_BLOCK_TARGET: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"\bTarget=(\[[^\]]+\]|\d+)").unwrap());
static RE_META_DATA: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"META_DATA - Meta=(\S+)\s+Data=(-?\d+)").unwrap());
static RE_SHUFFLE_DECK: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"SHUFFLE_DECK\s+PlayerID=(\d+)").unwrap());
static RE_CHANGE_ENTITY_BRACKET: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"CHANGE_ENTITY - Updating Entity=\[.*?id=(\d+).*?\] CardID=([^\s]*)").unwrap()
});
static RE_CHANGE_ENTITY_ID: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"CHANGE_ENTITY - Updating Entity=(\d+) CardID=([^\s]*)").unwrap());
static RE_CHOICES_START: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"id=(\d+)\s+Player=(.+?)\s+TaskList=\d+\s+ChoiceType=(\S+)").unwrap()
});
static RE_CHOICES_SOURCE_BRACKET: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"Source=\[([^\]]+)\]").unwrap());
static RE_CHOICES_SOURCE_ID: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"Source=(\d+)\b").unwrap());
static RE_CHOICE_OPTION_BRACKET: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"Entities\[(\d+)\]=\[([^\]]+)\]").unwrap());
static RE_CHOICE_OPTION_ID: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"Entities\[(\d+)\]=(\d+)\b").unwrap());
static RE_BRACKET_CARD_ID: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"\bcardId=([^\s\]]*)").unwrap());
static RE_ENTITIES_CHOSEN: Lazy<Regex> = Lazy::new(|| Regex::new(r"\bid=(\d+)").unwrap());
static RE_PLAYER_ID_INLINE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"\bPlayerID=(\d+)").unwrap());
static RE_BRACKET_PLAYER: Lazy<Regex> = Lazy::new(|| Regex::new(r"\bplayer=(\d+)\b").unwrap());
static RE_CHOSEN_ITEM_BRACKET: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?:Entities|m_chosenEntities)\[\d+\]=\[([^\]]+)\]").unwrap());
static RE_CHOSEN_ITEM_ID: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?:Entities|m_chosenEntities)\[\d+\]=(\d+)\b").unwrap());
static RE_SUB_SPELL_SOURCE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"SUB_SPELL_START\b.*?\bSource=(\[[^\]]+\]|\d+)").unwrap());

fn extract_bracket_card_id(inner: &str) -> String {
    RE_BRACKET_CARD_ID
        .captures(inner)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().trim().to_string())
        .unwrap_or_default()
}

fn extract_entity_id(raw: &str) -> Option<i32> {
    let trimmed = raw.trim();
    if let Ok(id) = trimmed.parse::<i32>() {
        return Some(id);
    }
    if let Some(cap) = RE_BRACKET_ID.captures(trimmed) {
        return cap.get(1)?.as_str().parse::<i32>().ok();
    }
    None
}

/// Extract the raw wall-clock timestamp token (`HH:MM:SS.fffffff`) from a Hearthstone log line.
pub fn parse_log_timestamp_token(line: &str) -> Option<String> {
    let trimmed = line.trim_start();
    let bytes = trimmed.as_bytes();
    if bytes.len() < 10 || bytes[1] != b' ' {
        return None;
    }
    let rest = &trimmed[2..];
    let ts_token = rest.split_whitespace().next()?;
    let mut parts = ts_token.split(':');
    let h: f64 = parts.next()?.parse().ok()?;
    let m: f64 = parts.next()?.parse().ok()?;
    let s: f64 = parts.next()?.parse().ok()?;
    if parts.next().is_some()
        || !(0.0..24.0).contains(&h)
        || !(0.0..60.0).contains(&m)
        || !(0.0..60.0).contains(&s)
    {
        return None;
    }
    Some(ts_token.to_string())
}

/// Parse Hearthstone log line wall-clock prefix (`D HH:MM:SS.fffffff ...`) into seconds since midnight.
pub fn parse_log_timestamp_secs(line: &str) -> Option<f64> {
    let trimmed = line.trim_start();
    let bytes = trimmed.as_bytes();
    if bytes.len() < 10 || bytes[1] != b' ' {
        return None;
    }
    let rest = &trimmed[2..];
    let ts_token = rest.split_whitespace().next()?;
    let mut parts = ts_token.split(':');
    let h: f64 = parts.next()?.parse().ok()?;
    let m: f64 = parts.next()?.parse().ok()?;
    let s: f64 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || !(0.0..24.0).contains(&h) || !(0.0..60.0).contains(&m) || !(0.0..60.0).contains(&s) {
        return None;
    }
    Some(h * 3600.0 + m * 60.0 + s)
}

pub fn parse_power_line(line: &str) -> Option<PowerEvent> {
    // Handle PlayerName, GameType & FormatType from GameState.DebugPrintGame()
    if line.contains("GameState.DebugPrintGame()") {
        if let Some(cap) = RE_PLAYER_NAME.captures(line) {
            let player_id = cap.get(1)?.as_str().parse::<i32>().ok()?;
            let name = cap.get(2)?.as_str().trim().to_string();
            return Some(PowerEvent::PlayerNameMapping { player_id, name });
        }
        if let Some(cap) = RE_GAME_TYPE.captures(line) {
            return Some(PowerEvent::GameType(cap.get(1)?.as_str().to_uppercase()));
        }
        if let Some(cap) = RE_FORMAT_TYPE.captures(line) {
            return Some(PowerEvent::FormatType(cap.get(1)?.as_str().to_uppercase()));
        }
        return None;
    }

    // Strictly ignore PowerTaskList duplicates
    if line.contains("PowerTaskList.") {
        return None;
    }

    // Handle GameState.DebugPrintEntityChoices()
    if let Some(idx) = line.find("GameState.DebugPrintEntityChoices() -") {
        let payload = line[idx + "GameState.DebugPrintEntityChoices() -".len()..].trim();
        if let Some(cap) = RE_CHOICES_START.captures(payload) {
            let choice_id = cap.get(1)?.as_str().parse::<i32>().ok()?;
            let player_raw = cap.get(2)?.as_str().trim().to_string();
            let player_id = player_raw.parse::<i32>().ok();
            let player_name = if player_id.is_none() && !player_raw.is_empty() {
                Some(player_raw)
            } else {
                None
            };
            let choice_type = cap.get(3)?.as_str().to_uppercase();
            let (source_entity_id, source_card_id) =
                if let Some(sc) = RE_CHOICES_SOURCE_BRACKET.captures(payload) {
                    let inner = sc.get(1).map(|m| m.as_str()).unwrap_or("");
                    (extract_entity_id(inner), extract_bracket_card_id(inner))
                } else if let Some(sc) = RE_CHOICES_SOURCE_ID.captures(payload) {
                    (sc.get(1).and_then(|m| m.as_str().parse::<i32>().ok()), String::new())
                } else {
                    (None, String::new())
                };
            return Some(PowerEvent::EntityChoicesStart {
                choice_id,
                player_id,
                player_name,
                choice_type,
                source_entity_id,
                source_card_id,
            });
        }
        if let Some(cap) = RE_CHOICES_SOURCE_BRACKET.captures(payload) {
            let inner = cap.get(1)?.as_str();
            return Some(PowerEvent::EntityChoicesSource {
                entity_id: extract_entity_id(inner),
                card_id: extract_bracket_card_id(inner),
            });
        }
        if let Some(cap) = RE_CHOICES_SOURCE_ID.captures(payload) {
            let eid = cap.get(1)?.as_str().parse::<i32>().ok();
            return Some(PowerEvent::EntityChoicesSource {
                entity_id: eid,
                card_id: String::new(),
            });
        }
        if let Some(cap) = RE_CHOICE_OPTION_BRACKET.captures(payload) {
            let index = cap.get(1)?.as_str().parse::<usize>().ok()?;
            let inner = cap.get(2)?.as_str();
            let entity_id = extract_entity_id(inner)?;
            let card_id = extract_bracket_card_id(inner);
            return Some(PowerEvent::EntityChoiceOption {
                index,
                entity_id,
                card_id,
            });
        }
        if let Some(cap) = RE_CHOICE_OPTION_ID.captures(payload) {
            let index = cap.get(1)?.as_str().parse::<usize>().ok()?;
            let entity_id = cap.get(2)?.as_str().parse::<i32>().ok()?;
            return Some(PowerEvent::EntityChoiceOption {
                index,
                entity_id,
                card_id: String::new(),
            });
        }
        return None;
    }

    // Handle GameState.DebugPrintEntitiesChosen() / GameState.SendChoices()
    if line.contains("GameState.DebugPrintEntitiesChosen()")
        || line.contains("GameState.SendChoices()")
    {
        // First check for individual chosen entity lines: `Entities[0]=[entityName=... id=101 ... cardId=... player=1]`
        if let Some(cap) = RE_CHOSEN_ITEM_BRACKET.captures(line) {
            let inner = cap.get(1)?.as_str();
            let entity_id = extract_entity_id(inner)?;
            let card_id = extract_bracket_card_id(inner);
            let player_id = RE_BRACKET_PLAYER
                .captures(inner)
                .and_then(|c| c.get(1))
                .and_then(|m| m.as_str().parse::<i32>().ok());
            return Some(PowerEvent::EntityChosenItem {
                entity_id,
                card_id,
                player_id,
            });
        }
        if let Some(cap) = RE_CHOSEN_ITEM_ID.captures(line) {
            let entity_id = cap.get(1)?.as_str().parse::<i32>().ok()?;
            return Some(PowerEvent::EntityChosenItem {
                entity_id,
                card_id: String::new(),
                player_id: None,
            });
        }
        if let Some(cap) = RE_ENTITIES_CHOSEN.captures(line) {
            let choice_id = cap.get(1)?.as_str().parse::<i32>().ok()?;
            let player_id = RE_PLAYER_ID_INLINE
                .captures(line)
                .and_then(|c| c.get(1))
                .and_then(|m| m.as_str().parse::<i32>().ok());
            return Some(PowerEvent::EntitiesChosen {
                choice_id,
                player_id,
            });
        }
        return None;
    }

    // Only parse GameState.DebugPrintPower() lines (ignore PowerTaskList duplicates)
    let payload = if let Some(idx) = line.find("GameState.DebugPrintPower() -") {
        &line[idx + "GameState.DebugPrintPower() -".len()..]
    } else if line.contains(" - ") {
        // Support simplified synthetic replay lines without full prefix
        line
    } else {
        return None;
    };

    let trimmed = payload.trim();
    if trimmed.is_empty() {
        return None;
    }

    if trimmed == "CREATE_GAME" {
        return Some(PowerEvent::CreateGame {
            log_timestamp: parse_log_timestamp_token(line),
        });
    }

    if trimmed == "RESET_GAME" {
        return Some(PowerEvent::ResetGame);
    }

    if trimmed == "BLOCK_END" {
        return Some(PowerEvent::BlockEnd);
    }

    if let Some(cap) = RE_GAME_ENTITY.captures(trimmed) {
        let entity_id = cap.get(1)?.as_str().parse::<i32>().ok()?;
        return Some(PowerEvent::GameEntity { entity_id });
    }

    if let Some(cap) = RE_PLAYER_ENTITY.captures(trimmed) {
        let entity_id = cap.get(1)?.as_str().parse::<i32>().ok()?;
        let player_id = cap.get(2)?.as_str().parse::<i32>().ok()?;
        return Some(PowerEvent::PlayerEntity {
            entity_id,
            player_id,
        });
    }

    if let Some(cap) = RE_FULL_ENTITY_CREATING
        .captures(trimmed)
        .or_else(|| RE_FULL_ENTITY_UPDATING.captures(trimmed))
    {
        let entity_id = cap.get(1)?.as_str().parse::<i32>().ok()?;
        let card_id = cap.get(2).map(|m| m.as_str().to_string()).unwrap_or_default();
        return Some(PowerEvent::FullEntity { entity_id, card_id });
    }

    if let Some(cap) = RE_SHOW_ENTITY_BRACKET
        .captures(trimmed)
        .or_else(|| RE_SHOW_ENTITY_ID.captures(trimmed))
    {
        let entity_id = cap.get(1)?.as_str().parse::<i32>().ok()?;
        let card_id = cap.get(2).map(|m| m.as_str().to_string()).unwrap_or_default();
        return Some(PowerEvent::ShowEntity { entity_id, card_id });
    }

    if let Some(cap) = RE_HIDE_ENTITY_BRACKET
        .captures(trimmed)
        .or_else(|| RE_HIDE_ENTITY_ID.captures(trimmed))
    {
        let entity_id = cap.get(1)?.as_str().parse::<i32>().ok()?;
        let tag = cap.get(2)?.as_str().to_string();
        let value = cap.get(3)?.as_str().to_string();
        return Some(PowerEvent::HideEntity {
            entity_id,
            tag,
            value,
        });
    }

    if let Some(cap) = RE_TAG_CHANGE.captures(trimmed) {
        let entity_raw = cap.get(1)?.as_str().trim().to_string();
        let entity_id = extract_entity_id(&entity_raw);
        let tag = cap.get(2)?.as_str().to_string();
        let value = cap.get(3)?.as_str().to_string();
        return Some(PowerEvent::TagChange {
            entity_raw,
            entity_id,
            tag,
            value,
        });
    }

    if let Some(cap) = RE_BLOCK_START.captures(trimmed) {
        let block_type = cap.get(1)?.as_str().to_string();
        let entity_id = cap.get(2).and_then(|m| extract_entity_id(m.as_str()));
        let raw_effect = cap
            .get(3)
            .map(|m| m.as_str().trim())
            .unwrap_or("");
        let effect_card_id = if raw_effect.starts_with("System.") {
            String::new()
        } else {
            raw_effect.to_string()
        };
        let target_id = RE_BLOCK_TARGET
            .captures(trimmed)
            .and_then(|tc| tc.get(1))
            .and_then(|m| extract_entity_id(m.as_str()));
        return Some(PowerEvent::BlockStart {
            block_type,
            entity_id,
            target_id,
            effect_card_id,
        });
    }

    if let Some(cap) = RE_SUB_SPELL_SOURCE.captures(trimmed) {
        let source_entity_id = cap.get(1).and_then(|m| extract_entity_id(m.as_str()));
        return Some(PowerEvent::SubSpellStart { source_entity_id });
    }

    if let Some(cap) = RE_META_DATA.captures(trimmed) {
        let meta = cap.get(1)?.as_str().to_string();
        let data = cap.get(2)?.as_str().parse::<i32>().ok()?;
        return Some(PowerEvent::MetaData { meta, data });
    }

    if let Some(cap) = RE_SHUFFLE_DECK.captures(trimmed) {
        let player_id = cap.get(1)?.as_str().parse::<i32>().ok()?;
        return Some(PowerEvent::ShuffleDeck { player_id });
    }

    if let Some(cap) = RE_CHANGE_ENTITY_BRACKET
        .captures(trimmed)
        .or_else(|| RE_CHANGE_ENTITY_ID.captures(trimmed))
    {
        let entity_id = cap.get(1)?.as_str().parse::<i32>().ok()?;
        let card_id = cap
            .get(2)
            .map(|m| m.as_str().to_string())
            .unwrap_or_default();
        return Some(PowerEvent::ChangeEntity { entity_id, card_id });
    }

    if let Some(cap) = RE_ENTITY_TAG.captures(trimmed) {
        let tag = cap.get(1)?.as_str().to_string();
        let value = cap.get(2)?.as_str().to_string();
        return Some(PowerEvent::EntityTag { tag, value });
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_core_power_events() {
        let line1 = "D 20:10:01.1234567 GameState.DebugPrintPower() - CREATE_GAME";
        assert_eq!(
            parse_power_line(line1),
            Some(PowerEvent::CreateGame {
                log_timestamp: Some("20:10:01.1234567".to_string())
            })
        );

        let line2 = "D 20:10:01.1234567 GameState.DebugPrintPower() -     FULL_ENTITY - Creating ID=14 CardID=CORE_CS2_029";
        assert_eq!(
            parse_power_line(line2),
            Some(PowerEvent::FullEntity {
                entity_id: 14,
                card_id: "CORE_CS2_029".to_string()
            })
        );

        let line3 = "D 20:10:05.1234567 GameState.DebugPrintPower() - TAG_CHANGE Entity=[entityName=火球术 id=14 zone=HAND zonePos=2 cardId=CORE_CS2_029 player=1] tag=ZONE value=PLAY";
        assert_eq!(
            parse_power_line(line3),
            Some(PowerEvent::TagChange {
                entity_raw: "[entityName=火球术 id=14 zone=HAND zonePos=2 cardId=CORE_CS2_029 player=1]".to_string(),
                entity_id: Some(14),
                tag: "ZONE".to_string(),
                value: "PLAY".to_string()
            })
        );

        let line4 = "D 20:10:06.1234567 GameState.DebugPrintPower() - BLOCK_START BlockType=ATTACK Entity=[entityName=法力浮龙 id=20 zone=PLAY zonePos=1 cardId=CORE_NEW1_012 player=1] EffectCardId=System.Collections.Generic.List`1[System.String] EffectIndex=0 Target=[entityName=雷克萨 id=66 zone=PLAY zonePos=0 cardId=HERO_05 player=2] SubOption=-1";
        assert_eq!(
            parse_power_line(line4),
            Some(PowerEvent::BlockStart {
                block_type: "ATTACK".to_string(),
                entity_id: Some(20),
                target_id: Some(66),
                effect_card_id: String::new(),
            })
        );

        // Ignore PowerTaskList duplicates
        let dup = "D 20:10:01.1234567 PowerTaskList.DebugPrintPower() - CREATE_GAME";
        assert_eq!(parse_power_line(dup), None);

        // Parse GameType & FormatType from DebugPrintGame
        let gt = "D 20:10:01.1234567 GameState.DebugPrintGame() - GameType=GT_CASUAL";
        assert_eq!(
            parse_power_line(gt),
            Some(PowerEvent::GameType("GT_CASUAL".to_string()))
        );
        let ft = "D 20:10:01.1234567 GameState.DebugPrintGame() - FormatType=FT_WILD";
        assert_eq!(
            parse_power_line(ft),
            Some(PowerEvent::FormatType("FT_WILD".to_string()))
        );
    }

    #[test]
    fn test_parse_shuffle_change_and_entity_choices() {
        let shuf = "D 20:11:00.000 GameState.DebugPrintPower() -     SHUFFLE_DECK PlayerID=1";
        assert_eq!(
            parse_power_line(shuf),
            Some(PowerEvent::ShuffleDeck { player_id: 1 })
        );

        let chg = "D 20:11:01.000 GameState.DebugPrintPower() -     CHANGE_ENTITY - Updating Entity=[entityName=变色龙 id=33 zone=HAND zonePos=2 cardId=GIL_142 player=2] CardID=CORE_CS2_029";
        assert_eq!(
            parse_power_line(chg),
            Some(PowerEvent::ChangeEntity {
                entity_id: 33,
                card_id: "CORE_CS2_029".to_string()
            })
        );

        let choice_start = "D 20:11:02.000 GameState.DebugPrintEntityChoices() - id=5 Player=HeroMage TaskList=42 ChoiceType=GENERAL CountMin=1 CountMax=1";
        assert_eq!(
            parse_power_line(choice_start),
            Some(PowerEvent::EntityChoicesStart {
                choice_id: 5,
                player_id: None,
                player_name: Some("HeroMage".to_string()),
                choice_type: "GENERAL".to_string(),
                source_entity_id: None,
                source_card_id: String::new(),
            })
        );

        let choice_src = "D 20:11:02.001 GameState.DebugPrintEntityChoices() -   Source=[entityName=魔杖窃贼 id=19 zone=PLAY zonePos=1 cardId=SCH_350 player=1]";
        assert_eq!(
            parse_power_line(choice_src),
            Some(PowerEvent::EntityChoicesSource {
                entity_id: Some(19),
                card_id: "SCH_350".to_string(),
            })
        );

        let choice_opt = "D 20:11:02.002 GameState.DebugPrintEntityChoices() -   Entities[0]=[entityName=火球术 id=77 zone=SETASIDE zonePos=0 cardId=CORE_CS2_029 player=1]";
        assert_eq!(
            parse_power_line(choice_opt),
            Some(PowerEvent::EntityChoiceOption {
                index: 0,
                entity_id: 77,
                card_id: "CORE_CS2_029".to_string(),
            })
        );

        let chosen = "D 20:11:05.000 GameState.DebugPrintEntitiesChosen() - id=5 Player=HeroMage EntitiesCount=1";
        assert_eq!(
            parse_power_line(chosen),
            Some(PowerEvent::EntitiesChosen {
                choice_id: 5,
                player_id: None,
            })
        );

        let send_choices = "D 20:11:05.001 GameState.SendChoices() - id=5 ChoiceType=GENERAL";
        assert_eq!(
            parse_power_line(send_choices),
            Some(PowerEvent::EntitiesChosen {
                choice_id: 5,
                player_id: None,
            })
        );

        // Ignore PowerTaskList choice duplicates
        let ptl = "D 20:11:02.000 PowerTaskList.DebugPrintEntityChoices() - id=5 Player=HeroMage TaskList=42 ChoiceType=GENERAL CountMin=1 CountMax=1";
        assert_eq!(parse_power_line(ptl), None);
    }
}
