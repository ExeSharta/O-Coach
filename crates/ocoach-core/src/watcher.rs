//! Watches the clients' folders (read-only) so new plays show up on their
//! own: a new stable replay is analysed within a second or two; a changed
//! osu!.db or lazer realm triggers a debounced rescan.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use ocoach_readers::install::{LazerPaths, StablePaths};
use ocoach_readers::safe_fs;
use ocoach_store::rusqlite::params;

use crate::contract::*;
use crate::util::{md5_hex, now_ms};
use crate::Core;

/// Keep this alive to keep watching; dropping it stops the watcher thread.
pub struct WatchHandle {
    _watchers: Vec<RecommendedWatcher>,
    stop: mpsc::Sender<Msg>,
}

impl Drop for WatchHandle {
    fn drop(&mut self) {
        let _ = self.stop.send(Msg::Stop);
    }
}

enum Msg {
    Path(PathBuf),
    Stop,
}

#[derive(Debug, PartialEq, Eq, Hash, Clone, Copy)]
enum Job {
    RescanStable,
    RescanLazer,
}

const STABLE_DEBOUNCE: Duration = Duration::from_secs(20);
const LAZER_DEBOUNCE: Duration = Duration::from_secs(15);

impl Core {
    /// Starts watching the installs that were found.
    pub fn start_watching(self: &Arc<Self>) -> AppResult<WatchHandle> {
        let (tx, rx) = mpsc::channel::<Msg>();
        let mut watchers = Vec::new();
        let mut roots: Vec<(PathBuf, RecursiveMode)> = Vec::new();
        let stable = self.stable_paths().ok();
        let lazer = self.lazer_paths().ok();
        if let Some(s) = &stable {
            roots.push((s.data_r(), RecursiveMode::NonRecursive));
            roots.push((s.replays(), RecursiveMode::NonRecursive));
            roots.push((s.root.clone(), RecursiveMode::NonRecursive)); // osu!.db, scores.db
        }
        if let Some(l) = &lazer {
            roots.push((l.root.clone(), RecursiveMode::NonRecursive)); // client.realm
        }
        for (dir, mode) in roots {
            if !dir.is_dir() {
                continue;
            }
            let tx = tx.clone();
            let mut w = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
                if let Ok(ev) = res {
                    if matches!(ev.kind, EventKind::Create(_) | EventKind::Modify(_)) {
                        for p in ev.paths {
                            let _ = tx.send(Msg::Path(p));
                        }
                    }
                }
            })
            .map_err(|e| AppError::new(ErrorCode::Io, e.to_string()))?;
            w.watch(&dir, mode).map_err(|e| AppError::new(ErrorCode::Io, e.to_string()))?;
            watchers.push(w);
        }
        let core = Arc::clone(self);
        std::thread::Builder::new()
            .name("ocoach-watcher".into())
            .spawn(move || core.watch_loop(rx, stable, lazer))
            .map_err(|e| AppError::new(ErrorCode::Internal, e.to_string()))?;
        Ok(WatchHandle { _watchers: watchers, stop: tx })
    }

    fn watch_loop(&self, rx: mpsc::Receiver<Msg>, stable: Option<StablePaths>, lazer: Option<LazerPaths>) {
        let mut pending: HashMap<Job, Instant> = HashMap::new();
        let mut seen: HashMap<PathBuf, Instant> = HashMap::new();
        loop {
            match rx.recv_timeout(Duration::from_secs(1)) {
                Ok(Msg::Stop) | Err(mpsc::RecvTimeoutError::Disconnected) => return,
                Ok(Msg::Path(p)) => {
                    let name = p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
                    if name.ends_with(".osr") {
                        // one import per file per minute; editors fire several events
                        if seen.get(&p).is_some_and(|t| t.elapsed() < Duration::from_secs(60)) {
                            continue;
                        }
                        seen.insert(p.clone(), Instant::now());
                        self.import_new_replay(&p, stable.as_ref());
                    } else if name == "osu!.db" || name == "scores.db" || name == "collection.db" {
                        pending.insert(Job::RescanStable, Instant::now() + STABLE_DEBOUNCE);
                    } else if name.starts_with("client") && name.contains(".realm") && lazer.is_some() {
                        pending.insert(Job::RescanLazer, Instant::now() + LAZER_DEBOUNCE);
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
            let due: Vec<Job> = pending.iter().filter(|(_, t)| **t <= Instant::now()).map(|(j, _)| *j).collect();
            for j in due {
                pending.remove(&j);
                let r = match (j, &stable, &lazer) {
                    (Job::RescanStable, Some(s), _) => self.scan_stable(s).map(|_| ()),
                    (Job::RescanLazer, _, Some(l)) => self.scan_lazer(l).map(|_| ()),
                    _ => Ok(()),
                };
                if r.is_ok() {
                    let _ = self.assign_sessions();
                    self.emit(events::LIBRARY_CHANGED, &serde_json::json!({}));
                }
            }
            seen.retain(|_, t| t.elapsed() < Duration::from_secs(300));
        }
    }

    /// A replay file appeared. It may still be being written, so retry briefly.
    fn import_new_replay(&self, path: &Path, stable: Option<&StablePaths>) {
        for attempt in 0..6 {
            std::thread::sleep(Duration::from_millis(300 * (attempt + 1)));
            match self.import_replay_file(path) {
                Ok(_) => return,
                Err(e) if e.code == ErrorCode::MapNotFound => {
                    // a brand-new map: stable only writes osu!.db on exit
                    if let Some(s) = stable {
                        if self.discover_recent_stable_maps(s, 2).unwrap_or(0) > 0 {
                            continue;
                        }
                    }
                    return;
                }
                Err(e) if e.code == ErrorCode::NotStandard => return,
                Err(_) => continue,
            }
        }
    }

    /// Finds `.osu` files in Songs folders changed in the last `days` days that
    /// osu!.db does not list yet, and adds them. Reads only.
    pub fn discover_recent_stable_maps(&self, s: &StablePaths, days: u64) -> AppResult<u32> {
        let cutoff = std::time::SystemTime::now() - Duration::from_secs(days * 86_400);
        let mut added = 0;
        let Ok(rd) = std::fs::read_dir(s.songs()) else { return Ok(0) };
        for dir in rd.flatten() {
            let recent = dir.metadata().and_then(|m| m.modified()).is_ok_and(|t| t >= cutoff);
            if !recent || !dir.path().is_dir() {
                continue;
            }
            for f in std::fs::read_dir(dir.path()).into_iter().flatten().flatten() {
                let p = f.path();
                if !p.extension().is_some_and(|e| e.eq_ignore_ascii_case("osu")) {
                    continue;
                }
                let Ok(bytes) = safe_fs::read_all(&p) else { continue };
                let md5 = md5_hex(&bytes);
                let exists: bool = self.db().conn.query_row("SELECT EXISTS(SELECT 1 FROM beatmap WHERE md5 = ?1)", [&md5], |r| r.get(0))?;
                if exists {
                    continue;
                }
                let m = OsuMeta::parse(&String::from_utf8_lossy(&bytes));
                if m.mode != 0 {
                    continue;
                }
                self.db().conn.execute(
                    "INSERT INTO beatmap(md5, online_id, set_id, title, artist, creator, version, status, ar, cs, od, hp, bpm, in_stable, stable_path)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'unknown', ?8, ?9, ?10, ?11, ?12, 1, ?13)",
                    params![md5, m.beatmap_id, m.set_id, m.title, m.artist, m.creator, m.version, m.ar, m.cs, m.od, m.hp, m.bpm, p.to_string_lossy()],
                )?;
                added += 1;
            }
        }
        if added > 0 {
            let _ = self.db().set_json("last_discover_at", &now_ms());
        }
        Ok(added)
    }
}

/// The few `.osu` header fields needed before osu!.db catches up.
#[derive(Debug, Default, PartialEq)]
pub struct OsuMeta {
    pub title: String,
    pub artist: String,
    pub creator: String,
    pub version: String,
    pub mode: u8,
    pub beatmap_id: Option<i64>,
    pub set_id: Option<i64>,
    pub ar: f64,
    pub cs: f64,
    pub od: f64,
    pub hp: f64,
    pub bpm: f64,
}

impl OsuMeta {
    pub fn parse(text: &str) -> Self {
        let mut m = OsuMeta { ar: -1.0, cs: 5.0, od: 5.0, hp: 5.0, ..Default::default() };
        let mut section = String::new();
        for line in text.lines() {
            let l = line.trim();
            if l.starts_with('[') {
                section = l.to_string();
                continue;
            }
            if section == "[TimingPoints]" && m.bpm == 0.0 {
                // first uninherited timing point
                let f: Vec<&str> = l.split(',').collect();
                if f.len() >= 2 {
                    if let Ok(bl) = f[1].trim().parse::<f64>() {
                        if bl > 0.0 {
                            m.bpm = (60_000.0 / bl * 100.0).round() / 100.0;
                        }
                    }
                }
                continue;
            }
            let Some((k, v)) = l.split_once(':') else { continue };
            let v = v.trim();
            match k.trim() {
                "Mode" => m.mode = v.parse().unwrap_or(0),
                "Title" => m.title = v.into(),
                "Artist" => m.artist = v.into(),
                "Creator" => m.creator = v.into(),
                "Version" => m.version = v.into(),
                "BeatmapID" => m.beatmap_id = v.parse().ok().filter(|x: &i64| *x > 0),
                "BeatmapSetID" => m.set_id = v.parse().ok().filter(|x: &i64| *x > 0),
                "ApproachRate" => m.ar = v.parse().unwrap_or(-1.0),
                "CircleSize" => m.cs = v.parse().unwrap_or(5.0),
                "OverallDifficulty" => m.od = v.parse().unwrap_or(5.0),
                "HPDrainRate" => m.hp = v.parse().unwrap_or(5.0),
                _ => {}
            }
        }
        if m.ar < 0.0 {
            m.ar = m.od; // old maps: AR = OD
        }
        m
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_osu_meta() {
        let t = "osu file format v14\n[General]\nMode: 0\n[Metadata]\nTitle:Song\nArtist:Band\nCreator:me\nVersion:Insane\nBeatmapID:123\nBeatmapSetID:-1\n[Difficulty]\nHPDrainRate:6\nCircleSize:4\nOverallDifficulty:8\n[TimingPoints]\n100,333.333,4,2,0,60,1,0\n";
        let m = OsuMeta::parse(t);
        assert_eq!((m.title.as_str(), m.version.as_str(), m.beatmap_id, m.set_id), ("Song", "Insane", Some(123), None));
        assert_eq!((m.ar, m.cs, m.od), (8.0, 4.0, 8.0));
        assert!((m.bpm - 180.0).abs() < 0.01);
    }
}
