//! Read-only, privacy-safe projections of `GameState` for the BYOK AI advisor
//! and post-match review timeline. Real Battle.net nicknames are never read
//! here: every side is described only as 「我方」 / 「对手」.
use super::GameState;
use crate::card_db::CardDb;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiBoardUnit {
    pub name: String,
    pub stats: String,
    pub statuses: Vec<String>,
    pub effect: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiSideSummary {
    pub class_code: String,
    pub class_zh: String,
    pub hero: String,
    pub health: i32,
    pub max_health: i32,
    pub armor: i32,
    pub mana: i32,
    pub max_mana: i32,
    pub overload: i32,
    pub overload_owed: i32,
    pub hero_power: String,
    pub weapon: String,
    pub board: Vec<AiBoardUnit>,
    pub hand_count: i32,
    pub deck_count: i32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiHandCard {
    pub name: String,
    pub cost: i32,
    pub stats: String,
    pub text: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiOpponentHandCard {
    pub summary: String,
    pub turn_acquired: i32,
    pub revealed: Option<String>,
    pub creator: Option<String>,
    pub origin: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiLiveContext {
    pub format_label: String,
    pub phase_label: String,
    pub phase: String,
    pub turn: i32,
    pub went_first: bool,
    pub is_player_turn: bool,
    pub local_mulligan_done: bool,
    pub player: AiSideSummary,
    pub opponent: AiSideSummary,
    pub player_hand: Vec<AiHandCard>,
    pub opponent_hand: Vec<AiOpponentHandCard>,
    pub player_played: Vec<String>,
    pub opponent_played: Vec<String>,
    pub player_deck_summary: Vec<String>,
    pub active_secrets: Vec<String>,
    pub discover_pool: Vec<String>,
    pub game_format: String,
    pub opponent_class: String,
}

/// Compact per-moment state used by the zero-overhead post-match timeline.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompactSide {
    pub class_code: String,
    pub hero: String,
    pub health: i32,
    pub armor: i32,
    pub mana: i32,
    pub max_mana: i32,
    pub overload: i32,
    pub overload_owed: i32,
    pub hero_power: String,
    pub weapon: String,
    pub board: Vec<String>,
    pub hand_count: i32,
    pub deck_count: i32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompactPlayed {
    pub player_played: Vec<String>,
    pub opponent_played: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompactRoundState {
    pub phase: String,
    pub turn: i32,
    pub is_player_turn: bool,
    pub player: CompactSide,
    pub opponent: CompactSide,
    pub player_hand: Vec<String>,
    pub player_played: Vec<String>,
    pub opponent_played: Vec<String>,
    pub secrets: Vec<String>,
}

impl GameState {
    fn ai_local_and_opp(&self) -> (i32, i32) {
        let local = self.local_player_id;
        let opp = if local == 1 { 2 } else { 1 };
        (local, opp)
    }

    fn ai_class_zh(&self, pid: i32, code: &str) -> String {
        let normalized = if code.trim().is_empty() || code.eq_ignore_ascii_case("NEUTRAL") {
            if pid == self.local_player_id {
                self.active_deck
                    .as_ref()
                    .map(|d| d.hero_class.clone())
                    .unwrap_or_else(|| code.to_string())
            } else {
                code.to_string()
            }
        } else {
            code.to_string()
        };
        class_zh(&normalized).to_string()
    }

    fn ai_card_type(&self, card_id: &str, fallback: &str, db: &CardDb) -> String {
        if !fallback.is_empty() {
            fallback.to_string()
        } else if !card_id.is_empty() {
            db.get_by_id(card_id)
                .map(|c| c.card_type.clone())
                .unwrap_or_default()
        } else {
            String::new()
        }
    }

    fn ai_tag_i32(&self, ent: &super::Entity, key: &str) -> Option<i32> {
        ent.tags.get(key).and_then(|v| v.parse::<i32>().ok())
    }

    fn ai_is_pos(ent: &super::Entity, key: &str) -> bool {
        ent.tags
            .get(key)
            .and_then(|v| v.parse::<i32>().ok())
            .map(|n| n > 0)
            .unwrap_or(false)
    }

    fn ai_side_hero(&self, pid: i32, db: &CardDb) -> Option<&super::Entity> {
        if let Some(&hid) = self.hero_entity_ids.get(&pid) {
            if let Some(ent) = self.entities.get(&hid) {
                return Some(ent);
            }
        }
        self.entities.values().find(|e| {
            e.controller == pid
                && e.zone == "PLAY"
                && self
                    .ai_card_type(&e.card_id, &e.card_type, db)
                    .eq_ignore_ascii_case("HERO")
        })
    }

    fn ai_side_summary(&self, pid: i32, db: &CardDb) -> AiSideSummary {
        let class_code = self
            .player_classes
            .get(&pid)
            .cloned()
            .or_else(|| {
                if pid == self.local_player_id {
                    self.active_deck.as_ref().map(|d| d.hero_class.clone())
                } else {
                    None
                }
            })
            .unwrap_or_else(|| "NEUTRAL".to_string());
        let hero_ent = self.ai_side_hero(pid, db);
        let hero_info = hero_ent.and_then(|e| {
            if e.card_id.is_empty() {
                None
            } else {
                db.get_by_id(&e.card_id)
            }
        });
        let hero_name = hero_info
            .map(|c| c.name.clone())
            .or_else(|| hero_ent.map(|e| e.card_id.clone()))
            .unwrap_or_else(|| "未知英雄".to_string());
        let max_health = hero_ent
            .and_then(|e| self.ai_tag_i32(e, "HEALTH"))
            .or_else(|| hero_info.and_then(|c| c.health))
            .unwrap_or(30);
        let damage = hero_ent.and_then(|e| self.ai_tag_i32(e, "DAMAGE")).unwrap_or(0);
        let health = (max_health - damage).max(0);
        let armor = hero_ent.and_then(|e| self.ai_tag_i32(e, "ARMOR")).unwrap_or(0);

        let player_ent = self.player_entity_ids.get(&pid).and_then(|id| self.entities.get(id));
        // Hearthstone mana: RESOURCES is the total crystals, RESOURCES_USED is spent,
        // TEMP_RESOURCES is temporary mana, OVERLOAD_LOCKED is locked this turn and
        // OVERLOAD_OWED is the overload scheduled for next turn.
        let resources = player_ent
            .and_then(|e| self.ai_tag_i32(e, "RESOURCES"))
            .unwrap_or(0);
        let resources_used = player_ent
            .and_then(|e| self.ai_tag_i32(e, "RESOURCES_USED"))
            .unwrap_or(0);
        let temp_resources = player_ent
            .and_then(|e| self.ai_tag_i32(e, "TEMP_RESOURCES"))
            .unwrap_or(0);
        let overload = player_ent
            .and_then(|e| self.ai_tag_i32(e, "OVERLOAD_LOCKED"))
            .unwrap_or(0);
        let overload_owed = player_ent
            .and_then(|e| self.ai_tag_i32(e, "OVERLOAD_OWED"))
            .unwrap_or(0);
        let max_mana = resources;
        let mana = (resources + temp_resources - resources_used - overload).max(0);

        // Hero power: entity in PLAY with card_type HERO_POWER owned by the side.
        let mut hero_power = "无".to_string();
        if let Some(ent) = self.entities.values().find(|e| {
            e.controller == pid
                && e.zone == "PLAY"
                && self
                    .ai_card_type(&e.card_id, &e.card_type, db)
                    .eq_ignore_ascii_case("HERO_POWER")
        }) {
            let info = db.get_by_id(&ent.card_id);
            let name = info
                .map(|c| c.name.clone())
                .filter(|n| !n.is_empty())
                .unwrap_or_else(|| ent.card_id.clone());
            let cost = self
                .ai_tag_i32(ent, "COST")
                .or_else(|| info.map(|c| c.cost))
                .unwrap_or(0);
            let used = Self::ai_is_pos(ent, "EXHAUSTED")
                || player_ent
                    .map(|pe| Self::ai_is_pos(pe, "NUM_TIMES_HERO_POWER_USED_THIS_TURN"))
                    .unwrap_or(false);
            hero_power = if used {
                format!("{}（{}费，本回合已用）", name, cost)
            } else {
                format!("{}（{}费，本回合可用）", name, cost)
            };
        }

        let mut board: Vec<AiBoardUnit> = Vec::new();
        let mut weapon = "无".to_string();
        let mut board_ents: Vec<&super::Entity> = self
            .entities
            .values()
            .filter(|e| e.controller == pid && e.zone == "PLAY")
            .collect();
        board_ents.sort_by_key(|e| (e.zone_position, e.id));

        for ent in board_ents {
            let eff_type = self.ai_card_type(&ent.card_id, &ent.card_type, db);
            if eff_type.eq_ignore_ascii_case("WEAPON") {
                let info = db.get_by_id(&ent.card_id);
                let name = info
                    .map(|c| c.name.clone())
                    .unwrap_or_else(|| ent.card_id.clone());
                let atk = self
                    .ai_tag_i32(ent, "ATK")
                    .or_else(|| info.and_then(|c| c.attack))
                    .unwrap_or(0);
                let dur = self
                    .ai_tag_i32(ent, "DURABILITY")
                    .or_else(|| {
                        self.ai_tag_i32(ent, "HEALTH").map(|h| {
                            (h - self.ai_tag_i32(ent, "DAMAGE").unwrap_or(0)).max(0)
                        })
                    })
                    .or_else(|| info.and_then(|c| c.durability))
                    .unwrap_or(0);
                weapon = format!("{}（{}/{}）", name, atk, dur);
                continue;
            }
            if !(eff_type.eq_ignore_ascii_case("MINION")
                || eff_type.eq_ignore_ascii_case("LOCATION"))
            {
                continue;
            }
            let info = db.get_by_id(&ent.card_id);
            let name = info
                .map(|c| c.name.clone())
                .filter(|n| !n.is_empty())
                .unwrap_or_else(|| {
                    if ent.card_id.is_empty() {
                        "未知随从".to_string()
                    } else {
                        ent.card_id.clone()
                    }
                });
            let is_location = eff_type.eq_ignore_ascii_case("LOCATION");
            let stats = if is_location {
                let dur = self
                    .ai_tag_i32(ent, "DURABILITY")
                    .or_else(|| self.ai_tag_i32(ent, "HEALTH"))
                    .or_else(|| info.and_then(|c| c.durability.or(c.health)))
                    .unwrap_or(0);
                format!("地标 耐久{}", dur)
            } else {
                let atk = self
                    .ai_tag_i32(ent, "ATK")
                    .or_else(|| info.and_then(|c| c.attack))
                    .unwrap_or(0);
                let max_hp = self
                    .ai_tag_i32(ent, "HEALTH")
                    .or_else(|| info.and_then(|c| c.health))
                    .unwrap_or(0);
                let dmg = self.ai_tag_i32(ent, "DAMAGE").unwrap_or(0);
                format!("{}/{}", atk, (max_hp - dmg).max(0))
            };
            let mut statuses: Vec<String> = Vec::new();
            let silenced = Self::ai_is_pos(ent, "SILENCED");
            let has = |tag: &str| Self::ai_is_pos(ent, tag);
            let mech = |m: &str| {
                !silenced
                    && info
                        .map(|c| c.mechanics.iter().any(|x| x.eq_ignore_ascii_case(m)))
                        .unwrap_or(false)
            };
            if has("TAUNT") || mech("TAUNT") {
                statuses.push("嘲讽".into());
            }
            if has("DIVINE_SHIELD") {
                statuses.push("圣盾".into());
            }
            if has("STEALTH") || mech("STEALTH") {
                statuses.push("潜行".into());
            }
            if has("DORMANT") {
                statuses.push("休眠".into());
            }
            if has("FROZEN") {
                statuses.push("冻结".into());
            }
            if has("WINDFURY") || has("MEGA_WINDFURY") || mech("WINDFURY") {
                statuses.push("风怒".into());
            }
            if has("CHARGE") || mech("CHARGE") {
                statuses.push("冲锋".into());
            }
            if has("RUSH") || mech("RUSH") {
                statuses.push("突袭".into());
            }
            if has("POISONOUS") || mech("POISONOUS") {
                statuses.push("剧毒".into());
            }
            if has("LIFESTEAL") || mech("LIFESTEAL") {
                statuses.push("吸血".into());
            }
            if has("REBORN") || mech("REBORN") {
                statuses.push("复生".into());
            }
            if has("ELUSIVE")
                || has("CANT_BE_TARGETED_BY_SPELLS")
                || has("CANT_BE_TARGETED_BY_HERO_POWERS")
                || mech("ELUSIVE")
            {
                statuses.push("魔免".into());
            }
            if !is_location && self.ai_minion_can_attack(ent, info, db) {
                statuses.push("本回合可攻击".into());
            }
            let effect = info
                .map(|c| truncate_chars(&clean_card_text(&c.text), 90))
                .unwrap_or_default();
            board.push(AiBoardUnit {
                name,
                stats,
                statuses,
                effect,
            });
        }

        let hand_count = self
            .entities
            .values()
            .filter(|e| e.controller == pid && e.zone == "HAND")
            .count() as i32;
        let deck_count = self
            .entities
            .values()
            .filter(|e| e.controller == pid && e.zone == "DECK")
            .count() as i32;

        AiSideSummary {
            class_zh: self.ai_class_zh(pid, &class_code),
            class_code,
            hero: hero_name,
            health,
            max_health,
            armor,
            mana,
            max_mana,
            overload,
            overload_owed,
            hero_power,
            weapon,
            board,
            hand_count,
            deck_count,
        }
    }

    fn ai_minion_can_attack(
        &self,
        ent: &super::Entity,
        info: Option<&crate::models::CardInfo>,
        db: &CardDb,
    ) -> bool {
        let _ = db;
        let has = |tag: &str| Self::ai_is_pos(ent, tag);
        if has("EXHAUSTED")
            || has("FROZEN")
            || has("DORMANT")
            || has("CANT_ATTACK")
            || has("TO_BE_DESTROYED")
        {
            return false;
        }
        let silenced = has("SILENCED");
        let mech = |m: &str| {
            !silenced
                && info
                    .map(|c| c.mechanics.iter().any(|x| x.eq_ignore_ascii_case(m)))
                    .unwrap_or(false)
        };
        let charge = has("CHARGE") || mech("CHARGE");
        if has("TITAN")
            && !(has("TITAN_ABILITY_USED_1")
                && has("TITAN_ABILITY_USED_2")
                && has("TITAN_ABILITY_USED_3"))
        {
            return false;
        }
        let sleep_tag = has("JUST_PLAYED")
            || self
                .ai_tag_i32(ent, "NUM_TURNS_IN_PLAY")
                .map(|n| n <= 0)
                .unwrap_or(false);
        let attacks = self.ai_tag_i32(ent, "NUM_ATTACKS_THIS_TURN").unwrap_or(0);
        let windfury = has("WINDFURY") || has("MEGA_WINDFURY");
        let max_attacks = if windfury { 2 } else { 1 };
        if charge {
            return attacks < max_attacks;
        }
        if sleep_tag {
            return false;
        }
        attacks < max_attacks
    }

    fn ai_player_hand(&self, pid: i32, db: &CardDb) -> Vec<AiHandCard> {
        let mut ents: Vec<&super::Entity> = self
            .entities
            .values()
            .filter(|e| e.controller == pid && e.zone == "HAND")
            .collect();
        ents.sort_by_key(|e| (e.zone_position, e.id));
        ents.into_iter()
            .map(|ent| {
                let info = if ent.card_id.is_empty() {
                    None
                } else {
                    db.get_by_id(&ent.card_id)
                };
                let name = info
                    .map(|c| c.name.clone())
                    .filter(|n| !n.is_empty())
                    .unwrap_or_else(|| {
                        if ent.card_id.is_empty() {
                            "未知手牌".to_string()
                        } else {
                            ent.card_id.clone()
                        }
                    });
                let cost = self
                    .ai_tag_i32(ent, "COST")
                    .or_else(|| info.map(|c| c.cost))
                    .unwrap_or(0);
                let stats = if info
                    .map(|c| c.card_type.eq_ignore_ascii_case("MINION"))
                    .unwrap_or(false)
                {
                    let atk = self
                        .ai_tag_i32(ent, "ATK")
                        .or_else(|| info.and_then(|c| c.attack))
                        .unwrap_or(0);
                    let hp = self
                        .ai_tag_i32(ent, "HEALTH")
                        .or_else(|| info.and_then(|c| c.health))
                        .unwrap_or(0);
                    format!("{}/{}", atk, hp)
                } else {
                    String::new()
                };
                let text = info
                    .map(|c| truncate_chars(&clean_card_text(&c.text), 400))
                    .unwrap_or_default();
                AiHandCard {
                    name,
                    cost,
                    stats,
                    text,
                }
            })
            .collect()
    }

    fn ai_opponent_hand(&self, pid: i32, db: &CardDb) -> Vec<AiOpponentHandCard> {
        let mut ents: Vec<&super::Entity> = self
            .entities
            .values()
            .filter(|e| e.controller == pid && e.zone == "HAND")
            .collect();
        ents.sort_by_key(|e| (e.zone_position, e.id));
        ents.into_iter()
            .map(|ent| {
                let revealed_cid = if ent.hide_from_opponent_hand {
                    None
                } else if !ent.card_id.is_empty() {
                    Some(ent.card_id.as_str())
                } else if !ent.remembered_card_id.is_empty() {
                    Some(ent.remembered_card_id.as_str())
                } else {
                    None
                };
                let revealed = revealed_cid.map(|cid| {
                    db.get_by_id(cid)
                        .map(|c| c.name.clone())
                        .filter(|n| !n.is_empty())
                        .unwrap_or_else(|| cid.to_string())
                });
                let creator = ent
                    .displayed_creator_id
                    .and_then(|id| self.entities.get(&id))
                    .and_then(|ce| {
                        let cid = if !ce.card_id.is_empty() {
                            &ce.card_id
                        } else {
                            &ce.remembered_card_id
                        };
                        db.get_by_id(cid).map(|c| c.name.clone())
                    })
                    .or_else(|| {
                        ent.creator_id
                            .and_then(|id| self.entities.get(&id))
                            .and_then(|ce| {
                                let cid = if !ce.card_id.is_empty() {
                                    &ce.card_id
                                } else {
                                    &ce.remembered_card_id
                                };
                                db.get_by_id(cid).map(|c| c.name.clone())
                            })
                    })
                    .or_else(|| {
                        ent.creator_dbf_id
                            .and_then(|dbf| db.get_by_dbf(dbf))
                            .map(|c| c.name.clone())
                    });
                let origin = if super::is_coin_card(revealed_cid.unwrap_or(""), db) {
                    "COIN".to_string()
                } else if !ent.origin_kind.is_empty() {
                    ent.origin_kind.clone()
                } else if creator.is_some() {
                    "GENERATED".to_string()
                } else if ent.is_mulligan_kept {
                    "MULLIGAN".to_string()
                } else {
                    "DRAW".to_string()
                };
                let summary = match (&revealed, &creator) {
                    (Some(name), _) => format!("已揭示：{}", name),
                    (None, Some(maker)) => format!("未知（衍生自 {}）", maker),
                    (None, None) => "未知".to_string(),
                };
                AiOpponentHandCard {
                    summary,
                    turn_acquired: ent.turn_entered_hand.max(1),
                    revealed,
                    creator,
                    origin,
                }
            })
            .collect()
    }

    fn ai_played_summary(&self, ids: &std::collections::HashSet<i32>, db: &CardDb) -> Vec<String> {
        let mut map: HashMap<String, i32> = HashMap::new();
        for id in ids {
            if let Some(ent) = self.entities.get(id) {
                let name = if !ent.card_id.is_empty() {
                    db.get_by_id(&ent.card_id)
                        .map(|c| c.name.clone())
                        .filter(|n| !n.is_empty())
                        .unwrap_or_else(|| ent.card_id.clone())
                } else {
                    "未知卡牌".to_string()
                };
                *map.entry(name).or_insert(0) += 1;
            }
        }
        let mut entries: Vec<(String, i32)> = map.into_iter().collect();
        entries.sort_by(|a, b| a.0.cmp(&b.0));
        entries
            .into_iter()
            .map(|(name, n)| if n > 1 { format!("{} x{}", name, n) } else { name })
            .collect()
    }

    fn ai_player_deck_summary(&self, pid: i32, db: &CardDb) -> Vec<String> {
        let mut map: BTreeMap<String, i32> = BTreeMap::new();
        for ent in self
            .entities
            .values()
            .filter(|e| e.controller == pid && e.zone == "DECK")
        {
            let name = if !ent.card_id.is_empty() {
                db.get_by_id(&ent.card_id)
                    .map(|c| c.name.clone())
                    .filter(|n| !n.is_empty())
                    .unwrap_or_else(|| ent.card_id.clone())
            } else {
                "未知牌".to_string()
            };
            *map.entry(name).or_insert(0) += 1;
        }
        map.into_iter()
            .map(|(name, n)| if n > 1 { format!("{} x{}", name, n) } else { name })
            .collect()
    }

    fn ai_active_secrets(&self) -> Vec<String> {
        self.secret_engine
            .active
            .iter()
            .map(|group| {
                let names: Vec<String> = group
                    .candidates
                    .iter()
                    .filter(|c| !c.excluded)
                    .map(|c| c.name.clone())
                    .collect();
                format!(
                    "第{}回合挂载（{}）候选：{}",
                    group.turn_played,
                    class_zh(&group.hero_class),
                    if names.is_empty() {
                        "未知".to_string()
                    } else {
                        names.join("、")
                    }
                )
            })
            .collect()
    }

    fn ai_discover_pool(&self, db: &CardDb) -> Vec<String> {
        let Some(choice) = self.pending_choice.as_ref().or(self.resolving_choice.as_ref()) else {
            return Vec::new();
        };
        if choice.options.is_empty() {
            return Vec::new();
        }
        let source = if !choice.source_card_id.is_empty() {
            db.get_by_id(&choice.source_card_id)
                .map(|c| c.name.clone())
                .unwrap_or_else(|| choice.source_card_id.clone())
        } else {
            "发现/抉择".to_string()
        };
        let options: Vec<String> = choice
            .options
            .iter()
            .map(|(_, _, cid)| {
                if cid.is_empty() {
                    "未知选项".to_string()
                } else {
                    db.get_by_id(cid)
                        .map(|c| format!("{}（{}费）", c.name, c.cost))
                        .unwrap_or_else(|| cid.clone())
                }
            })
            .collect();
        vec![format!("来源：{}；候选：{}", source, options.join("、"))]
    }

    /// Full privacy-safe live match context for the AI advisor.
    pub fn ai_live_context(&self, card_db: &CardDb) -> AiLiveContext {
        let (local, opp) = self.ai_local_and_opp();
        let player = self.ai_side_summary(local, card_db);
        let opponent = self.ai_side_summary(opp, card_db);
        let player_hand = self.ai_player_hand(local, card_db);
        let opponent_hand = self.ai_opponent_hand(opp, card_db);
        let local_mulligan_done = self
            .player_mulligan_states
            .get(&local)
            .map(|s| matches!(s.as_str(), "DEALING" | "WAITING" | "DONE"))
            .unwrap_or(false);
        let phase = self.phase.clone();
        let phase_label = if phase == "MULLIGAN" {
            "换牌阶段".to_string()
        } else if phase == "PLAYING" {
            "正式对局".to_string()
        } else {
            "等待对局".to_string()
        };
        AiLiveContext {
            format_label: format_zh(&self.game_format),
            phase_label,
            phase,
            turn: (self.turn + 1) / 2,
            went_first: self
                .first_player_id
                .map(|fpid| fpid == local)
                .unwrap_or(self.went_first),
            is_player_turn: self.current_player_id == local,
            local_mulligan_done,
            player,
            opponent,
            player_hand,
            opponent_hand,
            player_played: self.ai_played_summary(&self.player_played_entities, card_db),
            opponent_played: self.ai_played_summary(&self.opponent_played_entities, card_db),
            player_deck_summary: self.ai_player_deck_summary(local, card_db),
            active_secrets: self.ai_active_secrets(),
            discover_pool: self.ai_discover_pool(card_db),
            game_format: self.game_format.clone(),
            opponent_class: self
                .player_classes
                .get(&opp)
                .cloned()
                .unwrap_or_else(|| "NEUTRAL".to_string()),
        }
    }

    /// Lightweight played-cards projection for per-event timeline collection.
    pub fn ai_compact_played(&self, card_db: &CardDb) -> CompactPlayed {
        CompactPlayed {
            player_played: self.ai_played_summary(&self.player_played_entities, card_db),
            opponent_played: self.ai_played_summary(&self.opponent_played_entities, card_db),
        }
    }

    /// Minimal timeline snapshot (no nicknames, no local paths).
    pub fn ai_compact_snapshot(&self, card_db: &CardDb) -> CompactRoundState {
        let (local, opp) = self.ai_local_and_opp();
        let compact_side = |pid: i32| {
            let summary = self.ai_side_summary(pid, card_db);
            CompactSide {
                class_code: summary.class_code,
                hero: summary.hero,
                health: summary.health,
                armor: summary.armor,
                mana: summary.mana,
                max_mana: summary.max_mana,
                overload: summary.overload,
                overload_owed: summary.overload_owed,
                hero_power: summary.hero_power,
                weapon: summary.weapon,
                board: summary
                    .board
                    .into_iter()
                    .map(|u| {
                        let status = if u.statuses.is_empty() {
                            String::new()
                        } else {
                            format!("[{}]", u.statuses.join("/"))
                        };
                        format!("{} {}{}", u.name, u.stats, status)
                    })
                    .collect(),
                hand_count: summary.hand_count,
                deck_count: summary.deck_count,
            }
        };
        CompactRoundState {
            phase: self.phase.clone(),
            turn: (self.turn + 1) / 2,
            is_player_turn: self.current_player_id == local,
            player: compact_side(local),
            opponent: compact_side(opp),
            player_hand: self
                .ai_player_hand(local, card_db)
                .into_iter()
                .map(|c| {
                    if c.stats.is_empty() {
                        format!("{}（{}费）", c.name, c.cost)
                    } else {
                        format!("{}（{}费 {}）", c.name, c.cost, c.stats)
                    }
                })
                .collect(),
            player_played: self.ai_played_summary(&self.player_played_entities, card_db),
            opponent_played: self.ai_played_summary(&self.opponent_played_entities, card_db),
            secrets: self.ai_active_secrets(),
        }
    }
}

pub fn class_zh(code: &str) -> &'static str {
    match code.trim().to_ascii_uppercase().as_str() {
        "MAGE" => "法师",
        "HUNTER" => "猎人",
        "WARRIOR" => "战士",
        "DRUID" => "德鲁伊",
        "PALADIN" => "圣骑士",
        "PRIEST" => "牧师",
        "ROGUE" => "潜行者",
        "SHAMAN" => "萨满祭司",
        "WARLOCK" => "术士",
        "DEMONHUNTER" => "恶魔猎手",
        "DEATHKNIGHT" => "死亡骑士",
        "NEUTRAL" => "中立",
        _ => "未知职业",
    }
}

pub fn format_zh(format: &str) -> String {
    match format.trim().to_ascii_uppercase().as_str() {
        "STANDARD" => "标准",
        "WILD" => "狂野",
        "CASUAL" => "休闲",
        "ARENA" => "竞技场",
        "TWIST" => "幻变",
        "BRAWL" => "乱斗",
        "FRIENDLY" => "好友",
        "PRACTICE" => "练习",
        "" => "未知",
        other => other,
    }
    .to_string()
}

pub fn clean_card_text(raw: &str) -> String {
    let mut without_tags = String::with_capacity(raw.len());
    let mut in_tag = false;
    for ch in raw.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => without_tags.push(ch),
            _ => {}
        }
    }
    let replaced = without_tags.replace("[x]", "").replace("[X]", "");
    replaced
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .trim()
        .to_string()
}

pub fn truncate_chars(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_state::GameState;
    use crate::models::CardInfo;

    fn test_card(dbf: u32, id: &str, name: &str, card_type: &str, text: &str) -> CardInfo {
        CardInfo {
            dbf_id: dbf,
            card_id: id.to_string(),
            name: name.to_string(),
            cost: 2,
            card_class: "MAGE".to_string(),
            rarity: "COMMON".to_string(),
            card_type: card_type.to_string(),
            text: text.to_string(),
            attack: Some(2),
            health: Some(3),
            durability: None,
            armor: None,
            set: "TEST".to_string(),
            mechanics: vec![],
            collectible: true,
            spell_school: None,
            races: vec![],
            classes: vec![],
            referenced_tags: vec![],
            flavor: None,
            artist: None,
            rune_cost: None,
        }
    }

    #[test]
    fn live_context_never_contains_real_battle_tags() {
        let mut db = CardDb::new("target/test_ai_ctx".into(), "zhCN");
        db.insert_card_for_test(test_card(
            1,
            "TEST_MINION",
            "测试随从",
            "MINION",
            "<b>战吼：</b>[x]造成2点伤害。",
        ));
        let mut gs = GameState::default();
        gs.in_game = true;
        gs.phase = "PLAYING".to_string();
        gs.turn = 3;
        gs.local_player_id = 1;
        gs.player_names
            .insert(1, "SecretLocal#1234".to_string());
        gs.player_names
            .insert(2, "SecretOpponent#5678".to_string());
        gs.player_classes.insert(1, "MAGE".to_string());
        gs.player_classes.insert(2, "HUNTER".to_string());
        gs.player_mulligan_states
            .insert(1, "DONE".to_string());
        let mut hero = super::super::Entity::default();
        hero.id = 10;
        hero.controller = 1;
        hero.zone = "PLAY".to_string();
        hero.card_type = "HERO".to_string();
        hero.tags.insert("HEALTH".into(), "30".into());
        hero.tags.insert("DAMAGE".into(), "5".into());
        hero.tags.insert("ARMOR".into(), "3".into());
        gs.entities.insert(10, hero);
        gs.hero_entity_ids.insert(1, 10);
        let mut hand = super::super::Entity::default();
        hand.id = 11;
        hand.controller = 1;
        hand.zone = "HAND".to_string();
        hand.card_id = "TEST_MINION".to_string();
        hand.zone_position = 1;
        hand.tags.insert("COST".into(), "1".into());
        gs.entities.insert(11, hand);
        let mut opp_hero = super::super::Entity::default();
        opp_hero.id = 20;
        opp_hero.controller = 2;
        opp_hero.zone = "PLAY".to_string();
        opp_hero.card_type = "HERO".to_string();
        opp_hero.tags.insert("HEALTH".into(), "30".into());
        gs.entities.insert(20, opp_hero);
        gs.hero_entity_ids.insert(2, 20);

        let ctx = gs.ai_live_context(&db);
        let json = serde_json::to_string(&ctx).unwrap();
        let prompt = crate::ai_advisor::render_live_prompt(&ctx, "", None);
        for leaked in ["SecretLocal", "SecretOpponent", "1234", "5678"] {
            assert!(!json.contains(leaked));
            assert!(!prompt.contains(leaked));
        }
        assert!(prompt.contains("我方"));
        assert!(prompt.contains("对手"));
        assert_eq!(ctx.player.health, 25);
        assert_eq!(ctx.player.armor, 3);
        assert_eq!(ctx.player_hand[0].name, "测试随从");
        assert_eq!(ctx.player_hand[0].cost, 1);
        assert_eq!(ctx.player_hand[0].text, "战吼：造成2点伤害。");

        let compact = gs.ai_compact_snapshot(&db);
        let compact_json = serde_json::to_string(&compact).unwrap();
        assert!(!compact_json.contains("SecretLocal"));
        assert!(!compact_json.contains("SecretOpponent"));
    }

    #[test]
    fn card_text_cleaning_strips_html_and_markers() {
        assert_eq!(
            clean_card_text("<b>战吼：</b>[x]抽一张牌。\n<i>连击：</i>再抽一张。"),
            "战吼：抽一张牌。 连击：再抽一张。"
        );
    }

    #[test]
    fn mana_uses_resources_used_temp_and_overload_tags() {
        let db = CardDb::new("target/test_ai_mana".into(), "zhCN");
        let mut gs = GameState::default();
        gs.local_player_id = 1;
        gs.player_classes.insert(1, "MAGE".to_string());
        gs.player_entity_ids.insert(1, 2);
        let mut p = super::super::Entity::default();
        p.id = 2;
        p.controller = 1;
        p.zone = "PLAY".to_string();
        // RESOURCES=5, RESOURCES_USED=3, MAXRESOURCES=10 -> available 2, total 5.
        p.tags.insert("RESOURCES".into(), "5".into());
        p.tags.insert("RESOURCES_USED".into(), "3".into());
        p.tags.insert("MAXRESOURCES".into(), "10".into());
        gs.entities.insert(2, p);
        let ctx = gs.ai_live_context(&db);
        assert_eq!(ctx.player.mana, 2);
        assert_eq!(ctx.player.max_mana, 5);

        // TEMP_RESOURCES + OVERLOAD_LOCKED/OVERLOAD_OWED combination.
        let p = gs.entities.get_mut(&2).unwrap();
        p.tags.insert("RESOURCES".into(), "6".into());
        p.tags.insert("RESOURCES_USED".into(), "2".into());
        p.tags.insert("TEMP_RESOURCES".into(), "2".into());
        p.tags.insert("OVERLOAD_LOCKED".into(), "1".into());
        p.tags.insert("OVERLOAD_OWED".into(), "3".into());
        let ctx = gs.ai_live_context(&db);
        assert_eq!(ctx.player.mana, 5); // 6 + 2 - 2 - 1
        assert_eq!(ctx.player.max_mana, 6);
        assert_eq!(ctx.player.overload, 1);
        assert_eq!(ctx.player.overload_owed, 3);
        let compact = gs.ai_compact_snapshot(&db);
        assert_eq!(compact.player.mana, 5);
        assert_eq!(compact.player.overload_owed, 3);
    }

}
