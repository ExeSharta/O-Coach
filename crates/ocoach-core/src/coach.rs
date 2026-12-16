//! Coaching: the skill profile, weaknesses, post-play fixes and map picks.
//!
//! Every number here is a transparent heuristic over your own analysed
//! plays (engine v1). The UI shows the evidence next to each claim so a
//! player can judge it, and the formulas are documented in ARCHITECTURE.md.

use std::collections::HashMap;

use ocoach_analysis::analysis::Analysis;
use ocoach_analysis::judge::Cause;
use ocoach_analysis::patterns::Pattern;
use ocoach_analysis::pp::PpMap;
use ocoach_readers::mods::Mods;
use ocoach_store::rusqlite::{params, OptionalExtension, ToSql};

use crate::contract::*;
use crate::maps::{map_from_row, MAP_COLS};
use crate::util::{mean, now_ms};
use crate::Core;

pub const AXES: [&str; 6] = ["aim", "speed", "stamina", "reading", "accuracy", "tech"];

/// Library tag that trains each pattern.
pub fn tag_for(p: Pattern) -> Option<&'static str> {
    Some(match p {
        Pattern::Stream => "streams",
        Pattern::Burst => "bursts",
        Pattern::Jump => "jumps",
        Pattern::Slider => "sliders",
        Pattern::RhythmChange => "rhythm changes",
        _ => return None,
    })
}

fn axis_for(p: Pattern) -> &'static str {
    match p {
        Pattern::Stream | Pattern::Burst => "speed",
        Pattern::Jump => "aim",
        Pattern::Slider => "tech",
        Pattern::RhythmChange => "reading",
        _ => "accuracy",
    }
}

fn drill(tag: Option<&str>, stars: Option<f64>) -> SkillQuery {
    SkillQuery {
        skill: tag.map(String::from),
        stars_min: stars.map(|s| (s - 0.8).max(0.0)),
        stars_max: stars.map(|s| s - 0.2),
        tags: tag.map(|t| vec![t.to_string()]).unwrap_or_default(),
        ..Default::default()
    }
}

fn clamp100(x: f64) -> f64 {
    (x.clamp(0.0, 100.0) * 10.0).round() / 10.0
}

/// One analysed play, reduced to what the profile needs.
struct PlayFacts {
    accuracy: f64,
    ur: Option<f64>,
    mean_offset: Option<f64>,
    misses: u32,
    slider_breaks: u32,
    stars: f64,
    aim: f64,
    speed: f64,
    ar: f64,
    length_s: f64,
    objects_by_pattern: HashMap<Pattern, u32>,
    mistakes_by_pattern: HashMap<Pattern, u32>,
    causes: HashMap<Cause, u32>,
}

impl PlayFacts {
    fn from(a: &Analysis) -> Self {
        let mut objects_by_pattern = HashMap::new();
        for o in &a.objects {
            *objects_by_pattern.entry(o.pattern).or_insert(0) += 1;
        }
        let length_s = match (a.objects.first(), a.objects.last()) {
            (Some(f), Some(l)) => (l.time_ms - f.time_ms) / 1000.0 / a.rate.max(0.01),
            _ => 0.0,
        };
        Self {
            accuracy: a.accuracy,
            ur: a.ur_converted.or(a.ur),
            mean_offset: a.mean_offset_ms,
            misses: a.counts.miss,
            slider_breaks: a.slider_breaks,
            stars: a.map.stars,
            aim: a.map.aim,
            speed: a.map.speed,
            ar: a.map.ar,
            length_s,
            objects_by_pattern,
            mistakes_by_pattern: a.pattern_mistakes.iter().copied().collect(),
            causes: a.cause_summary.iter().copied().collect(),
        }
    }
    /// 0..1: how cleanly the play went.
    fn quality(&self) -> f64 {
        let n: u32 = self.objects_by_pattern.values().sum();
        let miss_rate = self.misses as f64 / n.max(1) as f64;
        ((self.accuracy / 100.0 - 0.8) / 0.2).clamp(0.0, 1.0) * (1.0 - miss_rate * 10.0).clamp(0.0, 1.0)
    }
}

