//! Mod-adjusted difficulty values and the formulas osu! derives from them.

use ocoach_readers::mods::Mods;
use serde::{Deserialize, Serialize};

#[derive(Copy, Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Difficulty {
    pub cs: f64,
    pub ar: f64,
    pub od: f64,
    pub hp: f64,
    /// Playback rate (1.5 DT, 0.75 HT).
    pub rate: f64,
}

impl Difficulty {
    /// Applies HR/EZ to raw map values. Rate is stored separately; values
    /// here are in map time (what the game judges against).
    pub fn new(cs: f64, ar: f64, od: f64, hp: f64, mods: Mods) -> Self {
        let (mut cs, mut ar, mut od, mut hp) = (cs, ar, od, hp);
        if mods.hard_rock() {
            cs = (cs * 1.3).min(10.0);
            ar = (ar * 1.4).min(10.0);
            od = (od * 1.4).min(10.0);
            hp = (hp * 1.4).min(10.0);
        } else if mods.easy() {
            cs *= 0.5;
            ar *= 0.5;
            od *= 0.5;
            hp *= 0.5;
        }
        Self { cs, ar, od, hp, rate: mods.clock_rate() }
    }

    /// Hit circle radius in osu! pixels.
    pub fn radius(&self) -> f64 {
        54.4 - 4.48 * self.cs
    }

    /// Object scale used for stacking offsets.
    pub fn scale(&self) -> f64 {
        (1.0 - 0.7 * (self.cs - 5.0) / 5.0) / 2.0
    }

    /// Approach preempt in map ms.
    pub fn preempt(&self) -> f64 {
        if self.ar < 5.0 {
            1200.0 + 600.0 * (5.0 - self.ar) / 5.0
        } else {
            1200.0 - 750.0 * (self.ar - 5.0) / 5.0
        }
    }

    /// Hit windows (300, 100, 50) in map ms, as half-widths.
    pub fn hit_windows(&self) -> HitWindows {
        HitWindows { w300: 80.0 - 6.0 * self.od, w100: 140.0 - 8.0 * self.od, w50: 200.0 - 10.0 * self.od }
    }

    /// AR and OD as they feel in real time (DT AR 9 feels like AR 10.33).
    pub fn effective_ar(&self) -> f64 {
        let preempt = self.preempt() / self.rate;
        if preempt > 1200.0 {
            5.0 - (preempt - 1200.0) / 120.0
        } else {
            5.0 + (1200.0 - preempt) / 150.0
        }
    }

    pub fn effective_od(&self) -> f64 {
        let w300 = self.hit_windows().w300 / self.rate;
        (80.0 - w300) / 6.0
    }
}

#[derive(Copy, Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct HitWindows {
    pub w300: f64,
    pub w100: f64,
    pub w50: f64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hr_and_dt() {
        let d = Difficulty::new(4.0, 9.0, 8.0, 5.0, Mods(Mods::HR));
        assert!((d.cs - 5.2).abs() < 1e-9);
        assert_eq!(d.ar, 10.0);
        let dt = Difficulty::new(4.0, 9.0, 8.0, 5.0, Mods(Mods::DT));
        assert!((dt.effective_ar() - 10.333).abs() < 0.01);
        assert!((dt.effective_od() - 9.78).abs() < 0.01);
        assert!((d.radius() - 31.104).abs() < 1e-3);
        let w = Difficulty::new(4.0, 9.0, 5.0, 5.0, Mods(0)).hit_windows();
        assert_eq!((w.w300, w.w100, w.w50), (50.0, 100.0, 150.0));
    }
}
