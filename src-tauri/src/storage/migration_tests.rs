use super::*;

const OLD_DECKS: &str = "
    CREATE TABLE decks (
        id TEXT PRIMARY KEY, name TEXT NOT NULL, hero_class TEXT NOT NULL,
        format INTEGER NOT NULL, deck_code TEXT NOT NULL, cards_json TEXT NOT NULL,
        created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL
    );
    INSERT INTO decks VALUES ('d', 'fixture', 'MAGE', 2, 'code', '[]', 1, 2);";

const OLD_GUIDES: &str = "
    CREATE TABLE mulligan_guides (
        source_key TEXT NOT NULL, format INTEGER NOT NULL, coin_mode TEXT NOT NULL,
        opponent_class TEXT NOT NULL, deck_id_num TEXT, archetype TEXT, source_url TEXT NOT NULL,
        cards_json TEXT NOT NULL, fetched_at INTEGER NOT NULL,
        PRIMARY KEY (source_key, format, coin_mode, opponent_class)
    );
    CREATE INDEX idx_mulligan_source ON mulligan_guides(source_key, format);
    INSERT INTO mulligan_guides VALUES ('deck:42', 2, 'coin', 'ALL', '42', NULL, 'fixture', '[]', 123);";

fn scalar(db: &Connection, sql: &str) -> i64 {
    db.query_row(sql, [], |row| row.get(0)).unwrap()
}

