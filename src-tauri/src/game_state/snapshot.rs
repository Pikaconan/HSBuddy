//! Project the current state without replaying events or mutating tracking data.
use super::{is_coin_card, Entity, GameState, PlayerGraveyardLog};
use crate::card_db::CardDb;
use crate::counters::{
    build_mechanic_counters, is_yshaarj_card, CounterContext, PlayerMechanicState,
};
use crate::models::{GameStateSnapshot, GraveyardSnapshot, OpponentHandCard, ResolvedDeckCard};
use std::collections::{HashMap, HashSet};

impl GameState {
    fn opponent_hand_snapshot(&self, opp_pid: i32, card_db: &CardDb) -> Vec<OpponentHandCard> {
        let mut attachments_by_target: HashMap<i32, Vec<String>> = HashMap::new();
        for ent in self.entities.values() {
            if matches!(ent.zone.as_str(), "PLAY" | "HAND")
                && ent.card_type == "ENCHANTMENT"
                && !ent.card_id.is_empty()
            {
                if let Some(target_id) =
                    ent.tags.get("ATTACHED").and_then(|v| v.parse::<i32>().ok())
                {
                    let ench_name = card_db
                        .get_by_id(&ent.card_id)
                        .map(|c| c.name.clone())
                        .filter(|n| !n.is_empty())
                        .unwrap_or_else(|| ent.card_id.clone());
                    attachments_by_target
                        .entry(target_id)
                        .or_default()
                        .push(ench_name);
                }
            }
        }

        let mut opponent_hand: Vec<OpponentHandCard> = self
            .entities
            .values()
            .filter(|e| e.controller == opp_pid && e.zone == "HAND")
            .map(|e| {
                let effective_cid = if e.hide_from_opponent_hand {
                    None
                } else if !e.card_id.is_empty() {
                    Some(e.card_id.as_str())
                } else if !e.remembered_card_id.is_empty() {
                    Some(e.remembered_card_id.as_str())
                } else {
                    None
                };

                // Creator resolution priority: DISPLAYED_CREATOR > CREATOR > CREATOR_DBID
                let creator_info = e
                    .displayed_creator_id
                    .and_then(|cid| self.entities.get(&cid))
                    .and_then(|ce| {
                        let cid = if !ce.card_id.is_empty() {
                            &ce.card_id
                        } else {
                            &ce.remembered_card_id
                        };
                        card_db.get_by_id(cid)
                    })
                    .or_else(|| {
                        e.creator_id
                            .and_then(|cid| self.entities.get(&cid))
                            .and_then(|ce| {
                                let cid = if !ce.card_id.is_empty() {
                                    &ce.card_id
                                } else {
                                    &ce.remembered_card_id
                                };
                                card_db.get_by_id(cid)
                            })
                    })
                    .or_else(|| e.creator_dbf_id.and_then(|dbf| card_db.get_by_dbf(dbf)));

                let creator_name = creator_info.map(|info| info.name.clone());
                let creator_card_id = creator_info.map(|info| info.card_id.clone());

                let revealed_info = effective_cid.and_then(|cid| card_db.get_by_id(cid));
                let base_cost = revealed_info.map(|c| c.cost);
                let tag_cost = e.tags.get("COST").and_then(|v| v.parse::<i32>().ok());
                let current_cost = tag_cost.or(base_cost);

                let buff_attack = match (
                    revealed_info.and_then(|c| c.attack),
                    e.tags.get("ATK").and_then(|v| v.parse::<i32>().ok()),
                ) {
                    (Some(base), Some(cur)) => cur - base,
                    _ => 0,
                };
                let buff_health = match (
                    revealed_info.and_then(|c| c.health),
                    e.tags.get("HEALTH").and_then(|v| v.parse::<i32>().ok()),
                ) {
                    (Some(base), Some(cur)) => cur - base,
                    _ => 0,
                };
                let enchantment_names = attachments_by_target
                    .get(&e.id)
                    .cloned()
                    .unwrap_or_default();
                let cost_changed =
                    matches!((base_cost, current_cost), (Some(b), Some(c)) if b != c);
                let is_buffed = buff_attack > 0
                    || buff_health > 0
                    || !enchantment_names.is_empty()
                    || cost_changed;

                let is_coin = effective_cid
                    .map(|cid| is_coin_card(cid, card_db))
                    .unwrap_or(false);
                let is_generated = e.displayed_creator_id.is_some()
                    || e.creator_id.is_some()
                    || e.creator_dbf_id.is_some()
                    || e.origin_kind == "GENERATED";
                // SHOW_ENTITY can reveal a coin after the initial HAND tag.
                let origin_kind = if is_coin {
                    "COIN".to_string()
                } else if !e.origin_kind.is_empty() {
                    e.origin_kind.clone()
                } else if is_generated {
                    "GENERATED".to_string()
                } else if e.is_mulligan_kept {
                    "MULLIGAN".to_string()
                } else {
                    "DRAW".to_string()
                };

                OpponentHandCard {
                    entity_id: e.id,
                    zone_position: e.zone_position,
                    turn_acquired: e.turn_entered_hand.max(1),
                    is_mulligan: !is_coin && e.is_mulligan_kept,
                    is_coin,
                    is_generated,
                    creator_name,
                    creator_card_id,
                    origin_kind,
                    revealed_card_id: effective_cid.map(|s| s.to_string()),
                    revealed_name: revealed_info
                        .map(|c| c.name.clone())
                        .or_else(|| effective_cid.map(|s| s.to_string())),
                    cost: current_cost,
                    base_cost,
                    current_cost,
                    buff_attack,
                    buff_health,
                    enchantment_names,
                    is_buffed,
                }
            })
            .collect();
        opponent_hand.sort_by_key(|c| (c.zone_position, c.entity_id));

        opponent_hand
    }

