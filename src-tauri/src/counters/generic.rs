use super::legacy::strip_html;
use super::*;

fn id_is(info: &CardInfo, id: &str) -> bool {
    info.card_id.eq_ignore_ascii_case(id)
}

fn is_aessina(info: &CardInfo) -> bool {
    id_is(info, "EDR_430") || (!is_cosmetic_or_hero(info) && info.name.contains("艾森娜"))
}

fn is_aessina_alt(info: &CardInfo) -> bool {
    id_is(info, "EDR_941") || (!is_cosmetic_or_hero(info) && info.name.contains("星涌术"))
}

fn is_sha_kar(info: &CardInfo) -> bool {
    id_is(info, "BE_565") || (!is_cosmetic_or_hero(info) && info.name.contains("巢穴女王沙卡尔"))
}

fn is_remnant(info: &CardInfo) -> bool {
    id_is(info, "END_004") || (!is_cosmetic_or_hero(info) && info.name.contains("愤怒残魂"))
}

fn is_phoenix(info: &CardInfo) -> bool {
    id_is(info, "FIR_919") || (!is_cosmetic_or_hero(info) && info.name.contains("永燃火凤"))
}

fn is_defias_wannabe(info: &CardInfo) -> bool {
    id_is(info, "JAIL_909") || (!is_cosmetic_or_hero(info) && info.name.contains("迪菲亚跟风狗"))
}

fn is_violet_decree(info: &CardInfo) -> bool {
    id_is(info, "JAIL_735") || (!is_cosmetic_or_hero(info) && info.name.contains("紫罗兰条令"))
}

fn is_hornswog(info: &CardInfo) -> bool {
    id_is(info, "END_030") || (!is_cosmetic_or_hero(info) && info.name.contains("失控龙蛙"))
}

fn is_duke(info: &CardInfo) -> bool {
    id_is(info, "CATA_493") || (!is_cosmetic_or_hero(info) && info.name.contains("地狱公爵"))
}

fn is_muradin(info: &CardInfo) -> bool {
    id_is(info, "CATA_568") || (!is_cosmetic_or_hero(info) && info.name.contains("穆拉丁的奋战"))
}

fn is_scullery(info: &CardInfo) -> bool {
    id_is(info, "JAIL_200") || (!is_cosmetic_or_hero(info) && info.name.contains("污染厨房"))
}

fn is_techysaurus(info: &CardInfo) -> bool {
    id_is(info, "DINO_409") || (!is_cosmetic_or_hero(info) && info.name.contains("科技恐龙"))
}

fn is_friendly_dead_game_card(info: &CardInfo) -> bool {
    is_aessina(info) || is_aessina_alt(info)
}

fn is_friendly_dead_turn_card(info: &CardInfo) -> bool {
    id_is(info, "BE_564")
        || id_is(info, "BE_565")
        || id_is(info, "BE_877")
        || id_is(info, "JAIL_445")
        || id_is(info, "EDR_491")
        || id_is(info, "MEND_805")
        || (!is_cosmetic_or_hero(info)
            && (info.name.contains("废土凶兽")
                || info.name.contains("巢穴女王沙卡尔")
                || info.name.contains("饥渴洞窟")
                || info.name.contains("骨刃乱舞")
                || info.name.contains("荆棘大德鲁伊")
                || info.name.contains("捐助")))
}

fn is_fire_spell_payoff(info: &CardInfo) -> bool {
    id_is(info, "CATA_EVENT_002")
        || id_is(info, "CATA_584")
        || (!is_cosmetic_or_hero(info)
            && (info.name.contains("怨毒焰魔") || info.name.contains("喷发火山")))
}

fn is_holy_shadow_payoff(info: &CardInfo) -> bool {
    id_is(info, "TLC_819") || (!is_cosmetic_or_hero(info) && info.name.contains("林歌海妖"))
}

