//! Re-judges a replay against its map.
//!
//! The judge follows osu!stable's rules (note lock, hit windows, slider
//! follow circle, partial slider scoring) and lazer's early-miss window for
//! lazer replays. It is a reconstruction, so every analysis is checked
//! against the judgement counts the game itself stored in the replay; a
//! mismatch is reported (see `Analysis::judged_match`) instead of hidden.

use ocoach_readers::osr::Frame;
use serde::{Deserialize, Serialize};

use crate::map::{CheckpointKind, Object, ObjectKind, Pos, PreparedMap};

/// Follow-circle radius while a slider is held, relative to circle radius.
const FOLLOW_RADIUS: f64 = 2.4;
/// lazer judges presses up to this far before an object as a miss.
const LAZER_MISS_WINDOW: f64 = 400.0;

#[derive(Copy, Clone, Debug, Serialize, Deserialize, PartialEq, Eq, Hash, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
pub enum Judgement {
    Great,
    Ok,
    Meh,
    Miss,
}

impl Judgement {
    pub fn score(self) -> u32 {
        match self {
            Self::Great => 300,
            Self::Ok => 100,
            Self::Meh => 50,
            Self::Miss => 0,
        }
    }
}

/// Judgement, timing offset and press position for one object.
type HitResult = (Judgement, Option<f64>, Option<Pos>);

