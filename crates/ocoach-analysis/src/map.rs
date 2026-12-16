//! Turns a parsed `.osu` file into the playfield objects the judge needs:
//! positions after Hard Rock flip and stacking, slider ticks and ends.

use rosu_map::section::general::GameMode;
use rosu_map::section::hit_objects::{CurveBuffers, HitObjectKind, SliderEventType, SliderEventsIter};
use serde::{Deserialize, Serialize};

use crate::difficulty::Difficulty;

pub const PLAYFIELD_W: f64 = 512.0;
pub const PLAYFIELD_H: f64 = 384.0;

#[derive(Copy, Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Pos {
    pub x: f64,
    pub y: f64,
}

impl Pos {
    pub const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }
    pub fn dist(self, o: Pos) -> f64 {
        ((self.x - o.x).powi(2) + (self.y - o.y).powi(2)).sqrt()
    }
    pub fn minus(self, o: Pos) -> Pos {
        Pos::new(self.x - o.x, self.y - o.y)
    }
    pub fn len(self) -> f64 {
        (self.x * self.x + self.y * self.y).sqrt()
    }
}

#[derive(Copy, Clone, Debug, Serialize, Deserialize, PartialEq, Eq, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
pub enum ObjectKind {
    Circle,
    Slider,
    Spinner,
}

#[derive(Copy, Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum CheckpointKind {
    Tick,
    Repeat,
    /// The tail check, 36 ms before the visual end as osu! does it.
    Tail,
}

#[derive(Copy, Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Checkpoint {
    pub kind: CheckpointKind,
    pub time: f64,
    pub pos: Pos,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Object {
    pub index: usize,
    pub kind: ObjectKind,
    pub start_time: f64,
    pub end_time: f64,
    /// Final (stacked, HR-flipped) head position.
    pub pos: Pos,
    pub end_pos: Pos,
    pub stack_height: i32,
    pub new_combo: bool,
    /// Ticks, repeats and the tail check, in time order (sliders only).
    pub checkpoints: Vec<Checkpoint>,
    /// Beat length (ms per beat) of the red line in effect at this object.
    pub beat_len: f64,
}

#[derive(Clone, Debug)]
pub struct PreparedMap {
    pub objects: Vec<Object>,
    pub difficulty: Difficulty,
    pub radius: f64,
    pub format_version: i32,
}

#[derive(Debug, thiserror::Error)]
pub enum MapError {
    #[error("could not parse the .osu file: {0}")]
    Parse(String),
    #[error("this map is not an osu!standard map")]
    NotStandard,
    #[error("this map has no hit objects")]
    Empty,
}

