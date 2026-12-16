//! Schema migrations, applied in order and tracked with `PRAGMA user_version`.

use rusqlite::Connection;

pub const MIGRATIONS: &[&str] = &[
    // 1: initial schema
    r#"
CREATE TABLE setting (key TEXT PRIMARY KEY, value TEXT NOT NULL);

CREATE TABLE install (
    client TEXT PRIMARY KEY CHECK (client IN ('stable', 'lazer')),
    path TEXT NOT NULL,
    detected_at INTEGER NOT NULL,
    last_scan_at INTEGER,
    status TEXT NOT NULL DEFAULT 'ok',
    detail TEXT
);

CREATE TABLE beatmap (
    md5 TEXT PRIMARY KEY,
    online_id INTEGER,
    set_id INTEGER,
    title TEXT NOT NULL,
    artist TEXT NOT NULL,
    creator TEXT NOT NULL,
    version TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'unknown',
    ar REAL NOT NULL, cs REAL NOT NULL, od REAL NOT NULL, hp REAL NOT NULL,
    bpm REAL NOT NULL DEFAULT 0,
    length_ms INTEGER NOT NULL DEFAULT 0,
    object_count INTEGER NOT NULL DEFAULT 0,
    stars REAL,
    tags_text TEXT NOT NULL DEFAULT '',
    last_played_at INTEGER,
    in_stable INTEGER NOT NULL DEFAULT 0,
    in_lazer INTEGER NOT NULL DEFAULT 0,
    stable_path TEXT,
    lazer_hash TEXT,
    bg_ref TEXT
);
CREATE INDEX beatmap_filter ON beatmap(stars, ar, bpm);
CREATE INDEX beatmap_set ON beatmap(set_id);

CREATE TABLE map_attrs (
    md5 TEXT NOT NULL REFERENCES beatmap(md5) ON DELETE CASCADE,
    mods INTEGER NOT NULL,
    json TEXT NOT NULL,
    PRIMARY KEY (md5, mods)
);

CREATE TABLE map_tag (
    md5 TEXT NOT NULL REFERENCES beatmap(md5) ON DELETE CASCADE,
    tag TEXT NOT NULL,
    source TEXT NOT NULL CHECK (source IN ('local', 'community')),
    confidence REAL NOT NULL,
    PRIMARY KEY (md5, tag, source)
);
CREATE INDEX map_tag_tag ON map_tag(tag);

CREATE TABLE score (
    id TEXT PRIMARY KEY,
    client TEXT NOT NULL,
    beatmap_md5 TEXT NOT NULL,
    played_at INTEGER NOT NULL,
    mods INTEGER NOT NULL,
    n300 INTEGER NOT NULL, n100 INTEGER NOT NULL, n50 INTEGER NOT NULL, nmiss INTEGER NOT NULL,
    max_combo INTEGER NOT NULL,
    score INTEGER NOT NULL,
    accuracy REAL NOT NULL,
    grade TEXT NOT NULL,
    pp REAL,
    online_id INTEGER,
    player TEXT NOT NULL DEFAULT '',
    replay_ref TEXT,
    session_id INTEGER REFERENCES session(id) ON DELETE SET NULL
);
CREATE INDEX score_map_time ON score(beatmap_md5, played_at);
CREATE INDEX score_time ON score(played_at);

CREATE TABLE analysis (
    score_id TEXT PRIMARY KEY REFERENCES score(id) ON DELETE CASCADE,
    engine_version INTEGER NOT NULL,
    ur REAL,
    ur_converted REAL,
    mean_offset REAL,
    judged_match INTEGER NOT NULL,
    slider_breaks INTEGER NOT NULL,
    if_fc_pp REAL,
    created_at INTEGER NOT NULL,
    json TEXT NOT NULL
);

CREATE TABLE aim_point (
    score_id TEXT NOT NULL REFERENCES score(id) ON DELETE CASCADE,
    dx REAL NOT NULL, dy REAL NOT NULL,
    judgement TEXT NOT NULL,
    jump_px REAL NOT NULL,
    pattern TEXT NOT NULL
);
CREATE INDEX aim_point_score ON aim_point(score_id);

CREATE TABLE mistake (
    score_id TEXT NOT NULL REFERENCES score(id) ON DELETE CASCADE,
    kind TEXT NOT NULL,
    cause TEXT,
    pattern TEXT NOT NULL
);
CREATE INDEX mistake_score ON mistake(score_id);

CREATE TABLE session (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    start_at INTEGER NOT NULL,
    end_at INTEGER NOT NULL,
    warmup_end_at INTEGER,
    play_count INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE goal (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    kind TEXT NOT NULL,
    target REAL NOT NULL,
    unit TEXT NOT NULL,
    period TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    done_at INTEGER
);

CREATE TABLE profile_snapshot (
    date TEXT PRIMARY KEY,
    pp REAL, global_rank INTEGER, country_rank INTEGER, accuracy REAL, play_count INTEGER,
    taken_at INTEGER NOT NULL
);

CREATE TABLE skill_snapshot (
    taken_at INTEGER PRIMARY KEY,
    json TEXT NOT NULL
);

CREATE TABLE collection (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    source TEXT NOT NULL CHECK (source IN ('stable', 'lazer', 'ocoach')),
    smart_query TEXT,
    UNIQUE (name, source)
);
CREATE TABLE collection_item (
    collection_id INTEGER NOT NULL REFERENCES collection(id) ON DELETE CASCADE,
    md5 TEXT NOT NULL,
    PRIMARY KEY (collection_id, md5)
);

CREATE TABLE api_cache (key TEXT PRIMARY KEY, body TEXT NOT NULL, fetched_at INTEGER NOT NULL, ttl_ms INTEGER NOT NULL);

CREATE TABLE import_job (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    path TEXT NOT NULL,
    target TEXT NOT NULL,
    state TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    detail TEXT
);
"#,
];

pub fn run(conn: &Connection) -> rusqlite::Result<()> {
    let current: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    for (i, sql) in MIGRATIONS.iter().enumerate().skip(current as usize) {
        let tx = conn.unchecked_transaction()?;
        tx.execute_batch(sql)?;
        tx.pragma_update(None, "user_version", (i + 1) as i64)?;
        tx.commit()?;
    }
    Ok(())
}
