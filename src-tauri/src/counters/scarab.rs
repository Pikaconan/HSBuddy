use super::*;

impl PlayerMechanicState {
    pub(super) fn observe_scarab_card(&mut self, _card_id: &str, info: Option<&CardInfo>) {
        let Some(ci) = info else {
            return;
        };
        if is_godfrey_card(ci) || is_godfrey_enchant_card(ci) {
            self.mark_seen(SEEN_GODFREY);
            if is_godfrey_enchant_card(ci) {
                self.godfrey_active = true;
            }
        }
        if is_silver_hand_aura_card(ci) {
            self.mark_seen(SEEN_SILVER_HAND);
        }
        if is_animal_companion_aura_card(ci) {
            self.mark_seen(SEEN_ANIMAL_COMPANION);
        }
        if is_bashana_card(ci) {
            self.mark_seen(SEEN_BASHANA);
        }
        if is_spellweaver_card(ci) {
            self.mark_seen(SEEN_SPELLWEAVER);
        }
        if is_aqir_card(ci) {
            self.mark_seen(SEEN_AQIR);
        }
        if is_jade_card(ci) {
            self.mark_seen(SEEN_JADE);
        }
    }

    pub(super) fn record_card_played_scarab(
        &mut self,
        _entity_id: i32,
        _card_id: &str,
        info: Option<&CardInfo>,
        card_type: &str,
        actual_mana_cost: Option<i32>,
        paid_with_alt_resource: bool,
    ) {
        let _effective_type = if !card_type.is_empty() {
            card_type
        } else {
            info.map(|i| i.card_type.as_str()).unwrap_or("")
        };
        if let Some(ci) = info {
            let id = ci.card_id.to_uppercase();
            if id == "MEND_803" {
                self.silver_hand_attack_buff += 1;
                self.silver_hand_health_buff += 1;
                self.mark_seen(SEEN_SILVER_HAND);
            }
            if is_talya_card(ci) {
                self.animal_companion_extra += 1;
                self.mark_seen(SEEN_ANIMAL_COMPANION);
            }
            match id.as_str() {
                "MEND_300" | "MEND_303" => {
                    self.animal_companion_cost_bonus += 1;
                    self.mark_seen(SEEN_ANIMAL_COMPANION);
                }
                "MEND_307" => {
                    self.animal_companion_cost_bonus += 2;
                    self.mark_seen(SEEN_ANIMAL_COMPANION);
                }
                _ => {}
            }
            if is_bashana_card(ci) {
                self.bashana_total_carved += 12;
                self.bashana_remaining_mana += 12;
                self.bashana_pending_treants += 3;
                self.mark_seen(SEEN_BASHANA);
            }
            if is_spellweaver_card(ci) {
                self.mark_seen(SEEN_SPELLWEAVER);
            }
            if is_aqir_card(ci) {
                self.mark_seen(SEEN_AQIR);
            }
            if is_jade_card(ci) {
                self.mark_seen(SEEN_JADE);
            }
            if is_godfrey_card(ci) || is_godfrey_enchant_card(ci) {
                self.godfrey_active = true;
                self.mark_seen(SEEN_GODFREY);
            }
            if ci.mechanics.iter().any(|m| m.eq_ignore_ascii_case("COMBO")) {
                self.combo_cards_played_turn += 1;
            }
            if !paid_with_alt_resource {
                let cost = actual_mana_cost.unwrap_or(ci.cost);
                if cost == 2 {
                    self.cards_played_for_two_mana_game += 1;
                }
            }
        }
    }

    pub(super) fn on_battlecry_triggered_scarab(&mut self, info: Option<&CardInfo>) {
        let Some(ci) = info else {
            return;
        };
        let id = ci.card_id.to_uppercase();
        if id == "MEND_803" {
            self.silver_hand_attack_buff += 1;
            self.silver_hand_health_buff += 1;
            self.mark_seen(SEEN_SILVER_HAND);
        }
        if is_talya_card(ci) {
            self.animal_companion_extra += 1;
            self.mark_seen(SEEN_ANIMAL_COMPANION);
        }
        if id == "MEND_303" {
            self.animal_companion_cost_bonus += 1;
            self.mark_seen(SEEN_ANIMAL_COMPANION);
        }
        if is_bashana_card(ci) {
            self.bashana_total_carved += 12;
            self.bashana_remaining_mana += 12;
            self.bashana_pending_treants += 3;
            self.mark_seen(SEEN_BASHANA);
        }
    }