#[test]
fn fresh_database_is_versioned_and_second_launch_does_no_ddl() {
    let dir = std::env::temp_dir().join(format!("hearthlens-migrate-{}", uuid::Uuid::new_v4()));
    let path = dir.join("test.db");
    let storage = Storage::open(&path).unwrap();
    assert_eq!(scalar(&storage.conn, "PRAGMA user_version"), 2);
    assert_eq!(
        scalar(
            &storage.conn,
            "SELECT count(*) FROM sqlite_schema WHERE name IN ('match_timelines','match_ai_reviews','idx_match_timelines_created_at')"
        ),
        3
    );
    let cookie = scalar(&storage.conn, "PRAGMA schema_version");
    drop(storage);
    let reopened = Storage::open(&path).unwrap();
    assert_eq!(scalar(&reopened.conn, "PRAGMA schema_version"), cookie);
    assert_eq!(scalar(&reopened.conn, "SELECT count(*) FROM decks"), 0);
    drop(reopened);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn legacy_upgrade_keeps_deck_match_recording_settings_and_cached_guide() {
    let mut db = Connection::open_in_memory().unwrap();
    db.execute_batch(OLD_DECKS).unwrap();
    db.execute_batch(OLD_GUIDES).unwrap();
    // The match, recording and settings layouts have not changed since v0.1.
    db.execute_batch(include_str!("schema_v1.sql")).unwrap();
    db.execute_batch(
        "INSERT INTO matches VALUES ('m','d','fixture','MAGE','DRUID',NULL,'STANDARD','WIN',1,5,50,100);
         INSERT INTO recordings VALUES ('r','m','fixture.mp4',1024,50,1280,720,60,1,1,0,'[]',100);
         INSERT INTO deleted_match_recording_intents VALUES ('old',1,12);",
    ).unwrap();
    let settings = AppSettings {
        overlay_opacity: 0.65,
        active_deck_id: Some("d".into()),
        ..Default::default()
    };
    db.execute(
        "INSERT INTO settings VALUES ('app_settings', ?1)",
        [serde_json::to_string(&settings).unwrap()],
    )
    .unwrap();
    migrations::migrate(&mut db).unwrap();
    migrations::migrate(&mut db).unwrap();
    let storage = Storage { conn: db };
    assert_eq!(storage.list_decks().unwrap()[0].deck_code, "code");
    let matches = storage.list_matches(10).unwrap();
    assert_eq!(matches.len(), 1);
    assert_eq!(matches[0].deck_id.as_deref(), Some("d"));
    let recording = matches[0].recording.as_ref().unwrap();
    assert_eq!(recording.id, "r");
    assert!(recording.pinned);
    assert_eq!(storage.get_deleted_match_intent("old").unwrap(), Some(true));
    let settings = storage.load_settings();
    assert_eq!(settings.active_deck_id.as_deref(), Some("d"));
    assert_eq!(settings.overlay_opacity, 0.65);
    let guide = storage
        .get_mulligan_guide("deck:42", 2, "diamond_to_legend", "coin", "ALL")
        .unwrap()
        .unwrap();
    assert_eq!(guide.fetched_at, 123);
    assert_eq!(
        scalar(&storage.conn, "SELECT count(*) FROM mulligan_guides"),
        1
    );
    assert_eq!(
        scalar(
            &storage.conn,
            "SELECT count(*) FROM pragma_foreign_key_check"
        ),
        0
    );
}

#[test]
fn version_zero_with_existing_rank_column_and_old_key_keeps_rank() {
    let mut db = Connection::open_in_memory().unwrap();
    db.execute_batch(OLD_DECKS).unwrap();
    db.execute_batch(OLD_GUIDES).unwrap();
    db.execute_batch(
        "ALTER TABLE decks ADD COLUMN hsguru_deck_id TEXT;
         UPDATE decks SET hsguru_deck_id = '42';
         ALTER TABLE mulligan_guides ADD COLUMN rank_bracket TEXT DEFAULT 'top_legend';",
    )
    .unwrap();
    migrations::migrate(&mut db).unwrap();
    let storage = Storage { conn: db };
    assert_eq!(
        storage
            .get_deck("d")
            .unwrap()
            .unwrap()
            .hsguru_deck_id
            .as_deref(),
        Some("42")
    );
    let mut guide = storage
        .get_mulligan_guide("deck:42", 2, "top_legend", "coin", "ALL")
        .unwrap()
        .unwrap();
    guide.rank_bracket = "all".into();
    storage.upsert_mulligan_guide(&guide).unwrap();
    assert_eq!(
        scalar(&storage.conn, "SELECT count(*) FROM mulligan_guides"),
        2
    );
}

#[test]
fn current_unversioned_schema_preserves_existing_metadata_and_rank_splits() {
    let mut db = Connection::open_in_memory().unwrap();
    db.execute_batch(include_str!("schema_v1.sql")).unwrap();
    db.execute_batch(
        "INSERT INTO decks VALUES ('d','fixture','MAGE',2,'code','[]',1,2,'42','arch','signature');
         INSERT INTO mulligan_guides VALUES ('deck:42',2,'all','coin','ALL','42',NULL,'url','[]',123);
         INSERT INTO mulligan_guides VALUES ('deck:42',2,'top_legend','coin','ALL','42',NULL,'url','[]',124);
         INSERT INTO bnet_accounts (id,account_email,display_name,region,created_at,updated_at)
             VALUES ('id','fixture@example.invalid','fixture','CN',1,1);
         INSERT INTO news_cache VALUES ('official','url','http','[]',123);",
    ).unwrap();
    migrations::migrate(&mut db).unwrap();
    assert_eq!(scalar(&db, "SELECT count(*) FROM decks WHERE deck_signature='signature' AND hsguru_archetype='arch'"), 1);
    assert_eq!(scalar(&db, "SELECT count(*) FROM mulligan_guides"), 2);
    assert_eq!(scalar(&db, "SELECT count(*) FROM bnet_accounts"), 1);
    assert_eq!(scalar(&db, "SELECT count(*) FROM news_cache"), 1);
}

#[test]
fn conflicting_guide_rows_roll_back_all_changes_and_allow_retry() {
    let mut db = Connection::open_in_memory().unwrap();
    db.execute_batch(OLD_DECKS).unwrap();
    db.execute_batch(OLD_GUIDES).unwrap();
    db.execute_batch(
        "CREATE TABLE bad AS SELECT * FROM mulligan_guides;
         INSERT INTO bad SELECT * FROM mulligan_guides;
         DROP TABLE mulligan_guides;
         ALTER TABLE bad RENAME TO mulligan_guides;",
    )
    .unwrap();
    let cookie = scalar(&db, "PRAGMA schema_version");
    assert!(migrations::migrate(&mut db).unwrap_err().contains("UNIQUE"));
    assert!(db.is_autocommit());
    assert_eq!(scalar(&db, "PRAGMA user_version"), 0);
    assert_eq!(scalar(&db, "PRAGMA schema_version"), cookie);
    assert_eq!(scalar(&db, "SELECT count(*) FROM mulligan_guides"), 2);
    assert_eq!(
        scalar(&db, "SELECT count(*) FROM pragma_table_info('decks')"),
        8
    );
    assert_eq!(
        scalar(
            &db,
            "SELECT count(*) FROM sqlite_schema WHERE name='mulligan_guides_legacy'"
        ),
        0
    );
    db.execute("DELETE FROM mulligan_guides WHERE rowid=2", [])
        .unwrap();
    migrations::migrate(&mut db).unwrap();
    assert_eq!(scalar(&db, "PRAGMA user_version"), 2);
    assert_eq!(scalar(&db, "SELECT count(*) FROM mulligan_guides"), 1);
}

#[test]
fn interrupted_legacy_rename_recovers_the_only_remaining_copy() {
    let mut db = Connection::open_in_memory().unwrap();
    db.execute_batch(OLD_GUIDES).unwrap();
    db.execute_batch("ALTER TABLE mulligan_guides RENAME TO mulligan_guides_v2;")
        .unwrap();
    migrations::migrate(&mut db).unwrap();
    assert_eq!(scalar(&db, "SELECT fetched_at FROM mulligan_guides"), 123);
}

#[test]
fn unsupported_schema_is_not_downgraded() {
    let mut db = Connection::open_in_memory().unwrap();
    db.pragma_update(None, "user_version", 99).unwrap();
    assert!(migrations::migrate(&mut db).unwrap_err().contains("99"));
    assert_eq!(scalar(&db, "PRAGMA user_version"), 99);
    assert_eq!(scalar(&db, "SELECT count(*) FROM sqlite_schema"), 0);
}


#[test]
fn upgrade_from_v1_to_v2_preserves_all_data_and_is_idempotent() {
    let mut db = Connection::open_in_memory().unwrap();
    db.execute_batch(include_str!("schema_v1.sql")).unwrap();
    db.execute_batch(
        "INSERT INTO decks VALUES ('d','fixture','MAGE',2,'code','[]',1,2,'42','arch','sig');
         INSERT INTO matches VALUES ('m1','d','fixture','MAGE','DRUID',NULL,'STANDARD','WIN',1,5,50,100);
         INSERT INTO mulligan_guides VALUES ('deck:42',2,'all','coin','ALL','42',NULL,'url','[]',123);
         INSERT INTO recordings VALUES ('r1','m1','fixture.mp4',1024,50,1280,720,60,1,1,0,'[]',100);
         INSERT INTO bnet_accounts (id,account_email,display_name,region,created_at,updated_at)
             VALUES ('id','fixture@example.invalid','fixture','CN',1,1);
         INSERT INTO news_cache VALUES ('official','url','http','[]',123);
         INSERT INTO deleted_match_recording_intents VALUES ('old',1,12);
         PRAGMA user_version = 1;",
    )
    .unwrap();
    migrations::migrate(&mut db).unwrap();
    assert_eq!(scalar(&db, "PRAGMA user_version"), 2);
    assert_eq!(
        scalar(
            &db,
            "SELECT count(*) FROM sqlite_schema WHERE name IN ('match_timelines','match_ai_reviews','idx_match_timelines_created_at')"
        ),
        3
    );
    assert_eq!(scalar(&db, "SELECT count(*) FROM decks"), 1);
    assert_eq!(scalar(&db, "SELECT count(*) FROM matches"), 1);
    assert_eq!(scalar(&db, "SELECT count(*) FROM mulligan_guides"), 1);
    assert_eq!(scalar(&db, "SELECT count(*) FROM recordings"), 1);
    assert_eq!(scalar(&db, "SELECT count(*) FROM bnet_accounts"), 1);
    assert_eq!(scalar(&db, "SELECT count(*) FROM news_cache"), 1);
    assert_eq!(scalar(&db, "SELECT count(*) FROM deleted_match_recording_intents"), 1);

    // New tables accept writes and keep the expected columns.
    db.execute_batch(
        "INSERT INTO match_timelines (match_id, format, player_class, opponent_class, timeline_json, created_at)
             VALUES ('m1','STANDARD','MAGE','DRUID','{}',100);
         INSERT INTO match_ai_reviews (match_id, model, review_markdown, prompt_tokens, completion_tokens, created_at)
             VALUES ('m1','model','## 本局总评',10,20,100);",
    )
    .unwrap();
    let cookie = scalar(&db, "PRAGMA schema_version");
    migrations::migrate(&mut db).unwrap();
    assert_eq!(scalar(&db, "PRAGMA user_version"), 2);
    assert_eq!(scalar(&db, "PRAGMA schema_version"), cookie);
    assert_eq!(scalar(&db, "SELECT count(*) FROM match_timelines"), 1);
    assert_eq!(scalar(&db, "SELECT count(*) FROM match_ai_reviews"), 1);
}

#[test]
fn fresh_database_uses_both_migration_steps_from_version_zero() {
    // schema_v1 pre-populated + user_version 0 should run 0 -> 1 -> 2 and land on 2.
    let mut db = Connection::open_in_memory().unwrap();
    db.execute_batch(include_str!("schema_v1.sql")).unwrap();
    db.execute_batch("INSERT INTO decks (id,name,hero_class,format,deck_code,cards_json,created_at,updated_at) VALUES ('d','fixture','MAGE',2,'code','[]',1,2);")
        .unwrap();
    migrations::migrate(&mut db).unwrap();
    assert_eq!(scalar(&db, "PRAGMA user_version"), 2);
    assert_eq!(scalar(&db, "SELECT count(*) FROM decks"), 1);
    assert_eq!(
        scalar(
            &db,
            "SELECT count(*) FROM sqlite_schema WHERE name='match_timelines'"
        ),
        1
    );
}
