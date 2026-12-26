//! Read-only deck reconciliation, known positions, duplicates and sideboards.
use super::{
    is_chainbreaker_hogger_card_id, is_chainbreaker_hogger_dbf, is_chainbreaker_hogger_info,
    is_coin_card, GameState,
};
use crate::card_db::CardDb;
use crate::models::{DeckStatusSummary, DuplicateCardEntry, ResolvedDeckCard, SideboardGroup};
use std::collections::{HashMap, HashSet};

impl GameState {
    pub(super) fn player_deck_snapshot(
        &self,
        local_pid: i32,
        card_db: &CardDb,
    ) -> (Vec<ResolvedDeckCard>, i32) {
        let mut player_deck_map: HashMap<(String, bool), ResolvedDeckCard> = HashMap::new();

        if let Some(deck) = &self.active_deck {
            for entry in &deck.cards {
                if entry.sideboard_owner.is_some() {
                    continue;
                }
                let info = card_db.get_by_dbf(entry.dbf_id);
                let card_id = info
                    .map(|c| c.card_id.clone())
                    .unwrap_or_else(|| format!("DBF_{}", entry.dbf_id));
                let item = player_deck_map
                    .entry((card_id.clone(), false))
                    .or_insert_with(|| {
                        ResolvedDeckCard::from_card_info(
                            entry.dbf_id,
                            card_id,
                            format!("卡牌 #{}", entry.dbf_id),
                            info,
                            0,
                            0,
                            false,
                        )
                    });
                item.count += entry.count;
                item.remaining += entry.count as i32;
            }

            // Subtract drawn base entities using their original pre-transform deck identity,
            // plus reconciled non-generated cards observed outside DECK after a reconnect snapshot.
            let mut deducted_entities: HashSet<i32> = HashSet::new();
            for (&eid, ent) in &self.entities {
                if ent.effective_initial_controller() != local_pid
                    || ent.has_any_creator()
                    || self.is_hogger_created_entity(local_pid, eid)
                {
                    continue;
                }
                if matches!(
                    ent.card_type.as_str(),
                    "HERO_POWER" | "ENCHANTMENT" | "GAME" | "PLAYER"
                ) {
                    continue;
                }
                // Only the true opening hero is excluded. Any entity confirmed
                // to originate from the original DECK/HAND (initial_in_deck or
                // pre-reconnect/drawn history) is never treated as the opening
                // hero, even after a hero-card transform updates HERO_ENTITY to
                // point at that played entity.
                let known_deck_origin = ent.initial_in_deck
                    || self.drawn_from_base_entities.contains(&eid)
                    || self.pre_reconnect_origins.contains_key(&eid);
                let is_opening_hero = ent.card_type == "HERO"
                    && !known_deck_origin
                    && !ent.has_any_creator()
                    && (self
                        .opening_hero_entity_ids
                        .values()
                        .any(|&hid| hid == eid)
                        || (ent.zone == "PLAY"
                            && self.hero_entity_ids.values().any(|&hid| hid == eid)));
                if is_opening_hero {
                    continue;
                }
                let transformed_away = ent.transformed
                    && !ent.original_card_id.is_empty()
                    && !ent.card_id.is_empty()
                    && ent.card_id != ent.original_card_id;
                let left_local_deck =
                    ent.zone != "DECK" || ent.controller != local_pid || transformed_away;
                if !left_local_deck {
                    continue;
                }
                let is_confirmed_base = self.drawn_from_base_entities.contains(&eid)
                    || (ent.initial_in_deck && left_local_deck)
                    || (self.reconnected_match
                        && matches!(
                            ent.zone.as_str(),
                            "HAND" | "PLAY" | "GRAVEYARD" | "SECRET" | "REMOVEDFROMGAME"
                        ));
                if !is_confirmed_base {
                    continue;
                }
                if let Some(deduct_id) = ent.base_deck_card_id() {
                    if is_coin_card(deduct_id, card_db) {
                        continue;
                    }
                    if let Some(card) = player_deck_map.get_mut(&(deduct_id.to_string(), false)) {
                        card.remaining = (card.remaining - 1).max(0);
                        deducted_entities.insert(eid);
                    }
                }
            }
            // Account for base entities drawn before reconnect that have not yet reappeared in the reconnect dump
            for (&eid, origin) in &self.pre_reconnect_origins {
                if deducted_entities.contains(&eid)
                    || self.entities.contains_key(&eid)
                    || !origin.was_drawn
                    || !origin.initial_in_deck
                    || origin.initial_controller != local_pid
                    || origin.original_card_id.is_empty()
                    || is_coin_card(&origin.original_card_id, card_db)
                {
                    continue;
                }
                if let Some(card) =
                    player_deck_map.get_mut(&(origin.original_card_id.clone(), false))
                {
                    card.remaining = (card.remaining - 1).max(0);
                }
            }
        }

        // Add any shuffled / generated / transformed cards currently in local player's DECK
        for (&eid, ent) in &self.entities {
            let transformed_in_deck = ent.transformed
                && !ent.original_card_id.is_empty()
                && !ent.card_id.is_empty()
                && ent.card_id != ent.original_card_id;
            let is_hogger_copy = self.is_hogger_created_entity(local_pid, eid);
            if ent.controller == local_pid
                && ent.zone == "DECK"
                && !ent.card_id.is_empty()
                && (ent.has_any_creator()
                    || is_hogger_copy
                    || !ent.initial_in_deck
                    || transformed_in_deck
                    || self.active_deck.is_none())
            {
                let info = card_db.get_by_id(&ent.card_id);
                let is_gen = ent.has_any_creator()
                    || is_hogger_copy
                    || !ent.initial_in_deck
                    || transformed_in_deck;
                let item = player_deck_map
                    .entry((ent.card_id.clone(), is_gen))
                    .or_insert_with(|| {
                        ResolvedDeckCard::from_card_info(
                            0,
                            ent.card_id.clone(),
                            ent.card_id.clone(),
                            info,
                            0,
                            0,
                            is_gen,
                        )
                    });
                item.count += 1;
                item.remaining += 1;
            }
        }

        // Form B (hidden CardID=""): synthesize unrevealed Chainbreaker Hogger (JAIL_384 / DBF 126002)
        // legendary copies from the main deck (excluding sideboards and Hogger itself), deducting any
        // Hogger copies already revealed in DECK (Form A) or already drawn/played/left DECK, and
        // capping total synthesized copies by the live count of hidden Hogger entities in DECK.
        if let Some(deck) = &self.active_deck {
            if self.hogger_triggered_players.contains(&local_pid) {
                let mut hogger_eids: HashSet<i32> = self
                    .hogger_created_entities
                    .get(&local_pid)
                    .cloned()
                    .unwrap_or_default();
                for (&eid, ent) in &self.entities {
                    if (ent.effective_initial_controller() == local_pid
                        || ent.controller == local_pid)
                        && !matches!(
                            ent.card_type.as_str(),
                            "ENCHANTMENT" | "HERO_POWER" | "GAME" | "PLAYER"
                        )
                        && !Self::is_entity_chainbreaker_hogger(ent, card_db)
                        && self.is_entity_created_by_hogger(ent, card_db)
                    {
                        hogger_eids.insert(eid);
                    }
                }

                let mut hidden_hogger_in_deck_count = 0usize;
                let mut revealed_hogger_counts: HashMap<String, usize> = HashMap::new();
                for eid in hogger_eids {
                    if let Some(ent) = self.entities.get(&eid) {
                        if ent.controller == local_pid && ent.zone == "DECK" {
                            if ent.card_id.is_empty() {
                                hidden_hogger_in_deck_count += 1;
                            } else {
                                // Already added via Form A above; deduct so Form B never double-counts.
                                let cid = if !ent.original_card_id.is_empty() {
                                    ent.original_card_id.clone()
                                } else {
                                    ent.card_id.clone()
                                };
                                *revealed_hogger_counts.entry(cid).or_insert(0) += 1;
                            }
                        } else {
                            // Left local player's DECK (drawn/played/graveyard/removed/stolen).
                            let revealed_cid = if !ent.original_card_id.is_empty() {
                                Some(ent.original_card_id.clone())
                            } else if !ent.card_id.is_empty() {
                                Some(ent.card_id.clone())
                            } else if !ent.remembered_card_id.is_empty() {
                                Some(ent.remembered_card_id.clone())
                            } else {
                                self.hogger_revealed_copies.get(&eid).cloned()
                            };
                            if let Some(cid) = revealed_cid {
                                *revealed_hogger_counts.entry(cid).or_insert(0) += 1;
                            }
                        }
                    } else if let Some(cid) = self.hogger_revealed_copies.get(&eid) {
                        // Pre-reconnect drawn/played copy absent from current entities dump.
                        *revealed_hogger_counts.entry(cid.clone()).or_insert(0) += 1;
                    }
                }

                if hidden_hogger_in_deck_count > 0 {
                    let mut candidate_by_cid: HashMap<String, (u32, usize)> = HashMap::new();
                    for entry in &deck.cards {
                        if entry.sideboard_owner.is_some() || entry.count == 0 {
                            continue;
                        }
                        if is_chainbreaker_hogger_dbf(entry.dbf_id, card_db) {
                            continue;
                        }
                        let Some(info) = card_db.get_by_dbf(entry.dbf_id) else {
                            continue;
                        };
                        if is_chainbreaker_hogger_info(info)
                            || !info.rarity.eq_ignore_ascii_case("LEGENDARY")
                        {
                            continue;
                        }
                        let slot = candidate_by_cid
                            .entry(info.card_id.clone())
                            .or_insert((entry.dbf_id, 0));
                        slot.1 += entry.count as usize;
                    }

                    let mut candidates: Vec<(String, u32, usize, i32, String)> = candidate_by_cid
                        .into_iter()
                        .map(|(cid, (dbf_id, count))| {
                            let info = card_db.get_by_id(&cid).or_else(|| card_db.get_by_dbf(dbf_id));
                            let cost = info.map(|c| c.cost).unwrap_or(0);
                            let name = info.map(|c| c.name.clone()).unwrap_or_else(|| cid.clone());
                            (cid, dbf_id, count, cost, name)
                        })
                        .collect();
                    candidates.sort_by(|a, b| {
                        a.3.cmp(&b.3)
                            .then_with(|| a.4.cmp(&b.4))
                            .then_with(|| a.0.cmp(&b.0))
                    });

                    let mut budget = hidden_hogger_in_deck_count;
                    for (cid, dbf_id, base_count, _, _) in candidates {
                        if budget == 0 {
                            break;
                        }
                        let already_revealed = revealed_hogger_counts.get(&cid).copied().unwrap_or(0);
                        let remaining_hidden = base_count.saturating_sub(already_revealed);
                        if remaining_hidden == 0 {
                            continue;
                        }
                        let add = remaining_hidden.min(budget);
                        budget -= add;
                        let info = card_db.get_by_id(&cid).or_else(|| card_db.get_by_dbf(dbf_id));
                        let item = player_deck_map
                            .entry((cid.clone(), true))
                            .or_insert_with(|| {
                                ResolvedDeckCard::from_card_info(
                                    dbf_id,
                                    cid.clone(),
                                    format!("卡牌 #{}", dbf_id),
                                    info,
                                    0,
                                    0,
                                    true,
                                )
                            });
                        item.count += add as u32;
                        item.remaining += add as i32;
                    }
                }
            }
        }

        let mut player_deck: Vec<ResolvedDeckCard> = player_deck_map.into_values().collect();
        player_deck.sort_by(|a, b| {
            a.cost
                .cmp(&b.cost)
                .then_with(|| a.name.cmp(&b.name))
                .then_with(|| a.generated.cmp(&b.generated))
        });

        let player_deck_entities = self
            .entities
            .values()
            .filter(|e| e.controller == local_pid && e.zone == "DECK")
            .count() as i32;
        let ledger_remaining: i32 = player_deck.iter().map(|c| c.remaining).sum();
        let unrestored_local_deck = if self.reconnected_match {
            self.pre_reconnect_origins
                .values()
                .filter(|o| o.initial_controller == local_pid && !o.was_drawn)
                .count() as i32
        } else {
            0
        };
        let reconnect_partial = self.reconnected_match
            && !self.reconnect_snapshot_complete
            && (unrestored_local_deck > 0 || (player_deck_entities == 0 && ledger_remaining > 0));
        let local_deck_synced = !reconnect_partial
            && self.entities.values().any(|e| {
                (e.effective_initial_controller() == local_pid || e.controller == local_pid)
                    && (e.initial_in_deck || e.zone == "DECK")
            });
        let player_deck_count = if reconnect_partial {
            player_deck_entities
                .max(ledger_remaining)
                .max(unrestored_local_deck)
        } else if self.in_game && local_deck_synced {
            player_deck_entities
        } else if self.in_game && player_deck_entities > 0 {
            player_deck_entities
        } else {
            ledger_remaining
        };
        (player_deck, player_deck_count)
    }