/// Parses `.osu` bytes and builds playfield objects for the given mods.
pub fn prepare(osu_bytes: &[u8], mods: ocoach_readers::mods::Mods) -> Result<PreparedMap, MapError> {
    let map = rosu_map::Beatmap::from_bytes(osu_bytes).map_err(|e| MapError::Parse(e.to_string()))?;
    if map.mode != GameMode::Osu {
        return Err(MapError::NotStandard);
    }
    if map.hit_objects.is_empty() {
        return Err(MapError::Empty);
    }
    let difficulty = Difficulty::new(
        f64::from(map.circle_size),
        f64::from(map.approach_rate),
        f64::from(map.overall_difficulty),
        f64::from(map.hp_drain_rate),
        mods,
    );
    let flip = mods.hard_rock();
    let fy = |y: f64| if flip { PLAYFIELD_H - y } else { y };

    let mut bufs = CurveBuffers::default();
    let mut ticks_buf = Vec::new();
    let mut objects = Vec::with_capacity(map.hit_objects.len());
    let tick_rate = map.slider_tick_rate;
    let slider_mult = map.slider_multiplier;

    for (index, h) in map.hit_objects.iter().enumerate() {
        let start_time = h.start_time;
        let beat_len = map.control_points.timing_point_at(start_time).map(|t| t.beat_len).unwrap_or(500.0);
        match &h.kind {
            HitObjectKind::Circle(c) => {
                let p = Pos::new(f64::from(c.pos.x), fy(f64::from(c.pos.y)));
                objects.push(Object {
                    index,
                    kind: ObjectKind::Circle,
                    start_time,
                    end_time: start_time,
                    pos: p,
                    end_pos: p,
                    stack_height: 0,
                    new_combo: c.new_combo,
                    checkpoints: Vec::new(),
                    beat_len,
                });
            }
            HitObjectKind::Slider(s) => {
                let mut s = s.clone();
                let head = Pos::new(f64::from(s.pos.x), f64::from(s.pos.y));
                let span_count = s.span_count();
                let velocity = s.velocity; // osu!px per ms, from rosu-map
                let curve = s.path.curve_with_bufs(&mut bufs).clone();
                let dist = curve.dist();
                let span_duration = if velocity > 0.0 { dist / velocity } else { 0.0 };
                let end_time = start_time + span_duration * f64::from(span_count);
                // Tick spacing: scoring distance / tick rate (format < 8 scales by SV).
                let sv = map.control_points.difficulty_point_at(start_time).map(|d| d.slider_velocity).unwrap_or(1.0);
                let scoring_dist = 100.0 * slider_mult * sv;
                let mut tick_dist = scoring_dist / tick_rate.max(0.01);
                if map.format_version < 8 && sv > 0.0 {
                    tick_dist /= sv;
                }
                let at = |progress: f64| {
                    let p = curve.position_at(progress);
                    Pos::new(head.x + f64::from(p.x), fy(head.y + f64::from(p.y)))
                };
                let events = SliderEventsIter::new(start_time, span_duration, velocity, tick_dist, dist, span_count, &mut ticks_buf);
                let mut checkpoints = Vec::new();
                for e in events {
                    let kind = match e.kind {
                        SliderEventType::Head | SliderEventType::Tail => continue,
                        SliderEventType::Tick => CheckpointKind::Tick,
                        SliderEventType::Repeat => CheckpointKind::Repeat,
                        SliderEventType::LastTick => CheckpointKind::Tail,
                    };
                    checkpoints.push(Checkpoint { kind, time: e.time, pos: at(e.path_progress) });
                }
                checkpoints.sort_by(|a, b| a.time.total_cmp(&b.time));
                let end_pos = if span_count % 2 == 1 { at(1.0) } else { at(0.0) };
                let pos = Pos::new(head.x, fy(head.y));
                objects.push(Object {
                    index,
                    kind: ObjectKind::Slider,
                    start_time,
                    end_time,
                    pos,
                    end_pos,
                    stack_height: 0,
                    new_combo: s.new_combo,
                    checkpoints,
                    beat_len,
                });
            }
            HitObjectKind::Spinner(sp) => {
                let p = Pos::new(256.0, 192.0);
                objects.push(Object {
                    index,
                    kind: ObjectKind::Spinner,
                    start_time,
                    end_time: start_time + sp.duration,
                    pos: p,
                    end_pos: p,
                    stack_height: 0,
                    new_combo: sp.new_combo,
                    checkpoints: Vec::new(),
                    beat_len,
                });
            }
            HitObjectKind::Hold(_) => return Err(MapError::NotStandard),
        }
    }

    apply_stacking(&mut objects, difficulty.preempt() * f64::from(map.stack_leniency));
    let offset = -6.4 * difficulty.scale();
    for o in &mut objects {
        if o.stack_height != 0 {
            let d = f64::from(o.stack_height) * offset;
            o.pos = Pos::new(o.pos.x + d, o.pos.y + d);
            o.end_pos = Pos::new(o.end_pos.x + d, o.end_pos.y + d);
            for c in &mut o.checkpoints {
                c.pos = Pos::new(c.pos.x + d, c.pos.y + d);
            }
        }
    }

    Ok(PreparedMap { radius: difficulty.radius(), objects, difficulty, format_version: map.format_version })
}

const STACK_DIST: f64 = 3.0;

