//! Pattern detection from the map alone: streams, bursts, jumps, sliders,
//! rhythm changes. Gives each object a local pattern and the map a tag set.

use serde::{Deserialize, Serialize};

use crate::map::{ObjectKind, PreparedMap};

#[derive(Copy, Clone, Debug, Serialize, Deserialize, PartialEq, Eq, Hash, PartialOrd, Ord, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
pub enum Pattern {
    Stream,
    Burst,
    Jump,
    Slider,
    Spinner,
    RhythmChange,
    Single,
}

impl Pattern {
    pub fn as_str(self) -> &'static str {
        match self {
            Pattern::Stream => "stream",
            Pattern::Burst => "burst",
            Pattern::Jump => "jump",
            Pattern::Slider => "slider",
            Pattern::Spinner => "spinner",
            Pattern::RhythmChange => "rhythm_change",
            Pattern::Single => "single",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, ts_rs::TS)]
pub struct MapTag {
    pub tag: String,
    /// 0..1, share of the map's objects (or strength) behind the tag.
    pub confidence: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, ts_rs::TS)]
pub struct PatternSection {
    pub start_ms: f64,
    pub end_ms: f64,
    pub pattern: Pattern,
    pub objects: u32,
}

/// Per-object pattern labels, in map order.
pub fn label_objects(map: &PreparedMap) -> Vec<Pattern> {
    let objs = &map.objects;
    let n = objs.len();
    let mut labels = vec![Pattern::Single; n];
    let r = map.radius;
    // Intervals: time from previous object's start (circles) or end.
    let quarter = |i: usize| objs[i].beat_len / 4.0;
    let is_tight = |i: usize| -> bool {
        // object i follows i-1 at about 1/4 beat (or faster) and both are circles/slider heads
        i > 0
            && objs[i].kind != ObjectKind::Spinner
            && objs[i - 1].kind != ObjectKind::Spinner
            && objs[i].start_time - objs[i - 1].start_time <= quarter(i) * 1.15
    };
    // Runs of tight notes.
    let mut i = 0;
    while i < n {
        let mut j = i;
        while j + 1 < n && is_tight(j + 1) {
            j += 1;
        }
        let len = j - i + 1;
        if len >= 5 {
            for l in &mut labels[i..=j] {
                *l = Pattern::Stream;
            }
        } else if len >= 3 {
            for l in &mut labels[i..=j] {
                *l = Pattern::Burst;
            }
        }
        i = j + 1;
    }
    for k in 0..n {
        let o = &objs[k];
        if o.kind == ObjectKind::Spinner {
            labels[k] = Pattern::Spinner;
            continue;
        }
        if labels[k] != Pattern::Single {
            continue;
        }
        if o.kind == ObjectKind::Slider {
            labels[k] = Pattern::Slider;
            continue;
        }
        if k > 0 {
            let prev = &objs[k - 1];
            let dt = o.start_time - prev.end_time;
            let dist = o.pos.dist(prev.end_pos);
            if dt <= o.beat_len / 2.0 * 1.15 && dist > 2.5 * r {
                labels[k] = Pattern::Jump;
                continue;
            }
            if k > 1 {
                let a = objs[k - 1].start_time - objs[k - 2].start_time;
                let b = o.start_time - prev.start_time;
                if a > 0.0 && b > 0.0 && (a / b > 1.45 || b / a > 1.45) && (a / b - 2.0).abs() > 0.2 && (b / a - 2.0).abs() > 0.2 {
                    labels[k] = Pattern::RhythmChange;
                }
            }
        }
    }
    labels
}

/// Merges consecutive labels into sections (for the map timeline).
pub fn sections(map: &PreparedMap, labels: &[Pattern]) -> Vec<PatternSection> {
    let mut out: Vec<PatternSection> = Vec::new();
    for (o, &p) in map.objects.iter().zip(labels) {
        match out.last_mut() {
            Some(s) if s.pattern == p && o.start_time - s.end_ms < 1000.0 => {
                s.end_ms = o.end_time;
                s.objects += 1;
            }
            _ => out.push(PatternSection { start_ms: o.start_time, end_ms: o.end_time, pattern: p, objects: 1 }),
        }
    }
    out
}