    pub(super) fn compute_opponent_known_deck(
        &self,
        opp_pid: i32,
        card_db: &CardDb,
    ) -> Vec<ResolvedDeckCard> {
        let mut real_entities_by_cid: HashMap<String, HashSet<i32>> = HashMap::new();
        let mut triggered_cids: HashSet<String> = HashSet::new();

        for e in self.entities.values() {
            if e.controller != opp_pid {
                continue;
            }
            let Some(ref cid) = e.sog_revealed_card_id else {
                continue;
            };
            if cid.is_empty() {
                continue;
            }
            // Cards that destroy/remove themselves at Start of Game (e.g. C'Thun the Shattered)
            // without ever being played are no longer inside the opponent's deck.
            if e.zone == "REMOVEDFROMGAME" && !self.opponent_played_entities.contains_key(&e.id) {
                continue;
            }
            if matches!(
                e.zone.as_str(),
                "DECK" | "HAND" | "PLAY" | "GRAVEYARD" | "SECRET"
            ) {
                real_entities_by_cid
                    .entry(cid.clone())
                    .or_default()
                    .insert(e.id);
            } else {
                triggered_cids.insert(cid.clone());
            }
        }

        for (pid, eid_opt, cid) in &self.sog_triggers {
            if *pid != opp_pid || cid.is_empty() {
                continue;
            }
            if let Some(eid) = eid_opt {
                if let Some(ent) = self.entities.get(eid) {
                    if ent.zone == "REMOVEDFROMGAME" && !self.opponent_played_entities.contains_key(eid)
                    {
                        continue;
                    }
                }
            }
            triggered_cids.insert(cid.clone());
        }

        let mut all_cids: HashSet<String> = real_entities_by_cid.keys().cloned().collect();
        all_cids.extend(triggered_cids.iter().cloned());

        let mut out = Vec::new();
        for cid in all_cids {
            let info = card_db.get_by_id(&cid);
            let max_copies = if info
                .map(|i| i.rarity.eq_ignore_ascii_case("LEGENDARY"))
                .unwrap_or(false)
                || is_chainbreaker_hogger_card_id(&cid, card_db)
            {
                1usize
            } else {
                2usize
            };
            let detected = if let Some(set) = real_entities_by_cid.get(&cid) {
                set.len().min(max_copies)
            } else if triggered_cids.contains(&cid) {
                1
            } else {
                0
            };
            if detected == 0 {
                continue;
            }

            // Deduct copies the opponent has already played, put on board/secret, or discarded/burned.
            let mut used_ids: HashSet<i32> = HashSet::new();
            for e in self.entities.values() {
                if e.controller != opp_pid {
                    continue;
                }
                let matches_cid =
                    e.card_id == cid || e.remembered_card_id == cid || e.original_card_id == cid;
                let revealed = real_entities_by_cid.get(&cid);
                if !revealed.map_or(matches_cid && !e.has_any_creator(), |ids| {
                    ids.contains(&e.id)
                }) {
                    continue;
                }
                let is_used = self.opponent_played_entities.contains_key(&e.id)
                    || matches!(
                        e.zone.as_str(),
                        "PLAY" | "GRAVEYARD" | "SECRET" | "REMOVEDFROMGAME"
                    );
                if is_used {
                    used_ids.insert(e.id);
                }
            }

            let remaining = (detected as i32 - used_ids.len() as i32).max(0);
            if remaining <= 0 {
                continue;
            }

            out.push(ResolvedDeckCard::from_card_info(
                0,
                cid.clone(),
                cid.clone(),
                info,
                remaining as u32,
                remaining,
                false,
            ));
        }

        out.sort_by(|a, b| a.cost.cmp(&b.cost).then_with(|| a.name.cmp(&b.name)));
        out
    }

