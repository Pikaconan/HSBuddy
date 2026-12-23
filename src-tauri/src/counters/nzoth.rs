use super::*;

impl PlayerMechanicState {
    pub(super) fn observe_nzoth_card(&mut self, card_id: &str, info: Option<&CardInfo>) {
        if let Some(ci) = info {
            if is_nzoth_card(ci) {
                self.seen_nzoth_card = true;
                self.mark_seen(SEEN_NZOTH);
                if is_nzoth_base_card(ci) && ci.cost > 0 {
                    self.nzoth_base_cost = ci.cost;
                }
            }
        } else if card_id.eq_ignore_ascii_case("BE_017") {
            self.seen_nzoth_card = true;
            self.mark_seen(SEEN_NZOTH);
        }
    }

    pub(super) fn record_card_played_nzoth(&mut self, _card_id: &str, info: Option<&CardInfo>) {
        if let Some(ci) = info {
            if is_nzoth_card(ci) {
                self.seen_nzoth_card = true;
                self.mark_seen(SEEN_NZOTH);
                if is_nzoth_base_card(ci) && ci.cost > 0 {
                    self.nzoth_base_cost = ci.cost;
                }
            }
        }
    }

    /// Called when a live N'Zoth entity reports a `COST` tag (hand/deck cost calibration).
    pub fn on_nzoth_cost_observed(&mut self, base_cost: i32, observed_cost: i32) {
        self.on_nzoth_cost_observed_entity(0, base_cost, observed_cost);
    }

    pub fn on_nzoth_cost_observed_entity(
        &mut self,
        entity_id: i32,
        base_cost: i32,
        observed_cost: i32,
    ) {
        if base_cost > 0 {
            self.nzoth_base_cost = base_cost;
        }
        if observed_cost >= 0 {
            self.nzoth_observed_cost = Some(observed_cost);
            self.nzoth_observed_cost_entity = Some(entity_id);
            self.seen_nzoth_card = true;
            self.mark_seen(SEEN_NZOTH);
        }
    }

    /// Clear live COST calibration when the observed N'Zoth entity leaves HAND/DECK
    /// (or transforms away), so stale costs never override the summon-based estimate.
    pub fn on_nzoth_cost_entity_left(&mut self, entity_id: i32) {
        if self.nzoth_observed_cost_entity == Some(entity_id) {
            self.nzoth_observed_cost = None;
            self.nzoth_observed_cost_entity = None;
        }
    }

    /// Count a minion that actually entered PLAY from a non-PLAY zone. Deduplicated per
    /// in-play entity id so FULL_ENTITY + TAG_CHANGE(ZONE=PLAY) + SHOW_ENTITY never double count;
    /// bounced and replayed entities are counted again after leaving PLAY.
    pub fn on_minion_entered_play(
        &mut self,
        entity_id: i32,
        is_minion: bool,
        is_deathrattle: bool,
    ) -> bool {
        if !is_minion || !is_deathrattle {
            return false;
        }
        if self.nzoth_in_play_counted.insert(entity_id) {
            self.nzoth_deathrattle_summoned += 1;
            true
        } else {
            false
        }
    }

    pub fn on_entity_left_play(&mut self, entity_id: i32) {
        self.nzoth_in_play_counted.remove(&entity_id);
    }

    pub fn effective_nzoth_discount(&self) -> i32 {
        let base = if self.nzoth_base_cost > 0 {
            self.nzoth_base_cost
        } else {
            NZOTH_BASE_COST
        };
        if let Some(obs) = self.nzoth_observed_cost {
            return base - obs.max(0);
        }
        self.nzoth_deathrattle_summoned
    }

    pub fn effective_nzoth_cost(&self) -> i32 {
        let base = if self.nzoth_base_cost > 0 {
            self.nzoth_base_cost
        } else {
            NZOTH_BASE_COST
        };
        if let Some(obs) = self.nzoth_observed_cost {
            return obs.max(0);
        }
        (base - self.nzoth_deathrattle_summoned).max(0)
    }
}

pub(super) fn build_nzoth_counters(
    state: &PlayerMechanicState,
    ctx: &CounterContext<'_>,
    card_db: &CardDb,
    out: &mut Vec<MechanicCounter>,
) {
    let mut has_nzoth = state.has_seen(SEEN_NZOTH) || state.seen_nzoth_card;
    scan_payoff_infos(state, ctx, card_db, |info| {
        if is_nzoth_card(info) {
            has_nzoth = true;
        }
    });
    if !has_nzoth {
        return;
    }

    let base = if state.nzoth_base_cost > 0 {
        state.nzoth_base_cost
    } else {
        NZOTH_BASE_COST
    };
    let discount = state.effective_nzoth_discount();
    let est_cost = state.effective_nzoth_cost();
    let count = state.nzoth_deathrattle_summoned;

    let discount_text = if discount >= 0 {
        format!("累计减费：-{} 费", discount)
    } else {
        format!("累计减费：+{} 费", -discount)
    };
    let mut details = vec![
        format!("原 {} 费 → 预计当前 {} 费", base, est_cost),
        discount_text,
        format!("本局已召唤亡语随从：{} 个", count),
    ];
    if let Some(obs) = state.nzoth_observed_cost {
        details.push(format!("手牌/牌库观测费用：{} 费", obs));
    }
    details.push("仅统计实际入场召唤的亡语随从（不含武器/地标/法术）".to_string());

    out.push(MechanicCounter {
        id: "nzoth_dreams_end".to_string(),
        label: "恩佐斯".to_string(),
        value: format!("{}只", count),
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