fn is_spells_turn_card(info: &CardInfo) -> bool {
    is_violet_decree(info)
        || id_is(info, "JAIL_321")
        || is_fire_spell_payoff(info)
        || is_holy_shadow_payoff(info)
        || (!is_cosmetic_or_hero(info) && info.name.contains("机灵的即兴舞者"))
}

fn is_cards_played_turn_card(info: &CardInfo) -> bool {
    is_phoenix(info) || is_defias_wannabe(info)
}

fn parse_overload_amount(info: &CardInfo) -> Option<i32> {
    // Must genuinely have the Overload mechanic (payoff text such as Haywire Hornswog's
    // "reduces cost by (1)" must never be parsed as an Overload cost).
    let has_mechanic = info
        .mechanics
        .iter()
        .any(|m| m.eq_ignore_ascii_case("OVERLOAD"));
    if !has_mechanic {
        return None;
    }
    let text = strip_html(&info.text);
    let lower = text.to_lowercase();
    let (haystack, keyword) = if text.contains("过载") {
        (text.as_str(), "过载")
    } else if lower.contains("overload") {
        (lower.as_str(), "overload")
    } else {
        return None;
    };
    let idx = haystack.find(keyword)?;
    let after = &haystack[idx + keyword.len()..];
    // Strictly require the value immediately attached to the Overload keyword:
    // `过载：（N）` / `过载(N)` / `Overload: (N)` (optional spaces/punctuation).
    let trimmed = after.trim_start();
    let trimmed = trimmed
        .strip_prefix('：')
        .or_else(|| trimmed.strip_prefix(':'))
        .unwrap_or(trimmed)
        .trim_start();
    let trimmed = trimmed
        .strip_prefix('（')
        .or_else(|| trimmed.strip_prefix('('))
        .unwrap_or(trimmed)
        .trim_start();
    let digits: String = trimmed
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    let n = digits.parse::<i32>().ok()?;
    if n > 0 {
        Some(n)
    } else {
        None
    }
}

impl PlayerMechanicState {
    pub(super) fn observe_generic_player_tag(&mut self, up: &str, value: &str) {
        let Ok(v) = value.parse::<i32>() else {
            return;
        };
        match up {
            "OVERLOAD_THIS_GAME" => {
                self.overload_this_game_tag = Some(v.max(0));
                self.sync_effective_overload_field();
            }
            "OVERLOAD_OWED" => {
                let v = v.max(0);
                if v > self.overload_owed_last {
                    self.overload_owed_accumulated += v - self.overload_owed_last;
                }
                self.overload_owed_last = v;
                self.overload_owed_seen = true;
                self.sync_effective_overload_field();
            }
            "NUM_TIMES_HERO_POWER_USED_THIS_GAME" => {
                self.on_hero_power_use_tag(v);
            }
            _ => {}
        }
    }

    fn sync_effective_overload_field(&mut self) {
        self.overload_this_game = self.effective_overload_this_game();
    }

    pub fn effective_overload_this_game(&self) -> i32 {
        if let Some(v) = self.overload_this_game_tag {
            return v.max(0);
        }
        if self.overload_owed_seen {
            return self.overload_owed_accumulated.max(0);
        }
        self.overload_card_fallback.max(0)
    }

