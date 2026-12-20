CREATE TABLE IF NOT EXISTS decks (
    id          TEXT PRIMARY KEY,
    name        TEXT NOT NULL,
    hero_class  TEXT NOT NULL,
    format      INTEGER NOT NULL,
    deck_code   TEXT NOT NULL,
    cards_json  TEXT NOT NULL,
    created_at  INTEGER NOT NULL,
    updated_at  INTEGER NOT NULL,
    hsguru_deck_id TEXT,
    hsguru_archetype TEXT,
    deck_signature TEXT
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

CREATE TABLE IF NOT EXISTS mulligan_guides (
    source_key      TEXT NOT NULL,
    format          INTEGER NOT NULL,
    rank_bracket    TEXT NOT NULL DEFAULT 'diamond_to_legend',
    coin_mode       TEXT NOT NULL,
    opponent_class  TEXT NOT NULL,
    deck_id_num     TEXT,
    archetype       TEXT,
    source_url      TEXT NOT NULL,
    cards_json      TEXT NOT NULL,
    fetched_at      INTEGER NOT NULL,
    PRIMARY KEY (source_key, format, rank_bracket, coin_mode, opponent_class)
);

CREATE TABLE IF NOT EXISTS bnet_accounts (
    id                  TEXT PRIMARY KEY,
    account_email       TEXT NOT NULL,
    display_name        TEXT NOT NULL,
    remark              TEXT,
    region              TEXT NOT NULL DEFAULT '',
    login_address       TEXT,
    login_tassadar      TEXT,
    sort_order          INTEGER NOT NULL DEFAULT 0,
    last_switched_at    INTEGER,
    created_at          INTEGER NOT NULL,
    updated_at          INTEGER NOT NULL
);
CREATE UNIQUE INDEX IF NOT EXISTS idx_bnet_accounts_email_region
    ON bnet_accounts(lower(account_email), upper(region));
CREATE INDEX IF NOT EXISTS idx_bnet_accounts_sort
    ON bnet_accounts(sort_order ASC, last_switched_at DESC, updated_at DESC);

CREATE TABLE IF NOT EXISTS news_cache (
    source      TEXT PRIMARY KEY,
    source_url  TEXT NOT NULL,
    fetch_mode  TEXT NOT NULL DEFAULT 'http',
    items_json  TEXT NOT NULL,
    updated_at  INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS deleted_match_recording_intents (
    match_id          TEXT PRIMARY KEY,
    delete_recording  INTEGER NOT NULL DEFAULT 0,
    created_at        INTEGER NOT NULL
);
