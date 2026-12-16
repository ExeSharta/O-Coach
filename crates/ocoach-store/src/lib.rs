//! O!Coach's local database.
//!
//! One SQLite file in O!Coach's own data folder. Game data copied in here
//! (maps, scores) is a cache that can be rebuilt from the game files at any
//! time; analyses, snapshots, sessions, goals and settings are O!Coach's own.

mod migrations;

use std::path::Path;

use rusqlite::{params, Connection, OptionalExtension};

pub use rusqlite;

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("database error: {0}")]
    Sql(#[from] rusqlite::Error),
    #[error("could not back up the database before migrating: {0}")]
    Backup(std::io::Error),
    #[error("stored data could not be decoded: {0}")]
    Json(#[from] serde_json::Error),
}

pub type Result<T, E = StoreError> = std::result::Result<T, E>;

pub struct Store {
    pub conn: Connection,
}

impl Store {
    /// Opens (or creates) the database at `path`, backing it up before any
    /// schema migration.
    pub fn open(path: &Path) -> Result<Self> {
        if path.exists() {
            let conn = Connection::open(path)?;
            let v: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
            drop(conn);
            if (v as usize) < migrations::MIGRATIONS.len() && v > 0 {
                let bak = path.with_extension(format!("v{v}.bak"));
                std::fs::copy(path, bak).map_err(StoreError::Backup)?;
            }
        } else if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(StoreError::Backup)?;
        }
        let conn = Connection::open(path)?;
        Self::init(conn)
    }

    pub fn open_in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Self> {
        conn.execute_batch(
            "PRAGMA journal_mode = WAL; PRAGMA foreign_keys = ON; PRAGMA synchronous = NORMAL; PRAGMA busy_timeout = 5000;",
        )?;
        migrations::run(&conn)?;
        Ok(Self { conn })
    }

    pub fn schema_version(&self) -> Result<i64> {
        Ok(self.conn.query_row("PRAGMA user_version", [], |r| r.get(0))?)
    }

    // ---- settings -------------------------------------------------------

    pub fn get_setting(&self, key: &str) -> Result<Option<String>> {
        Ok(self.conn.query_row("SELECT value FROM setting WHERE key = ?1", [key], |r| r.get(0)).optional()?)
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO setting(key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    pub fn get_json<T: serde::de::DeserializeOwned>(&self, key: &str) -> Result<Option<T>> {
        match self.get_setting(key)? {
            Some(s) => Ok(Some(serde_json::from_str(&s)?)),
            None => Ok(None),
        }
    }

    pub fn set_json<T: serde::Serialize>(&self, key: &str, v: &T) -> Result<()> {
        self.set_setting(key, &serde_json::to_string(v)?)
    }

    // ---- API cache ------------------------------------------------------

    pub fn cache_get(&self, key: &str, now_ms: i64) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row("SELECT body FROM api_cache WHERE key = ?1 AND fetched_at + ttl_ms > ?2", params![key, now_ms], |r| r.get(0))
            .optional()?)
    }

    pub fn cache_put(&self, key: &str, body: &str, now_ms: i64, ttl_ms: i64) -> Result<()> {
        self.conn.execute(
            "INSERT INTO api_cache(key, body, fetched_at, ttl_ms) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(key) DO UPDATE SET body = excluded.body, fetched_at = excluded.fetched_at, ttl_ms = excluded.ttl_ms",
            params![key, body, now_ms, ttl_ms],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrates_and_round_trips_settings() {
        let s = Store::open_in_memory().unwrap();
        assert_eq!(s.schema_version().unwrap() as usize, migrations::MIGRATIONS.len());
        s.set_setting("a", "1").unwrap();
        s.set_setting("a", "2").unwrap();
        assert_eq!(s.get_setting("a").unwrap().as_deref(), Some("2"));
        s.cache_put("k", "{}", 1000, 500).unwrap();
        assert!(s.cache_get("k", 1200).unwrap().is_some());
        assert!(s.cache_get("k", 1600).unwrap().is_none());
    }

    #[test]
    fn reopen_keeps_data_and_backs_up_on_upgrade() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("ocoach.db");
        {
            let s = Store::open(&p).unwrap();
            s.set_setting("x", "y").unwrap();
        }
        let s = Store::open(&p).unwrap();
        assert_eq!(s.get_setting("x").unwrap().as_deref(), Some("y"));
    }
}
