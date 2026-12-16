//! Adding maps: O!Coach never writes into a game folder. A downloaded `.osz`
//! is handed to the client's own importer, exactly like double-clicking it.
//! No mirrors are built in; you download maps from the osu! website yourself.

use std::path::{Path, PathBuf};
use std::process::Command;

use ocoach_readers::install::{self, Client};
use ocoach_store::rusqlite::params;

use crate::contract::*;
use crate::util::now_ms;
use crate::Core;

fn targets(setting: &str) -> Vec<Client> {
    match setting {
        "lazer" => vec![Client::Lazer],
        "both" => vec![Client::Stable, Client::Lazer],
        _ => vec![Client::Stable],
    }
}

impl Core {
    fn client_exe(&self, client: Client) -> AppResult<PathBuf> {
        let exe = match client {
            Client::Stable => self.stable_paths().ok().map(|p| p.exe()).filter(|e| e.is_file()),
            Client::Lazer => install::lazer_exe(),
        };
        exe.ok_or_else(|| AppError::new(ErrorCode::ClientNotFound, format!("could not find the osu!{} program", client.as_str())))
    }

    /// Hands `.osz` files to the client(s) chosen in settings. osu!stable
    /// deletes the file after importing it, so each client gets its own copy
    /// from O!Coach's cache and the original stays where you downloaded it.
    pub fn import_osz(&self, path: &Path) -> AppResult<Vec<ImportResult>> {
        let is_osz = path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("osz"));
        if !is_osz || !path.is_file() {
            return Err(AppError::new(ErrorCode::InvalidInput, "choose a .osz beatmap file"));
        }
        let setting = self.get_settings()?.add_target;
        let dir = self.dirs.cache.join("imports");
        std::fs::create_dir_all(&dir)?;
        let mut out = Vec::new();
        for client in targets(&setting) {
            let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "map.osz".into());
            let copy = dir.join(format!("{}-{}-{name}", client.as_str(), now_ms()));
            let result = self.client_exe(client).and_then(|exe| {
                std::fs::copy(path, &copy)?;
                Command::new(&exe)
                    .arg(&copy)
                    .spawn()
                    .map(|_| ())
                    .map_err(|e| AppError::new(ErrorCode::ImportFailed, format!("could not start {}: {e}", exe.display())))
            });
            let (started, detail) = match &result {
                Ok(()) => (true, format!("Sent to osu!{}. It will import the map itself.", client.as_str())),
                Err(e) => (false, e.message.clone()),
            };
            self.db().conn.execute(
                "INSERT INTO import_job(path, target, state, created_at, detail) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![path.to_string_lossy(), client.as_str(), if started { "handed_off" } else { "failed" }, now_ms(), detail],
            )?;
            let r = ImportResult { path: path.to_string_lossy().into(), target: client, started, detail };
            self.emit(events::IMPORT_PROGRESS, &r);
            out.push(r);
        }
        Ok(out)
    }

    /// Deletes handed-off copies older than a day (the clients have long
    /// finished with them by then).
    pub fn clean_import_cache(&self) -> AppResult<u32> {
        let dir = self.dirs.cache.join("imports");
        let mut n = 0;
        if let Ok(rd) = std::fs::read_dir(&dir) {
            for e in rd.flatten() {
                let old = e.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|d| d.as_secs() > 86_400);
                if old && std::fs::remove_file(e.path()).is_ok() {
                    n += 1;
                }
            }
        }
        Ok(n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_non_osz() {
        let (c, d) = crate::testutil::core();
        let f = d.path().join("x.zip");
        std::fs::write(&f, b"x").unwrap();
        assert_eq!(c.import_osz(&f).unwrap_err().code, ErrorCode::InvalidInput);
    }

    #[test]
    fn missing_client_is_reported_not_fatal() {
        let (c, d) = crate::testutil::core();
        let f = d.path().join("map.osz");
        std::fs::write(&f, b"PK").unwrap();
        let mut s = c.get_settings().unwrap();
        s.add_target = "stable".into();
        s.stable_path = Some(d.path().join("nowhere").to_string_lossy().into());
        c.set_settings(&s).unwrap();
        let r = c.import_osz(&f).unwrap();
        assert_eq!(r.len(), 1);
        assert!(!r[0].started);
        assert!(f.exists(), "the original file is never moved");
    }

    #[test]
    fn target_lists() {
        assert_eq!(targets("both"), vec![Client::Stable, Client::Lazer]);
        assert_eq!(targets("lazer"), vec![Client::Lazer]);
        assert_eq!(targets("x"), vec![Client::Stable]);
    }
}
