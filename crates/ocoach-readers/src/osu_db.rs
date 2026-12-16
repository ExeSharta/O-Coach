//! osu!stable `osu!.db` reader.
//!
//! Handles the 2014 (20140609), 2019 (20191106) and 2025 (20250107) format
//! changes. Star ratings stored in the file are skipped: O!Coach recomputes
//! them with rosu-pp so stable and lazer maps share one scale.

use serde::{Deserialize, Serialize};

use crate::binary::BinReader;
use crate::error::{ReadError, Result};
use crate::time::ticks_to_unix_ms;

pub const V_FLOAT_DIFF: i32 = 20140609;
pub const V_NO_ENTRY_SIZE: i32 = 20191106;
pub const V_FLOAT_STARS: i32 = 20250107;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct OsuDb {
    pub version: i32,
    pub folder_count: i32,
    pub player_name: String,
    pub beatmaps: Vec<StableBeatmap>,
}

#[derive(Copy, Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum RankedStatus {
    Unknown,
    Unsubmitted,
    Pending,
    Ranked,
    Approved,
    Qualified,
    Loved,
}

impl RankedStatus {
    fn from_byte(b: u8) -> Self {
        match b {
            1 => Self::Unsubmitted,
            2 => Self::Pending,
            4 => Self::Ranked,
            5 => Self::Approved,
            6 => Self::Qualified,
            7 => Self::Loved,
            _ => Self::Unknown,
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Unknown => "unknown",
            Self::Unsubmitted => "unsubmitted",
            Self::Pending => "pending",
            Self::Ranked => "ranked",
            Self::Approved => "approved",
            Self::Qualified => "qualified",
            Self::Loved => "loved",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct TimingPoint {
    /// Beat length in ms for uninherited points, negative SV value for inherited.
    pub bpm_or_sv: f64,
    pub offset_ms: f64,
    pub uninherited: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct StableBeatmap {
    pub artist: String,
    pub artist_unicode: String,
    pub title: String,
    pub title_unicode: String,
    pub creator: String,
    pub difficulty: String,
    pub audio_file: String,
    pub md5: String,
    pub osu_file: String,
    pub status: RankedStatus,
    pub circles: u16,
    pub sliders: u16,
    pub spinners: u16,
    pub last_modified_ms: Option<i64>,
    pub ar: f32,
    pub cs: f32,
    pub hp: f32,
    pub od: f32,
    pub slider_velocity: f64,
    pub drain_time_s: i32,
    pub total_time_ms: i32,
    pub preview_time_ms: i32,
    pub timing_points: Vec<TimingPoint>,
    pub beatmap_id: i32,
    pub set_id: i32,
    /// Local best grade in osu!standard (0 = XH ... 9 = none) as stored by stable.
    pub grade_std: u8,
    pub local_offset: i16,
    pub stack_leniency: f32,
    /// 0 = osu!standard. Other modes are kept so callers can filter them out.
    pub mode: u8,
    pub source: String,
    pub tags: String,
    pub online_offset: i16,
    pub unplayed: bool,
    pub last_played_ms: Option<i64>,
    pub folder: String,
}

impl StableBeatmap {
    /// Main BPM: the most common uninherited beat length weighted by duration.
    pub fn main_bpm(&self) -> Option<f64> {
        let reds: Vec<&TimingPoint> = self.timing_points.iter().filter(|t| t.uninherited && t.bpm_or_sv > 0.0).collect();
        if reds.is_empty() {
            return None;
        }
        let end = f64::from(self.total_time_ms.max(1));
        let mut best: Option<(f64, f64)> = None; // (beat_len, duration)
        let mut durations: Vec<(f64, f64)> = Vec::new();
        for (i, t) in reds.iter().enumerate() {
            let next = reds.get(i + 1).map(|n| n.offset_ms).unwrap_or(end);
            let dur = (next - t.offset_ms).max(0.0);
            match durations.iter_mut().find(|(bl, _)| (bl - t.bpm_or_sv).abs() < 1e-3) {
                Some(entry) => entry.1 += dur,
                None => durations.push((t.bpm_or_sv, dur)),
            }
        }
        for d in durations {
            if best.map_or(true, |b| d.1 > b.1) {
                best = Some(d);
            }
        }
        best.map(|(bl, _)| 60_000.0 / bl)
    }
}

/// Parses `osu!.db` bytes.
pub fn parse(bytes: &[u8]) -> Result<OsuDb> {
    let mut r = BinReader::new(bytes);
    let version = r.i32("osu!.db version")?;
    if !(20_000_000..=30_000_000).contains(&version) {
        return Err(ReadError::UnsupportedVersion { what: "osu!.db", version: version.into() });
    }
    let folder_count = r.i32("folder count")?;
    let _unlocked = r.bool("account unlocked")?;
    let _unlock_date = r.i64("unlock date")?;
    let player_name = r.string("player name")?;
    let n = r.count("beatmap count", 60)?;
    let mut beatmaps = Vec::with_capacity(n);
    for _ in 0..n {
        beatmaps.push(read_beatmap(&mut r, version)?);
    }
    // A trailing Int (user permissions) follows; we don't need it.
    Ok(OsuDb { version, folder_count, player_name, beatmaps })
}

fn read_beatmap(r: &mut BinReader, version: i32) -> Result<StableBeatmap> {
    if version < V_NO_ENTRY_SIZE {
        let _entry_size = r.i32("entry size")?;
    }
    let artist = r.string("artist")?;
    let artist_unicode = r.string("artist unicode")?;
    let title = r.string("title")?;
    let title_unicode = r.string("title unicode")?;
    let creator = r.string("creator")?;
    let difficulty = r.string("difficulty")?;
    let audio_file = r.string("audio file")?;
    let md5 = r.string("md5")?;
    let osu_file = r.string(".osu file name")?;
    let status = RankedStatus::from_byte(r.u8("ranked status")?);
    let circles = r.u16("circles")?;
    let sliders = r.u16("sliders")?;
    let spinners = r.u16("spinners")?;
    let last_modified_ms = ticks_to_unix_ms(r.i64("last modified")?);
    let (ar, cs, hp, od) = if version < V_FLOAT_DIFF {
        (f32::from(r.u8("ar")?), f32::from(r.u8("cs")?), f32::from(r.u8("hp")?), f32::from(r.u8("od")?))
    } else {
        (r.f32("ar")?, r.f32("cs")?, r.f32("hp")?, r.f32("od")?)
    };
    let slider_velocity = r.f64("slider velocity")?;
    if version >= V_FLOAT_DIFF {
        // Four star-rating caches (std, taiko, ctb, mania). Skipped.
        for _ in 0..4 {
            let pairs = r.count("star rating pairs", 10)?;
            for _ in 0..pairs {
                let at = r.position();
                let t0 = r.u8("star pair marker")?;
                if t0 != 0x08 {
                    return Err(ReadError::Malformed { what: "star pair", offset: at, detail: format!("marker 0x{t0:02x}") });
                }
                let _mods = r.i32("star pair mods")?;
                let t1 = r.u8("star pair value marker")?;
                match t1 {
                    0x0d => {
                        r.f64("star rating")?;
                    }
                    0x0c => {
                        r.f32("star rating")?;
                    }
                    other => {
                        return Err(ReadError::Malformed { what: "star pair", offset: at, detail: format!("value marker 0x{other:02x}") })
                    }
                }
            }
        }
    }
    let drain_time_s = r.i32("drain time")?;
    let total_time_ms = r.i32("total time")?;
    let preview_time_ms = r.i32("preview time")?;
    let tp_count = r.count("timing point count", 17)?;
    let mut timing_points = Vec::with_capacity(tp_count);
    for _ in 0..tp_count {
        timing_points.push(TimingPoint {
            bpm_or_sv: r.f64("timing bpm")?,
            offset_ms: r.f64("timing offset")?,
            uninherited: r.bool("timing uninherited")?,
        });
    }
    let beatmap_id = r.i32("beatmap id")?;
    let set_id = r.i32("set id")?;
    let _thread_id = r.i32("thread id")?;
    let grade_std = r.u8("grade std")?;
    let _grade_taiko = r.u8("grade taiko")?;
    let _grade_ctb = r.u8("grade ctb")?;
    let _grade_mania = r.u8("grade mania")?;
    let local_offset = r.i16("local offset")?;
    let stack_leniency = r.f32("stack leniency")?;
    let mode = r.u8("mode")?;
    let source = r.string("source")?;
    let tags = r.string("tags")?;
    let online_offset = r.i16("online offset")?;
    let _title_font = r.string("title font")?;
    let unplayed = r.bool("unplayed")?;
    let last_played_ms = ticks_to_unix_ms(r.i64("last played")?);
    let _osz2 = r.bool("is osz2")?;
    let folder = r.string("folder")?;
    let _last_checked = r.i64("last checked online")?;
    r.skip(5, "ignore/disable flags")?;
    if version < V_FLOAT_DIFF {
        r.skip(2, "unknown short")?;
    }
    let _last_mod_time = r.i32("last modification time")?;
    let _mania_scroll = r.u8("mania scroll speed")?;
    Ok(StableBeatmap {
        artist,
        artist_unicode,
        title,
        title_unicode,
        creator,
        difficulty,
        audio_file,
        md5,
        osu_file,
        status,
        circles,
        sliders,
        spinners,
        last_modified_ms,
        ar,
        cs,
        hp,
        od,
        slider_velocity,
        drain_time_s,
        total_time_ms,
        preview_time_ms,
        timing_points,
        beatmap_id,
        set_id,
        grade_std,
        local_offset,
        stack_leniency,
        mode,
        source,
        tags,
        online_offset,
        unplayed,
        last_played_ms,
        folder,
    })
}

#[cfg(any(test, feature = "fixtures"))]
#[doc(hidden)]
pub mod fixture {
    use crate::binary::test_writer::BinWriter;

    /// Builds one beatmap entry the way osu!stable writes it for `version`.
    pub fn write_beatmap(w: &mut BinWriter, version: i32, md5: &str, mode: u8) {
        let mut body = BinWriter::default();
        body.string("Artist")
            .string("")
            .string("Title")
            .string("")
            .string("Mapper")
            .string("Insane")
            .string("audio.mp3")
            .string(md5)
            .string("map.osu")
            .u8(4)
            .i16(100)
            .i16(50)
            .i16(2)
            .i64(637_450_560_000_000_000);
        if version < super::V_FLOAT_DIFF {
            body.u8(9).u8(4).u8(6).u8(8);
        } else {
            body.f32(9.3).f32(4.0).f32(6.0).f32(8.5);
        }
        body.f64(1.4);
        if version >= super::V_FLOAT_DIFF {
            for _ in 0..4 {
                body.i32(1).u8(0x08).i32(0);
                if version >= super::V_FLOAT_STARS {
                    body.u8(0x0c).f32(5.5);
                } else {
                    body.u8(0x0d).f64(5.5);
                }
            }
        }
        body.i32(120)
            .i32(125_000)
            .i32(40_000)
            .i32(2)
            .f64(333.333)
            .f64(1000.0)
            .bool(true)
            .f64(-50.0)
            .f64(5000.0)
            .bool(false)
            .i32(123)
            .i32(456)
            .i32(0)
            .u8(9)
            .u8(9)
            .u8(9)
            .u8(9)
            .i16(0)
            .f32(0.7)
            .u8(mode)
            .string("")
            .string("tag1 tag2")
            .i16(0)
            .string("")
            .bool(false)
            .i64(0)
            .bool(false)
            .string("456 Artist - Title")
            .i64(0)
            .bytes(&[0, 0, 0, 0, 0]);
        if version < super::V_FLOAT_DIFF {
            body.i16(0);
        }
        body.i32(0).u8(0);
        if version < super::V_NO_ENTRY_SIZE {
            w.i32(body.0.len() as i32);
        }
        w.bytes(&body.0);
    }

    pub fn write_db(version: i32, maps: &[(&str, u8)]) -> Vec<u8> {
        let mut w = BinWriter::default();
        w.i32(version).i32(1).bool(true).i64(0).string("Player").i32(maps.len() as i32);
        for (md5, mode) in maps {
            write_beatmap(&mut w, version, md5, *mode);
        }
        w.i32(0);
        w.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_every_format_generation() {
        for version in [20130101, 20150203, 20191106, 20211103, 20250107, 20250501] {
            let bytes = fixture::write_db(version, &[("aaa", 0), ("bbb", 3)]);
            let db = parse(&bytes).unwrap_or_else(|e| panic!("version {version}: {e}"));
            assert_eq!(db.beatmaps.len(), 2, "version {version}");
            let m = &db.beatmaps[0];
            assert_eq!(m.md5, "aaa");
            assert_eq!(m.set_id, 456);
            assert_eq!(m.mode, 0);
            assert_eq!(db.beatmaps[1].mode, 3);
            assert_eq!(m.status, RankedStatus::Ranked);
            assert!((m.main_bpm().unwrap() - 180.0).abs() < 0.01);
            assert_eq!(m.folder, "456 Artist - Title");
        }
    }

    #[test]
    fn rejects_garbage() {
        assert!(parse(&[1, 2, 3, 4, 5]).is_err());
        assert!(parse(&[]).is_err());
    }
}
