//! Library sync: reads each client's files (read-only) into O!Coach's cache
//! tables. Re-running a scan is always safe and idempotent.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use ocoach_readers::install::{self, Client, LazerPaths, StablePaths};
use ocoach_readers::{collection_db, lazer, osr, osu_db, safe_fs, scores_db};
use ocoach_store::rusqlite::{params, OptionalExtension};

use crate::contract::{events, AppError, AppResult, ErrorCode, Install, InstallStatus, ScanProgress};
use crate::util::now_ms;
use crate::Core;

#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct ScanSummary {
    pub maps: u32,
    pub scores: u32,
    pub collections: u32,
    pub replays_indexed: u32,
}

impl Core {
    /// Installs from settings, falling back to auto-detection.
    pub fn get_installs(&self) -> AppResult<Vec<Install>> {
        let s = self.get_settings()?;
        let mut out = Vec::new();
        for client in [Client::Stable, Client::Lazer] {
            let configured = match client {
                Client::Stable => s.stable_path.clone(),
                Client::Lazer => s.lazer_path.clone(),
            };
            let path = configured.map(PathBuf::from).or_else(|| match client {
                Client::Stable => install::detect_stable().into_iter().next(),
                Client::Lazer => install::detect_lazer().into_iter().next(),
            });
            let db = self.db();
            let row: Option<(Option<i64>, String, Option<String>)> = db
                .conn
                .query_row("SELECT last_scan_at, status, detail FROM install WHERE client = ?1", [client.as_str()], |r| {
                    Ok((r.get(0)?, r.get(1)?, r.get(2)?))
                })
                .optional()?;
            let col = if client == Client::Stable { "in_stable" } else { "in_lazer" };
            let maps: u32 = db.conn.query_row(&format!("SELECT COUNT(*) FROM beatmap WHERE {col} = 1"), [], |r| r.get(0))?;
            let scores: u32 = db.conn.query_row("SELECT COUNT(*) FROM score WHERE client = ?1", [client.as_str()], |r| r.get(0))?;
            let valid = path.as_ref().map(|p| match client {
                Client::Stable => StablePaths::new(p).is_valid(),
                Client::Lazer => LazerPaths::new(p).is_valid(),
            });
            let status = match (valid, row.as_ref().map(|r| r.1.as_str())) {
                (Some(true), Some("error")) => InstallStatus::Error,
                (Some(true), _) => InstallStatus::Ok,
                _ => InstallStatus::NotFound,
            };
            out.push(Install {
                client,
                path: path.map(|p| p.to_string_lossy().into_owned()).unwrap_or_default(),
                status,
                detail: row.as_ref().and_then(|r| r.2.clone()),
                last_scan_at: row.and_then(|r| r.0),
                maps,
                scores,
            });
        }
        Ok(out)
    }

    pub fn set_install_path(&self, client: Client, path: &str) -> AppResult<Install> {
        let valid = match client {
            Client::Stable => StablePaths::new(path).is_valid(),
            Client::Lazer => LazerPaths::new(path).is_valid(),
        };
        if !valid {
            let what = if client == Client::Stable { "osu!.db" } else { "client.realm" };
            return Err(AppError::new(ErrorCode::InstallNotFound, format!("no {what} in {path}")));
        }
        let mut s = self.get_settings()?;
        match client {
            Client::Stable => s.stable_path = Some(path.into()),
            Client::Lazer => s.lazer_path = Some(path.into()),
        }
        self.set_settings(&s)?;
        self.get_installs()?.into_iter().find(|i| i.client == client).ok_or_else(|| AppError::new(ErrorCode::Internal, "install vanished"))
    }

    fn install_path(&self, client: Client) -> AppResult<PathBuf> {
        self.get_installs()?
            .into_iter()
            .find(|i| i.client == client && i.status != InstallStatus::NotFound)
            .map(|i| PathBuf::from(i.path))
            .ok_or_else(|| AppError::new(ErrorCode::InstallNotFound, format!("osu!{} was not found", client.as_str())))
    }