    pub(super) fn compute_player_sideboards(
        &self,
        local_pid: i32,
        card_db: &CardDb,
    ) -> Vec<SideboardGroup> {
        let Some(deck) = &self.active_deck else {
            return Vec::new();
        };
        let mut by_owner: HashMap<u32, Vec<(u32, u32)>> = HashMap::new();
        for entry in &deck.cards {
            if let Some(owner_dbf) = entry.sideboard_owner {
                by_owner
                    .entry(owner_dbf)
                    .or_default()
                    .push((entry.dbf_id, entry.count));
            }
        }
        if by_owner.is_empty() {
            return Vec::new();
        }

        let mut groups = Vec::new();
        for (owner_dbf_id, items) in by_owner {
            let owner_info = card_db.get_by_dbf(owner_dbf_id);
            let owner_card_id = owner_info
                .map(|c| c.card_id.clone())
                .unwrap_or_else(|| format!("DBF_{}", owner_dbf_id));
            let owner_name = owner_info
                .map(|c| c.name.clone())
                .unwrap_or_else(|| format!("侧板 #{}", owner_dbf_id));

            // Count cards generated by this sideboard owner that have entered HAND/PLAY/GRAVEYARD/SECRET
            let mut used_counts: HashMap<String, i32> = HashMap::new();
            for ent in self.entities.values() {
                if ent.controller != local_pid || ent.card_id.is_empty() {
                    continue;
                }
                if !matches!(ent.zone.as_str(), "HAND" | "PLAY" | "GRAVEYARD" | "SECRET") {
                    continue;
                }
                let created_by_owner = ent.creator_dbf_id == Some(owner_dbf_id)
                    || ent
                        .displayed_creator_id
                        .or(ent.creator_id)
                        .and_then(|cid| self.entities.get(&cid))
                        .map(|ce| ce.card_id == owner_card_id)
                        .unwrap_or(false);
                if created_by_owner {
                    *used_counts.entry(ent.card_id.clone()).or_insert(0) += 1;
                }
            }

            let mut cards: Vec<ResolvedDeckCard> = items
                .into_iter()
                .map(|(dbf_id, count)| {
                    let info = card_db.get_by_dbf(dbf_id);
                    let card_id = info
                        .map(|c| c.card_id.clone())
                        .unwrap_or_else(|| format!("DBF_{}", dbf_id));
                    let used = *used_counts.get(&card_id).unwrap_or(&0);
                    let remaining = (count as i32 - used).max(0);
                    ResolvedDeckCard::from_card_info(
                        dbf_id,
                        card_id,
                        format!("卡牌 #{}", dbf_id),
                        info,
                        count,
                        remaining,
                        false,
                    )
                })
                .collect();
            cards.sort_by(|a, b| a.cost.cmp(&b.cost).then_with(|| a.name.cmp(&b.name)));
            groups.push(SideboardGroup {
                owner_dbf_id,
                owner_card_id,
                owner_name,
                cards,
            });
        }
        groups.sort_by(|a, b| a.owner_name.cmp(&b.owner_name));
        groups
    }

