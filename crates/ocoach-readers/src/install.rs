//! Finding osu!stable and osu!lazer installs. Read-only: we only look.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Copy, Clone, Debug, Serialize, Deserialize, PartialEq, Eq, Hash, ts_rs::TS)]
#[serde(rename_all = "lowercase")]
pub enum Client {
    Stable,
    Lazer,
}

impl Client {
    pub fn as_str(self) -> &'static str {
        match self {
            Client::Stable => "stable",
            Client::Lazer => "lazer",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "stable" => Some(Client::Stable),
            "lazer" => Some(Client::Lazer),
            _ => None,
        }
    }
}

/// Paths inside a stable install.
#[derive(Clone, Debug)]
pub struct StablePaths {
    pub root: PathBuf,
}

impl StablePaths {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }
    pub fn osu_db(&self) -> PathBuf {
        self.root.join("osu!.db")
    }
    pub fn scores_db(&self) -> PathBuf {
        self.root.join("scores.db")
    }
    pub fn collection_db(&self) -> PathBuf {
        self.root.join("collection.db")
    }
    /// Songs folder; honours `BeatmapDirectory` in the user's cfg if set.
    pub fn songs(&self) -> PathBuf {
        self.cfg_value("BeatmapDirectory")
            .map(|v| {
                let p = PathBuf::from(v);
                if p.is_absolute() {
                    p
                } else {
                    self.root.join(p)
                }
            })
            .unwrap_or_else(|| self.root.join("Songs"))
    }
    /// Auto-saved replays of passes.
    pub fn data_r(&self) -> PathBuf {
        self.root.join("Data").join("r")
    }
    /// Replays exported with F2.
    pub fn replays(&self) -> PathBuf {
        self.root.join("Replays")
    }
    pub fn exe(&self) -> PathBuf {
        self.root.join("osu!.exe")
    }
    pub fn is_valid(&self) -> bool {
        self.osu_db().is_file()
    }

    /// Reads a value from `osu!.<user>.cfg` (plain text, read-only).
    pub fn cfg_value(&self, key: &str) -> Option<String> {
        let entries = std::fs::read_dir(&self.root).ok()?;
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if name.starts_with("osu!.") && name.ends_with(".cfg") && name != "osu!.cfg" {
                let text = crate::safe_fs::read_all(&e.path()).ok()?;
                let text = String::from_utf8_lossy(&text);
                for line in text.lines() {
                    if let Some((k, v)) = line.split_once('=') {
                        if k.trim() == key {
                            let v = v.trim();
                            if !v.is_empty() {
                                return Some(v.to_string());
                            }
                        }
                    }
                }
            }
        }
        None
    }
}

/// Paths inside a lazer data folder.
#[derive(Clone, Debug)]
pub struct LazerPaths {
    pub root: PathBuf,
}

impl LazerPaths {
    /// `root` is the data folder; if it holds a `storage.ini` pointing
    /// elsewhere, that location is used.
    pub fn new(root: impl Into<PathBuf>) -> Self {
        let root = root.into();
        let moved = read_storage_ini(&root);
        Self { root: moved.unwrap_or(root) }
    }
    pub fn realm(&self) -> PathBuf {
        self.root.join("client.realm")
    }
    /// Files are stored as `files/<h0>/<h0h1>/<hash>`.
    pub fn file_by_hash(&self, sha256: &str) -> Option<PathBuf> {
        if sha256.len() < 2 || !sha256.chars().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        Some(self.root.join("files").join(&sha256[..1]).join(&sha256[..2]).join(sha256))
    }
    pub fn is_valid(&self) -> bool {
        self.realm().is_file()
    }
}

fn read_storage_ini(root: &Path) -> Option<PathBuf> {
    let text = std::fs::read_to_string(root.join("storage.ini")).ok()?;
    for line in text.lines() {
        if let Some((k, v)) = line.split_once('=') {
            if k.trim().eq_ignore_ascii_case("FullPath") {
                let p = PathBuf::from(v.trim());
                if p.join("client.realm").is_file() {
                    return Some(p);
                }
            }
        }
    }
    None
}

/// Default install guesses, best first. Only paths that exist are returned.
pub fn detect_stable() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        out.push(PathBuf::from(local).join("osu!"));
    }
    #[cfg(windows)]
    if let Some(p) = stable_from_registry() {
        out.insert(0, p);
    }
    for drive in ["C:", "D:", "E:"] {
        out.push(PathBuf::from(format!("{drive}\\osu!")));
        out.push(PathBuf::from(format!("{drive}\\Program Files\\osu!")));
        out.push(PathBuf::from(format!("{drive}\\Games\\osu!")));
    }
    if let Some(home) = std::env::var_os("HOME") {
        out.push(PathBuf::from(&home).join(".local/share/osu-wine/osu!"));
        out.push(PathBuf::from(home).join("osu!"));
    }
    dedup_existing(out, |p| StablePaths::new(p).is_valid())
}

pub fn detect_lazer() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(appdata) = std::env::var_os("APPDATA") {
        out.push(PathBuf::from(appdata).join("osu"));
    }
    if let Some(home) = std::env::var_os("HOME") {
        out.push(PathBuf::from(&home).join(".local/share/osu"));
        out.push(PathBuf::from(home).join("Library/Application Support/osu"));
    }
    dedup_existing(out, |p| LazerPaths::new(p).is_valid()).into_iter().map(|p| LazerPaths::new(p).root).collect()
}

/// Lazer's executable, used only to hand an `.osz` over for import.
pub fn lazer_exe() -> Option<PathBuf> {
    let local = std::env::var_os("LOCALAPPDATA")?;
    let p = PathBuf::from(local).join("osulazer").join("current").join("osu!.exe");
    p.is_file().then_some(p)
}

fn dedup_existing(paths: Vec<PathBuf>, valid: impl Fn(&Path) -> bool) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    for p in paths {
        if valid(&p) && !out.iter().any(|q| q == &p) {
            out.push(p);
        }
    }
    out
}

#[cfg(windows)]
fn stable_from_registry() -> Option<PathBuf> {
    use winreg::enums::HKEY_CLASSES_ROOT;
    // `osu\shell\open\command` = "C:\...\osu!.exe" "%1"
    let key = winreg::RegKey::predef(HKEY_CLASSES_ROOT).open_subkey("osu\\shell\\open\\command").ok()?;
    let cmd: String = key.get_value("").ok()?;
    let exe = cmd.trim().trim_start_matches('"').split('"').next()?.to_string();
    PathBuf::from(exe).parent().map(Path::to_path_buf)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lazer_hash_paths() {
        let l = LazerPaths { root: PathBuf::from("/data") };
        let p = l.file_by_hash("abcdef").unwrap();
        assert_eq!(p, PathBuf::from("/data/files/a/ab/abcdef"));
        assert!(l.file_by_hash("../etc").is_none());
    }

    #[test]
    fn stable_cfg_songs_override() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("osu!.Player.cfg"), "BeatmapDirectory = D:\\Maps\nVolume = 50\n").unwrap();
        let s = StablePaths::new(d.path());
        assert_eq!(s.cfg_value("Volume").as_deref(), Some("50"));
        assert!(s.songs().to_string_lossy().contains("Maps"));
    }
}
