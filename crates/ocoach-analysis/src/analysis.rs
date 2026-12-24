//! The full post-play analysis.

use ocoach_readers::mods::Mods;
use ocoach_readers::osr::Replay;
use serde::{Deserialize, Serialize};

use crate::heatmap::{self, AimPoint};
use crate::judge::{self, Cause, HitEvent, JudgeConfig, Judgement};
use crate::map::{self, ObjectKind};
use crate::patterns::{self, MapTag, Pattern, PatternSection};
use crate::pp::{MapAttrs, PlayPp, PpMap, StrainSeries};
use crate::stats;

/// Bumped whenever the analysis output changes, so stored analyses rerun.
pub const ENGINE_VERSION: u32 = 2;

#[derive(Debug, thiserror::Error)]
pub enum AnalysisError {
    #[error(transparent)]
    Map(#[from] map::MapError),
    #[error(transparent)]
    Pp(#[from] crate::pp::PpError),
    #[error("this replay is not osu!standard")]
    NotStandard,
    #[error("the replay has no cursor data")]
    NoFrames,
}

#[derive(Clone, Debug)]
pub struct AnalysisOptions {
    pub max_heatmap_points: usize,
}

impl Default for AnalysisOptions {
    fn default() -> Self {
        Self { max_heatmap_points: 2000 }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, ts_rs::TS)]
pub struct Counts {
    pub n300: u32,
    pub n100: u32,
    pub n50: u32,
    pub miss: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
pub enum MistakeKind {
    Miss,
    #[serde(rename = "100")]
    Hundred,
    #[serde(rename = "50")]
    Fifty,
    SliderBreak,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, ts_rs::TS)]
pub struct Mistake {
    pub object_index: u32,
    pub time_ms: f64,
    pub kind: MistakeKind,
    pub offset_ms: Option<f64>,
    pub cause: Option<Cause>,
    pub pattern: Pattern,
    pub jump_px: f64,
    pub cursor_speed: Option<f64>,
    pub local_ur: Option<f64>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, ts_rs::TS)]
pub struct ObjectResult {
    pub object_index: u32,
    pub kind: ObjectKind,
    pub time_ms: f64,
    pub x: f32,
    pub y: f32,
    pub judgement: Judgement,
    pub offset_ms: Option<f64>,
    pub cause: Option<Cause>,
    pub slider_break: bool,
    pub pattern: Pattern,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, ts_rs::TS)]
pub struct Analysis {
    pub engine_version: u32,
    pub mods: String,
    pub rate: f64,
    pub lazer: bool,
    /// Unstable rate as osu! shows it (map-time offsets).
    pub ur: Option<f64>,
    /// UR divided by the playback rate ("converted" UR, comparable across DT/HT).
    pub ur_converted: Option<f64>,
    pub mean_offset_ms: Option<f64>,
    pub hit_error_histogram: stats::Histogram,
    /// Counts from the game itself (replay header).
    pub counts: Counts,
    /// Counts O!Coach's judge reconstructed.
    pub judged_counts: Counts,
    /// True when the reconstruction matches the game's counts exactly.
    pub judged_match: bool,
    pub slider_breaks: u32,
    pub mistakes: Vec<Mistake>,
    pub objects: Vec<ObjectResult>,
    pub cause_summary: Vec<(Cause, u32)>,
    pub pattern_mistakes: Vec<(Pattern, u32)>,
    pub aim_points: Vec<AimPoint>,
    pub heatmap: heatmap::Heatmap,
    pub map: MapAttrs,
    pub pp: PlayPp,
    pub strains: StrainSeries,
    pub tags: Vec<MapTag>,
    pub sections: Vec<PatternSection>,
    pub grade: String,
    pub accuracy: f64,
    pub max_combo: u32,
}

