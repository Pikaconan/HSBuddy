use crate::models::{
    AppSettings, ClassMatchupStat, DailyReportItem, DailyReportOverview, Deck, DeckCardEntry,
    DeckStatSummary, DurationSummary, FormatStatSummary, HourlyStatItem, MatchRecord,
    MatchStatsOverview, RecordingInfo, SessionSummary, TurnMarker,
};
use chrono::{Duration as ChronoDuration, Local, TimeZone, Timelike};
use rusqlite::{params, Connection};
use std::collections::HashMap;
use std::path::Path;

pub struct Storage {
    conn: Connection,
}

impl Storage {
    pub fn open(db_path: &Path) -> Result<Self, String> {
        if let Some(parent) = db_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let conn = Connection::open(db_path).map_err(|e| e.to_string())?;
        let storage = Self { conn };
        storage.init_schema()?;
        Ok(storage)
    }

    #[cfg(test)]
    pub fn open_in_memory() -> Result<Self, String> {
        let conn = Connection::open_in_memory().map_err(|e| e.to_string())?;
        let storage = Self { conn };
        storage.init_schema()?;
        Ok(storage)
    }

    fn init_schema(&self) -> Result<(), String> {
        self.conn
            .execute_batch(
                "
                CREATE TABLE IF NOT EXISTS decks (
                    id          TEXT PRIMARY KEY,
                    name        TEXT NOT NULL,
                    hero_class  TEXT NOT NULL,
                    format      INTEGER NOT NULL,
                    deck_code   TEXT NOT NULL,
                    cards_json  TEXT NOT NULL,
                    created_at  INTEGER NOT NULL,
                    updated_at  INTEGER NOT NULL
                );

                CREATE TABLE IF NOT EXISTS matches (
                    id              TEXT PRIMARY KEY,
                    deck_id         TEXT REFERENCES decks(id) ON DELETE SET NULL,
                    deck_name       TEXT,
                    player_class    TEXT NOT NULL,
                    opponent_class  TEXT NOT NULL,
                    opponent_name   TEXT,
                    game_format     TEXT NOT NULL,
                    result          TEXT NOT NULL,
                    went_first      INTEGER NOT NULL,
                    turns           INTEGER NOT NULL,
                    duration_sec    INTEGER NOT NULL,
                    played_at       INTEGER NOT NULL
                );

                CREATE TABLE IF NOT EXISTS settings (
                    key         TEXT PRIMARY KEY,
                    value_json  TEXT NOT NULL
                );

                CREATE TABLE IF NOT EXISTS recordings (
                    id              TEXT PRIMARY KEY,
                    match_id        TEXT REFERENCES matches(id) ON DELETE SET NULL,
                    file_path       TEXT NOT NULL,
                    file_size_bytes INTEGER NOT NULL,
                    duration_sec    REAL NOT NULL,
                    width           INTEGER NOT NULL,
                    height          INTEGER NOT NULL,
                    fps             INTEGER NOT NULL,
                    has_audio       INTEGER NOT NULL,
                    pinned          INTEGER NOT NULL DEFAULT 0,
                    compressed      INTEGER NOT NULL DEFAULT 0,
                    markers_json    TEXT NOT NULL DEFAULT '[]',
                    created_at      INTEGER NOT NULL
                );
                CREATE INDEX IF NOT EXISTS idx_recordings_match_id ON recordings(match_id);
                CREATE INDEX IF NOT EXISTS idx_recordings_created_at ON recordings(created_at DESC);
                CREATE INDEX IF NOT EXISTS idx_matches_played_at ON matches(played_at DESC);
                ",
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn upsert_deck(&self, deck: &Deck) -> Result<(), String> {
        let cards_json = serde_json::to_string(&deck.cards).map_err(|e| e.to_string())?;
        self.conn
            .execute(
                "INSERT INTO decks (id, name, hero_class, format, deck_code, cards_json, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                 ON CONFLICT(id) DO UPDATE SET
                    name = excluded.name,
                    hero_class = excluded.hero_class,
                    format = excluded.format,
                    deck_code = excluded.deck_code,
                    cards_json = excluded.cards_json,
                    updated_at = excluded.updated_at",
                params![
                    deck.id,
                    deck.name,
                    deck.hero_class,
                    deck.format,
                    deck.deck_code,
                    cards_json,
                    deck.created_at,
                    deck.updated_at
                ],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn list_decks(&self) -> Result<Vec<Deck>, String> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT id, name, hero_class, format, deck_code, cards_json, created_at, updated_at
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
                "SELECT id, name, hero_class, format, deck_code, cards_json, created_at, updated_at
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
                })
            })
            .map_err(|e| e.to_string())?;

