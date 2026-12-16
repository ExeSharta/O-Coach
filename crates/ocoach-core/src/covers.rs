//! Map backgrounds as small local thumbnails. We never hotlink the osu!
//! website; covers come from the files already on disk and are cached in
//! the O!Coach cache folder.

use std::path::{Component, Path, PathBuf};

use image::imageops::FilterType;
use ocoach_readers::safe_fs;
use ocoach_store::rusqlite::OptionalExtension;

use crate::contract::*;
use crate::Core;

pub const SMALL: (u32, u32) = (300, 110);
pub const LARGE: (u32, u32) = (600, 220);

/// The background file name from an `.osu` file's `[Events]` section.
pub fn background_name(osu: &str) -> Option<String> {
    let mut in_events = false;
    for line in osu.lines() {
        let l = line.trim();
        if l.starts_with('[') {
            in_events = l.eq_ignore_ascii_case("[Events]");
            continue;
        }
        if !in_events || l.starts_with("//") {
            continue;
        }
        // `0,0,"bg.jpg",0,0` (also accepts the `Background` alias)
        let mut parts = l.splitn(4, ',');
        let kind = parts.next()?.trim();
        if kind == "0" || kind.eq_ignore_ascii_case("Background") {
            parts.next();
            let name = parts.next()?.trim().trim_matches('"').to_string();
            if !name.is_empty() {
                return Some(name);
            }
        }
    }
    None
}

/// Joins a map-relative name onto its folder, refusing anything that climbs out.
fn safe_join(dir: &Path, rel: &str) -> Option<PathBuf> {
    let rel = Path::new(rel);
    if rel.components().any(|c| !matches!(c, Component::Normal(_))) {
        return None;
    }
    Some(dir.join(rel))
}

impl Core {
    pub fn get_cover(&self, md5: &str) -> AppResult<Cover> {
        if !md5.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(AppError::new(ErrorCode::NotFound, "bad cover key"));
        }
        let dir = self.dirs.cache.join("covers");
        let small = dir.join(format!("{md5}_s.jpg"));
        let large = dir.join(format!("{md5}_l.jpg"));
        if !(small.exists() && large.exists()) {
            let bytes = self.background_bytes(md5)?;
            let img =
                image::load_from_memory(&bytes).map_err(|e| AppError::new(ErrorCode::NotFound, format!("background unreadable: {e}")))?;
            std::fs::create_dir_all(&dir)?;
            for (path, (w, h)) in [(&small, SMALL), (&large, LARGE)] {
                let out = img.resize_to_fill(w, h, FilterType::Triangle).to_rgb8();
                out.save_with_format(path, image::ImageFormat::Jpeg).map_err(|e| AppError::new(ErrorCode::Io, e.to_string()))?;
            }
        }
        Ok(Cover { small: small.to_string_lossy().into(), large: large.to_string_lossy().into() })
    }

    fn background_bytes(&self, md5: &str) -> AppResult<Vec<u8>> {
        let (stable_path, bg_ref): (Option<String>, Option<String>) = self
            .db()
            .conn
            .query_row("SELECT stable_path, bg_ref FROM beatmap WHERE md5 = ?1", [md5], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?
            .ok_or_else(|| AppError::new(ErrorCode::MapNotFound, "map is not in your library"))?;
        if let Some(h) = bg_ref {
            if let Ok(b) = self.read_ref(&format!("lazer:{h}")) {
                return Ok(b);
            }
        }
        if let Some(p) = stable_path {
            let p = PathBuf::from(p);
            let osu = safe_fs::read_all(&p).map_err(|e| AppError::new(ErrorCode::Io, e.to_string()))?;
            let name = background_name(&String::from_utf8_lossy(&osu))
                .ok_or_else(|| AppError::new(ErrorCode::NotFound, "map has no background"))?;
            let bg =
                p.parent().and_then(|d| safe_join(d, &name)).ok_or_else(|| AppError::new(ErrorCode::NotFound, "bad background path"))?;
            return safe_fs::read_all(&bg).map_err(|e| AppError::new(ErrorCode::NotFound, e.to_string()));
        }
        Err(AppError::new(ErrorCode::NotFound, "map has no background"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_background() {
        let osu = "osu file format v14\n[Events]\n//Background and Video events\n0,0,\"bg 1.jpg\",0,0\nVideo,0,\"v.mp4\"\n[TimingPoints]\n";
        assert_eq!(background_name(osu).as_deref(), Some("bg 1.jpg"));
        assert_eq!(background_name("[Events]\n2,100,200\n"), None);
    }

    #[test]
    fn refuses_escape() {
        assert!(safe_join(Path::new("/s"), "../x.jpg").is_none());
        assert!(safe_join(Path::new("/s"), "/etc/x").is_none());
        assert!(safe_join(Path::new("/s"), "sub/x.jpg").is_some());
    }
}
