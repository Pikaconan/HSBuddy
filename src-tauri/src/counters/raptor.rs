use super::*;

impl PlayerMechanicState {
    pub(super) fn observe_raptor_card(&mut self, _card_id: &str, info: Option<&CardInfo>) {
        let Some(ci) = info else {
            return;
        };
        if is_tyrande_card(ci) {
            self.mark_seen(SEEN_TYRANDE);
        }
        if is_aviana_card(ci) {
            self.mark_seen(SEEN_AVIANA);
        }
        if is_aviana_full_moon_card(ci) {
            self.mark_seen(SEEN_AVIANA);
            self.aviana_full_moon = true;
            self.aviana_turns_remaining = 0;
        }
        if is_ysondre_card(ci) {
            self.mark_seen(SEEN_YSONDRE);
        }
        if is_renferal_card(ci) {
            self.mark_seen(SEEN_RENFERAL);
        }
        if is_dive_quest_card(ci) {
            self.mark_seen(SEEN_DIVE_QUEST);
        }
    }

    pub(super) fn record_card_played_raptor(
        &mut self,
        _entity_id: i32,
        _card_id: &str,
        info: Option<&CardInfo>,
        card_type: &str,
    ) {
        let effective_type = if !card_type.is_empty() {
            card_type
        } else {
            info.map(|i| i.card_type.as_str()).unwrap_or("")
        };
        if let Some(ci) = info {
            if is_tyrande_card(ci) {
                self.tyrande_spells_remaining = 3;
                self.mark_seen(SEEN_TYRANDE);
            }
            if is_aviana_card(ci) {
                self.mark_seen(SEEN_AVIANA);
                if !self.aviana_full_moon && self.aviana_turns_remaining <= 0 {
                    self.aviana_turns_remaining = 3;
                }
            }
            if is_renferal_card(ci) {
                self.renferal_played_count += 1;
                self.mark_seen(SEEN_RENFERAL);
            }
            if is_dive_quest_card(ci) {
                self.dive_quest_active = true;
                self.dive_progress = 0;
                self.dive_completed = 0;
                self.dive_progress_tag_seen = false;
                self.dive_murlocs_summoned = 0;
                self.mark_seen(SEEN_DIVE_QUEST);
            }
        }
        // Tyrande's next-spell double-cast counter is consumed only by real spells
        // played from hand (never by SECRET -> GRAVEYARD or delayed discards).
        if effective_type.eq_ignore_ascii_case("SPELL") && self.tyrande_spells_remaining > 0 {
            self.tyrande_spells_remaining -= 1;
        }
    }

    pub(super) fn on_battlecry_triggered_raptor(&mut self, info: Option<&CardInfo>) {
        let Some(ci) = info else {
            return;
        };
        if is_tyrande_card(ci) {
            self.tyrande_spells_remaining = 3;
            self.mark_seen(SEEN_TYRANDE);
        }
        if is_aviana_card(ci) {
            self.mark_seen(SEEN_AVIANA);
            if !self.aviana_full_moon && self.aviana_turns_remaining <= 0 {
                self.aviana_turns_remaining = 3;
            }
        }
    }

    pub fn on_ysondre_death(&mut self) {
        self.ysondre_deaths += 1;
        self.mark_seen(SEEN_YSONDRE);
    }

    pub fn on_dive_quest_progress(&mut self, progress: i32) {
        if !self.dive_quest_active {
            return;
        }
        let v = progress.clamp(0, 6);
        if !self.dive_progress_tag_seen {
            // First observed tag only aligns the baseline; never invents a completion
            // from a stale fallback progress. If it already shows 6/6, settle one round.
            self.dive_progress_tag_seen = true;
            if v >= 6 {
                self.dive_completed = self.dive_completed.max(1);
            }
            self.dive_progress = v;
            return;
        }
        let prev = self.dive_progress;
        if v >= 6 {
            if prev < 6 {
                self.dive_completed += 1;
            }
        } else if v < prev {
            if prev >= 6 {
                // Already settled when reaching 6/6; wrap 6 -> 0 does not double count.
            } else if prev > 0 {
                // Direct >0 -> 0 skip (e.g. 5 -> 0) still settles one round.
                self.dive_completed += 1;
            }
        }
        self.dive_progress = v;
    }

    pub fn on_friendly_murloc_summoned(&mut self) {
        if !self.dive_quest_active {
            return;
        }
        self.dive_murlocs_summoned += 1;
        if !self.dive_progress_tag_seen {
            self.dive_completed = self.dive_murlocs_summoned / 6;
            self.dive_progress = self.dive_murlocs_summoned % 6;
        }
    }

    pub fn dive_quest_display_state(&self) -> (i32, i32) {
        if self.dive_progress_tag_seen {
            (self.dive_completed.max(0), self.dive_progress.max(0))
        } else {
            (
                self.dive_murlocs_summoned / 6,
                self.dive_murlocs_summoned % 6,
            )
        }
    }
}

