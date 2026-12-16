//! O!Coach core services.
//!
//! [`Core`] owns the database and implements every command the UI calls.
//! It is UI-agnostic: the Tauri app and the `ocoach` CLI both drive it.

pub mod api_service;
pub mod coach;
pub mod contract;
pub mod covers;
pub mod import;
pub mod library;
pub mod maps;
pub mod query;
pub mod scores;
pub mod secrets;
pub mod sessions;
pub mod util;
pub mod watcher;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use contract::{AppError, AppResult, ErrorCode, Settings};
use ocoach_store::Store;

/// Receives events for the UI (Tauri forwards them to the web view).
pub trait EventSink: Send + Sync {
    fn emit(&self, name: &str, payload: serde_json::Value);
}

/// Drops events; for the CLI and tests.
pub struct NoEvents;
impl EventSink for NoEvents {
    fn emit(&self, _: &str, _: serde_json::Value) {}
}

#[derive(Clone, Debug)]
pub struct Dirs {
    /// Holds `ocoach.db`.
    pub data: PathBuf,
    /// Covers, lazer snapshots, temporary files. Safe to delete.
    pub cache: PathBuf,
}

impl Dirs {
    pub fn new(data: impl Into<PathBuf>, cache: impl Into<PathBuf>) -> Self {
        Self { data: data.into(), cache: cache.into() }
    }
    pub fn db(&self) -> PathBuf {
        self.data.join("ocoach.db")
    }
}

pub struct Core {
    store: Mutex<Store>,
    pub dirs: Dirs,
    pub events: Arc<dyn EventSink>,
    pub api: api_service::ApiService,
    pub secrets: Arc<dyn secrets::SecretStore>,
}

impl Core {
    pub fn open(dirs: Dirs, events: Arc<dyn EventSink>, secrets: Arc<dyn secrets::SecretStore>) -> AppResult<Self> {
        std::fs::create_dir_all(&dirs.data)?;
        std::fs::create_dir_all(&dirs.cache)?;
        let store = Store::open(&dirs.db())?;
        Ok(Self { store: Mutex::new(store), dirs, events, api: api_service::ApiService::new(), secrets })
    }

    pub fn open_in_memory(cache: &Path) -> AppResult<Self> {
        Ok(Self {
            store: Mutex::new(Store::open_in_memory()?),
            dirs: Dirs::new(cache, cache),
            events: Arc::new(NoEvents),
            api: api_service::ApiService::new(),
            secrets: Arc::new(secrets::MemorySecrets::default()),
        })
    }

    /// Locks the database. Keep the guard short-lived.
    pub fn db(&self) -> MutexGuard<'_, Store> {
        self.store.lock().unwrap_or_else(|p| p.into_inner())
    }

    pub fn emit<T: serde::Serialize>(&self, name: &str, payload: &T) {
        if let Ok(v) = serde_json::to_value(payload) {
            self.events.emit(name, v);
        }
    }

    // ---- settings -------------------------------------------------------

    pub fn get_settings(&self) -> AppResult<Settings> {
        Ok(self.db().get_json::<Settings>("settings")?.unwrap_or_default())
    }

    pub fn set_settings(&self, s: &Settings) -> AppResult<Settings> {
        if !["stable", "lazer", "both"].contains(&s.add_target.as_str()) {
            return Err(AppError::new(ErrorCode::InvalidInput, "add_target must be stable, lazer or both"));
        }
        if !["stable", "lazer"].contains(&s.pp_mode.as_str()) {
            return Err(AppError::new(ErrorCode::InvalidInput, "pp_mode must be stable or lazer"));
        }
        self.db().set_json("settings", s)?;
        self.emit(contract::events::SETTINGS_CHANGED, s);
        Ok(s.clone())
    }
}

#[cfg(test)]
pub(crate) mod testutil {
    use super::*;

    pub fn core() -> (Core, tempfile::TempDir) {
        let d = tempfile::tempdir().unwrap();
        let c = Core::open(
            Dirs::new(d.path().join("data"), d.path().join("cache")),
            Arc::new(NoEvents),
            Arc::new(secrets::MemorySecrets::default()),
        )
        .unwrap();
        (c, d)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_round_trip_and_validate() {
        let (c, _d) = testutil::core();
        let mut s = c.get_settings().unwrap();
        assert_eq!(s, Settings::default());
        s.add_target = "both".into();
        c.set_settings(&s).unwrap();
        assert_eq!(c.get_settings().unwrap().add_target, "both");
        s.add_target = "nowhere".into();
        assert!(c.set_settings(&s).is_err());
    }
}
