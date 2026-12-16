//! Aim heatmaps: where the cursor was at each press, relative to the note.
//!
//! Offsets are divided by the circle radius (so CS doesn't matter) and
//! rotated so the direction of travel into the note points to +x. A cloud
//! right of centre means overshooting, left means undershooting.

use serde::{Deserialize, Serialize};

use crate::judge::{HitEvent, Judgement};
use crate::map::ObjectKind;

pub const GRID: usize = 32;
/// Grid spans [-EXTENT, EXTENT] radii on both axes.
pub const EXTENT: f64 = 1.6;

#[derive(Copy, Clone, Debug, Serialize, Deserialize, PartialEq, ts_rs::TS)]
pub struct AimPoint {
    /// Along the direction of travel, in radii.
    pub dx: f32,
    /// Across the direction of travel, in radii.
    pub dy: f32,
    pub judgement: crate::judge::Judgement,
    pub jump_px: f32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, ts_rs::TS)]
#[ts(export)]
pub struct Heatmap {
    pub grid_size: u32,
    pub extent: f64,
    /// Row-major `grid_size × grid_size` counts; row 0 is the top (-dy).
    pub grid: Vec<u32>,
    pub samples: u32,
    pub mean_dx: f64,
    pub mean_dy: f64,
    /// Up to `max_points` raw points for drawing dots.
    pub points: Vec<AimPoint>,
}

pub fn points_from_events(events: &[HitEvent], radius: f64) -> Vec<AimPoint> {
    events
        .iter()
        .filter(|e| e.kind != ObjectKind::Spinner)
        .filter_map(|e| {
            let p = e.press_pos?;
            let d = p.minus(e.pos);
            let (dx, dy) = match e.travel {
                Some(t) => (d.x * t.x + d.y * t.y, -d.x * t.y + d.y * t.x),
                None => (d.x, d.y),
            };
            Some(AimPoint { dx: (dx / radius) as f32, dy: (dy / radius) as f32, judgement: e.judgement, jump_px: e.jump_dist as f32 })
        })
        .collect()
}

/// Builds a heatmap from points, keeping only jumps of at least `min_jump_px`.
pub fn build(points: &[AimPoint], min_jump_px: f32, max_points: usize) -> Heatmap {
    let mut grid = vec![0u32; GRID * GRID];
    let mut sx = 0.0;
    let mut sy = 0.0;
    let mut n = 0u32;
    let kept: Vec<AimPoint> = points.iter().copied().filter(|p| p.jump_px >= min_jump_px).collect();
    for p in &kept {
        let gx = ((f64::from(p.dx) + EXTENT) / (2.0 * EXTENT) * GRID as f64).floor();
        let gy = ((f64::from(p.dy) + EXTENT) / (2.0 * EXTENT) * GRID as f64).floor();
        if (0.0..GRID as f64).contains(&gx) && (0.0..GRID as f64).contains(&gy) {
            grid[gy as usize * GRID + gx as usize] += 1;
        }
        if p.judgement != Judgement::Miss || p.dx.abs() < 3.0 {
            sx += f64::from(p.dx);
            sy += f64::from(p.dy);
            n += 1;
        }
    }
    // Evenly thin the dots so the drawing stays light.
    let points = if kept.len() <= max_points {
        kept.clone()
    } else {
        let step = kept.len() as f64 / max_points as f64;
        (0..max_points).map(|i| kept[(i as f64 * step) as usize]).collect()
    };
    Heatmap {
        grid_size: GRID as u32,
        extent: EXTENT,
        grid,
        samples: kept.len() as u32,
        mean_dx: if n > 0 { sx / f64::from(n) } else { 0.0 },
        mean_dy: if n > 0 { sy / f64::from(n) } else { 0.0 },
        points,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bins_and_means() {
        let pts = vec![
            AimPoint { dx: 0.5, dy: 0.0, judgement: Judgement::Great, jump_px: 200.0 },
            AimPoint { dx: 0.3, dy: 0.1, judgement: Judgement::Great, jump_px: 50.0 },
        ];
        let h = build(&pts, 100.0, 2000);
        assert_eq!(h.samples, 1);
        assert!((h.mean_dx - 0.5).abs() < 1e-6);
        assert_eq!(h.grid.iter().sum::<u32>(), 1);
    }
}
