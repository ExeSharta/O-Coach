//! `.osr` replay parser for osu!stable and osu!lazer legacy-format replays.

use serde::{Deserialize, Serialize};

use crate::binary::BinReader;
use crate::error::{ReadError, Result};
use crate::mods::Mods;
use crate::time::ticks_to_unix_ms;

/// First replay version written by osu!lazer (lazer writes `30000001`+).
pub const LAZER_VERSION_MIN: i32 = 30_000_001;

/// Judgement counts and metadata shared by `.osr` headers and `scores.db`.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ScoreHeader {
    pub mode: u8,
    pub version: i32,
    pub beatmap_md5: String,
    pub player: String,
    pub replay_md5: String,
    pub n300: u16,
    pub n100: u16,
    pub n50: u16,
    pub ngeki: u16,
    pub nkatu: u16,
    pub nmiss: u16,
    pub score: i32,
    pub max_combo: u16,
    pub perfect: bool,
    pub mods: Mods,
    pub played_at_ms: Option<i64>,
    pub online_id: i64,
}

impl ScoreHeader {
    /// osu!standard accuracy in percent (0-100).
    pub fn accuracy(&self) -> f64 {
        let total = u32::from(self.n300) + u32::from(self.n100) + u32::from(self.n50) + u32::from(self.nmiss);
        if total == 0 {
            return 0.0;
        }
        let pts = 300 * u32::from(self.n300) + 100 * u32::from(self.n100) + 50 * u32::from(self.n50);
        f64::from(pts) / f64::from(total * 300) * 100.0
    }

    pub fn is_lazer(&self) -> bool {
        self.version >= LAZER_VERSION_MIN
    }

    /// Stable-style grade from counts and mods.
    pub fn grade(&self) -> &'static str {
        let total = u32::from(self.n300) + u32::from(self.n100) + u32::from(self.n50) + u32::from(self.nmiss);
        if total == 0 {
            return "D";
        }
        let r300 = f64::from(self.n300) / f64::from(total);
        let r50 = f64::from(self.n50) / f64::from(total);
        let silver = self.mods.has(Mods::HD) || self.mods.has(Mods::FL);
        if r300 >= 1.0 {
            if silver {
                "XH"
            } else {
                "X"
            }
        } else if r300 > 0.9 && r50 <= 0.01 && self.nmiss == 0 {
            if silver {
                "SH"
            } else {
                "S"
            }
        } else if (r300 > 0.8 && self.nmiss == 0) || r300 > 0.9 {
            "A"
        } else if (r300 > 0.7 && self.nmiss == 0) || r300 > 0.8 {
            "B"
        } else if r300 > 0.6 {
            "C"
        } else {
            "D"
        }
    }
}

/// Reads the common header fields up to and including `mods`.
pub(crate) fn read_header_head(r: &mut BinReader) -> Result<ScoreHeader> {
    let mode = r.u8("mode")?;
    let version = r.i32("version")?;
    let beatmap_md5 = r.string("beatmap md5")?;
    let player = r.string("player")?;
    let replay_md5 = r.string("replay md5")?;
    let n300 = r.u16("300s")?;
    let n100 = r.u16("100s")?;
    let n50 = r.u16("50s")?;
    let ngeki = r.u16("gekis")?;
    let nkatu = r.u16("katus")?;
    let nmiss = r.u16("misses")?;
    let score = r.i32("score")?;
    let max_combo = r.u16("max combo")?;
    let perfect = r.bool("perfect")?;
    let mods = Mods(r.i32("mods")? as u32);
    Ok(ScoreHeader {
        mode,
        version,
        beatmap_md5,
        player,
        replay_md5,
        n300,
        n100,
        n50,
        ngeki,
        nkatu,
        nmiss,
        score,
        max_combo,
        perfect,
        mods,
        played_at_ms: None,
        online_id: 0,
    })
}

/// Key state bits in a replay frame.
pub mod keys {
    pub const M1: u8 = 1;
    pub const M2: u8 = 2;
    pub const K1: u8 = 4;
    pub const K2: u8 = 8;
    pub const SMOKE: u8 = 16;
}

/// One cursor frame. `time_ms` is absolute map time (not a delta).
#[derive(Copy, Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Frame {
    pub time_ms: f64,
    pub x: f32,
    pub y: f32,
    pub keys: u8,
}