    pub fn stable_paths(&self) -> AppResult<StablePaths> {
        Ok(StablePaths::new(self.install_path(Client::Stable)?))
    }

    pub fn lazer_paths(&self) -> AppResult<LazerPaths> {
        Ok(LazerPaths::new(self.install_path(Client::Lazer)?))
    }

    fn progress(&self, client: Client, phase: &str, done: u32, total: u32) {
        self.emit(events::SCAN_PROGRESS, &ScanProgress { client, phase: phase.into(), done, total });
    }

    fn record_install(&self, client: Client, path: &Path, result: &AppResult<ScanSummary>) {
        let (status, detail) = match result {
            Ok(_) => ("ok", None),
            Err(e) => ("error", Some(e.message.clone())),
        };
        let _ = self.db().conn.execute(
            "INSERT INTO install(client, path, detected_at, last_scan_at, status, detail) VALUES (?1, ?2, ?3, ?3, ?4, ?5)
             ON CONFLICT(client) DO UPDATE SET path = excluded.path, last_scan_at = excluded.last_scan_at,
             status = excluded.status, detail = excluded.detail",
            params![client.as_str(), path.to_string_lossy(), now_ms(), status, detail],
        );
    }

    /// Scans every install that is found. Errors on one client don't stop the other.
    pub fn scan_all(&self) -> Vec<(Client, AppResult<ScanSummary>)> {
        let mut out = Vec::new();
        for client in [Client::Stable, Client::Lazer] {
            if let Ok(path) = self.install_path(client) {
                let r = match client {
                    Client::Stable => self.scan_stable(&StablePaths::new(&path)),
                    Client::Lazer => self.scan_lazer(&LazerPaths::new(&path)),
                };
                self.record_install(client, &path, &r);
                out.push((client, r));
            }
        }
        self.emit(events::LIBRARY_CHANGED, &serde_json::json!({}));
        out
    }