/// "Comfort level" of a difficulty dimension: the 75th percentile of that
/// value over plays you played cleanly (quality >= 0.6).
fn comfort(plays: &[PlayFacts], f: impl Fn(&PlayFacts) -> f64) -> Option<f64> {
    let mut v: Vec<f64> = plays.iter().filter(|p| p.quality() >= 0.6).map(f).collect();
    if v.is_empty() {
        return None;
    }
    v.sort_by(f64::total_cmp);
    Some(v[((v.len() - 1) as f64 * 0.75).round() as usize])
}

fn compute_profile(plays: &[PlayFacts]) -> (Vec<(String, f64)>, Vec<Weakness>, SkillProfile) {
    let urs: Vec<f64> = plays.iter().filter_map(|p| p.ur).collect();
    let avg_ur = mean(&urs);
    let bias = mean(&plays.iter().filter_map(|p| p.mean_offset).collect::<Vec<_>>());
    let n = plays.len().max(1) as f64;
    let sb = plays.iter().map(|p| p.slider_breaks as f64).sum::<f64>() / n;
    let mpp = plays.iter().map(|p| p.misses as f64).sum::<f64>() / n;

    let mut pat_obj: HashMap<Pattern, u32> = HashMap::new();
    let mut pat_mis: HashMap<Pattern, u32> = HashMap::new();
    let mut causes: HashMap<Cause, u32> = HashMap::new();
    for p in plays {
        for (k, v) in &p.objects_by_pattern {
            *pat_obj.entry(*k).or_default() += v;
        }
        for (k, v) in &p.mistakes_by_pattern {
            *pat_mis.entry(*k).or_default() += v;
        }
        for (k, v) in &p.causes {
            *causes.entry(*k).or_default() += v;
        }
    }
    let rate = |p: Pattern| -> Option<f64> {
        let o = *pat_obj.get(&p)?;
        (o >= 30).then(|| *pat_mis.get(&p).unwrap_or(&0) as f64 / o as f64)
    };
    // success on a pattern, 0..100, where a 5% mistake rate is 0
    let success = |p: Pattern| rate(p).map(|r| clamp100(100.0 - r * 2000.0));

    let aim_c = comfort(plays, |p| p.aim);
    let speed_c = comfort(plays, |p| p.speed);
    let ar_c = comfort(plays, |p| p.ar);
    let long = plays.iter().filter(|p| p.length_s >= 180.0).collect::<Vec<_>>();
    let mut axes = Vec::new();
    // aim/speed: comfort star rating of that dimension, 4.0 aim stars = 100
    if let Some(a) = aim_c {
        let s = success(Pattern::Jump).unwrap_or(50.0);
        axes.push(("aim".to_string(), clamp100(a / 4.0 * 85.0 + s * 0.15)));
    }
    if let Some(sp) = speed_c {
        let s = success(Pattern::Stream).unwrap_or(50.0);
        axes.push(("speed".to_string(), clamp100(sp / 3.5 * 85.0 + s * 0.15)));
    }
    // stamina: clean long plays and stream success
    let stamina = if long.is_empty() {
        success(Pattern::Stream).map(|s| s * 0.6)
    } else {
        Some(clamp100(
            long.iter().map(|p| p.quality()).sum::<f64>() / long.len() as f64 * 70.0 + success(Pattern::Stream).unwrap_or(50.0) * 0.3,
        ))
    };
    if let Some(s) = stamina {
        axes.push(("stamina".to_string(), clamp100(s)));
    }
    // reading: comfortable AR, AR 7 = 0 and AR 11 = 100, nudged by rhythm-change success
    if let Some(ar) = ar_c {
        let r = success(Pattern::RhythmChange).unwrap_or(50.0);
        axes.push(("reading".to_string(), clamp100((ar - 7.0) / 4.0 * 85.0 + r * 0.15)));
    }
    // accuracy: UR 70 = 100, UR 250 = 0
    if let Some(u) = avg_ur {
        axes.push(("accuracy".to_string(), clamp100((250.0 - u) / 1.8)));
    }
    // tech: slider control
    let slider_s = success(Pattern::Slider).unwrap_or(60.0);
    axes.push(("tech".to_string(), clamp100(slider_s * 0.7 + (100.0 - sb * 20.0).max(0.0) * 0.3)));

    // weaknesses: patterns with the worst mistake rate relative to the average
    let total_o: u32 = pat_obj.values().sum();
    let total_m: u32 = pat_mis.values().sum();
    let avg_rate = total_m as f64 / total_o.max(1) as f64;
    let comfort_stars = comfort(plays, |p| p.stars);
    let mut ws: Vec<(f64, Weakness)> = Vec::new();
    for &p in pat_obj.keys() {
        let (Some(r), Some(tag)) = (rate(p), tag_for(p)) else { continue };
        if r > avg_rate * 1.3 && pat_mis.get(&p).copied().unwrap_or(0) >= 5 {
            ws.push((
                r / avg_rate.max(1e-9),
                Weakness {
                    axis: axis_for(p).into(),
                    title: format!("Mistakes in {tag}"),
                    evidence: format!(
                        "{:.1}% of your {} notes were mistakes, against {:.1}% overall ({} plays).",
                        r * 100.0,
                        p.as_str().replace('_', " "),
                        avg_rate * 100.0,
                        plays.len()
                    ),
                    drill: drill(Some(tag), comfort_stars),
                },
            ));
        }
    }
    if let Some(b) = bias {
        if b.abs() >= 6.0 {
            ws.push((
                b.abs() / 6.0,
                Weakness {
                    axis: "accuracy".into(),
                    title: if b < 0.0 { "You tap early".into() } else { "You tap late".into() },
                    evidence: format!(
                        "Your average hit is {:.1} ms {} over {} plays. Try a universal offset of {:+.0} ms, or focus on the beat.",
                        b.abs(),
                        if b < 0.0 { "early" } else { "late" },
                        plays.len(),
                        -b
                    ),
                    drill: drill(None, comfort_stars.map(|s| s - 0.5)),
                },
            ));
        }
    }
    let aim_c2 = causes.get(&Cause::Overshoot).copied().unwrap_or(0) + causes.get(&Cause::Undershoot).copied().unwrap_or(0);
    let timing_c = causes.get(&Cause::Early).copied().unwrap_or(0) + causes.get(&Cause::Late).copied().unwrap_or(0);
    if aim_c2 > timing_c * 2 && aim_c2 >= 10 {
        let over = causes.get(&Cause::Overshoot).copied().unwrap_or(0);
        let under = aim_c2 - over;
        ws.push((
            1.5,
            Weakness {
                axis: "aim".into(),
                title: if over >= under { "You overshoot jumps".into() } else { "You undershoot jumps".into() },
                evidence: format!("{over} overshoots and {under} undershoots, against {timing_c} timing mistakes."),
                drill: drill(Some("jumps"), comfort_stars),
            },
        ));
    }
    ws.sort_by(|a, b| b.0.total_cmp(&a.0));
    let weaknesses: Vec<Weakness> = ws.into_iter().map(|w| w.1).take(4).collect();
    let profile = SkillProfile {
        plays_used: plays.len() as u32,
        axes: vec![],
        weaknesses: weaknesses.clone(),
        avg_ur,
        mean_bias_ms: bias,
        slider_breaks_per_play: (sb * 10.0).round() / 10.0,
        misses_per_play: (mpp * 10.0).round() / 10.0,
        comfort_stars: comfort_stars.map(|s| (s * 100.0).round() / 100.0),
        previous_taken_at: None,
    };
    (axes, weaknesses, profile)
}

