//! pp and star rating through rosu-pp.

use ocoach_readers::mods::Mods;
use rosu_pp::{Beatmap, Difficulty, Performance};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, ts_rs::TS)]
pub struct MapAttrs {
    pub stars: f64,
    pub aim: f64,
    pub speed: f64,
    pub slider_factor: f64,
    pub speed_note_count: f64,
    pub max_combo: u32,
    pub ar: f64,
    pub od: f64,
    pub cs: f64,
    pub hp: f64,
    pub n_circles: u32,
    pub n_sliders: u32,
    pub n_spinners: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, ts_rs::TS)]
pub struct PpAtAcc {
    pub accuracy: f64,
    pub pp: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, ts_rs::TS)]
pub struct PlayPp {
    pub pp: f64,
    pub if_fc_pp: f64,
    pub pp_aim: f64,
    pub pp_speed: f64,
    pub pp_acc: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, ts_rs::TS)]
pub struct StrainSeries {
    pub section_ms: f64,
    pub aim: Vec<f64>,
    pub speed: Vec<f64>,
}

#[derive(Debug, thiserror::Error)]
pub enum PpError {
    #[error("could not parse map for pp: {0}")]
    Parse(String),
    #[error("map rejected: {0}")]
    Suspicious(String),
    #[error("map is not osu!standard")]
    NotStandard,
}

pub struct PpMap {
    map: Beatmap,
}

impl PpMap {
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, PpError> {
        let map = Beatmap::from_bytes(bytes).map_err(|e| PpError::Parse(e.to_string()))?;
        // Guards against maps built to make the calculator hang.
        map.check_suspicion().map_err(|e| PpError::Suspicious(format!("{e:?}")))?;
        if map.mode != rosu_pp::model::mode::GameMode::Osu {
            return Err(PpError::NotStandard);
        }
        Ok(Self { map })
    }

    fn diff(&self, mods: Mods) -> Option<rosu_pp::osu::OsuDifficultyAttributes> {
        match Difficulty::new().mods(mods.0).calculate(&self.map) {
            rosu_pp::any::DifficultyAttributes::Osu(a) => Some(a),
            _ => None,
        }
    }

    pub fn attrs(&self, mods: Mods) -> Option<MapAttrs> {
        let a = self.diff(mods)?;
        Some(MapAttrs {
            stars: a.stars,
            aim: a.aim,
            speed: a.speed,
            slider_factor: a.slider_factor,
            speed_note_count: a.speed_note_count,
            max_combo: a.max_combo(),
            ar: a.ar,
            od: od_from_window(a.great_hit_window),
            cs: self.cs_with(mods),
            hp: a.hp,
            n_circles: a.n_circles,
            n_sliders: a.n_sliders,
            n_spinners: a.n_spinners,
        })
    }

    fn cs_with(&self, mods: Mods) -> f64 {
        let cs = f64::from(self.map.cs);
        if mods.hard_rock() {
            (cs * 1.3).min(10.0)
        } else if mods.easy() {
            cs * 0.5
        } else {
            cs
        }
    }

    /// pp for a play with stable-style counts.
    #[allow(clippy::too_many_arguments)]
    pub fn play(&self, mods: Mods, lazer: bool, n300: u32, n100: u32, n50: u32, misses: u32, combo: u32) -> Option<PlayPp> {
        let attrs = self.diff(mods)?;
        let max_combo = attrs.max_combo();
        let calc = |n300, misses, combo| {
            Performance::new(attrs.clone()).mods(mods.0).lazer(lazer).n300(n300).n100(n100).n50(n50).misses(misses).combo(combo).calculate()
        };
        let p = calc(n300, misses, combo);
        let fc = calc(n300 + misses, 0, max_combo);
        let (aim, speed, acc) = match &p {
            rosu_pp::any::PerformanceAttributes::Osu(o) => (o.pp_aim, o.pp_speed, o.pp_acc),
            _ => (0.0, 0.0, 0.0),
        };
        Some(PlayPp { pp: p.pp(), if_fc_pp: fc.pp(), pp_aim: aim, pp_speed: speed, pp_acc: acc })
    }

    /// pp for a full combo at each accuracy (percent).
    pub fn pp_table(&self, mods: Mods, accs: &[f64]) -> Vec<PpAtAcc> {
        let Some(attrs) = self.diff(mods) else { return Vec::new() };
        accs.iter()
            .map(|&acc| PpAtAcc {
                accuracy: acc,
                pp: Performance::new(attrs.clone()).mods(mods.0).accuracy(acc).misses(0).calculate().pp(),
            })
            .collect()
    }

    pub fn strains(&self, mods: Mods) -> StrainSeries {
        let s = Difficulty::new().mods(mods.0).strains(&self.map);
        match s {
            rosu_pp::any::Strains::Osu(o) => StrainSeries { section_ms: s_len(), aim: o.aim, speed: o.speed },
            _ => StrainSeries { section_ms: s_len(), aim: Vec::new(), speed: Vec::new() },
        }
    }
}

fn s_len() -> f64 {
    rosu_pp::osu::OsuStrains::SECTION_LEN
}

fn od_from_window(great_window: f64) -> f64 {
    (80.0 - great_window) / 6.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::map::fixture::MAP;

    #[test]
    fn computes_pp() {
        let m = PpMap::from_bytes(MAP.as_bytes()).unwrap();
        let a = m.attrs(Mods(0)).unwrap();
        assert!(a.stars > 0.0);
        let p = m.play(Mods(0), false, 9, 1, 0, 1, 5).unwrap();
        assert!(p.if_fc_pp >= p.pp);
        let t = m.pp_table(Mods(0), &[95.0, 100.0]);
        assert!(t[1].pp >= t[0].pp);
        let dt = m.attrs(Mods(Mods::DT)).unwrap();
        assert!(dt.stars > a.stars);
        assert!(!m.strains(Mods(0)).aim.is_empty());
    }
}