/// Why a hit went wrong. Only set on misses, 100s, 50s and slider breaks.
#[derive(Copy, Clone, Debug, Serialize, Deserialize, PartialEq, Eq, Hash, PartialOrd, Ord, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
pub enum Cause {
    /// Tapped with the cursor past the circle, along the direction of travel.
    Overshoot,
    /// Tapped with the cursor short of the circle.
    Undershoot,
    /// Tapped with the cursor off to the side of the circle.
    OffTarget,
    /// Tapped too early (lazer early miss, or an early 100/50).
    Early,
    /// Tapped too late (late 100/50).
    Late,
    /// Cursor was on the circle but no key was pressed in time.
    NoTap,
    /// Neither aimed nor tapped: the note was skipped entirely.
    Skipped,
    /// A press landed on this note while an earlier note still blocked it.
    NoteLock,
    /// Slider: the cursor left the follow circle.
    SliderLeftFollow,
    /// Slider: keys were released before the slider ended.
    SliderReleased,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct HitEvent {
    pub object_index: usize,
    pub kind: ObjectKind,
    pub time: f64,
    pub pos: Pos,
    pub judgement: Judgement,
    /// Press time minus object time, in map ms. `None` when there was no hit.
    pub offset: Option<f64>,
    /// Cursor position at the press that hit (or the closest aim attempt on a miss).
    pub press_pos: Option<Pos>,
    /// Cause, for anything below a clean 300 or for a slider break.
    pub cause: Option<Cause>,
    /// Slider broke combo (head miss, or a tick or repeat dropped).
    pub slider_break: bool,
    /// Distance from the previous object's end, osu! px.
    pub jump_dist: f64,
    /// Direction of travel into this object (unit vector), if it moved.
    pub travel: Option<Pos>,
    /// Cursor speed at the moment of the hit, px/ms.
    pub cursor_speed: Option<f64>,
}

#[derive(Copy, Clone, Debug)]
struct Press {
    time: f64,
    pos: Pos,
    used: bool,
}

#[derive(Copy, Clone, Debug, Default)]
struct Attempts {
    aim: Option<(f64, Pos)>,
    notelock: bool,
    early_shake: bool,
}

pub struct JudgeConfig {
    pub lazer: bool,
}

/// Extracts key-down events (one per newly pressed key) from frames.
fn presses(frames: &[Frame]) -> Vec<Press> {
    let mut out = Vec::new();
    let mut prev = 0u8;
    for f in frames {
        let b = f.buttons();
        let new = b & !prev;
        for bit in 0..4 {
            if new & (1 << bit) != 0 {
                out.push(Press { time: f.time_ms, pos: Pos::new(f64::from(f.x), f64::from(f.y)), used: false });
            }
        }
        prev = b;
    }
    out
}

/// Index of the last frame at or before `t`.
fn frame_at(frames: &[Frame], t: f64) -> Option<usize> {
    let i = frames.partition_point(|f| f.time_ms <= t);
    if i == 0 {
        None
    } else {
        Some(i - 1)
    }
}

fn cursor_at(frames: &[Frame], t: f64) -> Option<Pos> {
    let i = frame_at(frames, t)?;
    let a = frames[i];
    let p = Pos::new(f64::from(a.x), f64::from(a.y));
    match frames.get(i + 1) {
        Some(b) if b.time_ms > a.time_ms => {
            let k = ((t - a.time_ms) / (b.time_ms - a.time_ms)).clamp(0.0, 1.0);
            Some(Pos::new(p.x + (f64::from(b.x) - p.x) * k, p.y + (f64::from(b.y) - p.y) * k))
        }
        _ => Some(p),
    }
}

fn speed_at(frames: &[Frame], t: f64) -> Option<f64> {
    let a = cursor_at(frames, t - 8.0)?;
    let b = cursor_at(frames, t + 8.0)?;
    Some(a.dist(b) / 16.0)
}

fn held_at(frames: &[Frame], t: f64) -> bool {
    frame_at(frames, t).map(|i| frames[i].buttons() != 0).unwrap_or(false)
}

/// Judges every object. Returns one event per object, in map order.
pub fn judge(map: &PreparedMap, frames: &[Frame], cfg: &JudgeConfig) -> Vec<HitEvent> {
    let objs = &map.objects;
    let w = map.difficulty.hit_windows();
    let r = map.radius;
    let mut presses = presses(frames);
    let mut results: Vec<Option<HitResult>> = vec![None; objs.len()];
    let mut attempts = vec![Attempts::default(); objs.len()];

    // Spinners are not re-judged (no rotation model); they count as 300s.
    for (i, o) in objs.iter().enumerate() {
        if o.kind == ObjectKind::Spinner {
            results[i] = Some((Judgement::Great, None, None));
        }
    }

    let hittable: Vec<usize> = (0..objs.len()).filter(|&i| objs[i].kind != ObjectKind::Spinner).collect();
    let mut cursor = 0; // first possibly-unjudged position in `hittable`

    for p in presses.iter_mut() {
        // Expire objects whose 50 window has passed.
        while cursor < hittable.len() {
            let i = hittable[cursor];
            if results[i].is_some() {
                cursor += 1;
                continue;
            }
            if objs[i].start_time + w.w50 < p.time {
                results[i] = Some((Judgement::Miss, None, None));
                cursor += 1;
            } else {
                break;
            }
        }
        let Some(&first) = hittable.get(cursor) else { break };
        let o = &objs[first];
        let offset = p.time - o.start_time;
        let early_limit = if cfg.lazer { LAZER_MISS_WINDOW } else { w.w50 };
        if offset < -early_limit.max(w.w50) - 200.0 {
            continue; // far too early to be aimed at this note
        }
        let inside = p.pos.dist(o.pos) <= r;
        if inside {
            if offset >= -w.w50 {
                let j = if offset.abs() <= w.w300 {
                    Judgement::Great
                } else if offset.abs() <= w.w100 {
                    Judgement::Ok
                } else {
                    Judgement::Meh
                };
                results[first] = Some((j, Some(offset), Some(p.pos)));
                p.used = true;
            } else if cfg.lazer && offset >= -LAZER_MISS_WINDOW {
                results[first] = Some((Judgement::Miss, Some(offset), Some(p.pos)));
                attempts[first].early_shake = true;
                p.used = true;
            } else {
                attempts[first].early_shake = true;
            }
            continue;
        }
        // Not on the first note: is it on a later note that is still locked?
        let mut locked = false;
        for &j in hittable[cursor + 1..].iter().take(8) {
            let later = &objs[j];
            if later.start_time - p.time > w.w50 + 400.0 {
                break;
            }
            if results[j].is_none() && p.pos.dist(later.pos) <= r {
                attempts[j].notelock = true;
                locked = true;
                break;
            }
        }
        if !locked && offset.abs() <= w.w50 + 50.0 {
            let better = attempts[first].aim.map_or(true, |(t, _)| (p.time - o.start_time).abs() < (t - o.start_time).abs());
            if better {
                attempts[first].aim = Some((p.time, p.pos));
            }
        }
    }
    for &i in &hittable {
        if results[i].is_none() {
            results[i] = Some((Judgement::Miss, None, None));
        }
    }

    // Build events with slider scoring and causes.
    let mut events = Vec::with_capacity(objs.len());
    for (i, o) in objs.iter().enumerate() {
        let (head_j, offset, press_pos) = results[i].expect("every object judged");
        let prev_end = if i > 0 { Some(objs[i - 1].end_pos) } else { None };
        let travel_vec = prev_end.map(|pe| o.pos.minus(pe));
        let jump_dist = travel_vec.map(|v| v.len()).unwrap_or(0.0);
        let travel = travel_vec.filter(|v| v.len() > 1.0).map(|v| Pos::new(v.x / v.len(), v.y / v.len()));

        let mut judgement = head_j;
        let mut cause = None;
        let mut slider_break = false;

        if o.kind == ObjectKind::Slider {
            let (parts_hit, parts_total, broke, slider_cause) = score_slider(o, frames, r, head_j != Judgement::Miss);
            slider_break = broke;
            judgement = if parts_hit == parts_total {
                Judgement::Great
            } else if parts_hit * 2 >= parts_total {
                Judgement::Ok
            } else if parts_hit > 0 {
                Judgement::Meh
            } else {
                Judgement::Miss
            };
            if head_j == Judgement::Miss {
                cause = Some(miss_cause(o, &attempts[i], frames, travel, r));
            } else if broke || judgement != Judgement::Great {
                cause = slider_cause;
            }
        } else if o.kind == ObjectKind::Circle {
            cause = match judgement {
                Judgement::Great => None,
                Judgement::Ok | Judgement::Meh => offset.map(|d| if d < 0.0 { Cause::Early } else { Cause::Late }),
                Judgement::Miss => {
                    if offset.is_some() && attempts[i].early_shake {
                        Some(Cause::Early)
                    } else {
                        Some(miss_cause(o, &attempts[i], frames, travel, r))
                    }
                }
            };
        }

        let shown_press = press_pos.or(attempts[i].aim.map(|(_, p)| p));
        events.push(HitEvent {
            object_index: o.index,
            kind: o.kind,
            time: o.start_time,
            pos: o.pos,
            judgement,
            offset: if o.kind == ObjectKind::Spinner { None } else { offset.filter(|_| head_j != Judgement::Miss) },
            press_pos: shown_press,
            cause,
            slider_break,
            jump_dist,
            travel,
            cursor_speed: speed_at(frames, o.start_time),
        });
    }
    events
}

fn miss_cause(o: &Object, a: &Attempts, frames: &[Frame], travel: Option<Pos>, r: f64) -> Cause {
    if let Some((_, p)) = a.aim {
        return aim_direction(o.pos, p, travel);
    }
    if a.notelock {
        return Cause::NoteLock;
    }
    if a.early_shake {
        return Cause::Early;
    }
    match cursor_at(frames, o.start_time) {
        Some(c) if c.dist(o.pos) <= r * 1.2 => Cause::NoTap,
        _ => Cause::Skipped,
    }
}

/// Classifies where a press landed relative to the note and the path into it.
pub fn aim_direction(target: Pos, press: Pos, travel: Option<Pos>) -> Cause {
    let d = press.minus(target);
    let Some(t) = travel else { return Cause::OffTarget };
    let along = d.x * t.x + d.y * t.y;
    let across = (d.x * t.y - d.y * t.x).abs();
    if along.abs() >= across {
        if along > 0.0 {
            Cause::Overshoot
        } else {
            Cause::Undershoot
        }
    } else {
        Cause::OffTarget
    }
}

/// Returns (parts hit, parts total, combo broke, cause).
fn score_slider(o: &Object, frames: &[Frame], r: f64, head_hit: bool) -> (u32, u32, bool, Option<Cause>) {
    let mut hit = u32::from(head_hit);
    let mut total = 1;
    let mut broke = !head_hit;
    let mut cause = None;
    for c in &o.checkpoints {
        total += 1;
        let held = held_at(frames, c.time);
        let near = cursor_at(frames, c.time).map(|p| p.dist(c.pos) <= r * FOLLOW_RADIUS).unwrap_or(false);
        if held && near {
            hit += 1;
        } else {
            if c.kind != CheckpointKind::Tail {
                broke = true;
            }
            if cause.is_none() {
                cause = Some(if !held { Cause::SliderReleased } else { Cause::SliderLeftFollow });
            }
        }
    }
    (hit, total, broke, cause)
}

#[cfg(any(test, feature = "fixtures"))]
#[doc(hidden)]
pub mod tests_support {
    use super::*;