impl Frame {
    /// The four gameplay buttons, as a 4-bit mask (M1, M2, K1, K2).
    /// In stable, K1 also sets M1 and K2 also sets M2; this normalises that so
    /// each physical key is one bit.
    pub fn buttons(&self) -> u8 {
        let k1 = self.keys & keys::K1 != 0;
        let k2 = self.keys & keys::K2 != 0;
        let m1 = self.keys & keys::M1 != 0 && !k1;
        let m2 = self.keys & keys::M2 != 0 && !k2;
        (m1 as u8) | (m2 as u8) << 1 | (k1 as u8) << 2 | (k2 as u8) << 3
    }
}

/// Extra data lazer appends after the legacy fields.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct LazerExtras {
    /// Raw JSON as written by lazer (`LegacyReplaySoloScoreInfo`): mods,
    /// statistics, maximum statistics, client version, ...
    pub json: Option<serde_json::Value>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Replay {
    pub header: ScoreHeader,
    pub frames: Vec<Frame>,
    pub rng_seed: Option<i32>,
    pub lazer: Option<LazerExtras>,
}

/// Parses a whole `.osr` file. `with_frames = false` skips decompression,
/// which is much faster when only the header is needed (library scans).
pub fn parse(bytes: &[u8], with_frames: bool) -> Result<Replay> {
    let mut r = BinReader::new(bytes);
    let mut header = read_header_head(&mut r)?;
    let _life_bar = r.string("life bar")?;
    header.played_at_ms = ticks_to_unix_ms(r.i64("timestamp")?);
    let len_at = r.position();
    let compressed_len = r.i32("replay length")?;
    if compressed_len < 0 {
        return Err(ReadError::Malformed { what: "replay length", offset: len_at, detail: compressed_len.to_string() });
    }
    let compressed = r.take(compressed_len as usize, "replay data")?;
    header.online_id = if r.remaining() >= 8 {
        r.i64("online score id")?
    } else if r.remaining() >= 4 {
        i64::from(r.i32("online score id (old)")?)
    } else {
        0
    };
    if header.mods.has(Mods::TARGET) && r.remaining() >= 8 {
        let _target_acc = r.f64("target practice accuracy")?;
    }
    let lazer = if header.is_lazer() && r.remaining() >= 4 {
        let n = r.i32("lazer data length")?;
        let data = if n > 0 && (n as usize) <= r.remaining() { Some(r.take(n as usize, "lazer data")?) } else { None };
        let json = data.and_then(|d| lzma_decompress(d).ok()).and_then(|raw| serde_json::from_slice(&raw).ok());
        Some(LazerExtras { json })
    } else {
        None
    };

    let (frames, rng_seed) = if with_frames && !compressed.is_empty() {
        let raw = lzma_decompress(compressed)?;
        parse_frames(&raw)?
    } else {
        (Vec::new(), None)
    };
    Ok(Replay { header, frames, rng_seed, lazer })
}

fn lzma_decompress(data: &[u8]) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    lzma_rs::lzma_decompress(&mut std::io::BufReader::new(data), &mut out).map_err(|e| ReadError::Lzma(e.to_string()))?;
    Ok(out)
}

/// Parses the decompressed `w|x|y|z,` frame text into absolute-time frames.
pub fn parse_frames(raw: &[u8]) -> Result<(Vec<Frame>, Option<i32>)> {
    let text = String::from_utf8_lossy(raw);
    let mut frames = Vec::with_capacity(text.len() / 16);
    let mut time = 0.0f64;
    let mut seed = None;
    for (i, part) in text.split(',').enumerate() {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        let mut it = part.split('|');
        let (Some(w), Some(x), Some(y), Some(z)) = (it.next(), it.next(), it.next(), it.next()) else {
            return Err(ReadError::Malformed { what: "replay frame", offset: i, detail: part.chars().take(40).collect() });
        };
        let bad = |what: &str| ReadError::Malformed { what: "replay frame", offset: i, detail: format!("bad {what} in {part:.40}") };
        let w: f64 = w.parse().map_err(|_| bad("time"))?;
        if w == -12345.0 {
            seed = z.parse::<i32>().ok();
            continue;
        }
        let x: f32 = x.parse().map_err(|_| bad("x"))?;
        let y: f32 = y.parse().map_err(|_| bad("y"))?;
        let z: f64 = z.parse().map_err(|_| bad("keys"))?;
        time += w;
        // The first frames of stable replays are bookkeeping (w = 0 at 256,-500
        // and w = -1); keep them out of gameplay.
        if i < 2 && (w <= 0.0 || (x == 256.0 && y == -500.0)) {
            continue;
        }
        frames.push(Frame { time_ms: time, x, y, keys: z as u8 });
    }
    Ok((frames, seed))
}

