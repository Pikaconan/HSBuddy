use crate::models::{
    AppSettings, BnetAccount, ClassMatchupStat, DailyReportItem, DailyReportOverview, Deck,
    DeckCardEntry, DeckStatSummary, DurationSummary, FormatStatSummary, HourlyStatItem,
    MatchAiReview, MatchDeckOption, MatchPageResult, MatchQueryFilter, MatchRecord,
    MatchStatsOverview, MatchTimelineRecord, MatchupBreakdown, MulliganCardStat, MulliganGuide,
    RecordingInfo, RecordingListItem, ReviewableMatchItem, SessionSummary, TurnMarker,
};
use chrono::{Duration as ChronoDuration, Local, TimeZone, Timelike};
use rusqlite::{params, params_from_iter, types::Value as SqlValue, Connection};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

/// Compute a canonical build signature for a deck from its normalized hero class,
/// format, and multiset of mainboard + sideboard cards (preserving sideboard owner).
/// Renaming the deck or reordering cards keeps the signature identical; changing any
/// card, count, sideboard relation, hero class, or format produces a different signature.
pub fn compute_deck_signature(hero_class: &str, format: u32, cards: &[DeckCardEntry]) -> String {
    let mut multiset: BTreeMap<(Option<u32>, u32), u32> = BTreeMap::new();
    for c in cards {
        if c.count == 0 {
            continue;
        }
        *multiset.entry((c.sideboard_owner, c.dbf_id)).or_insert(0) += c.count;
    }
    let mut out = format!("{}|{}|", hero_class.trim().to_uppercase(), format);
    for (idx, ((owner, dbf_id), count)) in multiset.into_iter().enumerate() {
        if idx > 0 {
            out.push(',');
        }
        match owner {
            Some(owner_dbf) => {
                out.push_str(&format!("sb{}:{}:{}", owner_dbf, dbf_id, count));
            }
            None => {
                out.push_str(&format!("{}:{}", dbf_id, count));
            }
        }
    }
    out
}

fn delete_match_rows(conn: &Connection, id: &str) -> Result<(), String> {
    conn.execute("DELETE FROM match_ai_reviews WHERE match_id = ?1", params![id])
        .map_err(|e| e.to_string())?;
    conn.execute("DELETE FROM match_timelines WHERE match_id = ?1", params![id])
        .map_err(|e| e.to_string())?;
    conn.execute("DELETE FROM matches WHERE id = ?1", params![id])
        .map_err(|e| e.to_string())?;
    Ok(())
}

mod migrations;
#[cfg(test)]
mod migration_tests;

pub struct Storage {
    conn: Connection,
}