    fn played_snapshot(
        &self,
        ids: &HashSet<i32>,
        pid: i32,
        card_db: &CardDb,
    ) -> Vec<ResolvedDeckCard> {
        let mut played_map: HashMap<String, ResolvedDeckCard> = HashMap::new();
        for &eid in ids {
            if let Some(ent) = self.entities.get(&eid) {
                if ent.card_id.is_empty() || ent.controller != pid {
                    continue;
                }
                let info = card_db.get_by_id(&ent.card_id);
                let item = played_map.entry(ent.card_id.clone()).or_insert_with(|| {
                    ResolvedDeckCard::from_card_info(
                        0,
                        ent.card_id.clone(),
                        ent.card_id.clone(),
                        info,
                        0,
                        0,
                        ent.creator_id.is_some(),
                    )
                });
                item.count += 1;
                item.remaining += 1;
            }
        }
        let mut played: Vec<ResolvedDeckCard> = played_map.into_values().collect();
        played.sort_by(|a, b| a.cost.cmp(&b.cost).then_with(|| a.name.cmp(&b.name)));

        played
    }

    fn turn_timer(&self, player_turn_num: i32) -> (i32, i32) {
        let turn_duration = if self.phase == "MULLIGAN" {
            75
        } else if let Some(&secs) = self.player_timeouts.get(&self.current_player_id) {
            secs
        } else {
            match player_turn_num {
                0 | 1 => 45,
                2 => 55,
                _ => 75,
            }
        };
        let wall_elapsed = self
            .turn_started_at
            .map(|t| t.elapsed().as_secs() as i32)
            .unwrap_or(0);
        let elapsed = match (self.log_clock_secs, self.turn_started_log_secs) {
            (Some(now_log), Some(turn_log)) if now_log >= turn_log => {
                let since_last_log = self
                    .last_log_wall
                    .map(|w| w.elapsed().as_secs_f64())
                    .unwrap_or(0.0);
                ((now_log - turn_log + since_last_log).floor() as i32).max(wall_elapsed)
            }
            _ => wall_elapsed,
        };
        let turn_seconds_remaining = if self.in_game {
            (turn_duration - elapsed).max(0)
        } else {
            turn_duration
        };

        (turn_duration, turn_seconds_remaining)
    }

