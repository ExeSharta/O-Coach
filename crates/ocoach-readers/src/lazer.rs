//! osu!lazer library reader.
//!
//! lazer keeps its library in `client.realm`, a Realm database written by a
//! current Realm Core. No maintained pure-Rust reader supports that file
//! format (realm-db-reader only reads format 9.9), so O!Coach:
//!
//! 1. copies `client.realm` into its own cache folder (never touching the
//!    original beyond a shared read), then
//! 2. runs the bundled `lazer-export` helper (C#, official Realm .NET SDK,
//!    dynamic schema) on the copy, which prints the JSON below.
//!
//! The helper only ever sees the copy, so even a Realm schema upgrade it
//! might perform can never reach lazer's real database.

use std::path::{Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};

use crate::error::{ReadError, Result};
use crate::install::LazerPaths;

/// Version of the JSON the helper prints. Bump on breaking changes.
pub const EXPORT_FORMAT: u32 = 1;

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct LazerExport {
    pub format: u32,
    /// Realm schema version of lazer's database, for diagnostics.
    pub schema_version: u64,
    pub beatmaps: Vec<LazerBeatmap>,
    pub scores: Vec<LazerScore>,
    pub collections: Vec<LazerCollection>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct LazerBeatmap {
    pub md5: String,
    /// SHA-256 of the `.osu` file, which is also its name in `files/`.
    pub file_hash: String,
    pub online_id: i64,
    pub set_online_id: i64,
    pub ruleset: String,
    pub title: String,
    pub title_unicode: String,
    pub artist: String,
    pub artist_unicode: String,
    pub creator: String,
    pub difficulty: String,
    pub source: String,
    pub tags: String,
    pub ar: f32,
    pub cs: f32,
    pub od: f32,
    pub hp: f32,
    pub bpm: f64,
    pub length_ms: f64,
    /// lazer `BeatmapOnlineStatus` as an int (-3 none ... 4 loved).
    pub status: i32,
    pub last_played_ms: Option<i64>,
    /// SHA-256 of the background image in `files/`, if any.
    pub background_hash: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct LazerScore {
    pub id: String,
    pub beatmap_md5: String,
    pub ruleset: String,
    pub played_at_ms: i64,
    pub total_score: i64,
    pub accuracy: f64,
    pub max_combo: i32,
    pub rank: String,
    pub pp: Option<f64>,
    pub online_id: i64,
    pub legacy_online_id: i64,
    pub user: String,
    pub mods_json: String,
    pub statistics_json: String,
    /// SHA-256 of the replay file in `files/`, if one was saved.
    pub replay_hash: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct LazerCollection {
    pub name: String,
    pub beatmap_md5s: Vec<String>,
}

/// Judgement counts parsed from lazer's statistics JSON.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct LazerStatistics {
    pub great: u32,
    pub ok: u32,
    pub meh: u32,
    pub miss: u32,
}

impl LazerScore {
    pub fn statistics(&self) -> LazerStatistics {
        let v: serde_json::Value = serde_json::from_str(&self.statistics_json).unwrap_or_default();
        let get = |k: &str| v.get(k).and_then(|x| x.as_u64()).unwrap_or(0) as u32;
        LazerStatistics { great: get("great"), ok: get("ok"), meh: get("meh"), miss: get("miss") }
    }

    /// Legacy mod bits from lazer's mods JSON (`[{"acronym":"HD"}, ...]`).
    pub fn legacy_mods(&self) -> crate::mods::Mods {
        let v: serde_json::Value = serde_json::from_str(&self.mods_json).unwrap_or_default();
        let acr: String = v
            .as_array()
            .map(|a| a.iter().filter_map(|m| m.get("acronym").and_then(|s| s.as_str())).collect::<Vec<_>>().join(""))
            .unwrap_or_default();
        crate::mods::Mods::from_acronyms(&acr)
    }
}

/// Where the helper lives: next to the app executable, or overridden by
/// `OCOACH_LAZER_EXPORT` for development.
pub fn helper_path() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("OCOACH_LAZER_EXPORT") {
        return Some(PathBuf::from(p));
    }
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    for name in ["lazer-export.exe", "lazer-export"] {
        let p = dir.join(name);
        if p.is_file() {
            return Some(p);
        }
        let p = dir.join("helpers").join(name);
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

/// Snapshots `client.realm` into `cache_dir` and exports it through the helper.
pub fn read_library(paths: &LazerPaths, cache_dir: &Path) -> Result<LazerExport> {
    let helper = helper_path().ok_or_else(|| ReadError::Lazer("lazer-export helper not found".into()))?;
    let snapshot_dir = cache_dir.join("lazer-snapshot");
    let copy = crate::safe_fs::snapshot_copy(&paths.realm(), &paths.root, &snapshot_dir)?;
    let out = Command::new(helper).arg(&copy).output().map_err(|e| ReadError::Lazer(format!("could not start helper: {e}")))?;
    if !out.status.success() {
        return Err(ReadError::Lazer(String::from_utf8_lossy(&out.stderr).trim().to_string()));
    }
    parse_export(&out.stdout)
}

pub fn parse_export(json: &[u8]) -> Result<LazerExport> {
    let export: LazerExport = serde_json::from_slice(json).map_err(|e| ReadError::Lazer(format!("bad helper output: {e}")))?;
    if export.format != EXPORT_FORMAT {
        return Err(ReadError::Lazer(format!("helper output format {} does not match expected {EXPORT_FORMAT}", export.format)));
    }
    Ok(export)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_helper_output() {
        let json = br#"{"format":1,"schema_version":48,
          "beatmaps":[{"md5":"m","file_hash":"h","online_id":1,"set_online_id":2,"ruleset":"osu",
            "title":"T","title_unicode":"","artist":"A","artist_unicode":"","creator":"C","difficulty":"D",
            "source":"","tags":"","ar":9,"cs":4,"od":8,"hp":5,"bpm":180,"length_ms":90000,"status":1,
            "last_played_ms":null,"background_hash":null}],
          "scores":[{"id":"x","beatmap_md5":"m","ruleset":"osu","played_at_ms":1,"total_score":1,"accuracy":0.98,
            "max_combo":10,"rank":"S","pp":null,"online_id":-1,"legacy_online_id":-1,"user":"Player",
            "mods_json":"[{\"acronym\":\"HD\"},{\"acronym\":\"DT\",\"settings\":{\"speed_change\":1.5}}]",
            "statistics_json":"{\"great\":100,\"ok\":3,\"miss\":1}","replay_hash":"r"}],
          "collections":[{"name":"c","beatmap_md5s":["m"]}]}"#;
        let e = parse_export(json).unwrap();
        assert_eq!(e.beatmaps[0].bpm, 180.0);
        let s = &e.scores[0];
        assert_eq!(s.statistics(), LazerStatistics { great: 100, ok: 3, meh: 0, miss: 1 });
        let m = s.legacy_mods();
        assert!(m.has(crate::mods::Mods::HD) && m.has(crate::mods::Mods::DT));
    }

    #[test]
    fn rejects_wrong_format() {
        assert!(parse_export(br#"{"format":99,"schema_version":1,"beatmaps":[],"scores":[],"collections":[]}"#).is_err());
    }
}