pub(super) fn build_raptor_counters(
    state: &PlayerMechanicState,
    ctx: &CounterContext<'_>,
    card_db: &CardDb,
    out: &mut Vec<MechanicCounter>,
) {
    let mut has_tyrande = state.has_seen(SEEN_TYRANDE);
    let mut has_aviana = state.has_seen(SEEN_AVIANA);
    let mut has_ysondre = state.has_seen(SEEN_YSONDRE);
    let mut has_renferal = state.has_seen(SEEN_RENFERAL);
    let mut has_dive = state.has_seen(SEEN_DIVE_QUEST);
    scan_payoff_infos(state, ctx, card_db, |info| {
        if is_tyrande_card(info) {
            has_tyrande = true;
        }
        if is_aviana_card(info) || is_aviana_full_moon_card(info) {
            has_aviana = true;
        }
        if is_ysondre_card(info) {
            has_ysondre = true;
        }
        if is_renferal_card(info) {
            has_renferal = true;
        }
        if is_dive_quest_card(info) {
            has_dive = true;
        }
    });

    // 1. Tyrande (EDR_464): remaining double-cast spells, auto-hide at 0.
    if state.tyrande_spells_remaining > 0 {
        out.push(MechanicCounter {
            id: "tyrande".to_string(),
            label: "泰兰德".to_string(),
            value: format!("{}张", state.tyrande_spells_remaining),
            sub_text: Some("双施放".to_string()),
            tone: "active".to_string(),
            details: vec![
                format!(
                    "剩余双施放法术：{} 张",
                    state.tyrande_spells_remaining
                ),
                "每从手牌施放一张法术消耗 1 层".to_string(),
                "旧奥秘触发 / 延迟弃牌不消耗层数；归 0 自动隐藏".to_string(),
            ],
        });
    }

    // 2. Aviana, Elune's Chosen (EDR_895): 3-turn lunar cycle -> Full Moon.
    if has_aviana
        || state.aviana_turns_remaining > 0
        || state.aviana_full_moon
    {
        if state.aviana_full_moon {
            out.push(MechanicCounter {
                id: "aviana_elunes_chosen".to_string(),
                label: "艾维娜".to_string(),
                value: "满月".to_string(),
                sub_text: Some("全牌1费".to_string()),
                tone: "emerald".to_string(),
                details: vec![
                    "满月已升起：本局你的卡牌法力值消耗为（1）点".to_string(),
                    "月相演变已完成".to_string(),
                ],
            });
        } else if state.aviana_turns_remaining > 0 {
            out.push(MechanicCounter {
                id: "aviana_elunes_chosen".to_string(),
                label: "艾维娜".to_string(),
                value: format!("{}回合", state.aviana_turns_remaining),
                sub_text: Some("距满月".to_string()),
                tone: "active".to_string(),
                details: vec![
                    format!(
                        "月相演变剩余：{} 个己方回合",
                        state.aviana_turns_remaining
                    ),
                    "每个己方回合开始时推进 1 回合".to_string(),
                    "满月后本局所有卡牌法力值消耗为（1）点".to_string(),
                ],
            });
        } else {
            out.push(MechanicCounter {
                id: "aviana_elunes_chosen".to_string(),
                label: "艾维娜".to_string(),
                value: "未启动".to_string(),
                sub_text: None,
                tone: "neutral".to_string(),
                details: vec![
                    "尚未触发月相演变".to_string(),
                    "打出艾维娜后开启为期三回合的月相演变".to_string(),
                ],
            });
        }
    }

    // 3. Ysondre (EDR_465): real friendly deaths of the actual Ysondre body.
    if has_ysondre || state.ysondre_deaths > 0 {
        out.push(MechanicCounter {
            id: "ysondre".to_string(),
            label: "伊森德雷".to_string(),
            value: format!("{}次", state.ysondre_deaths),
            sub_text: if state.ysondre_deaths > 0 {
                Some(format!("召{}龙", state.ysondre_deaths))
            } else {
                None
            },
            tone: if state.ysondre_deaths > 0 {
                "active".to_string()
            } else {
                "neutral".to_string()
            },
            details: vec![
                format!("本局伊森德雷本体死亡：{} 次", state.ysondre_deaths),
                format!(
                    "亡语预计随机召唤 {} 条龙",
                    state.ysondre_deaths
                ),
                "被沉默后死亡仍计；被变形后再死亡不计".to_string(),
            ],
        });
    }

    // 4. Renferal, the Malignant (EDR_526): played count -> next trapped cards.
    if has_renferal || state.renferal_played_count > 0 {
        let next_trap = 1 + state.renferal_played_count.max(0);
        out.push(MechanicCounter {
            id: "renferal_the_malignant".to_string(),
            label: "雷弗拉尔".to_string(),
            value: format!("{}次", state.renferal_played_count),
            sub_text: Some(format!("困{}", next_trap)),
            tone: if state.renferal_played_count > 0 {
                "active".to_string()
            } else {
                "neutral".to_string()
            },
            details: vec![
                format!(
                    "本局已使用雷弗拉尔：{} 次",
                    state.renferal_played_count
                ),
                format!(
                    "下一次打出预计困住敌方手牌：{} 张",
                    next_trap
                ),
                "每使用过一次本随从，困住张数 +1".to_string(),
            ],
        });
    }

    // 5. Dive the Golakka Depths (TLC_426): repeatable Murloc quest.
    if has_dive || state.dive_quest_active {
        let (completed, progress) = state.dive_quest_display_state();
        out.push(MechanicCounter {
            id: "dive_the_golakka_depths".to_string(),
            label: "葛拉卡任务".to_string(),
            value: format!("{}轮", completed),
            sub_text: Some(format!("{}/6", progress)),
            tone: if completed > 0 {
                "emerald".to_string()
            } else if progress > 0 || state.dive_quest_active {
                "active".to_string()
            } else {
                "neutral".to_string()
            },
            details: vec![
                format!(
                    "已完成轮数：{}（召唤的鱼人永久 +{}/+{}）",
                    completed, completed, completed
                ),
                format!("当前轮进度：{}/6", progress),
                if state.dive_progress_tag_seen {
                    "进度来源：任务实体 QUEST_PROGRESS 标签校准".to_string()
                } else {
                    format!(
                        "进度来源：己方召唤鱼人计数兜底（累计 {} 个）",
                        state.dive_murlocs_summoned
                    )
                },
            ],
        });
    }
}