impl Storage {
    pub fn open(db_path: &Path) -> Result<Self, String> {
        if let Some(parent) = db_path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("创建数据库目录失败：{e}"))?;
        }
        let mut conn = Connection::open(db_path).map_err(|e| e.to_string())?;
        conn.busy_timeout(std::time::Duration::from_secs(3))
            .map_err(|e| e.to_string())?;
        migrations::migrate(&mut conn)?;
        conn.pragma_update(None, "journal_mode", "WAL")
            .map_err(|e| e.to_string())?;
        Ok(Self { conn })
    }

    #[cfg(test)]
    pub fn open_in_memory() -> Result<Self, String> {
        let mut conn = Connection::open_in_memory().map_err(|e| e.to_string())?;
        migrations::migrate(&mut conn)?;
        Ok(Self { conn })
    }

    pub fn upsert_deck(&self, deck: &Deck) -> Result<(), String> {
        let cards_json = serde_json::to_string(&deck.cards).map_err(|e| e.to_string())?;
        let new_sig = compute_deck_signature(&deck.hero_class, deck.format, &deck.cards);

        // D4: Compare canonical build signature against existing row.
        // Same build (rename / card reorder) preserves existing HSGuru bindings;
        // modified cards / hero class / format invalidates stale exact deck ID & archetype.
        let existing_meta: Option<(
            String,
            u32,
            String,
            Option<String>,
            Option<String>,
            Option<String>,
        )> = self
            .conn
            .query_row(
                "SELECT hero_class, format, cards_json, deck_signature, hsguru_deck_id, hsguru_archetype
                 FROM decks WHERE id = ?1",
                params![deck.id],
                |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                        row.get(5)?,
                    ))
                },
            )
            .ok();

        let (effective_did, effective_arch) = if let Some((
            old_hero,
            old_fmt,
            old_cards_json,
            old_sig,
            old_did,
            old_arch,
        )) = existing_meta
        {
            let prev_sig = old_sig
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| {
                    let old_cards: Vec<DeckCardEntry> =
                        serde_json::from_str(&old_cards_json).unwrap_or_default();
                    compute_deck_signature(&old_hero, old_fmt, &old_cards)
                });
            if prev_sig == new_sig {
                (
                    deck.hsguru_deck_id.clone().or(old_did),
                    deck.hsguru_archetype.clone().or(old_arch),
                )
            } else {
                // Build changed: drop stale bindings unless caller explicitly supplied new ones.
                (deck.hsguru_deck_id.clone(), deck.hsguru_archetype.clone())
            }
        } else {
            (deck.hsguru_deck_id.clone(), deck.hsguru_archetype.clone())
        };

        self.conn
            .execute(
                "INSERT INTO decks (
                    id, name, hero_class, format, deck_code, cards_json,
                    created_at, updated_at, hsguru_deck_id, hsguru_archetype, deck_signature
                 )
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
                 ON CONFLICT(id) DO UPDATE SET
                    name = excluded.name,
                    hero_class = excluded.hero_class,
                    format = excluded.format,
                    deck_code = excluded.deck_code,
                    cards_json = excluded.cards_json,
                    updated_at = excluded.updated_at,
                    hsguru_deck_id = excluded.hsguru_deck_id,
                    hsguru_archetype = excluded.hsguru_archetype,
                    deck_signature = excluded.deck_signature",
                params![
                    deck.id,
                    deck.name,
                    deck.hero_class,
                    deck.format,
                    deck.deck_code,
                    cards_json,
                    deck.created_at,
                    deck.updated_at,
                    effective_did,
                    effective_arch,
                    new_sig,
                ],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    /// D4: Guarded HSGuru link update. When `expected_signature` is provided (from an async
    /// background match/fetch), refuses to write back if the deck's build has changed meanwhile.
    pub fn update_deck_hsguru_link_if_signature(
        &self,
        deck_id: &str,
        expected_signature: Option<&str>,
        hsguru_deck_id: Option<&str>,
        hsguru_archetype: Option<&str>,
    ) -> Result<bool, String> {
        if let Some(expected) = expected_signature {
            let current = self.get_deck(deck_id)?;
            let Some(cur) = current else {
                return Ok(false);
            };
            let cur_sig = compute_deck_signature(&cur.hero_class, cur.format, &cur.cards);
            if cur_sig != expected {
                return Ok(false);
            }
        }
        let changed = self
            .conn
            .execute(
                "UPDATE decks
                 SET hsguru_deck_id = ?2,
                     hsguru_archetype = COALESCE(?3, hsguru_archetype)
                 WHERE id = ?1",
                params![deck_id, hsguru_deck_id, hsguru_archetype],
            )
            .map_err(|e| e.to_string())?;
        Ok(changed > 0)
    }

    pub fn list_decks(&self) -> Result<Vec<Deck>, String> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT id, name, hero_class, format, deck_code, cards_json,
                        created_at, updated_at, hsguru_deck_id, hsguru_archetype
                 FROM decks ORDER BY updated_at DESC",
            )
            .map_err(|e| e.to_string())?;

        let rows = stmt
            .query_map([], |row| {
                let cards_str: String = row.get(5)?;
                let cards: Vec<DeckCardEntry> =
                    serde_json::from_str(&cards_str).unwrap_or_default();
                Ok(Deck {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    hero_class: row.get(2)?,
                    format: row.get(3)?,
                    deck_code: row.get(4)?,
                    cards,
                    created_at: row.get(6)?,
                    updated_at: row.get(7)?,
                    hsguru_deck_id: row.get(8)?,
                    hsguru_archetype: row.get(9)?,
                })
            })
            .map_err(|e| e.to_string())?;

        let mut decks = Vec::new();
        for r in rows {
            decks.push(r.map_err(|e| e.to_string())?);
        }
        Ok(decks)
    }

    pub fn get_deck(&self, id: &str) -> Result<Option<Deck>, String> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT id, name, hero_class, format, deck_code, cards_json,
                        created_at, updated_at, hsguru_deck_id, hsguru_archetype
                 FROM decks WHERE id = ?1",
            )
            .map_err(|e| e.to_string())?;

        let mut rows = stmt
            .query_map(params![id], |row| {
                let cards_str: String = row.get(5)?;
                let cards: Vec<DeckCardEntry> =
                    serde_json::from_str(&cards_str).unwrap_or_default();
                Ok(Deck {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    hero_class: row.get(2)?,
                    format: row.get(3)?,
                    deck_code: row.get(4)?,
                    cards,
                    created_at: row.get(6)?,
                    updated_at: row.get(7)?,
                    hsguru_deck_id: row.get(8)?,
                    hsguru_archetype: row.get(9)?,
                })
            })
            .map_err(|e| e.to_string())?;

        if let Some(row) = rows.next() {
            Ok(Some(row.map_err(|e| e.to_string())?))
        } else {
            Ok(None)
        }
    }

    pub fn upsert_mulligan_guide(&self, guide: &MulliganGuide) -> Result<(), String> {
        let cards_json = serde_json::to_string(&guide.cards).map_err(|e| e.to_string())?;
        let rank = if guide.rank_bracket.trim().is_empty() {
            "diamond_to_legend"
        } else {
            guide.rank_bracket.trim()
        };
        self.conn
            .execute(
                "INSERT INTO mulligan_guides (
                    source_key, format, rank_bracket, coin_mode, opponent_class,
                    deck_id_num, archetype, source_url, cards_json, fetched_at
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
                 ON CONFLICT(source_key, format, rank_bracket, coin_mode, opponent_class) DO UPDATE SET
                    deck_id_num = COALESCE(excluded.deck_id_num, mulligan_guides.deck_id_num),
                    archetype = COALESCE(excluded.archetype, mulligan_guides.archetype),
                    source_url = excluded.source_url,
                    cards_json = excluded.cards_json,
                    fetched_at = excluded.fetched_at",
                params![
                    guide.source_key,
                    guide.format,
                    rank,
                    guide.coin_mode,
                    guide.opponent_class.to_uppercase(),
                    guide.deck_id_num,
                    guide.archetype,
                    guide.source_url,
                    cards_json,
                    guide.fetched_at,
                ],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn get_mulligan_guide(
        &self,
        source_key: &str,
        format: u32,
        rank_bracket: &str,
        coin_mode: &str,
        opponent_class: &str,
    ) -> Result<Option<MulliganGuide>, String> {
        let opp_up = opponent_class.to_uppercase();
        let rank = if rank_bracket.trim().is_empty() {
            "diamond_to_legend"
        } else {
            rank_bracket.trim()
        };
        let mut stmt = self
            .conn
            .prepare(
                "SELECT source_key, format, rank_bracket, coin_mode, opponent_class,
                        deck_id_num, archetype, source_url, cards_json, fetched_at
                 FROM mulligan_guides
                 WHERE source_key = ?1 AND format = ?2 AND rank_bracket = ?3
                   AND coin_mode = ?4 AND opponent_class = ?5",
            )
            .map_err(|e| e.to_string())?;
        let mut rows = stmt
            .query_map(params![source_key, format, rank, coin_mode, opp_up], |row| {
                let cards_str: String = row.get(8)?;
                let cards: Vec<MulliganCardStat> =
                    serde_json::from_str(&cards_str).unwrap_or_default();
                Ok(MulliganGuide {
                    source_key: row.get(0)?,
                    format: row.get(1)?,
                    rank_bracket: row.get(2)?,
                    coin_mode: row.get(3)?,
                    opponent_class: row.get(4)?,
                    deck_id_num: row.get(5)?,
                    archetype: row.get(6)?,
                    source_url: row.get(7)?,
                    cards,
                    fetched_at: row.get(9)?,
                })
            })
            .map_err(|e| e.to_string())?;
        if let Some(row) = rows.next() {
            Ok(Some(row.map_err(|e| e.to_string())?))
        } else {
            Ok(None)
        }
    }

    pub fn list_mulligan_guides_for_source(
        &self,
        source_key: &str,
        format: u32,
        rank_bracket: Option<&str>,
    ) -> Result<Vec<MulliganGuide>, String> {
        let mut out = Vec::new();
        if let Some(rank) = rank_bracket.map(str::trim).filter(|s| !s.is_empty()) {
            let mut stmt = self
                .conn
                .prepare(
                    "SELECT source_key, format, rank_bracket, coin_mode, opponent_class,
                            deck_id_num, archetype, source_url, cards_json, fetched_at
                     FROM mulligan_guides
                     WHERE source_key = ?1 AND format = ?2 AND rank_bracket = ?3
                     ORDER BY fetched_at DESC",
                )
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map(params![source_key, format, rank], |row| {
                    let cards_str: String = row.get(8)?;
                    let cards: Vec<MulliganCardStat> =
                        serde_json::from_str(&cards_str).unwrap_or_default();
                    Ok(MulliganGuide {
                        source_key: row.get(0)?,
                        format: row.get(1)?,
                        rank_bracket: row.get(2)?,
                        coin_mode: row.get(3)?,
                        opponent_class: row.get(4)?,
                        deck_id_num: row.get(5)?,
                        archetype: row.get(6)?,
                        source_url: row.get(7)?,
                        cards,
                        fetched_at: row.get(9)?,
                    })
                })
                .map_err(|e| e.to_string())?;
            for r in rows {
                out.push(r.map_err(|e| e.to_string())?);
            }
        } else {
            let mut stmt = self
                .conn
                .prepare(
                    "SELECT source_key, format, rank_bracket, coin_mode, opponent_class,
                            deck_id_num, archetype, source_url, cards_json, fetched_at
                     FROM mulligan_guides
                     WHERE source_key = ?1 AND format = ?2
                     ORDER BY fetched_at DESC",
                )
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map(params![source_key, format], |row| {
                    let cards_str: String = row.get(8)?;
                    let cards: Vec<MulliganCardStat> =
                        serde_json::from_str(&cards_str).unwrap_or_default();
                    Ok(MulliganGuide {
                        source_key: row.get(0)?,
                        format: row.get(1)?,
                        rank_bracket: row.get(2)?,
                        coin_mode: row.get(3)?,
                        opponent_class: row.get(4)?,
                        deck_id_num: row.get(5)?,
                        archetype: row.get(6)?,
                        source_url: row.get(7)?,
                        cards,
                        fetched_at: row.get(9)?,
                    })
                })
                .map_err(|e| e.to_string())?;
            for r in rows {
                out.push(r.map_err(|e| e.to_string())?);
            }
        }
        Ok(out)
    }

    /// Minimum median `mulligan_samples` across cards for a cached guide to be considered
    /// statistically reliable (avoids noisy 10-game single-decklist matchup spikes).
    pub const MIN_RELIABLE_MEDIAN_SAMPLES: u32 = 50;

    pub fn guide_median_mulligan_samples(guide: &MulliganGuide) -> u32 {
        if guide.cards.is_empty() {
            return 0;
        }
        let mut counts: Vec<u32> = guide.cards.iter().map(|c| c.mulligan_samples).collect();
        counts.sort_unstable();
        counts[counts.len() / 2]
    }

    pub fn guide_has_reliable_samples(guide: &MulliganGuide) -> bool {
        Self::guide_median_mulligan_samples(guide) >= Self::MIN_RELIABLE_MEDIAN_SAMPLES
    }

    /// Find the best available cached MulliganGuide for `(source_keys, format, coin_mode, opponent_class)`
    /// returning `(guide, is_exact_match)`.
    /// Priority (interleaving `deck:` before `arch:` at each granularity level, and preferring
    /// statistically reliable guides with median >= 50 games before falling back to small samples):
    ///   1. Exact `(coin_mode, opponent_class)` (`deck:` then `arch:`)
    ///   2. `("all", opponent_class)` (`deck:` then `arch:`)
    ///   3. `(coin_mode, "ALL")` (`deck:` then `arch:`)
    ///   4. `("all", "ALL")` (`deck:` then `arch:`)
    pub fn find_best_mulligan_guide(
        &self,
        source_keys: &[String],
        format: u32,
        rank_bracket: &str,
        coin_mode: &str,
        opponent_class: &str,
    ) -> Result<(Option<MulliganGuide>, bool), String> {
        let opp_up = {
            let u = opponent_class.trim().to_uppercase();
            if u.is_empty() || u == "NEUTRAL" {
                "ALL".to_string()
            } else {
                u
            }
        };
        let cm = match coin_mode {
            "first" | "coin" => coin_mode,
            _ => "all",
        };
        let mut candidates: Vec<(&str, &str, bool)> = Vec::new();
        if opp_up != "ALL" {
            if cm != "all" {
                candidates.push((cm, opp_up.as_str(), true));
                candidates.push(("all", opp_up.as_str(), false));
                candidates.push((cm, "ALL", false));
                candidates.push(("all", "ALL", false));
            } else {
                candidates.push(("all", opp_up.as_str(), true));
                candidates.push(("all", "ALL", false));
            }
        } else if cm != "all" {
            candidates.push((cm, "ALL", true));
            candidates.push(("all", "ALL", false));
        } else {
            candidates.push(("all", "ALL", true));
        }

        let mut low_sample_fallback: Option<(MulliganGuide, bool, u32)> = None;

        // Interleave scope level outer, source_keys (deck -> arch) inner so a reliable archetype
        // matchup (e.g. C'Thun Druid vs Druid going first) wins over an all-class fallback,
        // while a tiny 14-game single-decklist matchup gracefully falls back to archetype or all-class.
        for &(c_mode, opp, exact) in &candidates {
            for key in source_keys {
                if let Some(g) = self.get_mulligan_guide(key, format, rank_bracket, c_mode, opp)? {
                    if g.cards.is_empty() {
                        continue;
                    }
                    let median = Self::guide_median_mulligan_samples(&g);
                    if median >= Self::MIN_RELIABLE_MEDIAN_SAMPLES {
                        return Ok((Some(g), exact));
                    }
                    let better = low_sample_fallback
                        .as_ref()
                        .map(|(_, _, best_med)| median > *best_med)
                        .unwrap_or(true);
                    if better {
                        low_sample_fallback = Some((g, exact, median));
                    }
                }
            }
        }

        if let Some((g, exact, _)) = low_sample_fallback {
            return Ok((Some(g), exact));
        }
        Ok((None, false))
    }

    pub(crate) fn delete_deck_with_preferences(
        &self,
        id: &str,
        settings: &mut AppSettings,
        clear_active: bool,
    ) -> Result<(), String> {
        let tx = self
            .conn
            .unchecked_transaction()
            .map_err(|e| e.to_string())?;
        self.delete_deck(id)?;
        let mut current = settings.clone();
        let mut next = current.clone();
        if clear_active {
            next.active_deck_id = None;
        }
        next.favorite_deck_ids.retain(|saved| saved != id);
        self.commit_settings(&mut current, next)?;
        tx.commit().map_err(|e| e.to_string())?;
        *settings = current;
        Ok(())
    }

    pub fn delete_deck(&self, id: &str) -> Result<(), String> {
        self.conn
            .execute("DELETE FROM decks WHERE id = ?1", params![id])
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn insert_match(&self, record: &MatchRecord) -> Result<(), String> {
        // Deterministic IDs are replayed on reconnect and after restarting.
        // A previously deleted match must stay deleted, including during retry.
        if self.get_deleted_match_intent(&record.id)?.is_some() {
            return Ok(());
        }
        self.conn
            .execute(
                "INSERT INTO matches (
                    id, deck_id, deck_name, player_class, opponent_class, opponent_name,
                    game_format, result, went_first, turns, duration_sec, played_at
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
                ON CONFLICT(id) DO UPDATE SET
                    deck_id = excluded.deck_id,
                    deck_name = excluded.deck_name,
                    player_class = excluded.player_class,
                    opponent_class = excluded.opponent_class,
                    opponent_name = excluded.opponent_name,
                    game_format = excluded.game_format,
                    result = excluded.result,
                    went_first = excluded.went_first,
                    turns = excluded.turns,
                    duration_sec = excluded.duration_sec,
                    played_at = MIN(matches.played_at, excluded.played_at)",
                params![
                    record.id,
                    record.deck_id,
                    record.deck_name,
                    record.player_class,
                    record.opponent_class,
                    record.opponent_name,
                    record.game_format,
                    record.result,
                    if record.went_first { 1 } else { 0 },
                    record.turns,
                    record.duration_sec,
                    record.played_at
                ],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn record_deleted_match_intent(
        &self,
        match_id: &str,
        delete_recording: bool,
    ) -> Result<(), String> {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        self.conn
            .execute(
                "INSERT INTO deleted_match_recording_intents (match_id, delete_recording, created_at)
                 VALUES (?1, ?2, ?3)
                 ON CONFLICT(match_id) DO UPDATE SET
                    delete_recording = excluded.delete_recording,
                    created_at = excluded.created_at",
                params![match_id, if delete_recording { 1 } else { 0 }, now],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn get_deleted_match_intent(&self, match_id: &str) -> Result<Option<bool>, String> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT delete_recording FROM deleted_match_recording_intents WHERE match_id = ?1",
            )
            .map_err(|e| e.to_string())?;
        let mut rows = stmt
            .query_map(params![match_id], |row| Ok(row.get::<_, i32>(0)? != 0))
            .map_err(|e| e.to_string())?;
        if let Some(r) = rows.next() {
            Ok(Some(r.map_err(|e| e.to_string())?))
        } else {
            Ok(None)
        }
    }

    pub(crate) fn delete_match_with_intent(&self, id: &str, delete_files: bool) -> Result<(), String> {
        let tx = self.conn.unchecked_transaction().map_err(|e| e.to_string())?;
        self.record_deleted_match_intent(id, delete_files)?;
        let sql = if delete_files {
            "DELETE FROM recordings WHERE match_id = ?1"
        } else {
            "UPDATE recordings SET match_id = NULL WHERE match_id = ?1"
        };
        tx.execute(sql, [id]).map_err(|e| e.to_string())?;
        delete_match_rows(&tx, id)?;
        tx.commit().map_err(|e| e.to_string())
    }

    pub(crate) fn match_exists(&self, id: &str) -> Result<bool, String> {
        self.conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM matches WHERE id = ?1)",
            [id], |row| row.get(0),
        ).map_err(|e| e.to_string())
    }

    fn list_all_matches_for_stats(
        &self,
        format_filter: Option<&str>,
    ) -> Result<Vec<MatchRecord>, String> {
        let normalized_fmt = format_filter
            .map(|s| s.trim().to_uppercase())
            .filter(|s| !s.is_empty() && s != "ALL");

        let mut list = Vec::new();
        if let Some(fmt) = normalized_fmt {
            if fmt == "OTHER" {
                let mut stmt = self
                    .conn
                    .prepare(
                        "SELECT id, deck_id, deck_name, player_class, opponent_class, opponent_name,
                                game_format, result, went_first, turns, duration_sec, played_at
                         FROM matches
                         WHERE UPPER(game_format) NOT IN ('STANDARD', 'WILD', 'CASUAL')
                         ORDER BY played_at DESC, id DESC",
                    )
                    .map_err(|e| e.to_string())?;
                let rows = stmt
                    .query_map([], |row| {
                        Ok(MatchRecord {
                            recording: None,
                            id: row.get(0)?,
                            deck_id: row.get(1)?,
                            deck_name: row.get(2)?,
                            player_class: row.get(3)?,
                            opponent_class: row.get(4)?,
                            opponent_name: row.get(5)?,
                            game_format: row.get(6)?,
                            result: row.get(7)?,
                            went_first: row.get::<_, i32>(8)? != 0,
                            turns: row.get(9)?,
                            duration_sec: row.get(10)?,
                            played_at: row.get(11)?,
                        })
                    })
                    .map_err(|e| e.to_string())?;
                for r in rows {
                    list.push(r.map_err(|e| e.to_string())?);
                }
            } else {
                let mut stmt = self
                    .conn
                    .prepare(
                        "SELECT id, deck_id, deck_name, player_class, opponent_class, opponent_name,
                                game_format, result, went_first, turns, duration_sec, played_at
                         FROM matches
                         WHERE UPPER(game_format) = ?1
                         ORDER BY played_at DESC, id DESC",
                    )
                    .map_err(|e| e.to_string())?;
                let rows = stmt
                    .query_map(params![fmt], |row| {
                        Ok(MatchRecord {
                            recording: None,
                            id: row.get(0)?,
                            deck_id: row.get(1)?,
                            deck_name: row.get(2)?,
                            player_class: row.get(3)?,
                            opponent_class: row.get(4)?,
                            opponent_name: row.get(5)?,
                            game_format: row.get(6)?,
                            result: row.get(7)?,
                            went_first: row.get::<_, i32>(8)? != 0,
                            turns: row.get(9)?,
                            duration_sec: row.get(10)?,
                            played_at: row.get(11)?,
                        })
                    })
                    .map_err(|e| e.to_string())?;
                for r in rows {
                    list.push(r.map_err(|e| e.to_string())?);
                }
            }
        } else {
            let mut stmt = self
                .conn
                .prepare(
                    "SELECT id, deck_id, deck_name, player_class, opponent_class, opponent_name,
                            game_format, result, went_first, turns, duration_sec, played_at
                     FROM matches
                     ORDER BY played_at DESC, id DESC",
                )
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map([], |row| {
                    Ok(MatchRecord {
                        recording: None,
                        id: row.get(0)?,
                        deck_id: row.get(1)?,
                        deck_name: row.get(2)?,
                        player_class: row.get(3)?,
                        opponent_class: row.get(4)?,
                        opponent_name: row.get(5)?,
                        game_format: row.get(6)?,
                        result: row.get(7)?,
                        went_first: row.get::<_, i32>(8)? != 0,
                        turns: row.get(9)?,
                        duration_sec: row.get(10)?,
                        played_at: row.get(11)?,
                    })
                })
                .map_err(|e| e.to_string())?;
            for r in rows {
                list.push(r.map_err(|e| e.to_string())?);
            }
        }
        Ok(list)
    }

    pub fn list_matches(&self, limit: usize) -> Result<Vec<MatchRecord>, String> {
        let recordings = self.list_recordings().unwrap_or_default();
        let mut rec_by_match: HashMap<String, RecordingInfo> = HashMap::new();
        for rec in recordings {
            if let Some(mid) = rec.match_id.clone() {
                rec_by_match.entry(mid).or_insert(rec);
            }
        }

        let mut stmt = self
            .conn
            .prepare(
                "SELECT id, deck_id, deck_name, player_class, opponent_class, opponent_name,
                        game_format, result, went_first, turns, duration_sec, played_at
                 FROM matches ORDER BY played_at DESC LIMIT ?1",
            )
            .map_err(|e| e.to_string())?;

        let rows = stmt
            .query_map(params![limit as i64], |row| {
                let id: String = row.get(0)?;
                Ok(MatchRecord {
                    recording: rec_by_match.get(&id).cloned(),
                    id,
                    deck_id: row.get(1)?,
                    deck_name: row.get(2)?,
                    player_class: row.get(3)?,
                    opponent_class: row.get(4)?,
                    opponent_name: row.get(5)?,
                    game_format: row.get(6)?,
                    result: row.get(7)?,
                    went_first: row.get::<_, i32>(8)? != 0,
                    turns: row.get(9)?,
                    duration_sec: row.get(10)?,
                    played_at: row.get(11)?,
                })
            })
            .map_err(|e| e.to_string())?;

        let mut list = Vec::new();
        for r in rows {
            list.push(r.map_err(|e| e.to_string())?);
        }
        Ok(list)
    }

    pub fn insert_recording(&self, rec: &RecordingInfo) -> Result<(), String> {
        // D3: Resolve parent match existence & persisted user deletion intent BEFORE insert:
        // - Parent match exists -> insert linked to match_id.
        // - Parent match was deleted with KEEP intent (delete_recording = false) -> insert with match_id = NULL.
        // - Parent match was deleted with DELETE intent (delete_recording = true) -> reject with explicit sentinel
        //   so the caller deletes the finalized file instead of registering an orphan.
        // - Parent match missing with NO deletion intent (transient match insert failure) -> do NOT swallow FK error;
        //   let SQLite/error propagate so the retry queue can re-link once the parent match recovers!
        let effective_match_id: Option<String> = match rec.match_id {
            Some(ref mid) => {
                let parent_exists = self.match_exists(mid)?;
                if parent_exists {
                    Some(mid.clone())
                } else {
                    match self.get_deleted_match_intent(mid)? {
                        Some(false) => None,
                        Some(true) => {
                            return Err("MATCH_DELETED_WITH_RECORDING".to_string());
                        }
                        None => Some(mid.clone()),
                    }
                }
            }
            None => None,
        };

        let markers_json = serde_json::to_string(&rec.markers).map_err(|e| e.to_string())?;
        self.conn
            .execute(
                "INSERT INTO recordings (
                    id, match_id, file_path, file_size_bytes, duration_sec,
                    width, height, fps, has_audio, pinned, compressed, markers_json, created_at
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)
                ON CONFLICT(id) DO UPDATE SET
                    match_id = excluded.match_id,
                    file_path = excluded.file_path,
                    file_size_bytes = excluded.file_size_bytes,
                    duration_sec = excluded.duration_sec,
                    width = excluded.width,
                    height = excluded.height,
                    fps = excluded.fps,
                    has_audio = excluded.has_audio,
                    pinned = excluded.pinned,
                    compressed = excluded.compressed,
                    markers_json = excluded.markers_json",
                params![
                    rec.id,
                    effective_match_id,
                    rec.file_path,
                    rec.file_size_bytes as i64,
                    rec.duration_sec,
                    rec.width as i64,
                    rec.height as i64,
                    rec.fps as i64,
                    if rec.has_audio { 1 } else { 0 },
                    if rec.pinned { 1 } else { 0 },
                    if rec.compressed { 1 } else { 0 },
                    markers_json,
                    rec.created_at
                ],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    fn map_recording_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<RecordingInfo> {
        let markers_str: String = row.get(11)?;
        let markers: Vec<TurnMarker> = serde_json::from_str(&markers_str).unwrap_or_default();
        Ok(RecordingInfo {
            id: row.get(0)?,
            match_id: row.get(1)?,
            file_path: row.get(2)?,
            file_size_bytes: row.get::<_, i64>(3)?.max(0) as u64,
            duration_sec: row.get(4)?,
            width: row.get::<_, i64>(5)?.max(0) as u32,
            height: row.get::<_, i64>(6)?.max(0) as u32,
            fps: row.get::<_, i64>(7)?.max(0) as u32,
            has_audio: row.get::<_, i32>(8)? != 0,
            pinned: row.get::<_, i32>(9)? != 0,
            compressed: row.get::<_, i32>(10)? != 0,
            markers,
            created_at: row.get(12)?,
        })
    }

    pub fn list_recordings(&self) -> Result<Vec<RecordingInfo>, String> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT id, match_id, file_path, file_size_bytes, duration_sec,
                        width, height, fps, has_audio, pinned, compressed, markers_json, created_at
                 FROM recordings ORDER BY created_at DESC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], Self::map_recording_row)
            .map_err(|e| e.to_string())?;
        let mut list = Vec::new();
        for r in rows {
            list.push(r.map_err(|e| e.to_string())?);
        }
        Ok(list)
    }

    pub fn get_recording(&self, id: &str) -> Result<Option<RecordingInfo>, String> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT id, match_id, file_path, file_size_bytes, duration_sec,
                        width, height, fps, has_audio, pinned, compressed, markers_json, created_at
                 FROM recordings WHERE id = ?1",
            )
            .map_err(|e| e.to_string())?;
        let mut rows = stmt
            .query_map(params![id], Self::map_recording_row)
            .map_err(|e| e.to_string())?;
        if let Some(row) = rows.next() {
            Ok(Some(row.map_err(|e| e.to_string())?))
        } else {
            Ok(None)
        }
    }

    pub fn set_recording_pinned(&self, id: &str, pinned: bool) -> Result<Option<RecordingInfo>, String> {
        self.conn
            .execute(
                "UPDATE recordings SET pinned = ?1 WHERE id = ?2",
                params![if pinned { 1 } else { 0 }, id],
            )
            .map_err(|e| e.to_string())?;
        self.get_recording(id)
    }

    pub fn update_recording_compressed(
        &self,
        id: &str,
        new_size_bytes: u64,
    ) -> Result<Option<RecordingInfo>, String> {
        self.conn
            .execute(
                "UPDATE recordings SET file_size_bytes = ?1, compressed = 1 WHERE id = ?2",
                params![new_size_bytes as i64, id],
            )
            .map_err(|e| e.to_string())?;
        self.get_recording(id)
    }

    pub fn delete_recording_record(&self, id: &str) -> Result<Option<RecordingInfo>, String> {
        let existing = self.get_recording(id)?;
        if existing.is_some() {
            self.conn
                .execute("DELETE FROM recordings WHERE id = ?1", params![id])
                .map_err(|e| e.to_string())?;
        }
        Ok(existing)
    }

    /// List oldest unpinned recordings exceeding `max_unpinned_count` WITHOUT deleting DB rows yet.
    /// Callers must remove the file on disk first and then call `delete_recording_record` so
    /// locked/unremovable files never become orphaned without a DB row.
    pub fn list_prunable_unpinned_recordings(
        &self,
        max_unpinned_count: usize,
        exclude_id: Option<&str>,
    ) -> Result<Vec<RecordingInfo>, String> {
        let all = self.list_recordings()?;
        let unpinned: Vec<RecordingInfo> = all.into_iter().filter(|r| !r.pinned).collect();
        if unpinned.len() <= max_unpinned_count {
            return Ok(Vec::new());
        }
        Ok(unpinned[max_unpinned_count..]
            .iter()
            .filter(|r| exclude_id.map(|ex| ex != r.id).unwrap_or(true))
            .cloned()
            .collect())
    }

    /// Delete oldest unpinned recordings exceeding `max_unpinned_count` (0 means keep none unless pinned).
    /// Returns the removed records so caller can delete their files on disk.
    pub fn prune_unpinned_recordings(&self, max_unpinned_count: usize) -> Result<Vec<RecordingInfo>, String> {
        let candidates = self.list_prunable_unpinned_recordings(max_unpinned_count, None)?;
        let mut removed = Vec::new();
        for rec in candidates {
            self.conn
                .execute("DELETE FROM recordings WHERE id = ?1", params![rec.id])
                .map_err(|e| e.to_string())?;
            removed.push(rec);
        }
        Ok(removed)
    }

    pub fn get_recordings_for_match(&self, match_id: &str) -> Result<Vec<RecordingInfo>, String> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT id, match_id, file_path, file_size_bytes, duration_sec,
                        width, height, fps, has_audio, pinned, compressed, markers_json, created_at
                 FROM recordings WHERE match_id = ?1 ORDER BY created_at DESC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![match_id], Self::map_recording_row)
            .map_err(|e| e.to_string())?;
        let mut list = Vec::new();
        for r in rows {
            list.push(r.map_err(|e| e.to_string())?);
        }
        Ok(list)
    }

    pub fn unlink_recordings_for_match(&self, match_id: &str) -> Result<(), String> {
        self.conn
            .execute(
                "UPDATE recordings SET match_id = NULL WHERE match_id = ?1",
                params![match_id],
            )
            .map_err(|e| e.to_string())?;
        // Persist user's "keep recording unlinked" intent so a recording still in its
        // 4s post-game tail finalization registers cleanly with match_id = NULL instead of failing FK.
        self.record_deleted_match_intent(match_id, false)?;
        Ok(())
    }

    /// B4: List ALL recordings (both linked to a match and unlinked/orphan), joined with match metadata.
    pub fn list_recordings_with_match(&self) -> Result<Vec<RecordingListItem>, String> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT r.id, r.match_id, r.file_path, r.file_size_bytes, r.duration_sec,
                        r.width, r.height, r.fps, r.has_audio, r.pinned, r.compressed, r.markers_json, r.created_at,
                        m.result, m.game_format, m.deck_name, m.player_class, m.opponent_class, m.opponent_name, m.played_at
                 FROM recordings r
                 LEFT JOIN matches m ON r.match_id = m.id
                 ORDER BY r.created_at DESC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |row| {
                let rec = Self::map_recording_row(row)?;
                Ok(RecordingListItem {
                    recording: rec,
                    match_result: row.get(13)?,
                    game_format: row.get(14)?,
                    deck_name: row.get(15)?,
                    player_class: row.get(16)?,
                    opponent_class: row.get(17)?,
                    opponent_name: row.get(18)?,
                    played_at: row.get(19)?,
                })
            })
            .map_err(|e| e.to_string())?;
        let mut list = Vec::new();
        for r in rows {
            list.push(r.map_err(|e| e.to_string())?);
        }
        Ok(list)
    }

    /// C3: Full-history SQL filtered + paginated match query (never truncates at 100 rows;
    /// filters decks by exact `deck_id` so two same-name decks are never merged).
    pub fn query_matches(&self, filter: &MatchQueryFilter) -> Result<MatchPageResult, String> {
        let page_size = filter.page_size.unwrap_or(25).clamp(5, 100);
        let requested_page = filter.page.unwrap_or(1).max(1);

        let mut where_clauses: Vec<String> = Vec::new();
        let mut sql_params: Vec<SqlValue> = Vec::new();

        let norm_fmt = filter
            .game_format
            .as_deref()
            .map(|s| s.trim().to_uppercase())
            .filter(|s| !s.is_empty() && s != "ALL");

        if let Some(ref fmt) = norm_fmt {
            if fmt == "OTHER" {
                where_clauses
                    .push("UPPER(game_format) NOT IN ('STANDARD', 'WILD', 'CASUAL')".to_string());
            } else {
                where_clauses.push("UPPER(game_format) = ?".to_string());
                sql_params.push(SqlValue::Text(fmt.clone()));
            }
        }

        // Build distinct deck options scoped to the active format filter (by deck_id, not merging same-name decks)
        let deck_options = {
            let mut opt_where = Vec::new();
            let mut opt_params: Vec<SqlValue> = Vec::new();
            if let Some(ref fmt) = norm_fmt {
                if fmt == "OTHER" {
                    opt_where
                        .push("UPPER(game_format) NOT IN ('STANDARD', 'WILD', 'CASUAL')".to_string());
                } else {
                    opt_where.push("UPPER(game_format) = ?".to_string());
                    opt_params.push(SqlValue::Text(fmt.clone()));
                }
            }
            let opt_where_sql = if opt_where.is_empty() {
                String::new()
            } else {
                format!("WHERE {}", opt_where.join(" AND "))
            };
            let opt_sql = format!(
                "SELECT deck_id,
                        COALESCE(MAX(deck_name), '') AS dname,
                        UPPER(MAX(player_class)) AS pcls,
                        COUNT(*) AS cnt
                 FROM matches
                 {}
                 GROUP BY CASE WHEN deck_id IS NOT NULL AND deck_id != '' THEN 'id:' || deck_id ELSE 'cls:' || UPPER(player_class) END
                 ORDER BY cnt DESC, dname ASC",
                opt_where_sql
            );
            let mut stmt = self.conn.prepare(&opt_sql).map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map(params_from_iter(opt_params.iter()), |row| {
                    let deck_id: Option<String> = row.get(0)?;
                    let dname: String = row.get(1)?;
                    let pcls: String = row.get(2)?;
                    let cnt: i64 = row.get(3)?;
                    Ok((deck_id, dname, pcls, cnt))
                })
                .map_err(|e| e.to_string())?;

            let mut raw_opts = Vec::new();
            let mut name_counts: HashMap<String, usize> = HashMap::new();
            for r in rows {
                let (deck_id, dname, pcls, cnt) = r.map_err(|e| e.to_string())?;
                let clean_id = deck_id.filter(|s| !s.trim().is_empty());
                let base_label = if !dname.trim().is_empty() {
                    dname
                } else {
                    pcls.clone()
                };
                *name_counts.entry(base_label.clone()).or_insert(0) += 1;
                raw_opts.push((clean_id, base_label, pcls, cnt));
            }
            raw_opts
                .into_iter()
                .map(|(clean_id, base_label, pcls, cnt)| {
                    let key = match &clean_id {
                        Some(id) => format!("id:{}", id),
                        None => format!("cls:{}", pcls),
                    };
                    let label = if name_counts.get(&base_label).copied().unwrap_or(0) > 1 {
                        if let Some(ref id) = clean_id {
                            let short: String = id.chars().take(6).collect();
                            format!("{} (#{})", base_label, short)
                        } else {
                            format!("{} (未绑定)", base_label)
                        }
                    } else {
                        base_label
                    };
                    MatchDeckOption {
                        key,
                        deck_id: clean_id,
                        label,
                        player_class: pcls,
                        count: cnt,
                    }
                })
                .collect::<Vec<_>>()
        };

        if let Some(ref res) = filter
            .result
            .as_deref()
            .map(|s| s.trim().to_uppercase())
            .filter(|s| !s.is_empty() && s != "ALL")
        {
            where_clauses.push("UPPER(result) = ?".to_string());
            sql_params.push(SqlValue::Text(res.clone()));
        }

        if let Some(since) = filter.since_ts {
            if since > 0 {
                where_clauses.push("played_at >= ?".to_string());
                sql_params.push(SqlValue::Integer(since));
            }
        }

        if let Some(ref dk) = filter
            .deck_id
            .as_deref()
            .map(|s| s.trim())
            .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("ALL"))
        {
            if let Some(id_val) = dk.strip_prefix("id:") {
                where_clauses.push("deck_id = ?".to_string());
                sql_params.push(SqlValue::Text(id_val.to_string()));
            } else if let Some(cls_val) = dk.strip_prefix("cls:") {
                where_clauses.push("(deck_id IS NULL OR deck_id = '') AND UPPER(player_class) = ?".to_string());
                sql_params.push(SqlValue::Text(cls_val.to_uppercase()));
            } else {
                where_clauses.push("deck_id = ?".to_string());
                sql_params.push(SqlValue::Text(dk.to_string()));
            }
        } else if let Some(ref dname) = filter
            .deck_name
            .as_deref()
            .map(|s| s.trim())
            .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("ALL"))
        {
            where_clauses.push("deck_name = ?".to_string());
            sql_params.push(SqlValue::Text(dname.to_string()));
        }

        if let Some(first) = filter.went_first {
            where_clauses.push("(went_first != 0) = ?".to_string());
            sql_params.push(SqlValue::Integer(i64::from(first)));
        }

        // Group before filtering by opponent so the user can compare and switch
        // opponents. Count and page the selected group using the same conditions.
        let conditions = |parts: &[String]| {
            if parts.is_empty() {
                String::new()
            } else {
                format!("WHERE {}", parts.join(" AND "))
            }
        };
        let opponent_key = "COALESCE(NULLIF(UPPER(TRIM(opponent_class)), ''), 'UNKNOWN')";
        let group_sql = format!(
            "SELECT {opponent_key}, COUNT(*), SUM(result = 'WIN'),
                    SUM(result = 'LOSS'), SUM(went_first != 0),
                    SUM(went_first != 0 AND result = 'WIN'), SUM(MAX(duration_sec, 0))
             FROM matches {} GROUP BY {opponent_key}
             ORDER BY COUNT(*) DESC, {opponent_key}",
            conditions(&where_clauses)
        );
        let mut groups = self.conn.prepare(&group_sql).map_err(|e| e.to_string())?;
        let matchups = groups
            .query_map(params_from_iter(sql_params.iter()), |row| {
                Ok(MatchupBreakdown {
                    opponent_class: row.get(0)?,
                    games: row.get(1)?,
                    wins: row.get(2)?,
                    losses: row.get(3)?,
                    first_games: row.get(4)?,
                    first_wins: row.get(5)?,
                    duration_sec: row.get(6)?,
                })
            })
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        let opponent = filter
            .opponent_class
            .as_deref()
            .map(|cls| cls.trim().to_ascii_uppercase())
            .filter(|cls| !cls.is_empty() && cls != "ALL");
        let total_count: usize = if let Some(cls) = opponent {
            let count = matchups
                .iter()
                .find(|m| m.opponent_class == cls)
                .map_or(0, |m| m.games);
            where_clauses.push(format!("{opponent_key} = ?"));
            sql_params.push(SqlValue::Text(cls));
            count
        } else {
            matchups.iter().map(|m| m.games).sum()
        };
        let where_sql = conditions(&where_clauses);

        let total_pages = if total_count == 0 {
            1
        } else {
            (total_count + page_size - 1) / page_size
        };
        let page = requested_page.min(total_pages);
        let offset = (page - 1) * page_size;

        let mut page_params = sql_params;
        page_params.push(SqlValue::Integer(page_size as i64));
        page_params.push(SqlValue::Integer(offset as i64));

        let select_sql = format!(
            "SELECT id, deck_id, deck_name, player_class, opponent_class, opponent_name,
                    game_format, result, went_first, turns, duration_sec, played_at,
                    EXISTS(SELECT 1 FROM match_timelines t WHERE t.match_id=matches.id),
                    EXISTS(SELECT 1 FROM match_ai_reviews r WHERE r.match_id=matches.id)
             FROM matches
             {}
             ORDER BY played_at DESC, id DESC
             LIMIT ? OFFSET ?",
            where_sql
        );

        let recordings = self.list_recordings().unwrap_or_default();
        let mut rec_by_match: HashMap<String, RecordingInfo> = HashMap::new();
        for rec in recordings {
            if let Some(mid) = rec.match_id.clone() {
                rec_by_match.entry(mid).or_insert(rec);
            }
        }

        let mut stmt = self.conn.prepare(&select_sql).map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params_from_iter(page_params.iter()), |row| {
                let id: String = row.get(0)?;
                Ok(crate::models::MatchPageRow {
                    has_timeline: row.get(12)?,
                    has_review: row.get(13)?,
                    record: MatchRecord {
                        recording: rec_by_match.get(&id).cloned(),
                        id,
                        deck_id: row.get(1)?,
                        deck_name: row.get(2)?,
                        player_class: row.get(3)?,
                        opponent_class: row.get(4)?,
                        opponent_name: row.get(5)?,
                        game_format: row.get(6)?,
                        result: row.get(7)?,
                        went_first: row.get::<_, i32>(8)? != 0,
                        turns: row.get(9)?,
                        duration_sec: row.get(10)?,
                        played_at: row.get(11)?,
                    },
                })
            })
            .map_err(|e| e.to_string())?;

        let mut items = Vec::new();
        for r in rows {
            items.push(r.map_err(|e| e.to_string())?);
        }

        Ok(MatchPageResult {
            matchups,
            items,
            total_count,
            page,
            page_size,
            total_pages,
            deck_options,
        })
    }

    pub fn delete_match(&self, id: &str) -> Result<(), String> {
        let tx = self.conn.unchecked_transaction().map_err(|e| e.to_string())?;
        delete_match_rows(&tx, id)?;
        tx.commit().map_err(|e| e.to_string())
    }

    /// Persist a desensitized per-match round timeline, retaining only the most
    /// recent 50 entries (`created_at ASC` oldest evicted first).
    pub fn insert_with_timeline(
        &self,
        rec: &MatchRecord,
        timeline: Option<&MatchTimelineRecord>,
    ) -> Result<(), String> {
        let tx = self
            .conn
            .unchecked_transaction()
            .map_err(|e| e.to_string())?;
        self.insert_match(rec)?;
        if let Some(t) = timeline {
            if t.match_id != rec.id {
                return Err("时间轴与对局不匹配".into());
            }
            if self.get_deleted_match_intent(&rec.id)?.is_none() {
                Self::write_timeline(&tx, t)?;
            }
        }
        tx.commit().map_err(|e| e.to_string())
    }
    #[cfg(test)]
    fn save_match_timeline(&self, record: &MatchTimelineRecord) -> Result<(), String> {
        let tx = self
            .conn
            .unchecked_transaction()
            .map_err(|e| e.to_string())?;
        Self::write_timeline(&tx, record)?;
        tx.commit().map_err(|e| e.to_string())
    }
    fn write_timeline(
        tx: &rusqlite::Transaction<'_>,
        record: &MatchTimelineRecord,
    ) -> Result<(), String> {
        tx.execute(
            "INSERT INTO match_timelines (
                match_id, format, player_class, opponent_class, timeline_json, created_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(match_id) DO UPDATE SET
                format = excluded.format,
                player_class = excluded.player_class,
                opponent_class = excluded.opponent_class,
                timeline_json = excluded.timeline_json,
                created_at = excluded.created_at",
            params![
                record.match_id,
                record.format,
                record.player_class,
                record.opponent_class,
                record.timeline_json,
                record.created_at,
            ],
        )
        .map_err(|e| e.to_string())?;
        let count: i64 = tx
            .query_row("SELECT COUNT(*) FROM match_timelines", [], |row| row.get(0))
            .map_err(|e| e.to_string())?;
        let excess = (count - 50).max(0);
        if excess > 0 {
            tx.execute(
                "DELETE FROM match_timelines WHERE match_id IN (
                    SELECT match_id FROM match_timelines
                    ORDER BY created_at ASC, rowid ASC LIMIT ?1
                 )",
                params![excess],
            )
            .map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    pub fn get_match_timeline(&self, match_id: &str) -> Result<Option<MatchTimelineRecord>, String> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT match_id, format, player_class, opponent_class, timeline_json, created_at
                 FROM match_timelines WHERE match_id = ?1",
            )
            .map_err(|e| e.to_string())?;
        let mut rows = stmt
            .query_map(params![match_id], |row| {
                Ok(MatchTimelineRecord {
                    match_id: row.get(0)?,
                    format: row.get::<_, Option<String>>(1)?.unwrap_or_default(),
                    player_class: row.get::<_, Option<String>>(2)?.unwrap_or_default(),
                    opponent_class: row.get::<_, Option<String>>(3)?.unwrap_or_default(),
                    timeline_json: row.get(4)?,
                    created_at: row.get(5)?,
                })
            })
            .map_err(|e| e.to_string())?;
        match rows.next() {
            Some(row) => Ok(Some(row.map_err(|e| e.to_string())?)),
            None => Ok(None),
        }
    }

    pub fn save_match_review(&self, review: &MatchAiReview) -> Result<(), String> {
        let tx = self.conn.unchecked_transaction().map_err(|e| e.to_string())?;
        // Refuse orphan writes when the parent match was deleted while the
        // review request was still in flight.
        let exists: i64 = tx
            .query_row(
                "SELECT COUNT(*) FROM matches WHERE id = ?1",
                params![review.match_id],
                |row| row.get(0),
            )
            .map_err(|e| e.to_string())?;
        let deleted_intent: i64 = tx
            .query_row(
                "SELECT COUNT(*) FROM deleted_match_recording_intents WHERE match_id = ?1",
                params![review.match_id],
                |row| row.get(0),
            )
            .map_err(|e| e.to_string())?;
        if exists == 0 || deleted_intent > 0 {
            return Err("对局记录不存在或已被删除，无法保存复盘".to_string());
        }
        tx.execute(
            "INSERT INTO match_ai_reviews (
                match_id, model, review_markdown, prompt_tokens, completion_tokens, created_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(match_id) DO UPDATE SET
                model = excluded.model,
                review_markdown = excluded.review_markdown,
                prompt_tokens = excluded.prompt_tokens,
                completion_tokens = excluded.completion_tokens,
                created_at = excluded.created_at",
            params![
                review.match_id,
                review.model,
                review.review_markdown,
                review.prompt_tokens,
                review.completion_tokens,
                review.created_at,
            ],
        )
        .map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())
    }

    pub fn get_match_review(&self, match_id: &str) -> Result<Option<MatchAiReview>, String> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT match_id, model, review_markdown, prompt_tokens, completion_tokens, created_at
                 FROM match_ai_reviews WHERE match_id = ?1",
            )
            .map_err(|e| e.to_string())?;
        let mut rows = stmt
            .query_map(params![match_id], |row| {
                Ok(MatchAiReview {
                    match_id: row.get(0)?,
                    model: row.get(1)?,
                    review_markdown: row.get(2)?,
                    prompt_tokens: row.get(3)?,
                    completion_tokens: row.get(4)?,
                    created_at: row.get(5)?,
                    cached: true,
                })
            })
            .map_err(|e| e.to_string())?;
        match rows.next() {
            Some(row) => Ok(Some(row.map_err(|e| e.to_string())?)),
            None => Ok(None),
        }
    }

    pub fn get_reviewable_match(
        &self,
        match_id: &str,
    ) -> Result<Option<ReviewableMatchItem>, String> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT m.id, m.result, m.player_class, m.opponent_class, m.game_format,
                        m.turns, m.played_at, m.deck_name, m.went_first,
                        EXISTS(SELECT 1 FROM match_timelines t WHERE t.match_id = m.id),
                        EXISTS(SELECT 1 FROM match_ai_reviews r WHERE r.match_id = m.id)
                 FROM matches m
                 WHERE m.id = ?1
                   AND (EXISTS(SELECT 1 FROM match_timelines t WHERE t.match_id = m.id)
                        OR EXISTS(SELECT 1 FROM match_ai_reviews r WHERE r.match_id = m.id))",
            )
            .map_err(|e| e.to_string())?;
        let mut rows = stmt
            .query_map(params![match_id], |row| {
                Ok(ReviewableMatchItem {
                    match_id: row.get(0)?,
                    result: row.get(1)?,
                    player_class: row.get(2)?,
                    opponent_class: row.get(3)?,
                    game_format: row.get(4)?,
                    turns: row.get(5)?,
                    played_at: row.get(6)?,
                    deck_name: row.get(7)?,
                    went_first: row.get::<_, i32>(8)? != 0,
                    has_timeline: row.get::<_, i32>(9)? != 0,
                    has_review: row.get::<_, i32>(10)? != 0,
                })
            })
            .map_err(|e| e.to_string())?;
        match rows.next() {
            Some(row) => Ok(Some(row.map_err(|e| e.to_string())?)),
            None => Ok(None),
        }
    }

    pub fn list_reviewable_matches(&self, limit: usize) -> Result<Vec<ReviewableMatchItem>, String> {
        let limit = limit.clamp(1, 500) as i64;
        let mut stmt = self
            .conn
            .prepare(
                "SELECT m.id, m.result, m.player_class, m.opponent_class, m.game_format,
                        m.turns, m.played_at, m.deck_name, m.went_first,
                        EXISTS(SELECT 1 FROM match_timelines t WHERE t.match_id = m.id),
                        EXISTS(SELECT 1 FROM match_ai_reviews r WHERE r.match_id = m.id)
                 FROM matches m
                 WHERE EXISTS(SELECT 1 FROM match_timelines t WHERE t.match_id = m.id)
                    OR EXISTS(SELECT 1 FROM match_ai_reviews r WHERE r.match_id = m.id)
                 ORDER BY m.played_at DESC, m.id DESC
                 LIMIT ?1",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![limit], |row| {
                Ok(ReviewableMatchItem {
                    match_id: row.get(0)?,
                    result: row.get(1)?,
                    player_class: row.get(2)?,
                    opponent_class: row.get(3)?,
                    game_format: row.get(4)?,
                    turns: row.get(5)?,
                    played_at: row.get(6)?,
                    deck_name: row.get(7)?,
                    went_first: row.get::<_, i32>(8)? != 0,
                    has_timeline: row.get::<_, i32>(9)? != 0,
                    has_review: row.get::<_, i32>(10)? != 0,
                })
            })
            .map_err(|e| e.to_string())?;
        rows.collect::<rusqlite::Result<Vec<_>>>()
            .map_err(|e| e.to_string())
    }

    pub fn match_has_timeline(&self, match_id: &str) -> Result<bool, String> {
        self.conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM match_timelines WHERE match_id = ?1)",
                params![match_id],
                |row| row.get::<_, i32>(0),
            )
            .map(|v| v != 0)
            .map_err(|e| e.to_string())
    }

    pub fn compute_stats(&self, format_filter: Option<&str>) -> Result<MatchStatsOverview, String> {
        let pct = |w: i32, t: i32| if t > 0 { (w as f64 / t as f64) * 100.0 } else { 0.0 };

        // Always compute format breakdown across ALL matches in SQL (no arbitrary row cap)
        let mut by_format_map: HashMap<String, (i32, i32, i32, i32, i32)> = HashMap::new();
        {
            let mut stmt = self
                .conn
                .prepare(
                    "SELECT UPPER(game_format),
                            SUM(CASE WHEN result = 'WIN' THEN 1 ELSE 0 END),
                            SUM(CASE WHEN result = 'LOSS' THEN 1 ELSE 0 END),
                            SUM(CASE WHEN result NOT IN ('WIN', 'LOSS') THEN 1 ELSE 0 END),
                            SUM(MAX(duration_sec, 0)),
                            SUM(MAX(turns, 0))
                     FROM matches
                     GROUP BY UPPER(game_format)",
                )
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map([], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, i32>(1)?,
                        row.get::<_, i32>(2)?,
                        row.get::<_, i32>(3)?,
                        row.get::<_, i32>(4)?,
                        row.get::<_, i32>(5)?,
                    ))
                })
                .map_err(|e| e.to_string())?;
            for r in rows {
                let (fmt, w, l, t, dur_sum, turns_sum) = r.map_err(|e| e.to_string())?;
                by_format_map.insert(fmt, (w, l, t, dur_sum, turns_sum));
            }
        }
        let format_order = |f: &str| match f {
            "STANDARD" => 0,
            "WILD" => 1,
            "CASUAL" => 2,
            "ARENA" => 3,
            "TWIST" => 4,
            "BRAWL" => 5,
            "FRIENDLY" => 6,
            "PRACTICE" => 7,
            _ => 99,
        };
        let mut by_format: Vec<FormatStatSummary> = by_format_map
            .into_iter()
            .map(|(game_format, (w, l, t, dur_sum, turns_sum))| {
                let games = w + l + t;
                FormatStatSummary {
                    game_format,
                    wins: w,
                    losses: l,
                    ties: t,
                    win_rate: pct(w, games),
                    avg_duration_sec: if games > 0 { dur_sum / games } else { 0 },
                    total_duration_sec: dur_sum,
                    avg_turns: if games > 0 {
                        turns_sum as f64 / games as f64
                    } else {
                        0.0
                    },
                }
            })
            .collect();
        by_format.sort_by(|a, b| {
            format_order(&a.game_format)
                .cmp(&format_order(&b.game_format))
                .then_with(|| (b.wins + b.losses + b.ties).cmp(&(a.wins + a.losses + a.ties)))
        });

        let filtered = self.list_all_matches_for_stats(format_filter)?;

        let mut wins = 0;
        let mut losses = 0;
        let mut ties = 0;
        let mut first_wins = 0;
        let mut first_total = 0;
        let mut coin_wins = 0;
        let mut coin_total = 0;

        let mut by_deck_map: HashMap<
            String,
            (Option<String>, String, String, i32, i32, i32, i32, i32),
        > = HashMap::new();
        let mut by_opp_map: HashMap<String, (i32, i32, i32)> = HashMap::new();

        for m in &filtered {
            let is_win = m.result == "WIN";
            let is_loss = m.result == "LOSS";
            if is_win {
                wins += 1;
            } else if is_loss {
                losses += 1;
            } else {
                ties += 1;
            }

            if m.went_first {
                first_total += 1;
                if is_win {
                    first_wins += 1;
                }
            } else {
                coin_total += 1;
                if is_win {
                    coin_wins += 1;
                }
            }

            let d_key = m
                .deck_id
                .clone()
                .unwrap_or_else(|| format!("untracked:{}", m.player_class));
            let d_name = m
                .deck_name
                .clone()
                .unwrap_or_else(|| format!("未绑定卡组 ({})", m.player_class));
            let entry = by_deck_map.entry(d_key).or_insert((
                m.deck_id.clone(),
                d_name,
                m.player_class.clone(),
                0,
                0,
                0,
                0,
                0,
            ));
            if is_win {
                entry.3 += 1;
            } else if is_loss {
                entry.4 += 1;
            } else {
                entry.5 += 1;
            }
            entry.6 += m.duration_sec.max(0);
            entry.7 += m.turns.max(0);

            let opp = by_opp_map
                .entry(m.opponent_class.clone())
                .or_insert((0, 0, 0));
            if is_win {
                opp.0 += 1;
            } else if is_loss {
                opp.1 += 1;
            } else {
                opp.2 += 1;
            }
        }

        let total_games = filtered.len() as i32;

        let mut by_deck: Vec<DeckStatSummary> = by_deck_map
            .into_values()
            .map(
                |(deck_id, deck_name, player_class, w, l, t, dur_sum, turns_sum)| {
                    let games = w + l + t;
                    DeckStatSummary {
                        deck_id,
                        deck_name,
                        player_class,
                        wins: w,
                        losses: l,
                        ties: t,
                        win_rate: pct(w, games),
                        avg_duration_sec: if games > 0 { dur_sum / games } else { 0 },
                        total_duration_sec: dur_sum,
                        avg_turns: if games > 0 {
                            turns_sum as f64 / games as f64
                        } else {
                            0.0
                        },
                    }
                },
            )
            .collect();
        by_deck.sort_by(|a, b| (b.wins + b.losses + b.ties).cmp(&(a.wins + a.losses + a.ties)));

        let mut by_opponent_class: Vec<ClassMatchupStat> = by_opp_map
            .into_iter()
            .map(|(opponent_class, (w, l, t))| ClassMatchupStat {
                opponent_class,
                wins: w,
                losses: l,
                ties: t,
                win_rate: pct(w, w + l + t),
            })
            .collect();
        by_opponent_class
            .sort_by(|a, b| (b.wins + b.losses + b.ties).cmp(&(a.wins + a.losses + a.ties)));

        Ok(MatchStatsOverview {
            total_games,
            wins,
            losses,
            ties,
            win_rate: pct(wins, total_games),
            first_win_rate: pct(first_wins, first_total),
            coin_win_rate: pct(coin_wins, coin_total),
            by_deck,
            by_opponent_class,
            by_format,
        })
    }

    pub fn compute_daily_report(
        &self,
        days: u32,
        format_filter: Option<&str>,
    ) -> Result<DailyReportOverview, String> {
        self.compute_daily_report_at(days, format_filter, Local::now().timestamp())
    }

    pub fn compute_daily_report_at(
        &self,
        days: u32,
        format_filter: Option<&str>,
        now_ts: i64,
    ) -> Result<DailyReportOverview, String> {
        let clamped_days = days.clamp(1, 90);
        let filtered = self.list_all_matches_for_stats(format_filter)?;
        let pct = |w: i32, t: i32| if t > 0 { (w as f64 / t as f64) * 100.0 } else { 0.0 };

        let format_label = format_filter
            .map(|s| s.trim().to_uppercase())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "ALL".to_string());

        // 1. Duration Summary across filtered matches
        let mut total_dur: i64 = 0;
        let mut win_dur_sum: i64 = 0;
        let mut win_dur_cnt: i64 = 0;
        let mut loss_dur_sum: i64 = 0;
        let mut loss_dur_cnt: i64 = 0;
        let mut turns_sum: i64 = 0;
        let mut valid_dur_turns_sum: i64 = 0;
        let mut valid_dur_sum: i64 = 0;
        let mut fastest = i32::MAX;
        let mut longest = 0i32;

        for m in &filtered {
            let d = m.duration_sec.max(0);
            total_dur += d as i64;
            turns_sum += m.turns.max(0) as i64;
            if d > 0 {
                if d < fastest {
                    fastest = d;
                }
                if d > longest {
                    longest = d;
                }
                if m.turns > 0 {
                    valid_dur_sum += d as i64;
                    valid_dur_turns_sum += m.turns as i64;
                }
            }
            if m.result == "WIN" {
                win_dur_sum += d as i64;
                win_dur_cnt += 1;
            } else if m.result == "LOSS" {
                loss_dur_sum += d as i64;
                loss_dur_cnt += 1;
            }
        }

        let n = filtered.len() as i64;
        let duration = DurationSummary {
            total_duration_sec: total_dur,
            avg_duration_sec: if n > 0 { (total_dur / n) as i32 } else { 0 },
            avg_win_duration_sec: if win_dur_cnt > 0 {
                (win_dur_sum / win_dur_cnt) as i32
            } else {
                0
            },
            avg_loss_duration_sec: if loss_dur_cnt > 0 {
                (loss_dur_sum / loss_dur_cnt) as i32
            } else {
                0
            },
            avg_turns: if n > 0 {
                turns_sum as f64 / n as f64
            } else {
                0.0
            },
            avg_sec_per_turn: if valid_dur_turns_sum > 0 {
                valid_dur_sum as f64 / valid_dur_turns_sum as f64
            } else {
                0.0
            },
            fastest_match_sec: if fastest == i32::MAX { 0 } else { fastest },
            longest_match_sec: longest,
        };

        // 2. Local date aggregation + time-of-day buckets
        let now_dt = Local
            .timestamp_opt(now_ts, 0)
            .single()
            .unwrap_or_else(Local::now);
        let today_date = now_dt.date_naive();
        let today_str = today_date.format("%Y-%m-%d").to_string();

        #[derive(Default)]
        struct DayAcc {
            wins: i32,
            losses: i32,
            ties: i32,
            dur_sec: i64,
            deck_counts: HashMap<String, i32>,
        }

        let mut day_map: HashMap<String, DayAcc> = HashMap::new();
        let mut bucket_acc: [(i32, i32, i32); 4] = [(0, 0, 0); 4]; // (total, wins, losses)

        for m in &filtered {
            let dt = Local
                .timestamp_opt(m.played_at, 0)
                .single()
                .unwrap_or(now_dt);
            let d_str = dt.date_naive().format("%Y-%m-%d").to_string();
            let acc = day_map.entry(d_str).or_default();
            if m.result == "WIN" {
                acc.wins += 1;
            } else if m.result == "LOSS" {
                acc.losses += 1;
            } else {
                acc.ties += 1;
            }
            acc.dur_sec += m.duration_sec.max(0) as i64;
            let deck_label = m
                .deck_name
                .clone()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| m.player_class.clone());
            *acc.deck_counts.entry(deck_label).or_insert(0) += 1;

            let hour = dt.hour();
            let b_idx = match hour {
                0..=5 => 0,
                6..=11 => 1,
                12..=17 => 2,
                _ => 3,
            };
            bucket_acc[b_idx].0 += 1;
            if m.result == "WIN" {
                bucket_acc[b_idx].1 += 1;
            } else if m.result == "LOSS" {
                bucket_acc[b_idx].2 += 1;
            }
        }

        // Build continuous daily series for the last `clamped_days` days (oldest -> today)
        let mut daily = Vec::with_capacity(clamped_days as usize);
        for offset in (0..clamped_days).rev() {
            let d = today_date - ChronoDuration::days(offset as i64);
            let d_str = d.format("%Y-%m-%d").to_string();
            if let Some(acc) = day_map.get(&d_str) {
                let total_games = acc.wins + acc.losses + acc.ties;
                let top_deck_name = acc
                    .deck_counts
                    .iter()
                    .max_by(|a, b| a.1.cmp(b.1).then_with(|| b.0.cmp(a.0)))
                    .map(|(k, _)| k.clone());
                daily.push(DailyReportItem {
                    date: d_str,
                    total_games,
                    wins: acc.wins,
                    losses: acc.losses,
                    ties: acc.ties,
                    win_rate: pct(acc.wins, total_games),
                    total_duration_sec: acc.dur_sec,
                    avg_duration_sec: if total_games > 0 {
                        (acc.dur_sec / total_games as i64) as i32
                    } else {
                        0
                    },
                    top_deck_name,
                });
            } else {
                daily.push(DailyReportItem {
                    date: d_str,
                    total_games: 0,
                    wins: 0,
                    losses: 0,
                    ties: 0,
                    win_rate: 0.0,
                    total_duration_sec: 0,
                    avg_duration_sec: 0,
                    top_deck_name: None,
                });
            }
        }

        // 3. Today & Current Continuous Session (<= 2 hours gap between consecutive matches) + Streaks
        let today_acc = day_map.get(&today_str);
        let today_wins = today_acc.map(|a| a.wins).unwrap_or(0);
        let today_losses = today_acc.map(|a| a.losses).unwrap_or(0);
        let today_ties = today_acc.map(|a| a.ties).unwrap_or(0);
        let today_games = today_wins + today_losses + today_ties;
        let today_dur = today_acc.map(|a| a.dur_sec).unwrap_or(0);
        let today_top_deck = today_acc.and_then(|a| {
            a.deck_counts
                .iter()
                .max_by(|x, y| x.1.cmp(y.1).then_with(|| y.0.cmp(x.0)))
                .map(|(k, _)| k.clone())
        });

        // `filtered` is ordered by played_at DESC
        const SESSION_GAP_SEC: i64 = 2 * 3600;
        let mut session_wins = 0;
        let mut session_losses = 0;
        let mut session_ties = 0;
        let mut session_dur: i64 = 0;
        let mut session_started_at: Option<i64> = None;
        // A8: Only count as current active session if the latest match is within SESSION_GAP_SEC of now_ts
        let is_active_session = filtered
            .first()
            .map(|latest| (now_ts - latest.played_at) <= SESSION_GAP_SEC)
            .unwrap_or(false);
        if is_active_session {
            let mut prev_ts: Option<i64> = None;
            for m in &filtered {
                if let Some(last) = prev_ts {
                    if (last - m.played_at).abs() > SESSION_GAP_SEC {
                        break;
                    }
                }
                prev_ts = Some(m.played_at);
                session_started_at = Some(m.played_at);
                if m.result == "WIN" {
                    session_wins += 1;
                } else if m.result == "LOSS" {
                    session_losses += 1;
                } else {
                    session_ties += 1;
                }
                session_dur += m.duration_sec.max(0) as i64;
            }
        }
        let session_games = session_wins + session_losses + session_ties;

        // Streaks in chronological order (oldest -> newest)
        let mut cur_win = 0i32;
        let mut cur_loss = 0i32;
        let mut best_win = 0i32;
        let mut worst_loss = 0i32;
        for m in filtered.iter().rev() {
            if m.result == "WIN" {
                cur_win += 1;
                cur_loss = 0;
                if cur_win > best_win {
                    best_win = cur_win;
                }
            } else if m.result == "LOSS" {
                cur_loss += 1;
                cur_win = 0;
                if cur_loss > worst_loss {
                    worst_loss = cur_loss;
                }
            } else {
                cur_win = 0;
                cur_loss = 0;
            }
        }
        let current_streak = if cur_win > 0 { cur_win } else { -cur_loss };

        let session = SessionSummary {
            today_games,
            today_wins,
            today_losses,
            today_ties,
            today_win_rate: pct(today_wins, today_games),
            today_duration_sec: today_dur,
            today_avg_duration_sec: if today_games > 0 {
                (today_dur / today_games as i64) as i32
            } else {
                0
            },
            today_top_deck_name: today_top_deck,
            session_games,
            session_wins,
            session_losses,
            session_ties,
            session_win_rate: pct(session_wins, session_games),
            session_duration_sec: session_dur,
            session_started_at,
            current_streak,
            best_win_streak: best_win,
            worst_loss_streak: worst_loss,
        };

        let bucket_names = ["凌晨 (0-6)", "上午 (6-12)", "下午 (12-18)", "晚间 (18-24)"];
        let by_time_bucket: Vec<HourlyStatItem> = bucket_names
            .iter()
            .enumerate()
            .map(|(i, &label)| {
                let (tot, w, l) = bucket_acc[i];
                HourlyStatItem {
                    bucket: label.to_string(),
                    total_games: tot,
                    wins: w,
                    losses: l,
                    win_rate: pct(w, tot),
                }
            })
            .collect();

        Ok(DailyReportOverview {
            days: clamped_days,
            game_format: format_label,
            duration,
            session,
            daily,
            by_time_bucket,
        })
    }

    pub fn load_settings(&self) -> AppSettings {
        let res: Result<String, _> = self.conn.query_row(
            "SELECT value_json FROM settings WHERE key = 'app_settings'",
            [],
            |row| row.get(0),
        );
        match res {
            Ok(json) => {
                let mut s: AppSettings = serde_json::from_str(&json).unwrap_or_default();
                if let Ok(url) = crate::ai_advisor::validate_ai_base_url(&s.ai_advisor_base_url) {
                    s.ai_advisor_base_url = url;
                }
                if let Ok(key) = crate::secret::stored(&s) {
                    let migrated = key != s.ai_advisor_api_key;
                    s.ai_advisor_api_key = key;
                    s.ai_advisor_has_api_key = !s.ai_advisor_api_key.is_empty();
                    if migrated {
                        if self.save_settings(&s).is_err() {
                            crate::app_log::warn("settings", "API Key migration pending");
                        }
                    }
                }
                s
            }
            Err(_) => AppSettings::default(),
        }
    }

    /// Caller holds the application settings mutex. Publish only a durable snapshot.
    pub(crate) fn commit_settings(
        &self,
        current: &mut AppSettings,
        mut next: AppSettings,
    ) -> Result<AppSettings, String> {
        if next.revision != current.revision {
            return Err("设置已在其他窗口更新，请刷新后重试".into());
        }
        next.revision = current.revision.checked_add(1).ok_or("设置版本号异常")?;
        self.save_settings(&next)?;
        *current = next.clone();
        Ok(next)
    }

    pub fn save_settings(&self, settings: &AppSettings) -> Result<(), String> {
        let mut value = serde_json::to_value(settings).map_err(|e| e.to_string())?;
        value["aiAdvisorApiKey"] = crate::secret::stored(settings)?.into();
        let json = value.to_string();
        self.conn
            .execute(
                "INSERT INTO settings (key, value_json) VALUES ('app_settings', ?1)
                 ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json",
                params![json],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    // ==================== Battle.net Accounts CRUD ====================

    /// Personal-use cap to prevent bulk/studio abuse.
    pub const MAX_BNET_ACCOUNTS: usize = 2;

    fn map_bnet_account_row(row: &rusqlite::Row) -> rusqlite::Result<BnetAccount> {
        Ok(BnetAccount {
            id: row.get(0)?,
            account_email: row.get(1)?,
            display_name: row.get(2)?,
            remark: row.get(3)?,
            region: row.get(4)?,
            login_address: row.get(5)?,
            login_tassadar: row.get(6)?,
            sort_order: row.get(7)?,
            last_switched_at: row.get(8)?,
            created_at: row.get(9)?,
            updated_at: row.get(10)?,
            is_current: false,
        })
    }

    pub fn list_bnet_accounts(&self) -> Result<Vec<BnetAccount>, String> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT id, account_email, display_name, remark, region,
                        login_address, login_tassadar, sort_order,
                        last_switched_at, created_at, updated_at
                 FROM bnet_accounts
                 ORDER BY sort_order ASC, COALESCE(last_switched_at, 0) DESC, updated_at DESC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], Self::map_bnet_account_row)
            .map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r.map_err(|e| e.to_string())?);
        }
        Ok(out)
    }

    pub fn get_bnet_account(&self, id: &str) -> Result<Option<BnetAccount>, String> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT id, account_email, display_name, remark, region,
                        login_address, login_tassadar, sort_order,
                        last_switched_at, created_at, updated_at
                 FROM bnet_accounts
                 WHERE id = ?1",
            )
            .map_err(|e| e.to_string())?;
        let mut rows = stmt
            .query_map(params![id], Self::map_bnet_account_row)
            .map_err(|e| e.to_string())?;
        if let Some(r) = rows.next() {
            Ok(Some(r.map_err(|e| e.to_string())?))
        } else {
            Ok(None)
        }
    }

    pub fn find_bnet_account_by_email_region(
        &self,
        email: &str,
        region: &str,
    ) -> Result<Option<BnetAccount>, String> {
        let email_trim = email.trim();
        let region_up = region.trim().to_uppercase();
        let mut stmt = self
            .conn
            .prepare(
                "SELECT id, account_email, display_name, remark, region,
                        login_address, login_tassadar, sort_order,
                        last_switched_at, created_at, updated_at
                 FROM bnet_accounts
                 WHERE lower(account_email) = lower(?1) AND upper(region) = upper(?2)
                 LIMIT 1",
            )
            .map_err(|e| e.to_string())?;
        let mut rows = stmt
            .query_map(params![email_trim, region_up], Self::map_bnet_account_row)
            .map_err(|e| e.to_string())?;
        if let Some(r) = rows.next() {
            Ok(Some(r.map_err(|e| e.to_string())?))
        } else {
            Ok(None)
        }
    }

    pub fn upsert_bnet_account(&self, acc: &BnetAccount) -> Result<BnetAccount, String> {
        let email_trim = acc.account_email.trim().to_string();
        let region_up = acc.region.trim().to_uppercase();
        if let Some(existing) = self.find_bnet_account_by_email_region(&email_trim, &region_up)? {
            self.conn
                .execute(
                    "UPDATE bnet_accounts
                     SET account_email = ?1,
                         display_name = ?2,
                         remark = ?3,
                         region = ?4,
                         login_address = COALESCE(?5, login_address),
                         login_tassadar = COALESCE(?6, login_tassadar),
                         sort_order = ?7,
                         last_switched_at = COALESCE(?8, last_switched_at),
                         updated_at = ?9
                     WHERE id = ?10",
                    params![
                        email_trim,
                        acc.display_name.trim(),
                        acc.remark,
                        region_up,
                        acc.login_address,
                        acc.login_tassadar,
                        acc.sort_order,
                        acc.last_switched_at,
                        acc.updated_at,
                        existing.id,
                    ],
                )
                .map_err(|e| e.to_string())?;
            return self
                .get_bnet_account(&existing.id)?
                .ok_or_else(|| "更新战网账号后读取失败".to_string());
        }

        let current_count: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM bnet_accounts", [], |row| row.get(0))
            .map_err(|e| e.to_string())?;
        if current_count as usize >= Self::MAX_BNET_ACCOUNTS {
            return Err(format!(
                "为防滥用，最多仅支持保存 {} 个个人战网账号。请先删除一个已有账号后再保存。",
                Self::MAX_BNET_ACCOUNTS
            ));
        }

        self.conn
            .execute(
                "INSERT INTO bnet_accounts (
                    id, account_email, display_name, remark, region,
                    login_address, login_tassadar, sort_order,
                    last_switched_at, created_at, updated_at
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                params![
                    acc.id,
                    email_trim,
                    acc.display_name.trim(),
                    acc.remark,
                    region_up,
                    acc.login_address,
                    acc.login_tassadar,
                    acc.sort_order,
                    acc.last_switched_at,
                    acc.created_at,
                    acc.updated_at,
                ],
            )
            .map_err(|e| e.to_string())?;
        self.get_bnet_account(&acc.id)?
            .ok_or_else(|| "保存战网账号后读取失败".to_string())
    }

    pub fn update_bnet_account_meta(
        &self,
        id: &str,
        display_name: Option<&str>,
        remark: Option<&str>,
        region: Option<&str>,
        updated_at: i64,
    ) -> Result<BnetAccount, String> {
        let existing = self
            .get_bnet_account(id)?
            .ok_or_else(|| "战网账号不存在".to_string())?;
        let next_region = region
            .map(|r| r.trim().to_uppercase())
            .unwrap_or_else(|| existing.region.clone());
        // If region changed, check composite unique constraint proactively for a friendly error
        if !next_region.eq_ignore_ascii_case(&existing.region) {
            if let Some(conflict) =
                self.find_bnet_account_by_email_region(&existing.account_email, &next_region)?
            {
                if conflict.id != id {
                    return Err("已存在相同邮箱和区服的账号".to_string());
                }
            }
        }
        // A masked edit only changes the region. Resolve hidden fields from the
        // latest row while the storage lock is held.
        let (name, clean_remark) = match display_name {
            Some(name) => (
                name.trim(),
                remark.map(str::trim).filter(|s| !s.is_empty()).map(str::to_string),
            ),
            None => (existing.display_name.as_str(), existing.remark),
        };
        self.conn
            .execute(
                "UPDATE bnet_accounts
                 SET display_name = ?1,
                     remark = ?2,
                     region = ?3,
                     updated_at = ?4
                 WHERE id = ?5",
                params![name, clean_remark, next_region, updated_at, id],
            )
            .map_err(|e| e.to_string())?;
        self.get_bnet_account(id)?
            .ok_or_else(|| "更新战网账号后读取失败".to_string())
    }

    pub fn update_bnet_account_region_details(
        &self,
        id: &str,
        region: &str,
        login_address: Option<&str>,
        login_tassadar: Option<&str>,
        updated_at: i64,
    ) -> Result<(), String> {
        self.conn
            .execute(
                "UPDATE bnet_accounts
                 SET region = CASE WHEN region = '' THEN ?1 ELSE region END,
                     login_address = COALESCE(login_address, ?2),
                     login_tassadar = COALESCE(login_tassadar, ?3),
                     updated_at = ?4
                 WHERE id = ?5",
                params![
                    region.trim().to_uppercase(),
                    login_address,
                    login_tassadar,
                    updated_at,
                    id,
                ],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn touch_bnet_account_switched(&self, id: &str, ts: i64) -> Result<(), String> {
        self.conn
            .execute(
                "UPDATE bnet_accounts
                 SET last_switched_at = ?1, updated_at = ?1
                 WHERE id = ?2",
                params![ts, id],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn delete_bnet_account(&self, id: &str) -> Result<(), String> {
        self.conn
            .execute("DELETE FROM bnet_accounts WHERE id = ?1", params![id])
            .map_err(|e| e.to_string())?;
        Ok(())
    }

}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_storage_decks_matches_settings() {
        let storage = Storage::open_in_memory().unwrap();

        let deck = Deck {
            id: "d1".to_string(),
            name: "奥秘法".to_string(),
            hero_class: "MAGE".to_string(),
            format: 2,
            deck_code: "AAECtest".to_string(),
            cards: vec![DeckCardEntry {
                dbf_id: 315,
                count: 2,
                sideboard_owner: None,
            }],
            created_at: 1000,
            updated_at: 1000,
            hsguru_deck_id: None,
            hsguru_archetype: None,
        };
        storage.upsert_deck(&deck).unwrap();
        assert_eq!(storage.list_decks().unwrap().len(), 1);

        let m1 = MatchRecord {
            id: "m1".to_string(),
            deck_id: Some("d1".to_string()),
            deck_name: Some("奥秘法".to_string()),
            player_class: "MAGE".to_string(),
            opponent_class: "HUNTER".to_string(),
            opponent_name: Some("Rexxar".to_string()),
            game_format: "STANDARD".to_string(),
            result: "WIN".to_string(),
            went_first: true,
            turns: 7,
            duration_sec: 320,
            played_at: 2000,
            recording: None,
        };
        let m2 = MatchRecord {
            id: "m2".to_string(),
            deck_id: Some("d1".to_string()),
            deck_name: Some("奥秘法".to_string()),
            player_class: "MAGE".to_string(),
            opponent_class: "WARRIOR".to_string(),
            opponent_name: Some("Garrosh".to_string()),
            game_format: "WILD".to_string(),
            result: "LOSS".to_string(),
            went_first: false,
            turns: 11,
            duration_sec: 540,
            played_at: 3000,
            recording: None,
        };
        let m3 = MatchRecord {
            id: "m3".to_string(),
            deck_id: Some("d1".to_string()),
            deck_name: Some("奥秘法".to_string()),
            player_class: "MAGE".to_string(),
            opponent_class: "PRIEST".to_string(),
            opponent_name: Some("Anduin".to_string()),
            game_format: "CASUAL".to_string(),
            result: "WIN".to_string(),
            went_first: true,
            turns: 6,
            duration_sec: 210,
            played_at: 3500,
            recording: None,
        };
        storage.insert_match(&m1).unwrap();
        storage.insert_match(&m2).unwrap();
        storage.insert_match(&m3).unwrap();

        let stats = storage.compute_stats(None).unwrap();
        assert_eq!(stats.total_games, 3);
        assert_eq!(stats.wins, 2);
        assert_eq!(stats.losses, 1);
        assert_eq!(stats.by_format.len(), 3);
        assert!((stats.first_win_rate - 100.0).abs() < 0.01);
        assert!((stats.coin_win_rate - 0.0).abs() < 0.01);

        let wild_stats = storage.compute_stats(Some("WILD")).unwrap();
        assert_eq!(wild_stats.total_games, 1);
        assert_eq!(wild_stats.losses, 1);
        assert_eq!(wild_stats.by_format.len(), 3);

        let casual_stats = storage.compute_stats(Some("CASUAL")).unwrap();
        assert_eq!(casual_stats.total_games, 1);
        assert_eq!(casual_stats.wins, 1);

        let mut settings = storage.load_settings();
        settings.overlay_opacity = 0.65;
        storage.save_settings(&settings).unwrap();
        assert!((storage.load_settings().overlay_opacity - 0.65).abs() < 0.001);
    }

    fn sample_decks() -> Storage {
        let storage = Storage::open_in_memory().unwrap();
        for id in ["a", "b"] {
            storage
                .upsert_deck(&Deck {
                    id: id.into(),
                    name: "同名套牌".into(),
                    hero_class: "MAGE".into(),
                    format: 2,
                    deck_code: format!("AAE_{id}"),
                    cards: Vec::new(),
                    created_at: 1,
                    updated_at: 1,
                    hsguru_deck_id: None,
                    hsguru_archetype: None,
                })
                .unwrap();
        }
        storage
    }

    #[test]
    fn matchup_breakdown_uses_all_pages_and_intersecting_filters() {
        let storage = sample_decks();
        for n in 0..126 {
            storage
                .insert_match(&MatchRecord {
                    id: format!("sample-{n}"),
                    deck_id: Some(if n == 125 { "b" } else { "a" }.into()),
                    deck_name: Some("同名套牌".into()),
                    player_class: "MAGE".into(),
                    opponent_class: if n < 120 { "HUNTER" } else { "DRUID" }.into(),
                    opponent_name: None,
                    game_format: "STANDARD".into(),
                    result: ["WIN", "LOSS", "TIE"][n % 3].into(),
                    went_first: n % 2 == 0,
                    turns: 5,
                    duration_sec: 90,
                    played_at: 1000 + n as i64,
                    recording: None,
                })
                .unwrap();
        }
        let mut filter = MatchQueryFilter {
            game_format: Some("standard".into()),
            deck_id: Some("id:a".into()),
            opponent_class: Some("hunter".into()),
            page: Some(99),
            ..Default::default()
        };
        let page = storage.query_matches(&filter).unwrap();
        assert_eq!(
            (page.total_count, page.page, page.items.len()),
            (120, 5, 20)
        );
        assert!(page.items.iter().all(|m| m.opponent_class == "HUNTER"));
        let group = &page.matchups[0];
        assert_eq!((group.games, group.wins, group.losses), (120, 40, 40));
        assert_eq!(
            (group.first_games, group.first_wins, group.duration_sec),
            (60, 20, 10800)
        );
        assert_eq!(page.matchups[1].games, 5);
        filter.since_ts = Some(1100);
        filter.went_first = Some(false);
        filter.result = Some("TIE".into());
        let page = storage.query_matches(&filter).unwrap();
        assert_eq!((page.total_count, page.page), (4, 1));
        assert!(page
            .items
            .iter()
            .all(|m| !m.went_first && m.result == "TIE"));
        filter.opponent_class = Some("NONE".into());
        let empty = storage.query_matches(&filter).unwrap();
        assert!(empty.items.is_empty() && empty.total_count == 0 && !empty.matchups.is_empty());
    }

    #[test]
    fn legacy_settings_keep_layout_and_tracking_on_upgrade() {
        let mut old = AppSettings::default();
        old.layout.turn_timer.x = 321.0;
        old.active_deck_id = Some("a".into());
        let mut json = serde_json::to_value(old).unwrap();
        for key in ["layoutEpoch", "overlayProfiles", "favoriteDeckIds"] {
            json.as_object_mut().unwrap().remove(key);
        }
        let upgraded: AppSettings = serde_json::from_value(json).unwrap();
        assert_eq!(upgraded.layout.turn_timer.x, 321.0);
        assert_eq!(upgraded.active_deck_id.as_deref(), Some("a"));
        assert!(upgraded.favorite_deck_ids.is_empty() && upgraded.overlay_profiles.is_empty());
        assert_eq!(upgraded.layout_epoch, 0);
    }

    #[test]
    fn removing_a_favorite_preserves_unrelated_tracking_and_history() {
        let storage = sample_decks();
        storage
            .insert_match(&MatchRecord {
                id: "old".into(),
                deck_id: Some("a".into()),
                deck_name: Some("同名套牌".into()),
                player_class: "MAGE".into(),
                opponent_class: "DRUID".into(),
                opponent_name: None,
                game_format: "STANDARD".into(),
                result: "WIN".into(),
                went_first: false,
                turns: 3,
                duration_sec: 60,
                played_at: 1500,
                recording: None,
            })
            .unwrap();
        let mut settings = AppSettings {
            favorite_deck_ids: vec!["a".into(), "b".into()],
            active_deck_id: Some("b".into()),
            ..Default::default()
        };
        storage.save_settings(&settings).unwrap();
        // Fail the settings write after DELETE. Neither the foreign key nor favorites should change.
        storage
            .conn
            .execute_batch(
                "CREATE TRIGGER reject_settings BEFORE INSERT ON settings
             BEGIN SELECT RAISE(ABORT, 'test'); END;",
            )
            .unwrap();
        assert!(storage
            .delete_deck_with_preferences("a", &mut settings, false)
            .is_err());
        assert!(storage.get_deck("a").unwrap().is_some());
        assert_eq!(settings.favorite_deck_ids, ["a", "b"]);
        assert_eq!(
            storage.list_matches(1).unwrap()[0].deck_id.as_deref(),
            Some("a")
        );
        storage
            .conn
            .execute_batch("DROP TRIGGER reject_settings;")
            .unwrap();
        storage
            .delete_deck_with_preferences("a", &mut settings, false)
            .unwrap();
        let loaded = storage.load_settings();
        assert_eq!(loaded.favorite_deck_ids, ["b"]);
        assert!(storage.get_deck("a").unwrap().is_none());
        assert!(storage.get_deck("b").unwrap().is_some());
        let unbound = storage
            .query_matches(&MatchQueryFilter {
                deck_id: Some("cls:MAGE".into()),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(unbound.matchups[0].wins, 1);
        assert_eq!(unbound.items[0].id, "old");
        assert_eq!(loaded.active_deck_id.as_deref(), Some("b"));
        storage
            .delete_deck_with_preferences("b", &mut settings, true)
            .unwrap();
        assert!(storage.load_settings().favorite_deck_ids.is_empty());
        assert!(settings.active_deck_id.is_none());
    }

    #[test]
    fn test_recordings_pin_and_prune() {
        let storage = Storage::open_in_memory().unwrap();
        for i in 1..=4 {
            let rec = RecordingInfo {
                id: format!("r{}", i),
                match_id: None,
                file_path: format!("C:\\Videos\\r{}.mp4", i),
                file_size_bytes: 1024 * i as u64,
                duration_sec: 120.0,
                width: 1920,
                height: 1080,
                fps: 60,
                has_audio: true,
                pinned: i == 1, // oldest is pinned!
                compressed: false,
                markers: vec![TurnMarker {
                    turn: 1,
                    phase: "PLAYING".to_string(),
                    is_player_turn: true,
                    offset_sec: 25.0,
                    label: "T1 我方".to_string(),
                }],
                created_at: 1000 * i as i64,
            };
            storage.insert_recording(&rec).unwrap();
        }

        // Keep at most 2 unpinned => r4 and r3 stay, r2 pruned, pinned r1 preserved
        let pruned = storage.prune_unpinned_recordings(2).unwrap();
        assert_eq!(pruned.len(), 1);
        assert_eq!(pruned[0].id, "r2");

        let remaining = storage.list_recordings().unwrap();
        assert_eq!(remaining.len(), 3);
        assert!(remaining.iter().any(|r| r.id == "r1" && r.pinned));
        assert!(remaining.iter().any(|r| r.id == "r3"));
        assert!(remaining.iter().any(|r| r.id == "r4"));

        let updated = storage.update_recording_compressed("r4", 512).unwrap().unwrap();
        assert!(updated.compressed);
        assert_eq!(updated.file_size_bytes, 512);
    }

    #[test]
    fn test_daily_report_cross_day_formats_session_and_streaks() {
        let storage = Storage::open_in_memory().unwrap();
        // Fixed reference timestamp: local 2026-06-15 20:00:00
        let now_dt = Local
            .with_ymd_and_hms(2026, 6, 15, 20, 0, 0)
            .single()
            .unwrap();
        let now_ts = now_dt.timestamp();

        let mk = |id: &str, fmt: &str, deck: &str, res: &str, dur: i32, turns: i32, offset_sec: i64| {
            MatchRecord {
                id: id.to_string(),
                deck_id: None,
                deck_name: Some(deck.to_string()),
                player_class: "MAGE".to_string(),
                opponent_class: "HUNTER".to_string(),
                opponent_name: Some("Opp".to_string()),
                game_format: fmt.to_string(),
                result: res.to_string(),
                went_first: true,
                turns,
                duration_sec: dur,
                played_at: now_ts + offset_sec,
                recording: None,
            }
        };

        // Yesterday (offset -1 day): STANDARD LOSS
        storage.insert_match(&mk("m1", "STANDARD", "节奏法", "LOSS", 400, 10, -86400)).unwrap();
        // Today morning (6 hours ago, outside 2h current session): STANDARD WIN
        storage.insert_match(&mk("m2", "STANDARD", "节奏法", "WIN", 300, 8, -6 * 3600)).unwrap();
        // Today current session (45m ago & 15m ago, within 2h gap): STANDARD WIN, STANDARD WIN
        storage.insert_match(&mk("m3", "STANDARD", "宇宙法", "WIN", 240, 6, -2700)).unwrap();
        storage.insert_match(&mk("m4", "STANDARD", "宇宙法", "WIN", 360, 9, -900)).unwrap();
        // Today CASUAL LOSS (10m ago)
        storage.insert_match(&mk("m5", "CASUAL", "娱乐法", "LOSS", 180, 5, -600)).unwrap();
        // Today WILD WIN (5m ago)
        storage.insert_match(&mk("m6", "WILD", "狂野法", "WIN", 200, 5, -300)).unwrap();

        // Filter: STANDARD only
        let std_rep = storage
            .compute_daily_report_at(7, Some("STANDARD"), now_ts)
            .unwrap();
        assert_eq!(std_rep.game_format, "STANDARD");
        assert_eq!(std_rep.daily.len(), 7);
        // Today STANDARD: m2, m3, m4 => 3W 0L, 900s total, avg 300s, top deck "宇宙法"
        assert_eq!(std_rep.session.today_games, 3);
        assert_eq!(std_rep.session.today_wins, 3);
        assert_eq!(std_rep.session.today_duration_sec, 900);
        assert_eq!(std_rep.session.today_avg_duration_sec, 300);
        assert_eq!(std_rep.session.today_top_deck_name.as_deref(), Some("宇宙法"));
        // Current session (2h gap splits m2 from m3/m4) => 2 games (m3, m4)
        assert_eq!(std_rep.session.session_games, 2);
        assert_eq!(std_rep.session.session_wins, 2);
        // Streaks across STANDARD: m1(L), m2(W), m3(W), m4(W) => current +3, best 3, worst 1
        assert_eq!(std_rep.session.current_streak, 3);
        assert_eq!(std_rep.session.best_win_streak, 3);
        assert_eq!(std_rep.session.worst_loss_streak, 1);
        // Duration stats across 4 STANDARD games: (400+300+240+360)/4 = 325
        assert_eq!(std_rep.duration.avg_duration_sec, 325);
        assert_eq!(std_rep.duration.fastest_match_sec, 240);
        assert_eq!(std_rep.duration.longest_match_sec, 400);

        // Verify ALL stats includes format avg_duration_sec
        let all_stats = storage.compute_stats(None).unwrap();
        let std_fmt = all_stats
            .by_format
            .iter()
            .find(|f| f.game_format == "STANDARD")
            .unwrap();
        assert_eq!(std_fmt.avg_duration_sec, 325);
    }

    #[test]
    fn test_c3_full_history_pagination_same_name_decks_and_b4_unlinked_recordings() {
        let storage = Storage::open_in_memory().unwrap();
        for (did, fmt) in [("deck-a", 2u32), ("deck-b", 1u32)] {
            storage
                .upsert_deck(&Deck {
                    id: did.into(),
                    name: "宇宙法".into(),
                    hero_class: "MAGE".into(),
                    format: fmt,
                    deck_code: format!("AAE_{}", did),
                    cards: Vec::new(),
                    created_at: 1_700_000_000,
                    updated_at: 1_700_000_000,
                    hsguru_deck_id: None,
                    hsguru_archetype: None,
                })
                .unwrap();
        }
        // Insert 120 STANDARD matches with deck-A ("宇宙法") and 1 older WILD match with deck-B (also named "宇宙法")
        storage
            .insert_match(&MatchRecord {
                id: "m-old-wild".into(),
                deck_id: Some("deck-b".into()),
                deck_name: Some("宇宙法".into()),
                player_class: "MAGE".into(),
                opponent_class: "HUNTER".into(),
                opponent_name: Some("WildOpp".into()),
                game_format: "WILD".into(),
                result: "WIN".into(),
                went_first: true,
                turns: 9,
                duration_sec: 300,
                played_at: 1_700_000_000,
                recording: None,
            })
            .unwrap();
        for i in 1..=120 {
            storage
                .insert_match(&MatchRecord {
                    id: format!("m-std-{}", i),
                    deck_id: Some("deck-a".into()),
                    deck_name: Some("宇宙法".into()),
                    player_class: "MAGE".into(),
                    opponent_class: "WARRIOR".into(),
                    opponent_name: None,
                    game_format: "STANDARD".into(),
                    result: if i % 2 == 0 { "WIN" } else { "LOSS" }.into(),
                    went_first: true,
                    turns: 7,
                    duration_sec: 200,
                    played_at: 1_700_000_000 + i as i64,
                    recording: None,
                })
                .unwrap();
        }

        // Page 1 across ALL matches: total 121, 5 pages (25 per page), two distinct deck_options for same name
        let p1 = storage
            .query_matches(&MatchQueryFilter {
                page: Some(1),
                page_size: Some(25),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(p1.total_count, 121);
        assert_eq!(p1.total_pages, 5);
        assert_eq!(p1.items.len(), 25);
        assert_eq!(p1.deck_options.len(), 2, "Same-name different deck_ids must stay distinct");

        // Filtering by exact deck-b finds the 121st (oldest) match beyond row 100!
        let only_b = storage
            .query_matches(&MatchQueryFilter {
                deck_id: Some("id:deck-b".into()),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(only_b.total_count, 1);
        assert_eq!(only_b.items[0].id, "m-old-wild");

        // B4: Attach a recording, unlink on match delete, confirm it still appears in list_recordings_with_match
        storage
            .insert_recording(&RecordingInfo {
                id: "rec-wild".into(),
                match_id: Some("m-old-wild".into()),
                file_path: "C:\\Videos\\wild.mp4".into(),
                file_size_bytes: 2048,
                duration_sec: 300.0,
                width: 1920,
                height: 1080,
                fps: 60,
                has_audio: true,
                pinned: true,
                compressed: false,
                markers: Vec::new(),
                created_at: 1_700_000_000,
            })
            .unwrap();
        storage.unlink_recordings_for_match("m-old-wild").unwrap();
        storage.delete_match("m-old-wild").unwrap();
        let all_recs = storage.list_recordings_with_match().unwrap();
        assert_eq!(all_recs.len(), 1);
        assert!(all_recs[0].recording.match_id.is_none());
        assert!(all_recs[0].match_result.is_none());
        assert!(all_recs[0].recording.pinned);
    }

    #[test]
    fn test_mulligan_guide_storage_and_fallback_cascade() {
        let storage = Storage::open_in_memory().unwrap();
        let mk_guide = |source_key: &str, rank: &str, coin_mode: &str, opp: &str, impact: f64| MulliganGuide {
            source_key: source_key.into(),
            deck_id_num: source_key.strip_prefix("deck:").map(|s| s.to_string()),
            archetype: Some("C'Thun Druid".into()),
            format: 2,
            rank_bracket: rank.into(),
            coin_mode: coin_mode.into(),
            opponent_class: opp.into(),
            source_url: "https://www.hsguru.com/card-stats".into(),
            cards: vec![MulliganCardStat {
                dbf_id: 121150,
                card_id: "TEST_121150".into(),
                name: "加速光环".into(),
                cost: 2,
                mulligan_impact: Some(impact),
                mulligan_samples: 5653,
                drawn_impact: Some(1.0),
                drawn_samples: 4000,
                not_drawn_impact: Some(-1.0),
                not_drawn_samples: 4000,
                kept_impact: Some(impact),
                kept_samples: 5600,
            }],
            fetched_at: 1_700_000_000,
        };

        storage.upsert_mulligan_guide(&mk_guide("deck:43673340", "diamond_to_legend", "all", "ALL", 4.2)).unwrap();
        storage.upsert_mulligan_guide(&mk_guide("deck:43673340", "diamond_to_legend", "first", "ALL", 4.8)).unwrap();
        storage.upsert_mulligan_guide(&mk_guide("deck:43673340", "top_legend", "all", "ALL", 5.9)).unwrap();
        storage.upsert_mulligan_guide(&mk_guide("arch:c'thun druid", "diamond_to_legend", "coin", "HUNTER", 5.5)).unwrap();

        let keys = vec!["deck:43673340".to_string(), "arch:c'thun druid".to_string()];

        // 1. Prefer deck's own first/ALL over archetype's unrelated entries when facing MAGE going first
        let (g1_opt, exact1) = storage
            .find_best_mulligan_guide(&keys, 2, "diamond_to_legend", "first", "MAGE")
            .unwrap();
        let g1 = g1_opt.unwrap();
        assert!(!exact1);
        assert_eq!(g1.source_key, "deck:43673340");
        assert_eq!(g1.coin_mode, "first");
        assert_eq!(g1.opponent_class, "ALL");

        // 2. Facing HUNTER with coin: archetype has a reliable exact coin/HUNTER guide (5653 samples)
        //    so it wins over deck's all/ALL fallback!
        let (g2_opt, exact2) = storage
            .find_best_mulligan_guide(&keys, 2, "diamond_to_legend", "coin", "HUNTER")
            .unwrap();
        let g2 = g2_opt.unwrap();
        assert!(exact2);
        assert_eq!(g2.source_key, "arch:c'thun druid");
        assert_eq!(g2.coin_mode, "coin");
        assert_eq!(g2.opponent_class, "HUNTER");

        // 3. Upsert tiny low-sample (14 games) exact deck coin/HUNTER -> still prefers reliable arch coin/HUNTER!
        let mut tiny_deck = mk_guide("deck:43673340", "diamond_to_legend", "coin", "HUNTER", 2.1);
        tiny_deck.cards[0].mulligan_samples = 14;
        storage.upsert_mulligan_guide(&tiny_deck).unwrap();
        let (g2b_opt, exact2b) = storage
            .find_best_mulligan_guide(&keys, 2, "diamond_to_legend", "coin", "HUNTER")
            .unwrap();
        let g2b = g2b_opt.unwrap();
        assert!(exact2b);
        assert_eq!(g2b.source_key, "arch:c'thun druid");

        // 4. Upsert reliable exact deck matchup coin/HUNTER -> exact deck match wins immediately
        storage
            .upsert_mulligan_guide(&mk_guide("deck:43673340", "diamond_to_legend", "coin", "HUNTER", 6.1))
            .unwrap();
        let (g3_opt, exact3) = storage
            .find_best_mulligan_guide(&keys, 2, "diamond_to_legend", "coin", "HUNTER")
            .unwrap();
        let g3 = g3_opt.unwrap();
        assert!(exact3);
        assert_eq!(g3.source_key, "deck:43673340");
        assert_eq!(g3.cards[0].mulligan_impact, Some(6.1));

        // 5. Rank isolation: top_legend returns top_legend guide (5.9), not diamond_to_legend (4.2)
        let (g_top, _) = storage
            .find_best_mulligan_guide(&keys, 2, "top_legend", "all", "ALL")
            .unwrap();
        assert_eq!(g_top.unwrap().cards[0].mulligan_impact, Some(5.9));

        // 6. Listing guides for deck:43673340 filtered by rank returns 3 for diamond_to_legend, 1 for top_legend
        let listed_d2l = storage
            .list_mulligan_guides_for_source("deck:43673340", 2, Some("diamond_to_legend"))
            .unwrap();
        assert_eq!(listed_d2l.len(), 3);
        let listed_top = storage
            .list_mulligan_guides_for_source("deck:43673340", 2, Some("top_legend"))
            .unwrap();
        assert_eq!(listed_top.len(), 1);
    }

    #[test]
    fn test_storage_bnet_accounts_same_email_different_regions() {
        let storage = Storage::open_in_memory().unwrap();
        let acc_cn = BnetAccount {
            id: "bnet-cn-1".into(),
            account_email: "Player@Example.com".into(),
            display_name: "国服大号".into(),
            remark: Some("标准传说".into()),
            region: "CN".into(),
            login_address: Some("cn.actual.battle.net".into()),
            login_tassadar: Some("www.battlenet.com.cn".into()),
            sort_order: 0,
            last_switched_at: Some(1_700_000_100),
            created_at: 1_700_000_000,
            updated_at: 1_700_000_100,
            is_current: false,
        };
        let acc_us = BnetAccount {
            id: "bnet-us-1".into(),
            account_email: "player@example.com".into(),
            display_name: "美服小号".into(),
            remark: None,
            region: "US".into(),
            login_address: Some("us.actual.battle.net".into()),
            login_tassadar: Some("account.battle.net".into()),
            sort_order: 0,
            last_switched_at: Some(1_700_000_200),
            created_at: 1_700_000_000,
            updated_at: 1_700_000_200,
            is_current: false,
        };

        storage.upsert_bnet_account(&acc_cn).unwrap();
        storage.upsert_bnet_account(&acc_us).unwrap();

        let list = storage.list_bnet_accounts().unwrap();
        assert_eq!(
            list.len(),
            2,
            "Same email in CN and US must coexist as two independent accounts"
        );
        // Ordered by last_switched_at DESC -> US first
        assert_eq!(list[0].id, "bnet-us-1");
        assert_eq!(list[1].id, "bnet-cn-1");

        // Same email (different case) + same region ("cn") must upsert in place rather than duplicate
        let mut acc_cn_updated = acc_cn.clone();
        acc_cn_updated.id = "bnet-cn-duplicate-id".into();
        acc_cn_updated.account_email = "player@example.com".into();
        acc_cn_updated.region = "cn".into();
        acc_cn_updated.display_name = "国服大号（已改名）".into();
        acc_cn_updated.updated_at = 1_700_000_300;
        let saved = storage.upsert_bnet_account(&acc_cn_updated).unwrap();
        assert_eq!(saved.id, "bnet-cn-1", "Upsert must preserve existing row id");
        assert_eq!(saved.display_name, "国服大号（已改名）");
        assert_eq!(saved.region, "CN");
        assert_eq!(storage.list_bnet_accounts().unwrap().len(), 2);

        // Attempting to insert a 3rd distinct account must be rejected by MAX_BNET_ACCOUNTS (2)
        let acc_third = BnetAccount {
            id: "bnet-third-1".into(),
            account_email: "third@example.com".into(),
            display_name: "第三个号".into(),
            remark: None,
            region: "CN".into(),
            login_address: None,
            login_tassadar: None,
            sort_order: 0,
            last_switched_at: None,
            created_at: 1_700_000_350,
            updated_at: 1_700_000_350,
            is_current: false,
        };
        let cap_err = storage.upsert_bnet_account(&acc_third).unwrap_err();
        assert!(cap_err.contains("2"), "Expected 2-account cap error, got: {}", cap_err);
        assert_eq!(storage.list_bnet_accounts().unwrap().len(), 2);

        // Update metadata + touch switched + delete
        let edited = storage
            .update_bnet_account_meta("bnet-us-1", Some("美服狂野号"), Some("狂野低保"), Some("EU"), 1_700_000_400)
            .unwrap();
        assert_eq!(edited.display_name, "美服狂野号");
        assert_eq!(edited.remark.as_deref(), Some("狂野低保"));
        assert_eq!(edited.region, "EU");

        let masked = storage
            .update_bnet_account_meta(&edited.id, None, None, Some("KR"), 1_700_000_401)
            .unwrap();
        assert_eq!(masked.display_name, edited.display_name);
        assert_eq!(masked.remark, edited.remark);
        assert_eq!(masked.region, "KR");
        let conflict = storage
            .update_bnet_account_meta(&edited.id, None, None, Some("CN"), 1_700_000_402)
            .unwrap_err();
        assert!(!conflict.contains(&saved.display_name));
        assert!(!conflict.contains(&saved.account_email));

        storage.touch_bnet_account_switched("bnet-cn-1", 1_700_000_500).unwrap();
        assert_eq!(
            storage.get_bnet_account("bnet-cn-1").unwrap().unwrap().last_switched_at,
            Some(1_700_000_500)
        );

        storage.delete_bnet_account("bnet-us-1").unwrap();
        assert_eq!(storage.list_bnet_accounts().unwrap().len(), 1);
    }

    #[test]
    fn test_d4_deck_signature_preserves_rename_and_invalidates_card_edit() {
        let storage = Storage::open_in_memory().unwrap();
        let mut deck = Deck {
            id: "hs-1001".into(),
            name: "旧名称".into(),
            hero_class: "MAGE".into(),
            format: 2,
            deck_code: "AAEC-v1".into(),
            cards: vec![
                DeckCardEntry { dbf_id: 315, count: 2, sideboard_owner: None },
                DeckCardEntry { dbf_id: 662, count: 1, sideboard_owner: Some(102983) },
            ],
            created_at: 1000,
            updated_at: 1000,
            hsguru_deck_id: Some("43673340".into()),
            hsguru_archetype: Some("Elemental Mage".into()),
        };
        storage.upsert_deck(&deck).unwrap();
        let orig_sig = compute_deck_signature(&deck.hero_class, deck.format, &deck.cards);

        // 1. Rename + reorder cards with empty bindings -> must preserve existing HSGuru bindings
        let mut renamed = deck.clone();
        renamed.name = "新名称".into();
        renamed.cards.reverse();
        renamed.hsguru_deck_id = None;
        renamed.hsguru_archetype = None;
        renamed.updated_at = 2000;
        storage.upsert_deck(&renamed).unwrap();
        let loaded = storage.get_deck("hs-1001").unwrap().unwrap();
        assert_eq!(loaded.name, "新名称");
        assert_eq!(loaded.hsguru_deck_id.as_deref(), Some("43673340"));
        assert_eq!(loaded.hsguru_archetype.as_deref(), Some("Elemental Mage"));

        // 2. Edit a card -> must invalidate stale exact ID & archetype
        deck.cards[0].dbf_id = 777;
        deck.deck_code = "AAEC-v2".into();
        deck.hsguru_deck_id = None;
        deck.hsguru_archetype = None;
        deck.updated_at = 3000;
        storage.upsert_deck(&deck).unwrap();
        let edited = storage.get_deck("hs-1001").unwrap().unwrap();
        assert_eq!(edited.hsguru_deck_id, None);
        assert_eq!(edited.hsguru_archetype, None);

        // 3. Stale async link update carrying the old build signature must be rejected
        let written = storage
            .update_deck_hsguru_link_if_signature(
                "hs-1001",
                Some(&orig_sig),
                Some("43673340"),
                Some("Elemental Mage"),
            )
            .unwrap();
        assert!(!written, "Stale async response must NOT write back after deck edit");
        assert_eq!(storage.get_deck("hs-1001").unwrap().unwrap().hsguru_deck_id, None);
    }

    #[test]
    fn test_d3_deleted_match_recording_intents_and_fk_preservation() {
        let storage = Storage::open_in_memory().unwrap();
        let mk_rec = |id: &str, match_id: Option<&str>| RecordingInfo {
            id: id.into(),
            match_id: match_id.map(str::to_string),
            file_path: format!("{}.mp4", id),
            file_size_bytes: 2048,
            duration_sec: 95.0,
            width: 1280,
            height: 720,
            fps: 60,
            has_audio: true,
            pinned: false,
            compressed: false,
            markers: vec![],
            created_at: 1_700_000_000,
        };

        // Case 1: Match deleted with KEEP recording intent -> recording inserts cleanly with match_id = NULL
        let m1 = MatchRecord {
            id: "m-keep".into(),
            deck_id: None,
            deck_name: None,
            player_class: "MAGE".into(),
            opponent_class: "PRIEST".into(),
            opponent_name: None,
            game_format: "STANDARD".into(),
            result: "WIN".into(),
            went_first: true,
            turns: 7,
            duration_sec: 180,
            played_at: 1_700_000_001,
            recording: None,
        };
        storage.insert_match(&m1).unwrap();
        storage.unlink_recordings_for_match(&m1.id).unwrap();
        storage.delete_match(&m1.id).unwrap();
        // A delayed retry or same-session log replay must not resurrect a deleted match.
        storage.insert_match(&m1).unwrap();
        assert!(storage.list_matches(10).unwrap().is_empty());
        assert_eq!(storage.get_deleted_match_intent(&m1.id).unwrap(), Some(false));
        storage.insert_recording(&mk_rec("rec-keep", Some(&m1.id))).unwrap();
        let saved_keep = storage.get_recording("rec-keep").unwrap().unwrap();
        assert_eq!(saved_keep.match_id, None);

        // Case 2: Match deleted with DELETE recording intent -> insert_recording returns sentinel error
        storage.record_deleted_match_intent("m-del", true).unwrap();
        let err_del = storage
            .insert_recording(&mk_rec("rec-del", Some("m-del")))
            .unwrap_err();
        assert_eq!(err_del, "MATCH_DELETED_WITH_RECORDING");

        // Case 3: Parent match never persisted (transient write failure, NO delete intent) -> FK error NOT swallowed
        let _ = storage.conn.execute("PRAGMA foreign_keys = ON", []);
        let err_missing = storage.insert_recording(&mk_rec("rec-orphan", Some("m-transient-missing")));
        assert!(err_missing.is_err(), "Missing parent without delete intent must NOT silently swallow FK error");
    }

    fn match_record(id: &str, played_at: i64) -> MatchRecord {
        MatchRecord {
            id: id.into(),
            deck_id: None,
            deck_name: Some("Fixture Deck".into()),
            player_class: "MAGE".into(),
            opponent_class: "HUNTER".into(),
            opponent_name: Some("Private#9999".into()),
            game_format: "STANDARD".into(),
            result: "WIN".into(),
            went_first: true,
            turns: 8,
            duration_sec: 200,
            played_at,
            recording: None,
        }
    }

    #[test]
    fn match_and_timeline_rollback_and_old_pages_retain_review_flags() {
        let db = Storage::open_in_memory().unwrap();
        let m = match_record("old", 1);
        let timeline = timeline_record("old", 1);
        db.conn.execute_batch("CREATE TRIGGER fail_t BEFORE INSERT ON match_timelines BEGIN SELECT RAISE(ABORT,'fail'); END;").unwrap();
        assert!(db.insert_with_timeline(&m, Some(&timeline)).is_err());
        assert!(!db.match_exists("old").unwrap());
        db.conn.execute_batch("DROP TRIGGER fail_t").unwrap();
        db.insert_with_timeline(&m, Some(&timeline)).unwrap();
        db.save_match_review(&MatchAiReview {
            match_id: "old".into(),
            model: "test".into(),
            review_markdown: "saved".into(),
            prompt_tokens: None,
            completion_tokens: None,
            created_at: 2,
            cached: false,
        })
        .unwrap();
        for i in 0..500 {
            db.insert_match(&match_record(&i.to_string(), 10 + i))
                .unwrap();
        }
        let page = db
            .query_matches(&MatchQueryFilter {
                page: Some(21),
                page_size: Some(25),
                ..Default::default()
            })
            .unwrap();
        let row = serde_json::to_value(&page.items[0]).unwrap();
        assert_eq!(row["id"], "old");
        assert_eq!(row["hasReview"], true);
        assert_eq!(row["hasTimeline"], true);
    }

    #[cfg(windows)]
    #[test]
    fn plaintext_migrates_to_bound_dpapi_and_never_serializes() {
        let db = Storage::open_in_memory().unwrap();
        let mut old = serde_json::to_value(AppSettings::default()).unwrap();
        let url = "https://example.com/v1";
        old["aiAdvisorBaseUrl"] = url.into();
        old["aiAdvisorApiKey"] = "private-token".into();
        db.conn
            .execute(
                "INSERT OR REPLACE INTO settings(key,value_json) VALUES('app_settings',?1)",
                [old.to_string()],
            )
            .unwrap();
        let s = db.load_settings();
        let raw: String = db
            .conn
            .query_row(
                "SELECT value_json FROM settings WHERE key='app_settings'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert!(raw.contains("dpapi:v1:") && !raw.contains("private-token"));
        assert_eq!(
            crate::secret::bound(&db.load_settings(), url).unwrap(),
            "private-token"
        );
        assert_eq!(
            crate::secret::bound(&s, "http://localhost:11434/v1").unwrap(),
            ""
        );
        let dto = serde_json::to_value(&s).unwrap();
        assert_eq!(dto["aiAdvisorHasApiKey"], true);
        assert!(dto.get("aiAdvisorApiKey").is_none());
    }

    fn timeline_record(match_id: &str, created_at: i64) -> MatchTimelineRecord {
        MatchTimelineRecord {
            match_id: match_id.into(),
            format: "STANDARD".into(),
            player_class: "MAGE".into(),
            opponent_class: "HUNTER".into(),
            timeline_json: "{\"result\":\"WIN\"}".into(),
            created_at,
        }
    }

    #[test]
    fn match_timelines_retain_only_latest_50_by_created_at() {
        let storage = Storage::open_in_memory().unwrap();
        for i in 0..55 {
            storage
                .save_match_timeline(&timeline_record(&format!("t-{i}"), 1000 + i))
                .unwrap();
        }
        let count: i64 = storage
            .conn
            .query_row("SELECT COUNT(*) FROM match_timelines", [], |row| row.get(0))
            .unwrap();
        assert_eq!(count, 50);
        // Oldest 5 (t-0..t-4) evicted, t-5..t-54 remain.
        for i in 0..5 {
            assert!(storage
                .get_match_timeline(&format!("t-{i}"))
                .unwrap()
                .is_none());
        }
        for i in 5..55 {
            assert!(storage
                .get_match_timeline(&format!("t-{i}"))
                .unwrap()
                .is_some());
        }
    }

    #[test]
    fn delete_match_cascades_timelines_and_ai_reviews() {
        let storage = Storage::open_in_memory().unwrap();
        for i in 0..2 {
            let id = format!("m-{i}");
            storage.insert_match(&match_record(&id, 100 + i)).unwrap();
            storage
                .save_match_timeline(&timeline_record(&id, 100 + i))
                .unwrap();
            storage
                .save_match_review(&MatchAiReview {
                    match_id: id.clone(),
                    model: "deepseek-chat".into(),
                    review_markdown: "## 本局总评".into(),
                    prompt_tokens: Some(10),
                    completion_tokens: Some(20),
                    created_at: 100 + i,
                    cached: true,
                })
                .unwrap();
        }
        let reviewable = storage.list_reviewable_matches(10).unwrap();
        assert_eq!(reviewable.len(), 2);
        assert!(reviewable[0].has_review);
        assert!(reviewable[0].has_timeline);

        storage.delete_match("m-0").unwrap();
        assert_eq!(
            storage
                .conn
                .query_row("SELECT COUNT(*) FROM match_timelines WHERE match_id='m-0'", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            0
        );
        assert!(storage.get_match_review("m-0").unwrap().is_none());
        assert_eq!(storage.list_reviewable_matches(10).unwrap().len(), 1);

        // delete_match_with_intent cascades too (delete files variant)
        storage.delete_match_with_intent("m-1", true).unwrap();
        assert!(storage.get_match_timeline("m-1").unwrap().is_none());
        assert!(storage.get_match_review("m-1").unwrap().is_none());
        assert!(storage.list_reviewable_matches(10).unwrap().is_empty());
    }

    #[test]
    fn match_ai_reviews_roundtrip_and_force_flag_storage() {
        let storage = Storage::open_in_memory().unwrap();
        storage.insert_match(&match_record("m-r", 10)).unwrap();
        storage.save_match_timeline(&timeline_record("m-r", 10)).unwrap();
        storage
            .save_match_review(&MatchAiReview {
                match_id: "m-r".into(),
                model: "deepseek-reasoner".into(),
                review_markdown: "## 本局总评\n测试".into(),
                prompt_tokens: Some(100),
                completion_tokens: Some(200),
                created_at: 10,
                cached: false,
            })
            .unwrap();
        let cached = storage.get_match_review("m-r").unwrap().unwrap();
        assert!(cached.cached);
        assert_eq!(cached.model, "deepseek-reasoner");
        assert_eq!(cached.prompt_tokens, Some(100));
        assert_eq!(cached.completion_tokens, Some(200));
        assert_eq!(storage.get_match_timeline("m-r").unwrap().unwrap().format, "STANDARD");
    }


    #[test]
    fn save_match_review_rejects_deleted_or_missing_parent_match() {
        let storage = Storage::open_in_memory().unwrap();
        storage.insert_match(&match_record("m-deleted", 10)).unwrap();
        storage.delete_match("m-deleted").unwrap();
        let review = MatchAiReview {
            match_id: "m-deleted".into(),
            model: "deepseek-chat".into(),
            review_markdown: "## 本局总评\n晚到的复盘".into(),
            prompt_tokens: Some(1),
            completion_tokens: Some(2),
            created_at: 10,
            cached: false,
        };
        let err = storage.save_match_review(&review).unwrap_err();
        assert!(err.contains("已被删除") || err.contains("不存在"));
        assert!(storage.get_match_review("m-deleted").unwrap().is_none());

        // Missing parent without any delete intent is also rejected.
        let orphan = MatchAiReview {
            match_id: "missing".into(),
            ..review
        };
        assert!(storage.save_match_review(&orphan).is_err());
        assert!(storage.get_match_review("missing").unwrap().is_none());

        // Explicit delete intent with a lingering row (should never happen) is rejected too.
        storage.insert_match(&match_record("m-intent", 11)).unwrap();
        storage.record_deleted_match_intent("m-intent", false).unwrap();
        let intent_review = MatchAiReview {
            match_id: "m-intent".into(),
            model: "m".into(),
            review_markdown: "x".into(),
            prompt_tokens: None,
            completion_tokens: None,
            created_at: 11,
            cached: false,
        };
        assert!(storage.save_match_review(&intent_review).is_err());
        assert!(storage.get_match_review("m-intent").unwrap().is_none());
    }

    #[test]
    fn reviewable_list_keeps_matches_with_only_cached_reviews() {
        let storage = Storage::open_in_memory().unwrap();
        storage.insert_match(&match_record("m-cached", 20)).unwrap();
        // No timeline row (e.g. rolled out of the 50-match cap), only a cached review.
        storage
            .save_match_review(&MatchAiReview {
                match_id: "m-cached".into(),
                model: "deepseek-chat".into(),
                review_markdown: "## 本局总评".into(),
                prompt_tokens: Some(1),
                completion_tokens: Some(1),
                created_at: 20,
                cached: true,
            })
            .unwrap();
        let list = storage.list_reviewable_matches(5).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].match_id, "m-cached");
        assert!(list[0].has_review);
        assert!(!list[0].has_timeline);
        assert!(storage.get_reviewable_match("m-cached").unwrap().is_some());
        assert!(storage.get_match_review("m-cached").unwrap().is_some());
    }

}
