use rusqlite::{Connection, Transaction, TransactionBehavior};

const SCHEMA_VERSION: i64 = 2;

pub(super) fn migrate(conn: &mut Connection) -> Result<(), String> {
    // Read the version after acquiring the writer lock. On any early return
    // rusqlite rolls back both the DDL and user_version.
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|e| format!("开始数据库迁移失败：{e}"))?;
    let version: i64 = tx
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .map_err(|e| format!("读取数据库版本失败：{e}"))?;
    match version {
        SCHEMA_VERSION => return Ok(()),
        0 => {
            upgrade_unversioned(&tx).map_err(|e| format!("数据库迁移 0 → 1 失败：{e}"))?;
            upgrade_v1_to_v2(&tx).map_err(|e| format!("数据库迁移 1 → 2 失败：{e}"))?;
        }
        1 => upgrade_v1_to_v2(&tx).map_err(|e| format!("数据库迁移 1 → 2 失败：{e}"))?,
        other => {
            return Err(format!(
                "不支持的数据库版本 {other}，当前支持版本 {SCHEMA_VERSION}"
            ))
        }
    }
    tx.pragma_update(None, "user_version", SCHEMA_VERSION)
        .map_err(|e| format!("写入数据库版本失败：{e}"))?;
    tx.commit().map_err(|e| format!("提交数据库迁移失败：{e}"))
}

fn upgrade_v1_to_v2(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute_batch(include_str!("schema_v2.sql"))
}

fn upgrade_unversioned(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    // Pre-0.2.4 builds could exit between DROP and RENAME. Preserve the only
    // remaining copy before CREATE TABLE IF NOT EXISTS can hide it.
    let orphan: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE name='mulligan_guides_v2')
            AND NOT EXISTS(SELECT 1 FROM sqlite_schema WHERE name='mulligan_guides')",
        [],
        |row| row.get(0),
    )?;
    if orphan {
        tx.execute_batch("ALTER TABLE mulligan_guides_v2 RENAME TO mulligan_guides;")?;
    }

    // Some installations have the rank column but still use the old primary key.
    let mut columns = tx.prepare("SELECT name, pk FROM pragma_table_info('mulligan_guides')")?;
    let guide_columns = columns
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, i32>(1)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut primary_key: Vec<_> = guide_columns.iter().filter(|(_, pk)| *pk > 0).collect();
    primary_key.sort_by_key(|(_, pk)| *pk);
    let rebuild = !guide_columns.is_empty()
        && !primary_key.iter().map(|(name, _)| name.as_str()).eq([
            "source_key",
            "format",
            "rank_bracket",
            "coin_mode",
            "opponent_class",
        ]);
    if rebuild {
        tx.execute_batch("ALTER TABLE mulligan_guides RENAME TO mulligan_guides_legacy;")?;
    }

    tx.execute_batch(include_str!("schema_v1.sql"))?;
    for column in ["hsguru_deck_id", "hsguru_archetype", "deck_signature"] {
        let exists: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info('decks') WHERE name = ?1)",
            [column],
            |row| row.get(0),
        )?;
        if !exists {
            tx.execute_batch(&format!("ALTER TABLE decks ADD COLUMN {column} TEXT;"))?;
        }
    }
    if rebuild {
        let rank = if guide_columns.iter().any(|(name, _)| name == "rank_bracket") {
            "COALESCE(NULLIF(rank_bracket, ''), 'diamond_to_legend')"
        } else {
            "'diamond_to_legend'"
        };
        // Never use OR REPLACE here: a duplicate must fail the whole migration.
        tx.execute_batch(&format!(
            "INSERT INTO mulligan_guides (
                source_key, format, rank_bracket, coin_mode, opponent_class,
                deck_id_num, archetype, source_url, cards_json, fetched_at
             )
             SELECT source_key, format, {rank}, coin_mode, opponent_class,
                    deck_id_num, archetype, source_url, cards_json, fetched_at
             FROM mulligan_guides_legacy;
             DROP TABLE mulligan_guides_legacy;"
        ))?;
    }
    tx.execute_batch(
        "DROP INDEX IF EXISTS idx_mulligan_source;
         CREATE INDEX idx_mulligan_source ON mulligan_guides(source_key, format, rank_bracket);",
    )
}