/// Fixes for one play, most useful first (at most three).
pub fn fixes_for(a: &Analysis, stars: f64) -> Vec<Fix> {
    let mut out = Vec::new();
    if let Some(&(p, n)) = a.pattern_mistakes.iter().filter(|(p, _)| tag_for(*p).is_some()).max_by_key(|(_, n)| *n) {
        if n >= 3 {
            let tag = tag_for(p).unwrap();
            out.push(Fix {
                title: format!("Drill {tag}"),
                detail: format!("{n} of your mistakes were in {tag}. Practise maps with {tag} a little below this one."),
                drill: drill(Some(tag), Some(stars)),
            });
        }
    }
    if let Some(&(c, n)) = a.cause_summary.iter().max_by_key(|(_, n)| *n) {
        let text = match c {
            Cause::Overshoot => Some(("Slow your jumps down", "You landed past the circle. Aim to stop on the note, not through it.")),
            Cause::Undershoot => Some(("Reach further", "You stopped short of the circle. Commit to the full jump distance.")),
            Cause::Early => Some(("Wait for the beat", "Most errors were early taps. Listen to the beat instead of the approach circle.")),
            Cause::Late => {
                Some(("Tap a little sooner", "Most errors were late taps; you may be reacting instead of following the rhythm."))
            }
            Cause::NoTap => Some(("Keep tapping", "Your cursor was on the note but no key was pressed. Watch for missed taps in streams.")),
            Cause::SliderReleased | Cause::SliderLeftFollow => {
                Some(("Hold your sliders", "Slider breaks came from releasing early or leaving the follow circle."))
            }
            _ => None,
        };
        if let (Some((t, d)), true) = (text, n >= 3) {
            let tag = match c {
                Cause::Overshoot | Cause::Undershoot => Some("jumps"),
                Cause::SliderReleased | Cause::SliderLeftFollow => Some("sliders"),
                _ => None,
            };
            out.push(Fix { title: t.into(), detail: format!("{d} ({n} times)"), drill: drill(tag, Some(stars)) });
        }
    }
    if let Some(m) = a.mean_offset_ms {
        if m.abs() >= 8.0 {
            out.push(Fix {
                title: "Check your offset".into(),
                detail: format!(
                    "Your hits averaged {:.0} ms {}. If this holds over many plays, adjust your universal offset by {:+.0} ms.",
                    m.abs(),
                    if m < 0.0 { "early" } else { "late" },
                    -m
                ),
                drill: drill(None, Some(stars)),
            });
        }
    }
    out.truncate(3);
    out
}