#[cfg(any(test, feature = "fixtures"))]
#[doc(hidden)]
pub mod fixture {
    use crate::binary::test_writer::BinWriter;

    pub fn lzma(raw: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        lzma_rs::lzma_compress(&mut std::io::BufReader::new(raw), &mut out).unwrap();
        out
    }

    pub fn write_header(w: &mut BinWriter, version: i32, counts: [i16; 6], mods: i32) {
        w.u8(0).i32(version).string("mapmd5").string("Player").string("replaymd5");
        for c in counts {
            w.i16(c);
        }
        w.i32(1_000_000).i16(500).bool(false).i32(mods);
    }

    /// A full replay for a given map, with Windows-ticks `played_ticks`.
    pub fn write_osr_for(
        map_md5: &str,
        replay_md5: &str,
        frames_text: &str,
        counts: [i16; 6],
        combo: i16,
        mods: i32,
        played_ticks: i64,
    ) -> Vec<u8> {
        let mut w = BinWriter::default();
        w.u8(0).i32(20210520).string(map_md5).string("Player").string(replay_md5);
        for c in counts {
            w.i16(c);
        }
        w.i32(1_000_000).i16(combo).bool(true).i32(mods);
        let data = lzma(frames_text.as_bytes());
        w.string("").i64(played_ticks).i32(data.len() as i32).bytes(&data).i64(4242);
        w.0
    }

    pub fn write_osr(frames_text: &str, counts: [i16; 6], mods: i32) -> Vec<u8> {
        let mut w = BinWriter::default();
        write_header(&mut w, 20210520, counts, mods);
        let data = lzma(frames_text.as_bytes());
        w.string("").i64(637_450_560_000_000_000).i32(data.len() as i32).bytes(&data).i64(4242);
        w.0
    }
}

/// Reads just the start of a replay: the score header, plus the play time
/// when the prefix is long enough to reach it (after the life-bar graph).
/// Enough to index thousands of replays cheaply.
pub fn peek_header(bytes: &[u8]) -> Result<ScoreHeader> {
    let mut r = BinReader::new(bytes);
    let mut h = read_header_head(&mut r)?;
    if r.string("life bar").is_ok() {
        if let Ok(t) = r.i64("timestamp") {
            h.played_at_ms = ticks_to_unix_ms(t);
        }
    }
    Ok(h)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_header_and_frames() {
        let text = "0|256|-500|0,-1|256|-500|0,10|100|100|0,16|110|100|5,16|120|100|0,-12345|0|0|777,";
        let bytes = fixture::write_osr(text, [90, 8, 1, 0, 0, 1], (Mods::HD | Mods::DT) as i32);
        let rep = parse(&bytes, true).unwrap();
        assert_eq!(rep.header.n300, 90);
        assert_eq!(rep.header.nmiss, 1);
        assert_eq!(rep.header.online_id, 4242);
        assert_eq!(rep.header.played_at_ms, Some(1_609_459_200_000));
        assert_eq!(rep.rng_seed, Some(777));
        assert_eq!(rep.frames.len(), 3);
        assert_eq!(rep.frames[0].time_ms, 9.0);
        assert_eq!(rep.frames[1].buttons(), 0b0100);
        assert_eq!(rep.frames[2].time_ms, 41.0);
        assert!((rep.header.accuracy() - 92.83).abs() < 0.01);
        assert_eq!(rep.header.grade(), "B");
        let head_only = parse(&bytes, false).unwrap();
        assert!(head_only.frames.is_empty());
    }

    #[test]
    fn grades() {
        let mut h = parse(&fixture::write_osr("", [100, 0, 0, 0, 0, 0], 8), false).unwrap().header;
        assert_eq!(h.grade(), "XH");
        h.n100 = 5;
        assert_eq!(h.grade(), "SH");
        h.nmiss = 1;
        assert_eq!(h.grade(), "A");
    }

    #[test]
    fn rejects_truncated() {
        let bytes = fixture::write_osr("1|2|3|0,", [1, 0, 0, 0, 0, 0], 0);
        assert!(parse(&bytes[..bytes.len() - 20], true).is_err());
    }
}
