use super::*;

const RAFAAM_NAMES: [(&str, &str); 10] = [
    ("TIME_005", "时空大盗拉法姆"),
    ("TIME_005T1", "小小拉法姆"),
    ("TIME_005T2", "绿色拉法姆"),
    ("TIME_005T3", "探险者拉法姆"),
    ("TIME_005T4", "大酋长拉法姆"),
    ("TIME_005T5", "夺心者拉法姆"),
    ("TIME_005T6", "灾异拉法姆"),
    ("TIME_005T7", "巨人拉法姆"),
    ("TIME_005T8", "鱼人拉法姆"),
    ("TIME_005T9", "大法师拉法姆"),
];

fn rafaam_name(id: &str) -> &'static str {
    RAFAAM_NAMES
        .iter()
        .find(|(cid, _)| *cid == id)
        .map(|(_, name)| *name)
        .unwrap_or("拉法姆")
}

impl PlayerMechanicState {
    pub(super) fn observe_fabled_card(&mut self, _card_id: &str, info: Option<&CardInfo>) {
        let Some(ci) = info else {
            return;
        };
        if is_rafaam_system_card(ci) {
            self.mark_seen(SEEN_RAFAAM);
        }
        if is_windrunner_card(ci) {
            self.mark_seen(SEEN_WINDRUNNER);
        }
        if is_leyline_any_card(ci) {
            self.mark_seen(SEEN_LEYLINE);
        }
        if is_therazane_card(ci) {
            self.mark_seen(SEEN_THERAZANE);
        }
    }

    fn activate_therazane(&mut self) {
        self.therazane_active = true;
        self.therazane_remaining = SPELL_SCHOOLS
            .iter()
            .map(|s| s.to_string())
            .collect::<HashSet<String>>();
        self.mark_seen(SEEN_THERAZANE);
    }

    fn apply_leyline_effect(&mut self, entity_id: i32, card_id: &str) {
        let id = card_id.to_uppercase();
        match id.as_str() {
            "MEND_501" => {
                self.leyline_discount += 1;
            }
            "MEND_503" => {
                self.leyline_extra_triggers += 1;
            }
            "MEND_506" => {
                self.leyline_power += 1;
            }
            "MEND_505T" => {
                if entity_id <= 0 || self.leyline_counted_entities.insert(entity_id) {
                    self.leyline_extra_triggers += 1;
                }
            }
            "MEND_505T2" => {
                if entity_id <= 0 || self.leyline_counted_entities.insert(entity_id) {
                    self.leyline_discount += 2;
                }
            }
            "MEND_505T3" => {
                if entity_id <= 0 || self.leyline_counted_entities.insert(entity_id) {
                    self.leyline_power += 2;
                }
            }
            _ => {}
        }
        if is_leyline_any_card_id(&id) {
            self.mark_seen(SEEN_LEYLINE);
        }
    }

    /// Called when a Leyline upgrade token is observed being cast/played (even if auto-cast).
    pub fn on_leyline_upgrade_observed(&mut self, entity_id: i32, info: &CardInfo) {
        if is_leyline_upgrade_card(info) {
            self.apply_leyline_effect(entity_id, &info.card_id);
        }
    }

    /// Confirmed choice (DebugPrintEntitiesChosen / EntityChosenItem) for a Leyline upgrade.
    pub fn on_leyline_upgrade_chosen(&mut self, entity_id: i32, info: &CardInfo) {
        if is_leyline_upgrade_card(info) {
            if entity_id > 0 {
                self.leyline_chosen_entities.insert(entity_id);
            }
            self.apply_leyline_effect(entity_id, &info.card_id);
        }
    }

    /// Auto-cast upgrade tokens may reach PLAY/GRAVEYARD without a HAND play; only count
    /// them when this exact entity was confirmed chosen (never unselected SETASIDE options).
    pub fn on_leyline_upgrade_zone_entered(&mut self, entity_id: i32, info: &CardInfo) {
        if is_leyline_upgrade_card(info) && self.leyline_chosen_entities.contains(&entity_id) {
            self.apply_leyline_effect(entity_id, &info.card_id);
        }
    }