impl Core {
    fn recent_analyses(&self, n: u32) -> AppResult<Vec<Analysis>> {
        let db = self.db();
        let mut st = db.conn.prepare(
            "SELECT a.json FROM analysis a JOIN score s ON s.id = a.score_id WHERE a.engine_version = ?1 ORDER BY s.played_at DESC LIMIT ?2",
        )?;
        let v = st
            .query_map(params![ocoach_analysis::ENGINE_VERSION, n], |r| r.get::<_, String>(0))?
            .filter_map(|j| j.ok().and_then(|j| serde_json::from_str::<Analysis>(&j).ok()))
            .collect();
        Ok(v)
    }

    /// Skill profile over your last `weakness_window` analysed plays, with the
    /// previous snapshot (at least a day old) for deltas. Saves a snapshot daily.
    pub fn get_skill_profile(&self) -> AppResult<SkillProfile> {
        let window = self.get_settings()?.weakness_window.clamp(10, 500);
        let plays: Vec<PlayFacts> = self.recent_analyses(window)?.iter().map(PlayFacts::from).collect();
        let (axes, _, mut profile) = compute_profile(&plays);
        let now = now_ms();
        let prev: Option<(i64, String)> = self
            .db()
            .conn
            .query_row(
                "SELECT taken_at, json FROM skill_snapshot WHERE taken_at <= ?1 ORDER BY taken_at DESC LIMIT 1",
                [now - 86_400_000],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let prev_map: HashMap<String, f64> = prev.as_ref().and_then(|(_, j)| serde_json::from_str(j).ok()).unwrap_or_default();
        profile.previous_taken_at = prev.map(|p| p.0);
        profile.axes = AXES
            .iter()
            .filter_map(|ax| {
                let v = axes.iter().find(|(a, _)| a == ax)?.1;
                let previous = prev_map.get(*ax).copied();
                Some(SkillValue { axis: (*ax).into(), value: v, previous, delta: previous.map(|p| ((v - p) * 10.0).round() / 10.0) })
            })
            .collect();
        if !plays.is_empty() {
            let last: Option<i64> = self.db().conn.query_row("SELECT MAX(taken_at) FROM skill_snapshot", [], |r| r.get(0))?;
            if last.map_or(true, |l| now - l >= 86_400_000) {
                let m: HashMap<&str, f64> = axes.iter().map(|(a, v)| (a.as_str(), *v)).collect();
                self.db().conn.execute(
                    "INSERT OR REPLACE INTO skill_snapshot(taken_at, json) VALUES (?1, ?2)",
                    params![now, serde_json::to_string(&m).unwrap_or_default()],
                )?;
            }
        }
        Ok(profile)
    }

    /// Maps from your library that train a skill at your level.
    pub fn search_by_skill(&self, q: &SkillQuery) -> AppResult<PickPage> {
        let mut q = q.clone();
        if q.auto {
            let p = self.get_skill_profile()?;
            if let Some(w) = p.weaknesses.first() {
                let d = &w.drill;
                q.skill = q.skill.or(d.skill.clone());
                if q.tags.is_empty() {
                    q.tags = d.tags.clone();
                }
                q.stars_min = q.stars_min.or(d.stars_min);
                q.stars_max = q.stars_max.or(d.stars_max);
            } else if let Some(c) = p.comfort_stars {
                q.stars_min = q.stars_min.or(Some(c - 0.5));
                q.stars_max = q.stars_max.or(Some(c + 0.3));
            }
        }
        let mut wh = vec!["b.stars IS NOT NULL".to_string()];
        let mut ps: Vec<Box<dyn ToSql>> = vec![];
        let mut push = |w: &str, v: Box<dyn ToSql>| {
            wh.push(w.to_string());
            ps.push(v);
        };
        if let Some(v) = q.stars_min {
            push("b.stars >= ?", Box::new(v));
        }
        if let Some(v) = q.stars_max {
            push("b.stars <= ?", Box::new(v));
        }
        if let Some(v) = q.bpm_min {
            push("b.bpm >= ?", Box::new(v));
        }
        if let Some(v) = q.bpm_max {
            push("b.bpm <= ?", Box::new(v));
        }
        let mut tags = q.tags.clone();
        if let Some(s) = &q.skill {
            if !tags.contains(s) {
                tags.push(s.clone());
            }
        }
        for t in &tags {
            push("EXISTS (SELECT 1 FROM map_tag t WHERE t.md5 = b.md5 AND t.tag = ?)", Box::new(t.to_lowercase()));
        }
        let w = wh.join(" AND ");
        // fit: tag confidence (60%) + closeness to the middle of the star range (40%)
        let mid = match (q.stars_min, q.stars_max) {
            (Some(a), Some(b)) => (a + b) / 2.0,
            (Some(a), None) => a + 0.3,
            (None, Some(b)) => b - 0.3,
            _ => 0.0,
        };
        let tag_list = if tags.is_empty() { "''".to_string() } else { tags.iter().map(|_| "?").collect::<Vec<_>>().join(",") };
        let fit_sql = format!(
            "(COALESCE((SELECT AVG(t.confidence) FROM map_tag t WHERE t.md5 = b.md5 AND t.tag IN ({tag_list})), 0.5) * 60.0
              + MAX(0.0, 40.0 - ABS(b.stars - {mid}) * 40.0))"
        );
        let mut all_ps: Vec<&dyn ToSql> = ps.iter().map(|b| b.as_ref()).collect();
        let lower: Vec<String> = tags.iter().map(|t| t.to_lowercase()).collect();
        let db = self.db();
        let total: u32 = db.conn.query_row(&format!("SELECT COUNT(*) FROM beatmap b WHERE {w}"), all_ps.as_slice(), |r| r.get(0))?;
        let mut sel_ps: Vec<&dyn ToSql> = lower.iter().map(|s| s as &dyn ToSql).collect();
        sel_ps.append(&mut all_ps);
        let sql = format!(
            "SELECT {MAP_COLS}, {fit_sql} AS fit FROM beatmap b WHERE {w} ORDER BY fit DESC, b.stars LIMIT {} OFFSET {}",
            q.page.limit(),
            q.page.offset()
        );
        let mut st = db.conn.prepare(&sql)?;
        let rows: Vec<(MapSummary, f64)> =
            st.query_map(sel_ps.as_slice(), |r| Ok((map_from_row(r)?, r.get::<_, f64>(21)?)))?.collect::<Result<_, _>>()?;
        drop(st);
        drop(db);
        let mods = Mods::from_acronyms(q.mods.as_deref().unwrap_or(""));
        let items = rows
            .into_iter()
            .map(|(map, fit)| {
                let (pp_ss, pp_98) = self
                    .load_osu_bytes(&map.md5)
                    .ok()
                    .and_then(|b| PpMap::from_bytes(&b).ok())
                    .map(|pm| {
                        let t = pm.pp_table(mods, &[98.0, 100.0]);
                        (t.get(1).map(|x| x.pp), t.first().map(|x| x.pp))
                    })
                    .unwrap_or((None, None));
                let reason = match (&q.skill, map.stars) {
                    (Some(s), Some(st)) => format!("{s} at {st:.2}★, {:.0} BPM", map.bpm),
                    (None, Some(st)) => format!("{st:.2}★ near your comfort level"),
                    _ => String::new(),
                };
                MapPick { fit: fit.round().clamp(0.0, 100.0) as u32, reason, pp_ss, pp_98, map }
            })
            .collect::<Vec<_>>();
        let next = q.page.offset() + items.len() as u32;
        Ok(PickPage { next_cursor: (next < total).then_some(next), total, items, resolved: q })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts(acc: f64, ur: f64, stars: f64, jumps: u32, jump_miss: u32) -> PlayFacts {
        PlayFacts {
            accuracy: acc,
            ur: Some(ur),
            mean_offset: Some(-9.0),
            misses: jump_miss,
            slider_breaks: 1,
            stars,
            aim: stars / 2.0,
            speed: stars / 2.2,
            ar: 9.3,
            length_s: 120.0,
            objects_by_pattern: [(Pattern::Jump, jumps), (Pattern::Stream, 200), (Pattern::Single, 300)].into_iter().collect(),
            mistakes_by_pattern: [(Pattern::Jump, jump_miss), (Pattern::Stream, 1)].into_iter().collect(),
            causes: [(Cause::Overshoot, jump_miss), (Cause::Early, 1)].into_iter().collect(),
        }
    }

    #[test]
    fn profile_finds_jump_weakness_and_early_bias() {
        let plays: Vec<PlayFacts> = (0..10).map(|i| facts(96.0, 120.0 + i as f64, 5.0, 100, 4)).collect();
        let (axes, ws, p) = compute_profile(&plays);
        assert_eq!(p.plays_used, 10);
        assert!(axes.iter().any(|(a, v)| a == "accuracy" && (*v - 69.2).abs() < 1.0), "{axes:?}");
        assert!(ws.iter().any(|w| w.title == "Mistakes in jumps"), "{ws:?}");
        assert!(ws.iter().any(|w| w.title == "You tap early"));
        assert!(ws.iter().any(|w| w.title == "You overshoot jumps"));
        assert_eq!(ws.iter().find(|w| w.title == "Mistakes in jumps").unwrap().drill.tags, vec!["jumps"]);
    }

    #[test]
    fn empty_profile_is_safe() {
        let (axes, ws, p) = compute_profile(&[]);
        assert_eq!(p.plays_used, 0);
        assert!(ws.is_empty());
        assert_eq!(axes.len(), 1); // tech has a neutral default
    }
}