        if let Some(row) = rows.next() {
            Ok(Some(row.map_err(|e| e.to_string())?))
        } else {
            Ok(None)
        }
    }

    pub fn delete_deck(&self, id: &str) -> Result<(), String> {
        self.conn
            .execute("DELETE FROM decks WHERE id = ?1", params![id])
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn insert_match(&self, record: &MatchRecord) -> Result<(), String> {
        self.conn
            .execute(
                "INSERT INTO matches (
                    id, deck_id, deck_name, player_class, opponent_class, opponent_name,
                    game_format, result, went_first, turns, duration_sec, played_at
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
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
                    rec.match_id,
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

    /// Delete oldest unpinned recordings exceeding `max_unpinned_count` (0 means keep none unless pinned).
    /// Returns the removed records so caller can delete their files on disk.
    pub fn prune_unpinned_recordings(&self, max_unpinned_count: usize) -> Result<Vec<RecordingInfo>, String> {
        let all = self.list_recordings()?;
        let unpinned: Vec<RecordingInfo> = all.into_iter().filter(|r| !r.pinned).collect();
        if unpinned.len() <= max_unpinned_count {
            return Ok(Vec::new());
        }
        let to_remove = unpinned[max_unpinned_count..].to_vec();
        for rec in &to_remove {
            let _ = self
                .conn
                .execute("DELETE FROM recordings WHERE id = ?1", params![rec.id]);
        }
        Ok(to_remove)
    }

    pub fn delete_match(&self, id: &str) -> Result<(), String> {
        self.conn
            .execute("DELETE FROM matches WHERE id = ?1", params![id])
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn compute_stats(&self, format_filter: Option<&str>) -> Result<MatchStatsOverview, String> {
        let all = self.list_matches(5000)?;
        let pct = |w: i32, t: i32| if t > 0 { (w as f64 / t as f64) * 100.0 } else { 0.0 };

        // Always compute format breakdown across all matches so filter tabs show exact totals
        let mut by_format_map: HashMap<String, (i32, i32, i32, i32, i32)> = HashMap::new();
        for m in &all {
            let fmt = m.game_format.to_uppercase();
            let entry = by_format_map.entry(fmt).or_insert((0, 0, 0, 0, 0));
            if m.result == "WIN" {
                entry.0 += 1;
            } else if m.result == "LOSS" {
                entry.1 += 1;
            } else {
                entry.2 += 1;
            }
            entry.3 += m.duration_sec.max(0);
            entry.4 += m.turns.max(0);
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

        let filtered = filter_matches_by_format(&all, format_filter);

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
        let all = self.list_matches(5000)?;
        let filtered = filter_matches_by_format(&all, format_filter);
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
            Ok(json) => serde_json::from_str(&json).unwrap_or_default(),
            Err(_) => AppSettings::default(),
        }
    }

    pub fn save_settings(&self, settings: &AppSettings) -> Result<(), String> {
        let json = serde_json::to_string(settings).map_err(|e| e.to_string())?;
        self.conn
            .execute(
                "INSERT INTO settings (key, value_json) VALUES ('app_settings', ?1)
                 ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json",
                params![json],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }
}

fn filter_matches_by_format<'a>(
    all: &'a [MatchRecord],
    format_filter: Option<&str>,
) -> Vec<&'a MatchRecord> {
    let filter_norm = format_filter
        .map(|s| s.trim().to_uppercase())
        .filter(|s| !s.is_empty() && s != "ALL");

    all.iter()
        .filter(|m| match filter_norm.as_deref() {
            None => true,
            Some("OTHER") => {
                let f = m.game_format.to_uppercase();
                f != "STANDARD" && f != "WILD" && f != "CASUAL"
            }
            Some(target) => m.game_format.eq_ignore_ascii_case(target),
        })
        .collect()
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
}