    pub fn on_godfrey_start_of_game(&mut self) {
        self.godfrey_active = true;
        self.mark_seen(SEEN_GODFREY);
    }

    pub fn on_godfrey_enchantment_entity(&mut self, entity_id: i32) {
        self.godfrey_active = true;
        self.godfrey_enchantment_entity = Some(entity_id);
        self.mark_seen(SEEN_GODFREY);
    }

    pub fn on_godfrey_stored_count(&mut self, count: i32) {
        self.godfrey_active = true;
        self.godfrey_stored_count_tag = Some(count.max(0));
        self.mark_seen(SEEN_GODFREY);
    }

    pub fn on_godfrey_stored_card(&mut self, source_entity_id: i32, card_id: &str) {
        self.godfrey_active = true;
        if source_entity_id > 0 && !card_id.is_empty() {
            self.godfrey_stored_cards
                .insert(source_entity_id, card_id.to_string());
        }
        self.mark_seen(SEEN_GODFREY);
    }

    pub fn on_godfrey_stored_entity_left(&mut self, entity_id: i32) {
        self.godfrey_stored_cards.remove(&entity_id);
    }

    pub fn effective_godfrey_stored_count(&self) -> i32 {
        if let Some(v) = self.godfrey_stored_count_tag {
            return v.max(0);
        }
        self.godfrey_stored_cards.len() as i32
    }

    pub fn on_silver_hand_divine_shield_lost(&mut self) {
        self.silver_hand_health_buff += 1;
        self.mark_seen(SEEN_SILVER_HAND);
    }

    pub fn on_silver_hand_deathrattle_death(&mut self) {
        self.silver_hand_attack_buff += 1;
        self.mark_seen(SEEN_SILVER_HAND);
    }

    pub fn on_bashana_treant_played(&mut self, cost: Option<i32>) {
        if self.bashana_pending_treants <= 0 {
            return;
        }
        self.bashana_pending_treants -= 1;
        match cost {
            Some(cost) => {
                self.bashana_remaining_mana =
                    (self.bashana_remaining_mana - cost.max(0)).max(0);
            }
            None => {
                self.bashana_unknown_treants += 1;
            }
        }
        if self.bashana_pending_treants == 0 {
            self.bashana_remaining_mana = 0;
        }
    }

    pub fn on_spell_damage_dealt(&mut self, delta: i32) {
        if delta > 0 {
            self.spell_damage_dealt_turn += delta;
        }
    }

    pub fn on_spellweaver_cost_observed_entity(
        &mut self,
        entity_id: i32,
        _base_cost: i32,
        observed_cost: i32,
    ) {
        if observed_cost >= 0 {
            self.spellweaver_observed_cost = Some(observed_cost);
            self.spellweaver_observed_cost_entity = Some(entity_id);
            self.mark_seen(SEEN_SPELLWEAVER);
        }
    }

    pub fn on_aqir_cost_observed_entity(
        &mut self,
        entity_id: i32,
        _base_cost: i32,
        observed_cost: i32,
    ) {
        if observed_cost >= 0 {
            self.aqir_observed_cost = Some(observed_cost);
            self.aqir_observed_cost_entity = Some(entity_id);
            self.mark_seen(SEEN_AQIR);
        }
    }

    pub fn on_jade_cost_observed_entity(
        &mut self,
        entity_id: i32,
        _base_cost: i32,
        observed_cost: i32,
    ) {
        if observed_cost >= 0 {
            self.jade_observed_cost = Some(observed_cost);
            self.jade_observed_cost_entity = Some(entity_id);
            self.mark_seen(SEEN_JADE);
        }
    }