    pub(super) fn compute_deck_status(
        &self,
        player_deck: &[ResolvedDeckCard],
        local_pid: i32,
        card_db: &CardDb,
    ) -> DeckStatusSummary {
        let mut is_highlander_deck = false;

        // Check active deck composition & highlander payoff cards
        if let Some(deck) = &self.active_deck {
            let main_cards: Vec<_> = deck
                .cards
                .iter()
                .filter(|c| c.sideboard_owner.is_none())
                .collect();
            let all_singletons = !main_cards.is_empty() && main_cards.iter().all(|c| c.count == 1);
            let has_payoff = main_cards.iter().any(|c| {
                card_db
                    .get_by_dbf(c.dbf_id)
                    .map(is_highlander_payoff_card)
                    .unwrap_or(false)
            });
            if all_singletons && has_payoff {
                is_highlander_deck = true;
            }
        }

        // Also detect Highlander payoff card seen in local player's entities during match
        if !is_highlander_deck {
            is_highlander_deck = self.entities.values().any(|e| {
                e.controller == local_pid
                    && !e.card_id.is_empty()
                    && card_db
                        .get_by_id(&e.card_id)
                        .map(is_highlander_payoff_card)
                        .unwrap_or(false)
            });
        }

        if !is_highlander_deck {
            return DeckStatusSummary {
                is_highlander_deck: false,
                has_duplicates: false,
                duplicates: Vec::new(),
            };
        }

        // Highlander decks break on ANY remaining duplicate in deck (including our own
        // Hogger-copied legendaries or opponent-shuffled plagues/bombs).
        let mut agg: HashMap<String, (String, i32, bool)> = HashMap::new();
        for card in player_deck {
            if card.remaining <= 0 {
                continue;
            }
            let entry = agg
                .entry(card.card_id.clone())
                .or_insert_with(|| (card.name.clone(), 0, false));
            entry.1 += card.remaining;
            entry.2 = entry.2 || card.generated;
        }

        let mut duplicates: Vec<DuplicateCardEntry> = agg
            .into_iter()
            .filter(|(_, (_, cnt, _))| *cnt >= 2)
            .map(
                |(card_id, (name, count, is_generated))| DuplicateCardEntry {
                    card_id,
                    name,
                    count,
                    is_generated,
                },
            )
            .collect();

        duplicates.sort_by(|a, b| {
            b.count
                .cmp(&a.count)
                .then_with(|| b.is_generated.cmp(&a.is_generated))
                .then_with(|| a.name.cmp(&b.name))
        });

        let has_duplicates = !duplicates.is_empty();
        DeckStatusSummary {
            is_highlander_deck,
            has_duplicates,
            duplicates,
        }
    }