/// Map-level skill tags.
pub fn tags(map: &PreparedMap, labels: &[Pattern], bpm: f64) -> Vec<MapTag> {
    let n = labels.len().max(1) as f64;
    let share = |p: Pattern| labels.iter().filter(|&&l| l == p).count() as f64 / n;
    let mut out = Vec::new();
    let mut push = |tag: &str, c: f64| {
        if c > 0.0 {
            out.push(MapTag { tag: tag.into(), confidence: (c * 100.0).round() / 100.0 });
        }
    };
    let streams = share(Pattern::Stream);
    if streams >= 0.15 {
        push("streams", (streams * 2.0).min(1.0));
        if bpm >= 200.0 {
            push("speed streams", (streams * 2.0).min(1.0));
        }
        // spaced streams: average spacing in streams > 1.5 radii
        let spaced: Vec<f64> = (1..map.objects.len())
            .filter(|&i| labels[i] == Pattern::Stream && labels[i - 1] == Pattern::Stream)
            .map(|i| map.objects[i].pos.dist(map.objects[i - 1].pos))
            .collect();
        if !spaced.is_empty() && spaced.iter().sum::<f64>() / spaced.len() as f64 > 1.5 * map.radius {
            push("spaced streams", (streams * 2.0).min(1.0));
        }
    }
    let bursts = share(Pattern::Burst);
    if bursts >= 0.1 {
        push("bursts", (bursts * 3.0).min(1.0));
    }
    let jumps = share(Pattern::Jump);
    if jumps >= 0.15 {
        push("jumps", (jumps * 2.0).min(1.0));
        let wide = (1..map.objects.len())
            .filter(|&i| labels[i] == Pattern::Jump)
            .filter(|&i| map.objects[i].pos.dist(map.objects[i - 1].end_pos) > 5.0 * map.radius)
            .count() as f64
            / n;
        if wide >= 0.05 {
            push("wide jumps", (wide * 4.0).min(1.0));
        }
    }
    let sliders = share(Pattern::Slider);
    if sliders >= 0.3 {
        push("sliders", sliders.min(1.0));
    }
    let rhythm = share(Pattern::RhythmChange);
    if rhythm >= 0.05 {
        push("rhythm changes", (rhythm * 5.0).min(1.0));
    }
    let ar = map.difficulty.effective_ar();
    if ar >= 10.3 {
        push("high ar", ((ar - 10.0) / 1.0).clamp(0.3, 1.0));
    } else if ar <= 8.0 {
        push("low ar", ((9.0 - ar) / 3.0).clamp(0.3, 1.0));
    }
    // stamina: longest stream run in seconds
    let mut longest = 0.0f64;
    let mut start: Option<f64> = None;
    for (o, &l) in map.objects.iter().zip(labels) {
        if l == Pattern::Stream {
            let s = *start.get_or_insert(o.start_time);
            longest = longest.max(o.start_time - s);
        } else {
            start = None;
        }
    }
    if longest >= 8000.0 {
        push("stamina", (longest / 20_000.0).clamp(0.4, 1.0));
    }
    out.sort_by(|a, b| b.confidence.total_cmp(&a.confidence));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::map::{fixture::MAP, prepare};
    use ocoach_readers::mods::Mods;

    #[test]
    fn labels_fixture() {
        let m = prepare(MAP.as_bytes(), Mods(0)).unwrap();
        let l = label_objects(&m);
        assert_eq!(&l[0..5], &[Pattern::Stream; 5]);
        assert_eq!(l[5], Pattern::Jump);
        assert_eq!(l[6], Pattern::Jump);
        assert_eq!(l[7], Pattern::Slider);
        assert_eq!(l[10], Pattern::Spinner);
        let s = sections(&m, &l);
        assert_eq!(s[0].pattern, Pattern::Stream);
        assert_eq!(s[0].objects, 5);
        let t = tags(&m, &l, 180.0);
        assert!(t.iter().any(|t| t.tag == "streams"));
        assert!(t.iter().any(|t| t.tag == "jumps"));
    }
}
