use crate::card_db::CardDb;
use crate::models::{ActiveSecretGroup, SecretCandidate};
use std::collections::HashMap;

#[derive(Debug, Clone, Default)]
pub struct SecretEngine {
    pub active: Vec<ActiveSecretGroup>,
    spell_school_filters: HashMap<i32, String>,
    explicit_class_filters: HashMap<i32, String>,
}

impl SecretEngine {
    pub fn reset(&mut self) {
        self.active.clear();
        self.spell_school_filters.clear();
        self.explicit_class_filters.clear();
    }

    pub fn add_secret(
        &mut self,
        entity_id: i32,
        hero_class: &str,
        turn_played: i32,
        standard_only: bool,
        card_db: &CardDb,
    ) {
        self.add_secret_filtered(
            entity_id,
            Some(hero_class),
            None,
            turn_played,
            standard_only,
            card_db,
        );
    }

    /// Add an opponent secret with optional explicit class and spell-school constraints
    /// (e.g. Fyrakk the Blazing -> `spell_school = Some("FIRE")` -> only Explosive Trap in Standard).
    pub fn add_secret_filtered(
        &mut self,
        entity_id: i32,
        hero_class: Option<&str>,
        spell_school: Option<&str>,
        turn_played: i32,
        standard_only: bool,
        card_db: &CardDb,
    ) {
        if self.active.iter().any(|s| s.entity_id == entity_id) {
            self.refine_secret(entity_id, hero_class, spell_school, standard_only, card_db);
            return;
        }
        if let Some(sch) = spell_school {
            self.spell_school_filters
                .insert(entity_id, sch.to_uppercase());
        }
        if let Some(cls) = hero_class {
            self.explicit_class_filters
                .insert(entity_id, cls.to_uppercase());
        }

        let mut pool = card_db.all_secrets_filtered(hero_class, spell_school, standard_only);
        // Fallback if explicit class + spell_school yielded empty (e.g. class defaulted to opponent's non-Fire hero class)
        if pool.is_empty() && spell_school.is_some() && hero_class.is_some() {
            pool = card_db.all_secrets_filtered(None, spell_school, standard_only);
        }

        let display_class = if let Some(first) = pool.first() {
            if pool
                .iter()
                .all(|c| c.card_class.eq_ignore_ascii_case(&first.card_class))
            {
                first.card_class.to_uppercase()
            } else {
                hero_class.unwrap_or("NEUTRAL").to_uppercase()
            }
        } else {
            hero_class.unwrap_or("NEUTRAL").to_uppercase()
        };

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
            hero_class: display_class,
            turn_played,
            candidates,
        });
    }

    /// Refine an already-active secret when its `CLASS` or `CREATOR` (e.g. Fyrakk) tag arrives
    /// after `ZONE=SECRET` in the same `FULL_ENTITY` block.
    pub fn refine_secret(
        &mut self,
        entity_id: i32,
        hero_class: Option<&str>,
        spell_school: Option<&str>,
        standard_only: bool,
        card_db: &CardDb,
    ) {
        let Some(group) = self.active.iter_mut().find(|s| s.entity_id == entity_id) else {
            return;
        };
        if let Some(sch) = spell_school {
            self.spell_school_filters
                .insert(entity_id, sch.to_uppercase());
        }
        if let Some(cls) = hero_class {
            self.explicit_class_filters
                .insert(entity_id, cls.to_uppercase());
        }

        let eff_school = self.spell_school_filters.get(&entity_id).map(|s| s.as_str());
        let eff_class = self
            .explicit_class_filters
            .get(&entity_id)
            .map(|s| s.as_str());

        let mut pool = card_db.all_secrets_filtered(eff_class, eff_school, standard_only);
        if pool.is_empty() && eff_school.is_some() && eff_class.is_some() {
            pool = card_db.all_secrets_filtered(None, eff_school, standard_only);
        }
        if pool.is_empty() {
            return;
        }

        let prev_exclusions: HashMap<String, (bool, Option<String>)> = group
            .candidates
            .iter()
            .map(|c| (c.card_id.clone(), (c.excluded, c.exclude_reason.clone())))
            .collect();

        if let Some(first) = pool.first() {
            if pool
                .iter()
                .all(|c| c.card_class.eq_ignore_ascii_case(&first.card_class))
            {
                group.hero_class = first.card_class.to_uppercase();
            } else if let Some(cls) = eff_class {
                group.hero_class = cls.to_uppercase();
            }
        }

        group.candidates = pool
            .into_iter()
            .map(|c| {
                let (excluded, exclude_reason) = prev_exclusions
                    .get(&c.card_id)
                    .cloned()
                    .unwrap_or((false, None));
                SecretCandidate {
                    card_id: c.card_id,
                    dbf_id: c.dbf_id,
                    name: c.name,
                    cost: c.cost,
                    text: c.text,
                    excluded,
                    exclude_reason,
                }
            })
            .collect();
    }

    pub fn remove_secret(&mut self, entity_id: i32) {
        self.active.retain(|s| s.entity_id != entity_id);
        self.spell_school_filters.remove(&entity_id);
        self.explicit_class_filters.remove(&entity_id);
    }

    fn exclude_cards(&mut self, card_ids: &[&str], reason: &str) {
        let canonical = |id: &str| {
            let up = id.to_ascii_uppercase();
            up.strip_prefix("CORE_")
                .or_else(|| up.strip_prefix("WON_"))
                .unwrap_or(&up)
                .to_string()
        };
        let target_bases: Vec<String> = card_ids.iter().map(|id| canonical(id)).collect();
        for group in &mut self.active {
            for cand in &mut group.candidates {
                if !cand.excluded {
                    let cand_base = canonical(&cand.card_id);
                    if card_ids
                        .iter()
                        .any(|id| cand.card_id.eq_ignore_ascii_case(id))
                        || target_bases.iter().any(|b| b == &cand_base)
                    {
                        cand.excluded = true;
                        cand.exclude_reason = Some(reason.to_string());
                    }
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