    pub(super) fn observe_generic_card(&mut self, _card_id: &str, info: Option<&CardInfo>) {
        let Some(ci) = info else {
            return;
        };
        if is_friendly_dead_game_card(ci) {
            self.mark_seen(SEEN_FRIENDLY_DEAD_GAME);
        }
        if is_friendly_dead_turn_card(ci) {
            self.mark_seen(SEEN_FRIENDLY_DEAD_TURN);
        }
        if is_remnant(ci) {
            self.mark_seen(SEEN_DEAD_TURN);
        }
        if is_cards_played_turn_card(ci) {
            self.mark_seen(SEEN_CARDS_PLAYED_TURN);
        }
        if is_spells_turn_card(ci) {
            self.mark_seen(SEEN_SPELLS_PLAYED_TURN);
        }
        if is_hornswog(ci) {
            self.mark_seen(SEEN_OVERLOAD);
        }
        if is_duke(ci) {
            self.mark_seen(SEEN_DISCARD);
        }
        if is_muradin(ci) {
            self.mark_seen(SEEN_FRIENDLY_ATTACKS);
        }
        if is_scullery(ci) {
            self.mark_seen(SEEN_HERO_ATTACKS);
        }
        if is_techysaurus(ci) {
            self.mark_seen(SEEN_NOT_IN_DECK);
        }
        if is_splintered_reality_card(ci) {
            self.mark_seen(SEEN_TREANT_DEAD);
        }
        if is_fel_fisher_card(ci) {
            self.mark_seen(SEEN_FEL_SPELLS);
        }
        if is_glowroot_lure_card(ci) {
            self.mark_seen(SEEN_HERO_POWER);
        }
        if is_devious_coyote_card(ci) {
            self.mark_seen(SEEN_HERO_DAMAGE);
        }
    }

    pub(super) fn record_card_played_generic(
        &mut self,
        _card_id: &str,
        info: Option<&CardInfo>,
        card_type: &str,
        from_initial_deck: bool,
    ) {
        self.cards_played_turn += 1;
        if !from_initial_deck {
            self.cards_not_in_deck += 1;
        }
        let effective_type = if !card_type.is_empty() {
            card_type
        } else {
            info.map(|i| i.card_type.as_str()).unwrap_or("")
        };
        if effective_type.eq_ignore_ascii_case("SPELL") {
            self.spells_played_turn += 1;
            if let Some(school) = info.and_then(|i| i.spell_school.as_deref()) {
                let up = school.to_uppercase();
                if !up.is_empty() {
                    if up == "FEL" {
                        self.fel_spells_cast_game += 1;
                    }
                    self.spell_schools_played_turn.insert(up);
                }
            }
        }
        if let Some(ci) = info {
            if let Some(n) = parse_overload_amount(ci) {
                self.overload_card_fallback += n;
                self.sync_effective_overload_field();
            }
        }
    }

    pub fn on_friendly_minion_died(&mut self) {
        self.friendly_dead_minions += 1;
        self.friendly_dead_minions_turn += 1;
    }

    pub fn on_any_minion_died(&mut self) {
        self.dead_minions_turn += 1;
    }

    pub fn on_card_discarded(&mut self) {
        self.cards_discarded += 1;
    }

    pub fn on_treant_death(&mut self) {
        self.treant_dead += 1;
    }

    pub fn on_attack(&mut self, is_hero: bool) {
        self.friendly_attacks += 1;
        if is_hero {
            self.hero_attacks += 1;
        }
    }
}