    pub fn snapshot(&self, card_db: &CardDb) -> GameStateSnapshot {
        let local_pid = self.local_player_id;
        let opp_pid = if local_pid == 1 { 2 } else { 1 };

        let (player_deck, player_deck_count) = self.player_deck_snapshot(local_pid, card_db);

        let mut player_hand_entities: Vec<&Entity> = self
            .entities
            .values()
            .filter(|e| e.controller == local_pid && e.zone == "HAND")
            .collect();
        player_hand_entities.sort_by_key(|e| (e.zone_position, e.id));
        let player_hand_count = player_hand_entities.len() as i32;
        let player_hand: Vec<ResolvedDeckCard> = player_hand_entities
            .into_iter()
            .map(|ent| {
                let info = card_db.get_by_id(&ent.card_id);
                let card_id = if ent.card_id.is_empty() {
                    format!("ENT_{}", ent.id)
                } else {
                    ent.card_id.clone()
                };
                let fallback_name = if ent.card_id.is_empty() {
                    "未知手牌".to_string()
                } else {
                    ent.card_id.clone()
                };
                ResolvedDeckCard::from_card_info(
                    0,
                    card_id,
                    fallback_name,
                    info,
                    1,
                    1,
                    ent.creator_id.is_some(),
                )
            })
            .collect();

        let draw_prob_one = if player_deck_count > 0 {
            (1.0 / player_deck_count as f64) * 100.0
        } else {
            0.0
        };
        let draw_prob_two = if player_deck_count > 0 {
            ((2.0 / player_deck_count as f64).min(1.0)) * 100.0
        } else {
            0.0
        };

        let player_played = self.played_snapshot(&self.player_played_entities, local_pid, card_db);
        let opponent_played =
            self.played_snapshot(&self.opponent_played_entities, opp_pid, card_db);
        let opponent_hand = self.opponent_hand_snapshot(opp_pid, card_db);
        // Highlander / Deck Duplicate Status
        let deck_status = self.compute_deck_status(&player_deck, local_pid, card_db);

        // Known Deck Top / Bottom Order
        let player_remaining_by_cid: HashMap<String, i32> = {
            let mut m = HashMap::new();
            for c in &player_deck {
                if c.remaining > 0 {
                    *m.entry(c.card_id.clone()).or_insert(0) += c.remaining;
                }
            }
            m
        };
        let player_deck_top = self.resolve_deck_order_list(local_pid, true, None, card_db);
        let player_deck_bottom = self.resolve_deck_order_list(
            local_pid,
            false,
            if self.active_deck.is_some() || !player_remaining_by_cid.is_empty() {
                Some(&player_remaining_by_cid)
            } else {
                None
            },
            card_db,
        );
        let opponent_deck_top = self.resolve_deck_order_list(opp_pid, true, None, card_db);
        let opponent_known_deck = self.compute_opponent_known_deck(opp_pid, card_db);

        // Graveyard Snapshots
        let player_graveyard = self
            .graveyards
            .get(&local_pid)
            .map(|g| build_graveyard_snapshot(g, card_db))
            .unwrap_or_default();
        let opponent_graveyard = self
            .graveyards
            .get(&opp_pid)
            .map(|g| build_graveyard_snapshot(g, card_db))
            .unwrap_or_default();

        // Sideboard Groups (e.g. E.T.C., Zilliax Deluxe 3000) with live used-card deduction
        let player_sideboards = self.compute_player_sideboards(local_pid, card_db);

        let opponent_deck_count = self
            .entities
            .values()
            .filter(|e| e.controller == opp_pid && e.zone == "DECK")
            .count() as i32;

        // Check whether local player's live deck (or hand before play) contains Y'Shaarj
        let has_yshaarj_in_live_deck = self.entities.values().any(|e| {
            e.controller == local_pid
                && matches!(e.zone.as_str(), "DECK" | "HAND")
                && !e.card_id.is_empty()
                && card_db
                    .get_by_id(&e.card_id)
                    .map(is_yshaarj_card)
                    .unwrap_or(false)
        });

        let player_fatigue = *self.player_fatigue.get(&local_pid).unwrap_or(&0);
        let opponent_fatigue = *self.player_fatigue.get(&opp_pid).unwrap_or(&0);

        let player_class_for_counters = self
            .player_classes
            .get(&local_pid)
            .cloned()
            .or_else(|| self.active_deck.as_ref().map(|d| d.hero_class.clone()))
            .unwrap_or_else(|| "NEUTRAL".to_string());
        let opponent_class_for_counters = self
            .player_classes
            .get(&opp_pid)
            .cloned()
            .unwrap_or_else(|| "NEUTRAL".to_string());
        let player_live_cards: Vec<&crate::models::CardInfo> = self
            .entities
            .values()
            .filter(|e| {
                e.controller == local_pid
                    && matches!(e.zone.as_str(), "DECK" | "HAND" | "PLAY")
                    && !e.card_id.is_empty()
            })
            .filter_map(|e| card_db.get_by_id(&e.card_id))
            .collect();
        let opponent_live_cards: Vec<&crate::models::CardInfo> = self
            .entities
            .values()
            .filter(|e| {
                e.controller == opp_pid
                    && matches!(e.zone.as_str(), "DECK" | "HAND" | "PLAY")
                    && !e.card_id.is_empty()
            })
            .filter_map(|e| card_db.get_by_id(&e.card_id))
            .collect();

        // Standard Mechanic Counters (legacy + N'Zoth / Death Knight / generic / fabled)
        let player_counter_ctx = CounterContext {
            is_local_player: true,
            in_game: self.in_game,
            turn: self.turn,
            deck_remaining: player_deck_count,
            fatigue: player_fatigue,
            active_deck: self.active_deck.as_ref(),
            has_yshaarj_in_live_deck,
            player_class: &player_class_for_counters,
            live_cards: &player_live_cards,
        };
        let opponent_counter_ctx = CounterContext {
            is_local_player: false,
            in_game: self.in_game,
            turn: self.turn,
            deck_remaining: opponent_deck_count,
            fatigue: opponent_fatigue,
            active_deck: None,
            has_yshaarj_in_live_deck: false,
            player_class: &opponent_class_for_counters,
            live_cards: &opponent_live_cards,
        };
        let player_counters = build_mechanic_counters(
            self.mechanic_states
                .get(&local_pid)
                .unwrap_or(&PlayerMechanicState::default()),
            &player_counter_ctx,
            card_db,
        );
        let opponent_counters = build_mechanic_counters(
            self.mechanic_states
                .get(&opp_pid)
                .unwrap_or(&PlayerMechanicState::default()),
            &opponent_counter_ctx,
            card_db,
        );

        // Discover pool preview is queried on-demand via hover (pre-play deck/hand cards and
        // opponent's unrevealed discovered hand cards) rather than auto-popping after the
        // local player is already locked into the 3-choice screen.
        let active_discover_pool = None;

        // Face-reachable Board Attack Calculator (respects Windfury/Frozen/CantAttack/CantAttackHeroes/Rush/Charge/Dormant/Launchpad/Exhausted/Titan)
        let (player_board_attack, player_ready_attack) =
            self.compute_board_attack(local_pid, card_db);
        let (opponent_board_attack, opponent_ready_attack) =
            self.compute_board_attack(opp_pid, card_db);

        let local_mulligan_done = self
            .player_mulligan_states
            .get(&local_pid)
            .map(|s| matches!(s.as_str(), "DEALING" | "WAITING" | "DONE"))
            .unwrap_or(false);

        // Turn / Mulligan timer (driven by Power.log `tag=TIMEOUT`: T1=45s, T2=55s, T3+=75s; Mulligan=75s)
        let player_turn_num = (self.turn + 1) / 2;
        let (turn_duration, turn_seconds_remaining) = self.turn_timer(player_turn_num);
        GameStateSnapshot {
            in_game: self.in_game,
            scene: self.scene.clone(),
            phase: self.phase.clone(),
            game_format: self.game_format.clone(),
            turn: player_turn_num,
            is_player_turn: self.current_player_id == local_pid,
            went_first: self
                .first_player_id
                .map(|fpid| fpid == local_pid)
                .unwrap_or(self.went_first),
            turn_seconds_remaining,
            turn_duration,
            player_name: self
                .player_names
                .get(&local_pid)
                .cloned()
                .unwrap_or_else(|| "我方".to_string()),
            opponent_name: self
                .player_names
                .get(&opp_pid)
                .cloned()
                .unwrap_or_else(|| "对手".to_string()),
            player_class: self
                .player_classes
                .get(&local_pid)
                .cloned()
                .or_else(|| self.active_deck.as_ref().map(|d| d.hero_class.clone()))
                .unwrap_or_else(|| "NEUTRAL".to_string()),
            opponent_class: self
                .player_classes
                .get(&opp_pid)
                .cloned()
                .unwrap_or_else(|| "NEUTRAL".to_string()),
            active_deck_id: self.active_deck.as_ref().map(|d| d.id.clone()),
            active_deck_name: self.active_deck.as_ref().map(|d| d.name.clone()),
            suggested_deck_id: self.suggested_deck.as_ref().map(|(id, _)| id.clone()),
            suggested_deck_name: self.suggested_deck.as_ref().map(|(_, n)| n.clone()),
            player_deck,
            player_hand,
            player_played,
            player_deck_count,
            player_hand_count,
            player_fatigue: *self.player_fatigue.get(&local_pid).unwrap_or(&0),
            draw_prob_one,
            draw_prob_two,
            opponent_played,
            opponent_hand,
            opponent_known_deck,
            opponent_deck_count,
            opponent_fatigue: *self.player_fatigue.get(&opp_pid).unwrap_or(&0),
            player_board_attack,
            player_ready_attack,
            opponent_board_attack,
            opponent_ready_attack,
            active_secrets: self.secret_engine.active.clone(),
            last_event: self.last_event.clone(),
            deck_status,
            player_deck_top,
            player_deck_bottom,
            opponent_deck_top,
            player_graveyard,
            opponent_graveyard,
            player_sideboards,
            player_counters,
            opponent_counters,
            active_discover_pool,
            local_mulligan_done,
        }
    }
}

fn build_graveyard_snapshot(log: &PlayerGraveyardLog, card_db: &CardDb) -> GraveyardSnapshot {
    let aggregate = |items: &[(i32, String)]| -> Vec<ResolvedDeckCard> {
        let mut map: HashMap<String, ResolvedDeckCard> = HashMap::new();
        for (_, cid) in items {
            let info = card_db.get_by_id(cid);
            let entry = map.entry(cid.clone()).or_insert_with(|| {
                ResolvedDeckCard::from_card_info(0, cid.clone(), cid.clone(), info, 0, 0, false)
            });
            entry.count += 1;
            entry.remaining += 1;
        }
        let mut vec: Vec<ResolvedDeckCard> = map.into_values().collect();
        vec.sort_by(|a, b| a.cost.cmp(&b.cost).then_with(|| a.name.cmp(&b.name)));
        vec
    };

    GraveyardSnapshot {
        dead_minions: aggregate(&log.dead_minions),
        cast_spells: aggregate(&log.cast_spells),
        discarded_cards: aggregate(&log.discarded_cards),
        burned_cards: aggregate(&log.burned_cards),
    }
}