/// osu!'s stacking pass (beatmap version 6+), applied to every map.
fn apply_stacking(objs: &mut [Object], threshold: f64) {
    let n = objs.len();
    for i in (0..n).rev() {
        if objs[i].stack_height != 0 || objs[i].kind == ObjectKind::Spinner {
            continue;
        }
        let mut cur = i;
        match objs[i].kind {
            ObjectKind::Circle => {
                let mut k = i;
                while k > 0 {
                    k -= 1;
                    if objs[k].kind == ObjectKind::Spinner {
                        continue;
                    }
                    if objs[cur].start_time - objs[k].end_time > threshold {
                        break;
                    }
                    if objs[k].kind == ObjectKind::Slider && objs[k].end_pos.dist(objs[cur].pos) < STACK_DIST {
                        let offset = objs[cur].stack_height - objs[k].stack_height + 1;
                        let end = objs[k].end_pos;
                        for o in objs.iter_mut().take(i + 1).skip(k + 1) {
                            if end.dist(o.pos) < STACK_DIST {
                                o.stack_height -= offset;
                            }
                        }
                        break;
                    }
                    if objs[k].pos.dist(objs[cur].pos) < STACK_DIST {
                        objs[k].stack_height = objs[cur].stack_height + 1;
                        cur = k;
                    }
                }
            }
            ObjectKind::Slider => {
                let mut k = i;
                while k > 0 {
                    k -= 1;
                    if objs[k].kind == ObjectKind::Spinner {
                        continue;
                    }
                    if objs[cur].start_time - objs[k].start_time > threshold {
                        break;
                    }
                    if objs[k].end_pos.dist(objs[cur].pos) < STACK_DIST {
                        objs[k].stack_height = objs[cur].stack_height + 1;
                        cur = k;
                    }
                }
            }
            ObjectKind::Spinner => {}
        }
    }
}

#[cfg(any(test, feature = "fixtures"))]
#[doc(hidden)]
pub mod fixture {
    /// A tiny 180 BPM map: a 5-note stream, a jump, a slider and a spinner.
    pub const MAP: &str = "osu file format v14

[General]
AudioFilename: audio.mp3
StackLeniency: 0.7
Mode: 0

[Metadata]
Title:Fixture
Artist:O!Coach
Creator:Test
Version:Insane
BeatmapID:1
BeatmapSetID:2

[Difficulty]
HPDrainRate:5
CircleSize:4
OverallDifficulty:8
ApproachRate:9
SliderMultiplier:1.4
SliderTickRate:1

[TimingPoints]
1000,333.333333333333,4,2,0,50,1,0

[HitObjects]
100,100,1000,1,0,0:0:0:0:
130,100,1083,1,0,0:0:0:0:
160,100,1167,1,0,0:0:0:0:
190,100,1250,1,0,0:0:0:0:
220,100,1333,1,0,0:0:0:0:
450,300,1500,5,0,0:0:0:0:
60,300,1667,1,0,0:0:0:0:
100,200,2333,2,0,L|300:200,1,140
300,200,3000,1,0,0:0:0:0:
300,200,3167,1,0,0:0:0:0:
256,192,4000,12,0,6000,0:0:0:0:
";
}

#[cfg(test)]
mod tests {
    use super::*;
    use ocoach_readers::mods::Mods;

    #[test]
    fn prepares_objects() {
        let m = prepare(fixture::MAP.as_bytes(), Mods(0)).unwrap();
        assert_eq!(m.objects.len(), 11);
        let slider = &m.objects[7];
        assert_eq!(slider.kind, ObjectKind::Slider);
        // 140px at SV 1.4 * 100 px/beat = one beat (333 ms)
        assert!((slider.end_time - slider.start_time - 333.33).abs() < 1.0, "{}", slider.end_time);
        assert!(slider.checkpoints.iter().any(|c| c.kind == CheckpointKind::Tail));
        assert!((slider.end_pos.x - 240.0).abs() < 1.0 || (slider.end_pos.x - 300.0).abs() < 1.0);
        // the two stacked circles at (300,200): the earlier one is lifted
        assert_eq!(m.objects[8].stack_height, 1);
        assert!(m.objects[8].pos.x < 300.0);
        assert_eq!(m.objects[10].kind, ObjectKind::Spinner);
    }

    #[test]
    fn hard_rock_flips_y() {
        let m = prepare(fixture::MAP.as_bytes(), Mods(Mods::HR)).unwrap();
        assert!((m.objects[0].pos.y - 284.0).abs() < 1e-6);
    }

    #[test]
    fn rejects_other_modes() {
        let mania = fixture::MAP.replace("Mode: 0", "Mode: 3");
        assert!(matches!(prepare(mania.as_bytes(), Mods(0)), Err(MapError::NotStandard)));
    }
}