    pub fn on_coyote_cost_observed_entity(
        &mut self,
        entity_id: i32,
        _base_cost: i32,
        observed_cost: i32,
    ) {
        if observed_cost >= 0 {
            self.coyote_observed_cost = Some(observed_cost);
            self.coyote_observed_cost_entity = Some(entity_id);
            self.mark_seen(SEEN_HERO_DAMAGE);
        }
    }

    pub fn on_turn_card_cost_entity_left(&mut self, entity_id: i32) {
        if self.spellweaver_observed_cost_entity == Some(entity_id) {
            self.spellweaver_observed_cost = None;
            self.spellweaver_observed_cost_entity = None;
        }
        if self.aqir_observed_cost_entity == Some(entity_id) {
            self.aqir_observed_cost = None;
            self.aqir_observed_cost_entity = None;
        }
        if self.jade_observed_cost_entity == Some(entity_id) {
            self.jade_observed_cost = None;
            self.jade_observed_cost_entity = None;
        }
        if self.coyote_observed_cost_entity == Some(entity_id) {
            self.coyote_observed_cost = None;
            self.coyote_observed_cost_entity = None;
        }
    }

    pub fn on_hero_power_use_tag(&mut self, value: i32) {
        self.hero_power_use_tag = Some(value.max(0));
        self.hero_power_use_count = self.effective_hero_power_use();
    }

    pub fn on_hero_power_used_fallback(&mut self) {
        self.hero_power_use_fallback += 1;
        self.hero_power_use_count = self.effective_hero_power_use();
    }

    pub fn effective_hero_power_use(&self) -> i32 {
        if let Some(v) = self.hero_power_use_tag {
            return v.max(0);
        }
        self.hero_power_use_fallback.max(0)
    }

    pub fn on_enemy_hero_damaged_instance(&mut self) {
        self.enemy_hero_damage_instances_turn += 1;
    }
}