    /// Builds frames that tap each object at `offset` ms with the cursor
    /// placed by `place`, alternating keys, holding through sliders.
    pub fn synth(map: &PreparedMap, offset: impl Fn(usize) -> f64, place: impl Fn(usize, Pos) -> Pos) -> Vec<Frame> {
        let mut frames = Vec::new();
        let mut t = 0.0;
        for (i, o) in map.objects.iter().enumerate() {
            let p = place(i, o.pos);
            let key = if i % 2 == 0 { 5 } else { 10 };
            let hit_t = o.start_time + offset(i);
            // move to the note, then press, then hold/follow
            while t < hit_t - 16.0 {
                frames.push(Frame { time_ms: t, x: p.x as f32, y: p.y as f32, keys: 0 });
                t += 16.0;
            }
            frames.push(Frame { time_ms: hit_t, x: p.x as f32, y: p.y as f32, keys: key });
            t = hit_t + 1.0;
            for c in &o.checkpoints {
                while t < c.time + 4.0 {
                    frames.push(Frame { time_ms: t, x: c.pos.x as f32, y: c.pos.y as f32, keys: key });
                    t += 8.0;
                }
            }
            frames.push(Frame { time_ms: t.max(o.end_time + 10.0), x: p.x as f32, y: p.y as f32, keys: 0 });
            t = t.max(o.end_time + 10.0) + 1.0;
        }
        frames
    }
}

#[cfg(test)]
mod tests {
    use super::tests_support::synth;
    use super::*;
    use crate::map::{fixture::MAP, prepare};
    use ocoach_readers::mods::Mods;