    pub(super) fn record_card_played_fabled(
        &mut self,
        entity_id: i32,
        card_id: &str,
        info: Option<&CardInfo>,
        card_type: &str,
    ) {
        let Some(ci) = info else {
            return;
        };
        let id_up = card_id.to_uppercase();
        if is_rafaam_minion_card(ci) {
            self.rafaam_played.insert(id_up.clone());
            self.mark_seen(SEEN_RAFAAM);
        }
        if is_windrunner_card(ci) {
            self.windrunner_played.insert(id_up.clone());
            self.mark_seen(SEEN_WINDRUNNER);
        }
        if is_leyline_any_card(ci) {
            self.mark_seen(SEEN_LEYLINE);
            self.apply_leyline_effect(entity_id, &id_up);
        }
        if is_therazane_card(ci) {
            self.activate_therazane();
        }

        let effective_type = if !card_type.is_empty() {
            card_type
        } else {
            ci.card_type.as_str()
        };
        if effective_type.eq_ignore_ascii_case("SPELL") {
            self.on_spell_cast_observed(ci);
        }
    }

    /// Consume the matching Therazane school when a spell is cast (hand-played or auto-cast).
    pub fn on_spell_cast_observed(&mut self, info: &CardInfo) {
        if !self.therazane_active {
            return;
        }
        if !info.card_type.eq_ignore_ascii_case("SPELL") {
            return;
        }
        if let Some(school) = info.spell_school.as_deref() {
            let up = school.to_uppercase();
            if self.therazane_remaining.remove(&up) && self.therazane_remaining.is_empty() {
                self.therazane_active = false;
            }
        }
    }

    pub(super) fn on_battlecry_triggered_fabled(&mut self, info: Option<&CardInfo>) {
        let Some(ci) = info else {
            return;
        };
        if is_leyline_core_card(ci) {
            match ci.card_id.to_uppercase().as_str() {
                "MEND_501" => self.leyline_discount += 1,
                "MEND_503" => self.leyline_extra_triggers += 1,
                "MEND_506" => self.leyline_power += 1,
                _ => {}
            }
            self.mark_seen(SEEN_LEYLINE);
        }
        if is_therazane_card(ci) {
            self.activate_therazane();
        }
    }

    pub fn therazane_remaining_count(&self) -> i32 {
        if self.therazane_active {
            self.therazane_remaining.len() as i32
        } else {
            0
        }
    }
}

fn is_leyline_any_card_id(id: &str) -> bool {
    matches!(
        id,
        "MEND_500"
            | "MEND_501"
            | "MEND_502"
            | "MEND_503"
            | "MEND_504"
            | "MEND_505"
            | "MEND_506"
            | "MEND_505T"
            | "MEND_505T2"
            | "MEND_505T3"
    )
}