pub(super) fn build_generic_counters(
    state: &PlayerMechanicState,
    ctx: &CounterContext<'_>,
    card_db: &CardDb,
    out: &mut Vec<MechanicCounter>,
) {
    let mut has_friendly_dead_game = false;
    let mut has_aessina = false;
    let mut has_aessina_alt = false;
    let mut has_friendly_dead_turn = false;
    let mut has_sha_kar = false;
    let mut has_remnant = false;
    let mut has_phoenix = false;
    let mut has_defias_wannabe = false;
    let mut has_violet_decree = false;
    let mut has_spells_turn = false;
    let mut has_fire_spell_payoff = false;
    let mut has_holy_shadow_payoff = false;
    let mut has_hornswog = false;
    let mut has_duke = false;
    let mut has_muradin = false;
    let mut has_scullery = false;
    let mut has_techysaurus = false;
    let mut has_splintered = false;
    let mut has_fel_fisher = false;
    let mut has_glowroot = false;
    let mut has_coyote = false;

    scan_payoff_infos(state, ctx, card_db, |info| {
        if is_friendly_dead_game_card(info) {
            has_friendly_dead_game = true;
        }
        if is_aessina(info) {
            has_aessina = true;
        }
        if is_aessina_alt(info) {
            has_aessina_alt = true;
        }
        if is_friendly_dead_turn_card(info) {
            has_friendly_dead_turn = true;
        }
        if is_sha_kar(info) {
            has_sha_kar = true;
        }
        if is_remnant(info) {
            has_remnant = true;
        }
        if is_phoenix(info) {
            has_phoenix = true;
        }
        if is_defias_wannabe(info) {
            has_defias_wannabe = true;
        }
        if is_violet_decree(info) {
            has_violet_decree = true;
        }
        if is_spells_turn_card(info) {
            has_spells_turn = true;
        }
        if is_fire_spell_payoff(info) {
            has_fire_spell_payoff = true;
        }
        if is_holy_shadow_payoff(info) {
            has_holy_shadow_payoff = true;
        }
        if is_hornswog(info) {
            has_hornswog = true;
        }
        if is_duke(info) {
            has_duke = true;
        }
        if is_muradin(info) {
            has_muradin = true;
        }
        if is_scullery(info) {
            has_scullery = true;
        }
        if is_techysaurus(info) {
            has_techysaurus = true;
        }
        if is_splintered_reality_card(info) {
            has_splintered = true;
        }
        if is_fel_fisher_card(info) {
            has_fel_fisher = true;
        }
        if is_glowroot_lure_card(info) {
            has_glowroot = true;
        }
        if is_devious_coyote_card(info) {
            has_coyote = true;
        }
    });

    has_aessina |= state.has_seen_card("EDR_430");
    has_aessina_alt |= state.has_seen_card("EDR_941");
    has_sha_kar |= state.has_seen_card("BE_565");
    has_remnant |= state.has_seen_card("END_004");
    has_phoenix |= state.has_seen_card("FIR_919");
    has_defias_wannabe |= state.has_seen_card("JAIL_909");
    has_violet_decree |= state.has_seen_card("JAIL_735");
    has_fire_spell_payoff |= state.has_seen_card("CATA_EVENT_002") || state.has_seen_card("CATA_584");
    has_holy_shadow_payoff |= state.has_seen_card("TLC_819");
    has_hornswog |= state.has_seen_card("END_030");
    has_duke |= state.has_seen_card("CATA_493");
    has_muradin |= state.has_seen_card("CATA_568");
    has_scullery |= state.has_seen_card("JAIL_200");
    has_techysaurus |= state.has_seen_card("DINO_409");
    has_spells_turn |= has_violet_decree
        || has_fire_spell_payoff
        || has_holy_shadow_payoff
        || state.has_seen_card("JAIL_321");
    has_friendly_dead_turn |= has_sha_kar
        || ["BE_564", "BE_877", "JAIL_445", "EDR_491", "MEND_805"]
            .iter()
            .any(|id| state.has_seen_card(id));
    has_friendly_dead_game |= has_aessina || has_aessina_alt || state.has_seen(SEEN_FRIENDLY_DEAD_GAME);
    has_friendly_dead_turn |= state.has_seen(SEEN_FRIENDLY_DEAD_TURN);
    has_remnant |= state.has_seen(SEEN_DEAD_TURN);
    let show_cards_played_turn =
        has_phoenix || has_defias_wannabe || state.has_seen(SEEN_CARDS_PLAYED_TURN);
    has_spells_turn |= state.has_seen(SEEN_SPELLS_PLAYED_TURN);
    has_hornswog |= state.has_seen(SEEN_OVERLOAD);
    has_duke |= state.has_seen(SEEN_DISCARD);
    has_muradin |= state.has_seen(SEEN_FRIENDLY_ATTACKS);
    has_scullery |= state.has_seen(SEEN_HERO_ATTACKS);
    has_techysaurus |= state.has_seen(SEEN_NOT_IN_DECK);
    has_splintered |= state.has_seen(SEEN_TREANT_DEAD) || state.has_seen_card("END_009");
    has_fel_fisher |= state.has_seen(SEEN_FEL_SPELLS) || state.has_seen_card("CATA_529");
    has_glowroot |= state.has_seen(SEEN_HERO_POWER) || state.has_seen_card("EDR_477");
    has_coyote |= state.has_seen(SEEN_HERO_DAMAGE) || state.has_seen_card("TIME_047");

    // 1. Friendly minions died this game (Aessina / Starfall Surge)
    if has_friendly_dead_game {
        let count = state.friendly_dead_minions;
        let ready = count >= 20;
        let (value, sub_text, tone) = if has_aessina {
            (
                format!("{}/20", count),
                if ready {
                    Some("已就绪".to_string())
                } else {
                    Some(format!("差{}", 20 - count))
                },
                if ready {
                    "emerald"
                } else if count >= 15 {
                    "warning"
                } else if count > 0 {
                    "active"
                } else {
                    "neutral"
                },
            )
        } else {
            (
                format!("{}只", count),
                if has_aessina_alt {
                    Some(format!("伤{}", 1 + count))
                } else {
                    None
                },
                if count > 0 { "active" } else { "neutral" },
            )
        };
        let mut details = vec![format!("本局友方随从死亡：{} 个", count)];
        if has_aessina {
            details.push(if ready {
                "艾森娜（20 个门槛）已就绪！".to_string()
            } else {
                format!("艾森娜还需 {} 个友方随从死亡", 20 - count)
            });
        }
        if has_aessina_alt {
            details.push(format!("星涌术当前伤害：1 + {} = {} 点", count, 1 + count));
        }
        details.push("按随从死亡归属 controller 精确计数并去重".to_string());
        out.push(MechanicCounter {
            id: "friendly_dead_minions".to_string(),
            label: "友方阵亡".to_string(),
            value,
            sub_text,
            tone: tone.to_string(),
            details,
        });
    }

    // 2. Friendly minions died this turn (Broodqueen Sha'kar / Wastes Beast / etc.)
    if has_friendly_dead_turn {
        let count = state.friendly_dead_minions_turn;
        let ready = count >= 5;
        let (value, sub_text, tone) = if has_sha_kar {
            (
                format!("{}/5", count),
                if ready {
                    Some("冲锋就绪".to_string())
                } else {
                    Some(format!("差{}", 5 - count))
                },
                if ready {
                    "emerald"
                } else if count > 0 {
                    "active"
                } else {
                    "neutral"
                },
            )
        } else {
            (
                format!("{}只", count),
                if count > 0 {
                    Some("已触发".to_string())
                } else {
                    None
                },
                if count > 0 { "active" } else { "neutral" },
            )
        };
        let mut details = vec![format!("本回合友方随从死亡：{} 个", count)];
        if has_sha_kar {
            details.push(if ready {
                "巢穴女王沙卡尔已满足 5 个门槛！".to_string()
            } else {
                format!("巢穴女王沙卡尔还需 {} 个友方随从死亡", 5 - count)
            });
        }
        details.push(if count > 0 {
            "废土凶兽 / 饥渴洞窟 / 骨刃乱舞 / 荆棘大德鲁伊 / 捐助 本回合条件已满足".to_string()
        } else {
            "废土凶兽 / 饥渴洞窟 / 骨刃乱舞 / 荆棘大德鲁伊 / 捐助 尚未满足本回合条件".to_string()
        });
        details.push("每次回合切换自动清零".to_string());
        out.push(MechanicCounter {
            id: "friendly_dead_minions_turn".to_string(),
            label: "本回合阵亡".to_string(),
            value,
            sub_text,
            tone: tone.to_string(),
            details,
        });
    }

    // 3. All minions died this turn (Remnant of Rage)
    if has_remnant {
        let count = state.dead_minions_turn;
        let est_cost = (7 - count).max(0);
        out.push(MechanicCounter {
            id: "dead_minions_turn".to_string(),
            label: "本回合总阵亡".to_string(),
            value: format!("{}只", count),
            sub_text: Some(format!("现{}费", est_cost)),
            tone: if est_cost <= 0 {
                "emerald".to_string()
            } else if count > 0 {
                "active".to_string()
            } else {
                "neutral".to_string()
            },
            details: vec![
                format!("本回合总随从死亡：{} 个（敌我均计入）", count),
                format!("愤怒残魂 原 7 费 → 预计当前 {} 费", est_cost),
                "每次回合切换自动清零".to_string(),
            ],
        });
    }

    // 4. Cards played this turn (Everburning Phoenix / Defias Wannabe)
    if show_cards_played_turn {
        let count = state.cards_played_turn;
        let sub_text = if has_phoenix {
            Some(format!("现{}费", (4 - count).max(0)))
        } else if has_defias_wannabe {
            Some(format!("+{0}/+{0}", count))
        } else {
            None
        };
        let mut details = vec![
            format!("本回合已使用牌：{} 张", count),
            "每次回合切换自动清零".to_string(),
        ];
        if has_phoenix {
            details.insert(1, format!("永燃火凤 原 4 费 → 预计当前 {} 费", (4 - count).max(0)));
        }
        if has_defias_wannabe {
            details.insert(
                1,
                format!("迪菲亚跟风狗（连击）预计获得 +{0}/+{0}", count),
            );
        }
        out.push(MechanicCounter {
            id: "cards_played_turn".to_string(),
            label: "本回合用牌".to_string(),
            value: format!("{}张", count),
            sub_text,
            tone: if count > 0 {
                "active".to_string()
            } else {
                "neutral".to_string()
            },
            details,
        });
    }

    // 5. Spells played this turn (Code Violet)
    if has_spells_turn {
        let count = state.spells_played_turn;
        let ready = count >= 3;
        let (value, sub_text, tone) = if has_violet_decree {
            (
                format!("{}/3", count),
                if ready {
                    Some("就绪".to_string())
                } else {
                    Some(format!("差{}", 3 - count))
                },
                if ready {
                    "emerald"
                } else if count > 0 {
                    "active"
                } else {
                    "neutral"
                },
            )
        } else {
            (
                format!("{}个", count),
                if count > 0 {
                    Some("已施放".to_string())
                } else {
                    None
                },
                if count > 0 { "active" } else { "neutral" },
            )
        };
        let mut details = vec![
            format!("本回合已施放法术：{} 个", count),
            "每次回合切换自动清零".to_string(),
        ];
        if has_violet_decree {
            details.insert(
                1,
                if ready {
                    "紫罗兰条令已满足 3 个其他法术条件！".to_string()
                } else {
                    format!("紫罗兰条令还需 {} 个其他法术", 3 - count)
                },
            );
        }
        if !state.spell_schools_played_turn.is_empty() {
            let mut schools: Vec<&str> = SPELL_SCHOOLS
                .iter()
                .filter(|s| state.spell_schools_played_turn.contains(**s))
                .map(|s| spell_school_zh(s))
                .collect();
            schools.sort();
            details.push(format!("本回合已施放派系：{}", schools.join("、")));
        }
        if has_fire_spell_payoff {
            let has_fire = state.spell_schools_played_turn.contains("FIRE");
            details.push(format!(
                "本回合{}施放过火焰法术（怨毒焰魔 / 喷发火山）",
                if has_fire { "已" } else { "尚未" }
            ));
        }
        if has_holy_shadow_payoff {
            let has_holy = state.spell_schools_played_turn.contains("HOLY");
            let has_shadow = state.spell_schools_played_turn.contains("SHADOW");
            details.push(format!(
                "林歌海妖：神圣{} / 暗影{}",
                if has_holy { "✓" } else { "○" },
                if has_shadow { "✓" } else { "○" }
            ));
        }
        out.push(MechanicCounter {
            id: "spells_played_turn".to_string(),
            label: "本回合法术".to_string(),
            value,
            sub_text,
            tone: tone.to_string(),
            details,
        });
    }

    // 6. Overloaded mana crystals this game (Haywire Hornswog)
    if has_hornswog {
        let count = state.effective_overload_this_game();
        let est_cost = (6 - count).max(0);
        out.push(MechanicCounter {
            id: "overload_this_game".to_string(),
            label: "过载水晶".to_string(),
            value: format!("{}晶", count),
            sub_text: Some(format!("现{}费", est_cost)),
            tone: if est_cost <= 0 {
                "emerald".to_string()
            } else if count > 0 {
                "active".to_string()
            } else {
                "neutral".to_string()
            },
            details: vec![
                format!("本局已过载法力水晶：{} 个", count),
                format!("失控龙蛙 原 6 费 → 预计当前 {} 费", est_cost),
                "优先依据 PlayerEntity OVERLOAD_THIS_GAME / OVERLOAD_OWED 标签累计".to_string(),
            ],
        });
    }

    // 7. Cards discarded this game (Duke of Below)
    if has_duke {
        let count = state.cards_discarded;
        let buff = count * 2;
        out.push(MechanicCounter {
            id: "cards_discarded".to_string(),
            label: "本局弃牌".to_string(),
            value: format!("{}张", count),
            sub_text: Some(format!("+{0}/+{0}", buff)),
            tone: if count > 0 {
                "active".to_string()
            } else {
                "neutral".to_string()
            },
            details: vec![
                format!("本局已弃掉卡牌：{} 张", count),
                format!("地狱公爵预计获得 +{0}/+{0}（当前 {1}/{1}）", buff, 2 + buff),
                "按真实弃牌事件去重统计".to_string(),
            ],
        });
    }

    // 8. Friendly character attacks this game (Muradin's Last Stand)
    if has_muradin {
        let count = state.friendly_attacks;
        let est_cost = (9 - count).max(0);
        out.push(MechanicCounter {
            id: "friendly_attacks".to_string(),
            label: "友方攻击".to_string(),
            value: format!("{}次", count),
            sub_text: Some(format!("现{}费", est_cost)),
            tone: if est_cost <= 0 {
                "emerald".to_string()
            } else if count > 0 {
                "active".to_string()
            } else {
                "neutral".to_string()
            },
            details: vec![
                format!("本局友方角色累计攻击：{} 次", count),
                format!("其中英雄攻击：{} 次", state.hero_attacks),
                format!("穆拉丁的奋战 原 9 费 → 预计当前 {} 费", est_cost),
                "仅统计真实攻击结算，取消的拟攻击不计".to_string(),
            ],
        });
    }

    // 9. Hero attacks this game (Infest the Scullery)
    if has_scullery {
        let count = state.hero_attacks;
        out.push(MechanicCounter {
            id: "hero_attacks".to_string(),
            label: "英雄攻击".to_string(),
            value: format!("{}次", count),
            sub_text: None,
            tone: if count > 0 {
                "active".to_string()
            } else {
                "neutral".to_string()
            },
            details: vec![
                format!("本局英雄累计攻击：{} 次", count),
                format!("污染厨房已提升 {} 次", count),
                format!("友方角色总攻击：{} 次", state.friendly_attacks),
                "仅统计真实攻击结算，取消的拟攻击不计".to_string(),
            ],
        });
    }

    // 10. Cards played that didn't start in the deck (Techysaurus)
    if has_techysaurus {
        let count = state.cards_not_in_deck;
        let est_cost = (7 - count).max(0);
        out.push(MechanicCounter {
            id: "cards_not_in_deck".to_string(),
            label: "套外卡牌".to_string(),
            value: format!("{}张", count),
            sub_text: Some(format!("现{}费", est_cost)),
            tone: if est_cost <= 0 {
                "emerald".to_string()
            } else if count > 0 {
                "active".to_string()
            } else {
                "neutral".to_string()
            },
            details: vec![
                format!("本局使用套牌之外的卡牌：{} 张", count),
                format!("科技恐龙 原 7 费 → 预计当前 {} 费", est_cost),
                "含幸运币与衍生/发现/创建/变形来源，不含初始套牌普通牌".to_string(),
            ],
        });
    }
    // 11. Friendly Treants died this game (Splintered Reality)
    if has_splintered {
        let count = state.treant_dead;
        out.push(MechanicCounter {
            id: "treant_dead".to_string(),
            label: "树人阵亡".to_string(),
            value: format!("{}只", count),
            sub_text: if count > 0 {
                Some(format!("+{}/+{}", count, count))
            } else {
                None
            },
            tone: if count > 0 {
                "active".to_string()
            } else {
                "neutral".to_string()
            },
            details: vec![
                format!("本局友方树人死亡：{} 个", count),
                format!(
                    "破碎现实召唤的树人预计获得 +{0}/+{0}（{1}/{1}）",
                    count,
                    2 + count
                ),
                "仅统计树人随从死亡（不含古树等非树人）".to_string(),
            ],
        });
    }

    // 12. Fel spells cast this game (Ravenous Felfisher)
    if has_fel_fisher {
        let count = state.fel_spells_cast_game;
        let est_cost = (6 - count).max(0);
        out.push(MechanicCounter {
            id: "fel_spells".to_string(),
            label: "邪能法术".to_string(),
            value: format!("{}个", count),
            sub_text: Some(format!("现{}费", est_cost)),
            tone: if est_cost <= 0 {
                "emerald".to_string()
            } else if count > 0 {
                "active".to_string()
            } else {
                "neutral".to_string()
            },
            details: vec![
                format!("本局已施放邪能法术：{} 个", count),
                format!("贪婪的邪能钓鱼者 原 6 费 → 预计当前 {} 费", est_cost),
                "仅统计从手牌真实施放的邪能法术（排除延迟弃牌与奥秘入墓）".to_string(),
            ],
        });
    }

    // 13. Hero Power uses this game (Glowroot Lure)
    if has_glowroot {
        let count = state.effective_hero_power_use();
        let est_cost = (6 - count).max(0);
        out.push(MechanicCounter {
            id: "hero_power_use".to_string(),
            label: "英雄技能".to_string(),
            value: format!("{}次", count),
            sub_text: Some(format!("现{}费", est_cost)),
            tone: if est_cost <= 0 {
                "emerald".to_string()
            } else if count > 0 {
                "active".to_string()
            } else {
                "neutral".to_string()
            },
            details: vec![
                format!("本局已使用英雄技能：{} 次", count),
                format!("明根捕食花 原 6 费 → 预计当前 {} 费", est_cost),
                "优先依据 NUM_TIMES_HERO_POWER_USED_THIS_GAME 标签，缺标签时按 HERO_POWER PLAY 块兜底".to_string(),
            ],
        });
    }

    // 14. Enemy hero damage instances this turn (Devious Coyote)
    if has_coyote {
        let count = state.enemy_hero_damage_instances_turn;
        let est_cost = if let Some(obs) = state.coyote_observed_cost {
            obs.max(0)
        } else {
            (5 - count).max(0)
        };
        let mut details = vec![
            format!("本回合敌方英雄受到伤害次数：{} 次", count),
            format!("狡诈的郊狼 原 5 费 → 预计当前 {} 费", est_cost),
            "单次伤害同时击破护甲与生命只计 1 次".to_string(),
            "随回合切换清零".to_string(),
        ];
        if let Some(obs) = state.coyote_observed_cost {
            details.insert(1, format!("手牌/牌库观测费用：{} 费", obs));
        }
        out.push(MechanicCounter {
            id: "hero_damage_instances_turn".to_string(),
            label: "敌方英雄受击".to_string(),
            value: format!("{}次", count),
            sub_text: Some(format!("现{}费", est_cost)),
            tone: if est_cost <= 0 {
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
