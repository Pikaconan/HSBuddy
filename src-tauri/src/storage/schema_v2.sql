CREATE TABLE IF NOT EXISTS match_timelines (
    match_id        TEXT PRIMARY KEY,
    format          TEXT,
    player_class    TEXT,
    opponent_class  TEXT,
    timeline_json   TEXT NOT NULL,
    created_at      INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_match_timelines_created_at ON match_timelines(created_at DESC);

CREATE TABLE IF NOT EXISTS match_ai_reviews (
    match_id          TEXT PRIMARY KEY,
    model             TEXT NOT NULL,
    review_markdown   TEXT NOT NULL,
    prompt_tokens     INTEGER,
    completion_tokens INTEGER,
    created_at        INTEGER NOT NULL
);
