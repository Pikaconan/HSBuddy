use super::*;

impl PlayerMechanicState {
    pub(super) fn observe_deathknight_player_tag(&mut self, up: &str, value: &str) {
        let Ok(v) = value.parse::<i32>() else {
            return;
        };
        match up {
            "CORPSES" => {
                let v = v.max(0);
                if self.corpses_tag_seen && v < self.corpses_tag {
                    self.corpses_saw_decrease = true;
                    self.corpses_spent_fallback += self.corpses_tag - v;
                }
                if v > self.corpses_max_seen {
                    self.corpses_max_seen = v;
                }
                self.corpses_tag = v;
                self.corpses_tag_seen = true;
            }
            "CORPSES_SPENT_THIS_GAME" => {
                self.corpses_spent_tag = Some(v.max(0));
            }
            _ => {}
        }
    }

    pub(super) fn observe_deathknight_card(&mut self, _card_id: &str, info: Option<&CardInfo>) {
        let Some(ci) = info else {
            return;
        };
        if is_uldir_card(ci) {
            self.mark_seen(SEEN_ULDIR);
        }
        if is_ghuun_card(ci) {
            self.mark_seen(SEEN_GHUUN);
        }
        if is_corpse_card(ci) {
            self.mark_seen(SEEN_CORPSE);
        }
    }

    pub(super) fn record_card_played_deathknight(
        &mut self,
        entity_id: i32,
        _card_id: &str,
        info: Option<&CardInfo>,
    ) {
        let Some(ci) = info else {
            return;
        };
        if let Some(rc) = &ci.rune_cost {
            let mut bits = 0u8;
            if rc.blood > 0 {
                bits |= ULDIR_BIT_BLOOD;
                self.ghuun_blood_runes += rc.blood as i32;
            }
            if rc.frost > 0 {
                bits |= ULDIR_BIT_FROST;
            }
            if rc.unholy > 0 {
                bits |= ULDIR_BIT_UNHOLY;
            }
            // A played rune card lights every Uldir Quarantine location already in play.
            // The newly played Uldir itself is inserted afterwards with 0/3, so it never
            // self-unlocks, while a second Uldir can unlock the first one.
            if bits != 0 {
                for mask in self.uldir_instances.values_mut() {
                    *mask |= bits;
                }
            }
            if is_uldir_card(ci) && entity_id > 0 {
                self.uldir_instances.insert(entity_id, 0);
            }
            self.refresh_uldir_display_mask();
        }
        if is_corpse_card(ci) {
            self.mark_seen(SEEN_CORPSE);
        }
    }

    fn refresh_uldir_display_mask(&mut self) {
        self.uldir_runes_mask = self
            .uldir_instances
            .values()
            .copied()
            .max_by_key(|m| (m.count_ones(), *m))
            .unwrap_or(0);
    }

    pub fn uldir_instance_mask(&self, entity_id: i32) -> u8 {
        self.uldir_instances.get(&entity_id).copied().unwrap_or(0)
    }

    pub fn on_uldir_entity_left(&mut self, entity_id: i32) {
        if self.uldir_instances.remove(&entity_id).is_some() {
            self.refresh_uldir_display_mask();
        }
    }

    /// Available corpses. Real logs show `CORPSES` increasing by 1 per friendly minion death;
    /// some versions expose cumulative gained `CORPSES` alongside `CORPSES_SPENT_THIS_GAME`
    /// while others emit current available `CORPSES` (which decreases when spending).
    /// We detect a decrease in `CORPSES` and switch to available-direct semantics automatically.
    pub fn corpses_available(&self) -> i32 {
        if !self.corpses_tag_seen {
            return 0;
        }
        if self.corpses_saw_decrease {
            self.corpses_tag.max(0)
        } else {
            let spent = self.corpses_spent_tag.unwrap_or(0).max(0);
            (self.corpses_tag - spent).max(0)
        }
    }

    pub fn corpses_spent(&self) -> i32 {
        if let Some(spent) = self.corpses_spent_tag {
            spent.max(0)
        } else {
            self.corpses_spent_fallback.max(0)
        }
    }

    pub fn corpses_gained(&self) -> i32 {
        self.corpses_available() + self.corpses_spent()
    }
}

