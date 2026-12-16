//! Timing statistics: unstable rate, bias and hit-error histograms.

use serde::{Deserialize, Serialize};

/// Mean and population standard deviation.
pub fn mean_std(xs: &[f64]) -> Option<(f64, f64)> {
    if xs.is_empty() {
        return None;
    }
    let n = xs.len() as f64;
    let mean = xs.iter().sum::<f64>() / n;
    let var = xs.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / n;
    Some((mean, var.sqrt()))
}

/// Unstable rate = 10 × standard deviation of hit offsets (osu!'s definition).
pub fn unstable_rate(offsets: &[f64]) -> Option<f64> {
    mean_std(offsets).map(|(_, sd)| sd * 10.0)
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, ts_rs::TS)]
pub struct Histogram {
    /// Left edge of the first bin, ms.
    pub start_ms: f64,
    pub bin_ms: f64,
    pub counts: Vec<u32>,
}

/// Histogram of offsets over [-limit, +limit] in `bin` ms bins.
pub fn histogram(offsets: &[f64], limit: f64, bin: f64) -> Histogram {
    let n = ((2.0 * limit) / bin).ceil() as usize;
    let mut counts = vec![0u32; n.max(1)];
    for &o in offsets {
        let i = ((o + limit) / bin).floor();
        if i >= 0.0 && (i as usize) < counts.len() {
            counts[i as usize] += 1;
        }
    }
    Histogram { start_ms: -limit, bin_ms: bin, counts }
}

/// UR over a sliding window of `half` hits either side of each index.
/// `None` where there are fewer than 4 hits in the window.
pub fn local_ur(offsets: &[Option<f64>], half: usize) -> Vec<Option<f64>> {
    (0..offsets.len())
        .map(|i| {
            let lo = i.saturating_sub(half);
            let hi = (i + half + 1).min(offsets.len());
            let w: Vec<f64> = offsets[lo..hi].iter().flatten().copied().collect();
            if w.len() < 4 {
                None
            } else {
                unstable_rate(&w)
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ur_matches_definition() {
        let o = [-10.0, 10.0, -10.0, 10.0];
        assert_eq!(unstable_rate(&o), Some(100.0));
        assert_eq!(unstable_rate(&[]), None);
        let h = histogram(&[-1.0, 0.5, 9.9, 100.0], 10.0, 5.0);
        assert_eq!(h.counts, vec![0, 1, 1, 1]);
        let l = local_ur(&[Some(1.0), Some(-1.0), None, Some(1.0), Some(-1.0)], 2);
        assert!(l[2].is_some());
    }
}