    pub fn scan_stable(&self, paths: &StablePaths) -> AppResult<ScanSummary> {
        let err = |e: ocoach_readers::ReadError| AppError::new(ErrorCode::StableReadFailed, e.to_string());
        self.progress(Client::Stable, "reading osu!.db", 0, 1);
        let db = osu_db::parse(&safe_fs::read_all(&paths.osu_db()).map_err(err)?).map_err(err)?;
        let songs = paths.songs();
        let maps: Vec<&osu_db::StableBeatmap> = db.beatmaps.iter().filter(|b| b.mode == 0 && !b.md5.is_empty()).collect();
        let total = maps.len() as u32;
        let mut summary = ScanSummary::default();
        {
            let mut store = self.db();
            let tx = store.conn.transaction()?;
            tx.execute("UPDATE beatmap SET in_stable = 0", [])?;
            {
                let mut up = tx.prepare(
                    "INSERT INTO beatmap(md5, online_id, set_id, title, artist, creator, version, status, ar, cs, od, hp, bpm,
                        length_ms, object_count, tags_text, last_played_at, in_stable, stable_path)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, 1, ?18)
                     ON CONFLICT(md5) DO UPDATE SET online_id = COALESCE(excluded.online_id, online_id),
                        set_id = COALESCE(excluded.set_id, set_id), title = excluded.title, artist = excluded.artist,
                        creator = excluded.creator, version = excluded.version, status = excluded.status,
                        ar = excluded.ar, cs = excluded.cs, od = excluded.od, hp = excluded.hp, bpm = excluded.bpm,
                        length_ms = excluded.length_ms, object_count = excluded.object_count, tags_text = excluded.tags_text,
                        last_played_at = MAX(COALESCE(last_played_at, 0), COALESCE(excluded.last_played_at, 0)),
                        in_stable = 1, stable_path = excluded.stable_path",
                )?;
                for (i, b) in maps.iter().enumerate() {
                    let path = songs.join(&b.folder).join(&b.osu_file);
                    up.execute(params![
                        b.md5,
                        (b.beatmap_id > 0).then_some(b.beatmap_id),
                        (b.set_id > 0).then_some(b.set_id),
                        b.title,
                        b.artist,
                        b.creator,
                        b.difficulty,
                        b.status.as_str(),
                        b.ar,
                        b.cs,
                        b.od,
                        b.hp,
                        b.main_bpm().unwrap_or(0.0),
                        b.total_time_ms,
                        u32::from(b.circles) + u32::from(b.sliders) + u32::from(b.spinners),
                        format!("{} {}", b.tags, b.source),
                        b.last_played_ms,
                        path.to_string_lossy(),
                    ])?;
                    if i % 2000 == 0 {
                        self.progress(Client::Stable, "maps", i as u32, total);
                    }
                }
            }
            tx.commit()?;
        }
        summary.maps = total;

        // Replay index: replay md5 -> file, from Data/r and Replays.
        self.progress(Client::Stable, "indexing replays", 0, 1);
        let index = index_replays(&[paths.data_r(), paths.replays()]);
        summary.replays_indexed = index.len() as u32;

        if paths.scores_db().is_file() {
            self.progress(Client::Stable, "reading scores.db", 0, 1);
            let sdb = scores_db::parse(&safe_fs::read_all(&paths.scores_db()).map_err(err)?).map_err(err)?;
            let mut store = self.db();
            let tx = store.conn.transaction()?;
            for s in sdb.scores.iter().filter(|s| s.mode == 0) {
                let id = format!(
                    "stable:{}",
                    if s.replay_md5.is_empty() {
                        format!("{}-{}", s.beatmap_md5, s.played_at_ms.unwrap_or(0))
                    } else {
                        s.replay_md5.clone()
                    }
                );
                let replay = index.get(&s.replay_md5).map(|p| format!("file:{}", p.to_string_lossy()));
                insert_score(&tx, &id, Client::Stable, s, replay.as_deref())?;
                summary.scores += 1;
            }
            tx.commit()?;
        }
        // Replays that have no scores.db entry yet (scores.db is only written on exit).
        {
            let mut store = self.db();
            let tx = store.conn.transaction()?;
            for (md5, path) in &index {
                let id = format!("stable:{md5}");
                let exists: bool = tx.query_row("SELECT 1 FROM score WHERE id = ?1", [&id], |_| Ok(true)).optional()?.unwrap_or(false);
                if exists {
                    tx.execute(
                        "UPDATE score SET replay_ref = COALESCE(replay_ref, ?2) WHERE id = ?1",
                        params![id, format!("file:{}", path.to_string_lossy())],
                    )?;
                    continue;
                }
                if let Ok(bytes) = safe_fs::read_prefix(path, 64 * 1024) {
                    if let Ok(h) = osr::peek_header(&bytes) {
                        if h.mode == 0 && !h.is_lazer() {
                            insert_score(&tx, &id, Client::Stable, &h, Some(&format!("file:{}", path.to_string_lossy())))?;
                            summary.scores += 1;
                        }
                    }
                }
            }
            tx.commit()?;
        }

        if paths.collection_db().is_file() {
            let cols = collection_db::parse(&safe_fs::read_all(&paths.collection_db()).map_err(err)?).map_err(err)?;
            summary.collections = cols.len() as u32;
            self.replace_collections("stable", cols.into_iter().map(|c| (c.name, c.beatmap_md5s)))?;
        }
        self.progress(Client::Stable, "done", total, total);
        Ok(summary)
    }

    pub fn scan_lazer(&self, paths: &LazerPaths) -> AppResult<ScanSummary> {
        self.progress(Client::Lazer, "reading lazer database", 0, 1);
        let export = lazer::read_library(paths, &self.dirs.cache).map_err(|e| {
            let code = if e.to_string().contains("not found") { ErrorCode::LazerHelperMissing } else { ErrorCode::LazerReadFailed };
            AppError::new(code, e.to_string())
        })?;
        self.import_lazer_export(&export)
    }

    pub fn import_lazer_export(&self, export: &lazer::LazerExport) -> AppResult<ScanSummary> {
        let mut summary = ScanSummary::default();
        let mut store = self.db();
        let tx = store.conn.transaction()?;
        tx.execute("UPDATE beatmap SET in_lazer = 0", [])?;
        for b in export.beatmaps.iter().filter(|b| b.ruleset == "osu" && !b.md5.is_empty()) {
            let status = match b.status {
                1 => "ranked",
                2 => "approved",
                3 => "qualified",
                4 => "loved",
                0 => "pending",
                -1 => "pending",
                -2 => "pending",
                _ => "unknown",
            };
            tx.execute(
                "INSERT INTO beatmap(md5, online_id, set_id, title, artist, creator, version, status, ar, cs, od, hp, bpm,
                    length_ms, tags_text, last_played_at, in_lazer, lazer_hash, bg_ref)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, 1, ?17, ?18)
                 ON CONFLICT(md5) DO UPDATE SET online_id = COALESCE(excluded.online_id, online_id),
                    set_id = COALESCE(excluded.set_id, set_id), in_lazer = 1, lazer_hash = excluded.lazer_hash,
                    bg_ref = COALESCE(bg_ref, excluded.bg_ref),
                    last_played_at = MAX(COALESCE(last_played_at, 0), COALESCE(excluded.last_played_at, 0))",
                params![
                    b.md5,
                    (b.online_id > 0).then_some(b.online_id),
                    (b.set_online_id > 0).then_some(b.set_online_id),
                    b.title,
                    b.artist,
                    b.creator,
                    b.difficulty,
                    status,
                    b.ar,
                    b.cs,
                    b.od,
                    b.hp,
                    b.bpm,
                    b.length_ms as i64,
                    format!("{} {}", b.tags, b.source),
                    b.last_played_ms,
                    b.file_hash,
                    b.background_hash.as_ref().map(|h| format!("lazer:{h}")),
                ],
            )?;
            summary.maps += 1;
        }
        for s in export.scores.iter().filter(|s| s.ruleset == "osu") {
            let st = s.statistics();
            let mods = s.legacy_mods();
            let id = format!("lazer:{}", s.id);
            tx.execute(
                "INSERT INTO score(id, client, beatmap_md5, played_at, mods, n300, n100, n50, nmiss, max_combo, score, accuracy, grade, pp, online_id, player, replay_ref)
                 VALUES (?1, 'lazer', ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)
                 ON CONFLICT(id) DO UPDATE SET replay_ref = COALESCE(excluded.replay_ref, replay_ref)",
                params![
                    id,
                    s.beatmap_md5,
                    s.played_at_ms,
                    mods.0,
                    st.great,
                    st.ok,
                    st.meh,
                    st.miss,
                    s.max_combo,
                    s.total_score,
                    s.accuracy * 100.0,
                    s.rank,
                    s.pp,
                    (s.online_id > 0).then_some(s.online_id).or((s.legacy_online_id > 0).then_some(s.legacy_online_id)),
                    s.user,
                    s.replay_hash.as_ref().map(|h| format!("lazer:{h}")),
                ],
            )?;
            summary.scores += 1;
        }
        tx.commit()?;
        drop(store);
        summary.collections = export.collections.len() as u32;
        self.replace_collections("lazer", export.collections.iter().map(|c| (c.name.clone(), c.beatmap_md5s.clone())))?;
        self.progress(Client::Lazer, "done", summary.maps, summary.maps);
        Ok(summary)
    }

    fn replace_collections(&self, source: &str, cols: impl Iterator<Item = (String, Vec<String>)>) -> AppResult<()> {
        let mut store = self.db();
        let tx = store.conn.transaction()?;
        tx.execute("DELETE FROM collection WHERE source = ?1", [source])?;
        for (name, md5s) in cols {
            tx.execute("INSERT OR IGNORE INTO collection(name, source) VALUES (?1, ?2)", params![name, source])?;
            let id: i64 = tx.query_row("SELECT id FROM collection WHERE name = ?1 AND source = ?2", params![name, source], |r| r.get(0))?;
            for m in md5s {
                tx.execute("INSERT OR IGNORE INTO collection_item(collection_id, md5) VALUES (?1, ?2)", params![id, m])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn list_collections(&self) -> AppResult<Vec<crate::contract::Collection>> {
        let db = self.db();
        let mut st = db.conn.prepare(
            "SELECT c.id, c.name, c.source, c.smart_query, (SELECT COUNT(*) FROM collection_item i WHERE i.collection_id = c.id)
             FROM collection c ORDER BY c.source, c.name",
        )?;
        let rows = st.query_map([], |r| {
            Ok(crate::contract::Collection { id: r.get(0)?, name: r.get(1)?, source: r.get(2)?, smart_query: r.get(3)?, size: r.get(4)? })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// A collection kept by O!Coach only (game collections are never written).
    pub fn save_smart_collection(&self, name: &str, query: &str) -> AppResult<crate::contract::Collection> {
        let compiled = crate::query::compile(query);
        if let Some(e) = compiled.errors.first() {
            return Err(AppError::new(ErrorCode::QueryInvalid, e.message.clone()));
        }
        {
            let db = self.db();
            db.conn.execute(
                "INSERT INTO collection(name, source, smart_query) VALUES (?1, 'ocoach', ?2)
                 ON CONFLICT(name, source) DO UPDATE SET smart_query = excluded.smart_query",
                params![name, query],
            )?;
        }
        self.list_collections()?
            .into_iter()
            .find(|c| c.source == "ocoach" && c.name == name)
            .ok_or_else(|| AppError::new(ErrorCode::Internal, "collection not saved"))
    }
}

pub(crate) fn insert_score(
    tx: &ocoach_store::rusqlite::Transaction<'_>,
    id: &str,
    client: Client,
    s: &osr::ScoreHeader,
    replay_ref: Option<&str>,
) -> ocoach_store::rusqlite::Result<usize> {
    tx.execute(
        "INSERT INTO score(id, client, beatmap_md5, played_at, mods, n300, n100, n50, nmiss, max_combo, score, accuracy, grade, online_id, player, replay_ref)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)
         ON CONFLICT(id) DO UPDATE SET replay_ref = COALESCE(excluded.replay_ref, replay_ref),
            online_id = COALESCE(excluded.online_id, online_id)",
        params![
            id,
            client.as_str(),
            s.beatmap_md5,
            s.played_at_ms.unwrap_or(0),
            s.mods.0,
            s.n300,
            s.n100,
            s.n50,
            s.nmiss,
            s.max_combo,
            s.score,
            s.accuracy(),
            s.grade(),
            (s.online_id > 0).then_some(s.online_id),
            s.player,
            replay_ref,
        ],
    )
}

/// Maps replay md5 → file by reading only the first KB of each `.osr`.
pub fn index_replays(dirs: &[PathBuf]) -> HashMap<String, PathBuf> {
    let mut out = HashMap::new();
    for dir in dirs {
        let Ok(entries) = std::fs::read_dir(dir) else { continue };
        for e in entries.flatten() {
            let p = e.path();
            if p.extension().map(|x| x.eq_ignore_ascii_case("osr")).unwrap_or(false) {
                if let Ok(bytes) = safe_fs::read_prefix(&p, 1024) {
                    if let Ok(h) = osr::peek_header(&bytes) {
                        if !h.replay_md5.is_empty() {
                            out.entry(h.replay_md5).or_insert(p);
                        }
                    }
                }
            }
        }
    }
    out
}