    fn counts(ev: &[HitEvent]) -> [usize; 4] {
        let mut c = [0; 4];
        for e in ev {
            c[match e.judgement {
                Judgement::Great => 0,
                Judgement::Ok => 1,
                Judgement::Meh => 2,
                Judgement::Miss => 3,
            }] += 1;
        }
        c
    }

    #[test]
    fn perfect_play_is_all_greats() {
        let m = prepare(MAP.as_bytes(), Mods(0)).unwrap();
        let f = synth(&m, |_| 0.0, |_, p| p);
        let ev = judge(&m, &f, &JudgeConfig { lazer: false });
        assert_eq!(counts(&ev), [11, 0, 0, 0], "{ev:#?}");
        assert!(ev.iter().all(|e| !e.slider_break));
    }

    #[test]
    fn timing_errors_give_100s_with_direction() {
        let m = prepare(MAP.as_bytes(), Mods(0)).unwrap();
        // OD8: 300 window 32ms, 100 window 76ms
        let f = synth(
            &m,
            |i| {
                if i == 1 {
                    -60.0
                } else if i == 2 {
                    60.0
                } else {
                    0.0
                }
            },
            |_, p| p,
        );
        let ev = judge(&m, &f, &JudgeConfig { lazer: false });
        assert_eq!(ev[1].judgement, Judgement::Ok);
        assert_eq!(ev[1].cause, Some(Cause::Early));
        assert_eq!(ev[2].cause, Some(Cause::Late));
        assert!((ev[2].offset.unwrap() - 60.0).abs() < 1e-6);
    }

    #[test]
    fn aim_misses_are_classified() {
        let m = prepare(MAP.as_bytes(), Mods(0)).unwrap();
        // object 6 at (60,300) comes from (450,300): travel is -x. Overshoot = further -x.
        let f = synth(
            &m,
            |_| 0.0,
            |i, p| {
                if i == 6 {
                    Pos::new(p.x - 60.0, p.y)
                } else if i == 5 {
                    Pos::new(p.x - 70.0, p.y)
                } else {
                    p
                }
            },
        );
        let ev = judge(&m, &f, &JudgeConfig { lazer: false });
        assert_eq!(ev[6].judgement, Judgement::Miss);
        assert_eq!(ev[6].cause, Some(Cause::Overshoot));
        // object 5 at (450,300) comes from (220,100); pressing 70px to its left is short of it
        assert_eq!(ev[5].judgement, Judgement::Miss);
        assert_eq!(ev[5].cause, Some(Cause::Undershoot));
    }

    #[test]
    fn skipped_notes_and_slider_breaks() {
        let m = prepare(MAP.as_bytes(), Mods(0)).unwrap();
        let mut f = synth(&m, |_| 0.0, |_, p| p);
        // drop every frame from 900ms to 1100ms: the first note is skipped
        let first = m.objects[0].start_time;
        f.retain(|fr| !(fr.time_ms > first - 100.0 && fr.time_ms < first + 100.0) || fr.keys == 0 && false);
        f.push(Frame { time_ms: first, x: 500.0, y: 380.0, keys: 0 });
        f.sort_by(|a, b| a.time_ms.total_cmp(&b.time_ms));
        // release keys in the middle of the slider
        let s = &m.objects[7];
        for fr in f.iter_mut() {
            if fr.time_ms > s.start_time + 20.0 && fr.time_ms < s.end_time + 5.0 {
                fr.keys = 0;
            }
        }
        let ev = judge(&m, &f, &JudgeConfig { lazer: false });
        assert_eq!(ev[0].judgement, Judgement::Miss);
        assert_eq!(ev[0].cause, Some(Cause::Skipped));
        assert_ne!(ev[7].judgement, Judgement::Great);
        assert_eq!(ev[7].cause, Some(Cause::SliderReleased));
    }

    #[test]
    fn aim_direction_math() {
        let t = Some(Pos::new(1.0, 0.0));
        assert_eq!(aim_direction(Pos::new(0.0, 0.0), Pos::new(10.0, 1.0), t), Cause::Overshoot);
        assert_eq!(aim_direction(Pos::new(0.0, 0.0), Pos::new(-10.0, 1.0), t), Cause::Undershoot);
        assert_eq!(aim_direction(Pos::new(0.0, 0.0), Pos::new(1.0, 10.0), t), Cause::OffTarget);
    }
}