/// Analyses a parsed replay (with frames) against its `.osu` bytes.
pub fn analyze(replay: &Replay, osu_bytes: &[u8], opts: &AnalysisOptions) -> Result<Analysis, AnalysisError> {
    let h = &replay.header;
    if h.mode != 0 {
        return Err(AnalysisError::NotStandard);
    }
    if replay.frames.is_empty() {
        return Err(AnalysisError::NoFrames);
    }
    let mods = h.mods;
    let prepared = map::prepare(osu_bytes, mods)?;
    let lazer = h.is_lazer();
    let events = judge::judge(&prepared, &replay.frames, &JudgeConfig { lazer });
    let labels = patterns::label_objects(&prepared);

    let offsets: Vec<f64> = events
        .iter()
        .filter(|e| e.kind != ObjectKind::Spinner && e.judgement != Judgement::Miss || (e.kind == ObjectKind::Slider && e.offset.is_some()))
        .filter_map(|e| e.offset)
        .collect();
    let ur = stats::unstable_rate(&offsets);
    let rate = mods.clock_rate();
    let mean = stats::mean_std(&offsets).map(|(m, _)| m);
    let w50 = prepared.difficulty.hit_windows().w50;
    let hist = stats::histogram(&offsets, w50.ceil(), 2.0);
    let per_obj_offsets: Vec<Option<f64>> = events.iter().map(|e| e.offset).collect();
    let local = stats::local_ur(&per_obj_offsets, 10);

    let judged_counts = count(&events);
    let counts = Counts { n300: h.n300.into(), n100: h.n100.into(), n50: h.n50.into(), miss: h.nmiss.into() };
    let judged_match = judged_counts == counts;

    let mut mistakes = Vec::new();
    for (i, e) in events.iter().enumerate() {
        let kind = match (e.judgement, e.slider_break) {
            (Judgement::Miss, _) => MistakeKind::Miss,
            (_, true) => MistakeKind::SliderBreak,
            (Judgement::Ok, _) => MistakeKind::Hundred,
            (Judgement::Meh, _) => MistakeKind::Fifty,
            (Judgement::Great, false) => continue,
        };
        mistakes.push(Mistake {
            object_index: e.object_index as u32,
            time_ms: e.time,
            kind,
            offset_ms: e.offset,
            cause: e.cause,
            pattern: labels[i],
            jump_px: e.jump_dist,
            cursor_speed: e.cursor_speed,
            local_ur: local[i],
        });
    }
    let cause_summary = tally(mistakes.iter().filter_map(|m| m.cause));
    let pattern_mistakes =
        tally(mistakes.iter().filter(|m| matches!(m.kind, MistakeKind::Miss | MistakeKind::SliderBreak)).map(|m| m.pattern));

    let aim_points = heatmap::points_from_events(&events, prepared.radius);
    let hm = heatmap::build(&aim_points, 0.0, opts.max_heatmap_points);

    let pp_map = PpMap::from_bytes(osu_bytes)?;
    let attrs = pp_map.attrs(mods).ok_or(AnalysisError::NotStandard)?;
    let pp = pp_map
        .play(mods, lazer, counts.n300, counts.n100, counts.n50, counts.miss, h.max_combo.into())
        .ok_or(AnalysisError::NotStandard)?;
    let strains = pp_map.strains(mods);
    let bpm = 60_000.0 / prepared.objects.first().map(|o| o.beat_len).unwrap_or(500.0) * rate;
    let tags = patterns::tags(&prepared, &labels, bpm);
    let sections = patterns::sections(&prepared, &labels);

    let objects = events
        .iter()
        .zip(&labels)
        .map(|(e, &p)| ObjectResult {
            object_index: e.object_index as u32,
            kind: e.kind,
            time_ms: e.time,
            x: e.pos.x as f32,
            y: e.pos.y as f32,
            judgement: e.judgement,
            offset_ms: e.offset,
            cause: e.cause,
            slider_break: e.slider_break,
            pattern: p,
        })
        .collect();

    Ok(Analysis {
        engine_version: ENGINE_VERSION,
        mods: mods.acronyms(),
        rate,
        lazer,
        ur,
        ur_converted: ur.map(|u| u / rate),
        mean_offset_ms: mean,
        hit_error_histogram: hist,
        counts,
        judged_counts,
        judged_match,
        slider_breaks: events.iter().filter(|e| e.slider_break && e.judgement != Judgement::Miss).count() as u32,
        mistakes,
        objects,
        cause_summary,
        pattern_mistakes,
        aim_points,
        heatmap: hm,
        map: attrs,
        pp,
        strains,
        tags,
        sections,
        grade: h.grade().to_string(),
        accuracy: h.accuracy(),
        max_combo: h.max_combo.into(),
    })
}

fn count(events: &[HitEvent]) -> Counts {
    let mut c = Counts { n300: 0, n100: 0, n50: 0, miss: 0 };
    for e in events {
        match e.judgement {
            Judgement::Great => c.n300 += 1,
            Judgement::Ok => c.n100 += 1,
            Judgement::Meh => c.n50 += 1,
            Judgement::Miss => c.miss += 1,
        }
    }
    c
}

fn tally<T: Ord + Copy>(it: impl Iterator<Item = T>) -> Vec<(T, u32)> {
    let mut v: Vec<(T, u32)> = Vec::new();
    for x in it {
        match v.iter_mut().find(|(k, _)| *k == x) {
            Some(e) => e.1 += 1,
            None => v.push((x, 1)),
        }
    }
    v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    v
}

/// Convenience: `Mods` re-export for callers that only depend on this crate.
pub fn mods_from_bits(bits: u32) -> Mods {
    Mods(bits)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::map::{fixture::MAP, prepare, Pos};
    use ocoach_readers::osr::{Replay, ScoreHeader};

    fn replay_for(frames: Vec<ocoach_readers::osr::Frame>, counts: [u16; 4]) -> Replay {
        Replay {
            header: ScoreHeader {
                mode: 0,
                version: 20210520,
                beatmap_md5: "x".into(),
                player: "p".into(),
                replay_md5: "r".into(),
                n300: counts[0],
                n100: counts[1],
                n50: counts[2],
                ngeki: 0,
                nkatu: 0,
                nmiss: counts[3],
                score: 0,
                max_combo: 20,
                perfect: false,
                mods: Mods(0),
                played_at_ms: None,
                online_id: 0,
            },
            frames,
            rng_seed: None,
            lazer: None,
        }
    }

    #[test]
    fn end_to_end_on_fixture() {
        let m = prepare(MAP.as_bytes(), Mods(0)).unwrap();
        let frames = crate::judge::tests_support::synth(
            &m,
            |i| if i == 2 { 50.0 } else { 0.0 },
            |i, p| if i == 6 { Pos::new(p.x - 60.0, p.y) } else { p },
        );
        let rep = replay_for(frames, [9, 1, 0, 1]);
        let a = analyze(&rep, MAP.as_bytes(), &AnalysisOptions::default()).unwrap();
        assert!(a.judged_match, "judged {:?} vs {:?}", a.judged_counts, a.counts);
        assert_eq!(a.mistakes.len(), 2);
        assert!(a.ur.unwrap() > 0.0);
        assert_eq!(a.cause_summary.iter().find(|(c, _)| *c == Cause::Overshoot).map(|x| x.1), Some(1));
        assert!(a.pp.if_fc_pp >= a.pp.pp);
        assert!(!a.aim_points.is_empty());
        let json = serde_json::to_string(&a).unwrap();
        assert!(json.contains("\"overshoot\""));
    }
}