pub(super) fn build_deathknight_counters(
    state: &PlayerMechanicState,
    ctx: &CounterContext<'_>,
    card_db: &CardDb,
    out: &mut Vec<MechanicCounter>,
) {
    let mut has_corpse_card = false;
    let mut has_uldir = false;
    let mut has_ghuun = false;
    scan_payoff_infos(state, ctx, card_db, |info| {
        if is_corpse_card(info) {
            has_corpse_card = true;
        }
        if is_uldir_card(info) {
            has_uldir = true;
        }
        if is_ghuun_card(info) {
            has_ghuun = true;
        }
    });

    // 1. Death Knight Corpses
    let is_dk = ctx.player_class.eq_ignore_ascii_case("DEATHKNIGHT");
    let show_corpses = is_dk || has_corpse_card || state.corpses_spent() > 0;
    if show_corpses {
        let available = state.corpses_available();
        let spent = state.corpses_spent();
        let gained = state.corpses_gained();
        out.push(MechanicCounter {
            id: "corpses".to_string(),
            label: "残骸".to_string(),
            value: format!("{}", available),
            sub_text: if spent > 0 {
                Some(format!("耗{}", spent))
            } else {
                None
            },
            tone: if available > 0 {
                "active".to_string()
            } else {
                "neutral".to_string()
            },
            details: vec![
                format!("当前可用残骸：{} 份", available),
                format!("本局累计消耗残骸：{} 份", spent),
                format!("本局累计获得残骸：{} 份", gained),
                "可用残骸随获得/消耗实时校准".to_string(),
            ],
        });
    }

    // 2. Uldir Quarantine (BE_780)
    if has_uldir || state.has_seen(SEEN_ULDIR) || state.has_seen_card("BE_780") {
        let mask = state.uldir_runes_mask;
        let done = mask.count_ones() as i32;
        let mut lit: Vec<&str> = Vec::new();
        if mask & ULDIR_BIT_BLOOD != 0 {
            lit.push("血");
        }
        if mask & ULDIR_BIT_FROST != 0 {
            lit.push("冰");
        }
        if mask & ULDIR_BIT_UNHOLY != 0 {
            lit.push("邪");
        }
        out.push(MechanicCounter {
            id: "uldir_runes".to_string(),
            label: "奥迪尔".to_string(),
            value: format!("{}/3", done),
            sub_text: if lit.is_empty() {
                None
            } else {
                Some(lit.join("·"))
            },
            tone: if done >= 3 {
                "emerald".to_string()
            } else if done > 0 {
                "active".to_string()
            } else {
                "neutral".to_string()
            },
            details: vec![
                format!(
                    "{} 鲜血符文{}",
                    if mask & ULDIR_BIT_BLOOD != 0 { "✓" } else { "○" },
                    if mask & ULDIR_BIT_BLOOD != 0 { "（已使用）" } else { "" }
                ),
                format!(
                    "{} 冰霜符文{}",
                    if mask & ULDIR_BIT_FROST != 0 { "✓" } else { "○" },
                    if mask & ULDIR_BIT_FROST != 0 { "（已使用）" } else { "" }
                ),
                format!(
                    "{} 邪恶符文{}",
                    if mask & ULDIR_BIT_UNHOLY != 0 { "✓" } else { "○" },
                    if mask & ULDIR_BIT_UNHOLY != 0 { "（已使用）" } else { "" }
                ),
                if done >= 3 {
                    "三种符文均已使用，奥迪尔隔离区已开启".to_string()
                } else if state.uldir_instances.is_empty() {
                    "奥迪尔隔离区尚未入场（牌库/手牌中显示 0/3）".to_string()
                } else {
                    format!("还需点亮 {} 种符文才能开启", 3 - done)
                },
            ],
        });
    }

    // 3. G'huun Blood Runes (BE_287)
    if has_ghuun || state.has_seen(SEEN_GHUUN) || state.has_seen_card("BE_287") {
        let runes = state.ghuun_blood_runes;
        let steal = 6 + runes;
        out.push(MechanicCounter {
            id: "ghuun_blood_runes".to_string(),
            label: "戈霍恩".to_string(),
            value: format!("{}红", runes),
            sub_text: Some(format!("吸{}", steal)),
            tone: if runes > 0 {
                "active".to_string()
            } else {
                "neutral".to_string()
            },
            details: vec![
                format!("本局已使用鲜血符文：{} 个", runes),
                format!("预计偷取生命值：6 + {} = {} 点", runes, steal),
                "基础偷取 6 点，每使用 1 个鲜血符文 +1 点".to_string(),
            ],
        });
    }
}