    pub(super) fn resolve_deck_order_list(
        &self,
        player_id: i32,
        top: bool,
        remaining_by_cid: Option<&HashMap<String, i32>>,
        card_db: &CardDb,
    ) -> Vec<ResolvedDeckCard> {
        let Some(order) = self.deck_orders.get(&player_id) else {
            return Vec::new();
        };
        let ids = if top {
            &order.known_top
        } else {
            &order.known_bottom
        };
        let mut emitted_counts: HashMap<String, i32> = HashMap::new();
        let mut result: Vec<ResolvedDeckCard> = ids
            .iter()
            .filter_map(|eid| {
                let ent = self.entities.get(eid)?;
                if ent.zone != "DECK" {
                    return None;
                }
                let cid = if !ent.card_id.is_empty() {
                    &ent.card_id
                } else if !ent.remembered_card_id.is_empty() {
                    &ent.remembered_card_id
                } else {
                    return None;
                };
                *emitted_counts.entry(cid.clone()).or_insert(0) += 1;
                let info = card_db.get_by_id(cid);
                Some(ResolvedDeckCard::from_card_info(
                    0,
                    cid.clone(),
                    cid.clone(),
                    info,
                    1,
                    1,
                    ent.creator_id.is_some() || !ent.initial_in_deck,
                ))
            })
            .collect();

        if !top && !order.known_bottom_cards.is_empty() {
            let live_deck_count = self
                .entities
                .values()
                .filter(|e| e.controller == player_id && e.zone == "DECK")
                .count();
            if live_deck_count > 0 {
                for cid in &order.known_bottom_cards {
                    if result.len() >= live_deck_count {
                        break;
                    }
                    let already = *emitted_counts.get(cid).unwrap_or(&0);
                    if let Some(rem_map) = remaining_by_cid {
                        let rem = *rem_map.get(cid).unwrap_or(&0);
                        if already >= rem {
                            continue;
                        }
                    }
                    *emitted_counts.entry(cid.clone()).or_insert(0) += 1;
                    let info = card_db.get_by_id(cid);
                    result.push(ResolvedDeckCard::from_card_info(
                        0,
                        cid.clone(),
                        cid.clone(),
                        info,
                        1,
                        1,
                        false,
                    ));
                }
            }
        }
        result
    }
}

fn is_highlander_payoff_card(info: &crate::models::CardInfo) -> bool {
    const KNOWN_HIGHLANDER_IDS: &[&str] = &[
        "WW_0700", "LOE_011", "ULD_238", "ULD_003", "ULD_152", "ULD_240", "ULD_726", "WW_336",
        "WW_381", "WW_429", "WW_391", "WW_827", "WW_367", "WW_379", "CFM_621", "CFM_020",
        "CFM_685", "CFM_606", "DRG_258",
    ];
    if KNOWN_HIGHLANDER_IDS.iter().any(|&id| id == info.card_id) {
        return true;
    }
    let lower = info.text.to_lowercase();
    info.text.contains("没有相同的牌")
        || info.text.contains("没有重复")
        || lower.contains("no duplicates")
}
