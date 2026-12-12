use crate::card_db::CardDb;
use crate::models::{ActiveSecretGroup, SecretCandidate};

#[derive(Debug, Default)]
pub struct SecretEngine {
    pub active: Vec<ActiveSecretGroup>,
}

impl SecretEngine {
    pub fn reset(&mut self) {
        self.active.clear();
    }

    pub fn add_secret(
        &mut self,
        entity_id: i32,
        hero_class: &str,
        turn_played: i32,
        standard_only: bool,
        card_db: &CardDb,
    ) {
        if self.active.iter().any(|s| s.entity_id == entity_id) {
            return;
        }
        let pool = card_db.all_secrets_for_class(hero_class, standard_only);
        let candidates = pool
            .into_iter()
            .map(|c| SecretCandidate {
                card_id: c.card_id,
                dbf_id: c.dbf_id,
                name: c.name,
                cost: c.cost,
                text: c.text,
                excluded: false,
                exclude_reason: None,
            })
            .collect();

        self.active.push(ActiveSecretGroup {
            entity_id,
            hero_class: hero_class.to_uppercase(),
            turn_played,
            candidates,
        });
    }

    pub fn remove_secret(&mut self, entity_id: i32) {
        self.active.retain(|s| s.entity_id != entity_id);
    }

    fn exclude_cards(&mut self, card_ids: &[&str], reason: &str) {
        for group in &mut self.active {
            for cand in &mut group.candidates {
                if !cand.excluded && card_ids.iter().any(|id| cand.card_id.eq_ignore_ascii_case(id)) {
                    cand.excluded = true;
                    cand.exclude_reason = Some(reason.to_string());
                }
            }
        }
    }

    /// Player played a spell and no secret triggered.
    pub fn on_player_played_spell(&mut self) {
        self.exclude_cards(
            &["CORE_EX1_287", "EX1_287", "CORE_KAR_004", "KAR_004", "CORE_BT_707", "BT_707"],
            "施放法术未触发",
        );
    }

    /// Player played a minion and no secret triggered.
    pub fn on_player_played_minion(&mut self) {
        self.exclude_cards(
            &[
                "CORE_LOOT_101",
                "LOOT_101",
                "CORE_EX1_294",
                "EX1_294",
                "REV_513",
                "CORE_EX1_609",
                "EX1_609",
                "CORE_BT_709",
                "BT_709",
            ],
            "使用随从未触发",
        );
    }

    /// Player attacked enemy hero and no secret triggered.
    pub fn on_player_attacked_hero(&mut self, attacker_is_minion: bool) {
        self.exclude_cards(
            &[
                "CORE_EX1_610",
                "EX1_610",
                "CORE_EX1_289",
                "EX1_289",
                "CORE_EX1_130",
                "EX1_130",
            ],
            "攻击敌方英雄未触发",
        );
        if attacker_is_minion {
            self.exclude_cards(&["CORE_EX1_611", "EX1_611"], "随从攻击未触发");
        }
    }

    /// Player attacked an enemy minion and no secret triggered.
    pub fn on_player_attacked_minion(&mut self, attacker_is_minion: bool) {
        self.exclude_cards(
            &["CORE_EX1_554", "EX1_554", "CORE_EX1_130", "EX1_130"],
            "攻击敌方随从未触发",
        );
        if attacker_is_minion {
            self.exclude_cards(&["CORE_EX1_611", "EX1_611"], "随从攻击未触发");
        }
    }

    /// An enemy minion died and no secret triggered.
    pub fn on_opponent_minion_died(&mut self) {
        self.exclude_cards(
            &["CORE_FP1_020", "FP1_020", "CORE_EX1_136", "EX1_136"],
            "敌方随从死亡未触发",
        );
    }

    /// Enemy hero took non-lethal damage and no secret triggered.
    pub fn on_opponent_hero_damaged(&mut self) {
        self.exclude_cards(&["CORE_LOOT_214", "LOOT_214"], "敌方英雄受伤未触发");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn test_secret_exclusion_flow() {
        let db = CardDb::new(PathBuf::from("target/test_cache_secrets"), "zhCN");
        let mut engine = SecretEngine::default();
        engine.add_secret(50, "HUNTER", 2, true, &db);
        assert!(!engine.active.is_empty());
        assert!(engine.active[0].candidates.len() >= 4);

        engine.on_player_played_spell();
        let cat_trick = engine.active[0]
            .candidates
            .iter()
            .find(|c| c.card_id == "CORE_KAR_004")
            .unwrap();
        assert!(cat_trick.excluded);

        engine.on_player_attacked_hero(true);
        let explosive = engine.active[0]
            .candidates
            .iter()
            .find(|c| c.card_id == "CORE_EX1_610")
            .unwrap();
        let freezing = engine.active[0]
            .candidates
            .iter()
            .find(|c| c.card_id == "CORE_EX1_611")
            .unwrap();
        assert!(explosive.excluded);
        assert!(freezing.excluded);

        engine.remove_secret(50);
        assert!(engine.active.is_empty());
    }
}