pub(super) fn build_scarab_counters(
    state: &PlayerMechanicState,
    ctx: &CounterContext<'_>,
    card_db: &CardDb,
    out: &mut Vec<MechanicCounter>,
) {
    let mut has_godfrey = state.has_seen(SEEN_GODFREY) || state.godfrey_active;
    let mut has_silver = state.has_seen(SEEN_SILVER_HAND);
    let mut has_animal = state.has_seen(SEEN_ANIMAL_COMPANION);
    let mut has_bashana = state.has_seen(SEEN_BASHANA);
    let mut has_spellweaver = state.has_seen(SEEN_SPELLWEAVER);
    let mut has_aqir = state.has_seen(SEEN_AQIR);
    let mut has_jade = state.has_seen(SEEN_JADE);

    scan_payoff_infos(state, ctx, card_db, |info| {
        if is_godfrey_card(info) || is_godfrey_enchant_card(info) {
            has_godfrey = true;
        }
        if is_silver_hand_aura_card(info) {
            has_silver = true;
        }
        if is_animal_companion_aura_card(info) {
            has_animal = true;
        }
        if is_bashana_card(info) {
            has_bashana = true;
        }
        if is_spellweaver_card(info) {
            has_spellweaver = true;
        }
        if is_aqir_card(info) {
            has_aqir = true;
        }
        if is_jade_card(info) {
            has_jade = true;
        }
    });

    // 1. Godfrey the Betrayer (JAIL_509): stored overdraw cards & known names.
    if has_godfrey {
        let count = state.effective_godfrey_stored_count();
        let mut details = vec![
            format!("当前暂存过量抽牌：{} 张", count),
            "手牌有空位时返回手牌，且其法力值消耗减少（1）点".to_string(),
        ];
        if ctx.is_local_player {
            if state.godfrey_stored_cards.is_empty() {
                details.push("已知暂存卡牌：暂无".to_string());
            } else {
                let mut names: Vec<String> = state
                    .godfrey_stored_cards
                    .values()
                    .map(|cid| {
                        card_db
                            .get_by_id(cid)
                            .map(|ci| ci.name.clone())
                            .filter(|n| !n.is_empty())
                            .unwrap_or_else(|| cid.clone())
                    })
                    .collect();
                names.sort();
                names.dedup();
                details.push(format!("已知暂存卡牌：{}", names.join("、")));
            }
        } else {
            details.push(format!("暂存卡牌明细：未揭示（共 {} 张）", count));
        }
        out.push(MechanicCounter {
            id: "godfrey_the_betrayer".to_string(),
            label: "高弗雷".to_string(),
            value: format!("{}张", count),
            sub_text: if count > 0 {
                Some("返手-1费".to_string())
            } else {
                None
            },
            tone: if count > 0 {
                "active".to_string()
            } else {
                "neutral".to_string()
            },
            details,
        });
    }

    // 2. Silver Hand Recruit permanent aura
    let atk = state.silver_hand_attack_buff;
    let hp = state.silver_hand_health_buff;
    if has_silver || atk > 0 || hp > 0 {
        out.push(MechanicCounter {
            id: "silver_hand_recruit_aura".to_string(),
            label: "白银新兵".to_string(),
            value: format!("+{}/+{}", atk, hp),
            sub_text: Some(format!("{}/{}", 1 + atk, 1 + hp)),
            tone: if atk + hp > 0 {
                "active".to_string()
            } else {
                "neutral".to_string()
            },
            details: vec![
                format!("本局白银之手新兵累计永久增益：+{}/+{}", atk, hp),
                format!("当前基础身材：(1+{})/(1+{}) = {}/{}", atk, hp, 1 + atk, 1 + hp),
                "来源：莽撞的战场军官亡语 +1 攻 / 坚定的救援者失去圣盾 +1 血 / 砺胆重剑战吼 +1/+1".to_string(),
                "沉默或变形后的错误触发已排除".to_string(),
            ],
        });
    }

    // 3. Animal Companion aura (Talya Earthstrider + cost upgrades)
    let extra = state.animal_companion_extra;
    let cost_bonus = state.animal_companion_cost_bonus;
    if has_animal || extra > 0 || cost_bonus > 0 {
        out.push(MechanicCounter {
            id: "animal_companion_aura".to_string(),
            label: "动物伙伴".to_string(),
            value: format!("+{}伙伴", extra),
            sub_text: if cost_bonus > 0 {
                Some(format!("费+{}", cost_bonus))
            } else {
                None
            },
            tone: if extra > 0 || cost_bonus > 0 {
                "active".to_string()
            } else {
                "neutral".to_string()
            },
            details: vec![
                format!("额外召唤动物伙伴：+{} 个", extra),
                format!("动物伙伴召唤野兽费用强化：+{} 费", cost_bonus),
                "来源：塔雅·陆行 +1 伙伴（重复战吼/回手重打逐次累计）；驯服宠物/迁徙的雷象 +1 费、自由漫步 +2 费".to_string(),
            ],
        });
    }

    // 4. Bashana Runetotem (MEND_046): per-batch 3 treants / 12 mana pool.
    if state.bashana_pending_treants > 0 {
        let remaining = state.bashana_remaining_mana;
        let total = state.bashana_total_carved.max(remaining);
        let consumed = (total - remaining).max(0);
        let unknown = state.bashana_unknown_treants;
        let mut details = vec![
            if unknown > 0 {
                format!(
                    "树人池剩余可施放自然法术法力值：≤{} 费（含 {} 张未知关联树人）",
                    remaining, unknown
                )
            } else {
                format!("树人池剩余可施放自然法术法力值：{} 费", remaining)
            },
            format!("总计刻下：{} 费，已确认消耗：{} 费", total, consumed),
            format!("尚未打出的树人：{} 张", state.bashana_pending_treants),
            "按树人 TAG_SCRIPT_DATA_NUM_1 关联的自然法术费用精确扣减".to_string(),
            "3 张树人全部打出后自动隐藏".to_string(),
        ];
        if unknown > 0 {
            details.push("存在缺失/非自然法术关联的树人，剩余费用为上限估计".to_string());
        }
        out.push(MechanicCounter {
            id: "bashana".to_string(),
            label: "巴珊娜".to_string(),
            value: if unknown > 0 {
                format!("≤{}费", remaining)
            } else {
                format!("{}费", remaining)
            },
            sub_text: if unknown > 0 {
                Some("含未知".to_string())
            } else {
                Some("可施放".to_string())
            },
            tone: "active".to_string(),
            details,
        });
    }

    // 5. Spellweaver's Brilliance (CATA_452): local player only.
    if ctx.is_local_player && has_spellweaver {
        let damage = state.spell_damage_dealt_turn;
        let est_cost = if let Some(obs) = state.spellweaver_observed_cost {
            obs.max(0)
        } else {
            (10 - damage).max(0)
        };
        let discount = 10 - est_cost;
        let mut details = vec![
            format!("本回合法术伤害总点数：{} 点", damage),
            format!(
                "织法者的光辉 原 10 费 → 预计当前 {} 费（减费 {} 点）",
                est_cost, discount
            ),
            "仅统计法术块内真实伤害（含护甲消耗，PREDAMAGE 不重复计）".to_string(),
            "随回合切换清零".to_string(),
        ];
        if let Some(obs) = state.spellweaver_observed_cost {
            details.insert(2, format!("手牌/牌库观测费用：{} 费", obs));
        }
        out.push(MechanicCounter {
            id: "spellweavers_brilliance".to_string(),
            label: "织法者".to_string(),
            value: format!("{}伤", damage),
            sub_text: Some(format!("现{}费", est_cost)),
            tone: if est_cost <= 0 {
                "emerald".to_string()
            } else if damage > 0 {
                "active".to_string()
            } else {
                "neutral".to_string()
            },
            details,
        });
    }

    // 6. Aqir Goliath (BE_721): local player only.
    if ctx.is_local_player && has_aqir {
        let combo = state.combo_cards_played_turn;
        let est_cost = if let Some(obs) = state.aqir_observed_cost {
            obs.max(0)
        } else {
            (8 - 2 * combo).max(0)
        };
        let mut details = vec![
            format!("本回合已使用连击牌：{} 张", combo),
            format!(
                "亚基巨怪 原 8 费 → 预计当前 {} 费（每张连击牌 -2 费）",
                est_cost
            ),
            "随回合切换清零".to_string(),
        ];
        if let Some(obs) = state.aqir_observed_cost {
            details.insert(1, format!("手牌/牌库观测费用：{} 费", obs));
        }
        out.push(MechanicCounter {
            id: "aqir_goliath".to_string(),
            label: "亚基巨怪".to_string(),
            value: format!("{}张", combo),
            sub_text: Some(format!("现{}费", est_cost)),
            tone: if est_cost <= 0 {
                "emerald".to_string()
            } else if combo > 0 {
                "active".to_string()
            } else {
                "neutral".to_string()
            },
            details,
        });
    }

    // 7. Jade Guardians (JAIL_474): local player only.
    if ctx.is_local_player && has_jade {
        let count = state.cards_played_for_two_mana_game;
        let gen_cost = (8 - count).max(0);
        let mut details = vec![
            format!("本局以 2 费打出的牌：{} 张", count),
            format!(
                "获取的两张 8 费随从预计当前费用：{} 费（每张 -1 费）",
                gen_cost
            ),
            "仅统计实际消耗 2 点法力打出的牌（不含生命/护甲支付与延迟弃牌）".to_string(),
        ];
        if let Some(obs) = state.jade_observed_cost {
            details.insert(2, format!("青玉守卫当前观测费用：{} 费", obs));
        }
        out.push(MechanicCounter {
            id: "jade_guardians".to_string(),
            label: "青玉守卫".to_string(),
            value: format!("{}张", count),
            sub_text: Some(format!("现{}费", gen_cost)),
            tone: if gen_cost <= 0 {
                "emerald".to_string()
            } else if count > 0 {
                "active".to_string()
            } else {
                "neutral".to_string()
            },
            details,
        });
    }
}