pub(super) fn build_fabled_counters(
    state: &PlayerMechanicState,
    ctx: &CounterContext<'_>,
    card_db: &CardDb,
    out: &mut Vec<MechanicCounter>,
) {
    let mut has_rafaam = state.has_seen(SEEN_RAFAAM)
        || state.has_seen_card("TIME_005")
        || state.has_seen_card_prefix("TIME_005T");
    let mut has_windrunner = state.has_seen(SEEN_WINDRUNNER)
        || state.has_seen_card(WINDRUNNER_SYLVANAS_ID)
        || state.has_seen_card(WINDRUNNER_ALLERIA_ID)
        || state.has_seen_card(WINDRUNNER_VEREESA_ID);
    let mut has_leyline = state.has_seen(SEEN_LEYLINE)
        || ["MEND_500", "MEND_501", "MEND_502", "MEND_503", "MEND_504", "MEND_505", "MEND_506"]
            .iter()
            .any(|id| state.has_seen_card(id));
    scan_payoff_infos(state, ctx, card_db, |info| {
        if is_rafaam_system_card(info) {
            has_rafaam = true;
        }
        if is_windrunner_card(info) {
            has_windrunner = true;
        }
        if is_leyline_any_card(info) {
            has_leyline = true;
        }
    });

    // 1. Timethief Rafaam (TIME_005 + 9 other Rafaams)
    if has_rafaam {
        let played_other = RAFAAM_OTHER_IDS
            .iter()
            .filter(|id| state.rafaam_played.contains(**id))
            .count() as i32;
        let ultimate_played = state.rafaam_played.contains(RAFAAM_ULTIMATE_ID);
        let ready = played_other >= 9;
        let mut details: Vec<String> = RAFAAM_OTHER_IDS
            .iter()
            .map(|id| {
                let ok = state.rafaam_played.contains(*id);
                format!("{} {}", if ok { "✓" } else { "○" }, rafaam_name(id))
            })
            .collect();
        details.push(format!(
            "{} 时空大盗拉法姆（本体）",
            if ultimate_played { "✓" } else { "○" }
        ));
        details.push(if ready {
            "其余 9 位拉法姆已集齐，打出时空大盗拉法姆即可消灭敌方英雄！".to_string()
        } else {
            format!("其余 9 位拉法姆还差 {} 位", 9 - played_other)
        });
        out.push(MechanicCounter {
            id: "rafaam_time".to_string(),
            label: "拉法姆".to_string(),
            value: format!("{}/9", played_other),
            sub_text: if ready {
                Some("斩杀就绪".to_string())
            } else {
                Some(format!("差{}", 9 - played_other))
            },
            tone: if ready {
                "emerald".to_string()
            } else if played_other > 0 {
                "purple".to_string()
            } else {
                "neutral".to_string()
            },
            details,
        });
    }

    // 2. Windrunner Sisters / Ranger General Sylvanas
    if has_windrunner {
        let alleria = state.windrunner_played.contains(WINDRUNNER_ALLERIA_ID);
        let vereesa = state.windrunner_played.contains(WINDRUNNER_VEREESA_ID);
        let sylvanas = state.windrunner_played.contains(WINDRUNNER_SYLVANAS_ID);
        let played_other = alleria as i32 + vereesa as i32;
        let sylvanas_triggers = 1 + alleria as i32 + vereesa as i32;
        let alleria_triggers = 1 + sylvanas as i32 + vereesa as i32;
        let vereesa_triggers = 1 + sylvanas as i32 + alleria as i32;
        let total_triggers = sylvanas_triggers + alleria_triggers + vereesa_triggers;
        let details = vec![
            format!(
                "{} 游侠将军希尔瓦娜斯（战吼将触发 {} 次）",
                if sylvanas { "✓" } else { "○" },
                sylvanas_triggers
            ),
            format!(
                "{} 游侠队长奥蕾莉亚（战吼将触发 {} 次）",
                if alleria { "✓" } else { "○" },
                alleria_triggers
            ),
            format!(
                "{} 游侠新兵温蕾萨（战吼将触发 {} 次）",
                if vereesa { "✓" } else { "○" },
                vereesa_triggers
            ),
            format!("预计战吼总触发次数：{} 次", total_triggers),
        ];
        out.push(MechanicCounter {
            id: "windrunner_sisters".to_string(),
            label: "风行者".to_string(),
            value: format!("{}/2", played_other),
            sub_text: if played_other >= 2 {
                Some("已集齐".to_string())
            } else {
                None
            },
            tone: if played_other >= 2 {
                "emerald".to_string()
            } else if played_other > 0 {
                "active".to_string()
            } else {
                "neutral".to_string()
            },
            details,
        });
    }

    // 3. Mage Leyline Aura (7 Cataclysm Leyline cards)
    if has_leyline {
        let discount = state.leyline_discount;
        let power = state.leyline_power;
        let extra = state.leyline_extra_triggers;
        let sub_text = match (power > 0, extra > 0) {
            (true, true) => Some(format!("强+{} 触+{}", power, extra)),
            (true, false) => Some(format!("强+{}", power)),
            (false, true) => Some(format!("触+{}", extra)),
            (false, false) => None,
        };
        out.push(MechanicCounter {
            id: "leyline_aura".to_string(),
            label: "魔网".to_string(),
            value: format!("-{}费", discount),
            sub_text,
            tone: if discount + power + extra > 0 {
                "active".to_string()
            } else {
                "neutral".to_string()
            },
            details: vec![
                format!("魔网牌累计减费：-{} 费", discount),
                format!("魔网效果强度提升：+{}", power),
                format!("魔网额外触发：+{} 次", extra),
                "来源：魔力行者 -1费 / 湍流之针 +1触发 / 秘魔刃豹 +1强度 / 魔网地图升级（导通 -2费、充能 +1触发、强化 +2强度）".to_string(),
                "重复战吼与额外触发已逐次累计".to_string(),
            ],
        });
    }

    // 4. Therazane the Earthmother (active Battlecry double-cast per school)
    if state.therazane_active && !state.therazane_remaining.is_empty() {
        let remaining = &state.therazane_remaining;
        let count = remaining.len() as i32;
        let short: Vec<&str> = SPELL_SCHOOLS
            .iter()
            .filter(|s| remaining.contains(**s))
            .map(|s| spell_school_short_zh(s))
            .collect();
        let details: Vec<String> = SPELL_SCHOOLS
            .iter()
            .map(|s| {
                if remaining.contains(*s) {
                    format!("✓ {}（下一张法术将施放两次）", spell_school_zh(s))
                } else {
                    format!("○ {}（已消耗）", spell_school_zh(s))
                }
            })
            .collect();
        out.push(MechanicCounter {
            id: "therazane".to_string(),
            label: "塞拉赞恩".to_string(),
            value: format!("{}/7", count),
            sub_text: Some(short.join("·")),
            tone: "active".to_string(),
            details,
        });
    }
}
