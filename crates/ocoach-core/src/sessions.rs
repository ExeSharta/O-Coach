//! Play sessions, warm-up detection, streaks, goals, the activity calendar,
//! weekly reports and the progress timeline.
//!
//! Day boundaries use the UI's local UTC offset (`tz_offset_min`, minutes
//! east of UTC, i.e. `-new Date().getTimezoneOffset()`).

use std::collections::{BTreeMap, HashMap};

use ocoach_store::rusqlite::{params, OptionalExtension};

use crate::contract::*;
use crate::scores::{score_from_row, SCORE_COLS};
use crate::util::{date_string, day_number, mean, median, now_ms};
use crate::Core;

const DAY: i64 = 86_400_000;
/// A session's last play still counts as practice for this long.
const TAIL_MS: i64 = 3 * 60_000;

/// Groups sorted play times into sessions split by gaps longer than `gap_ms`.
pub fn group(times: &[i64], gap_ms: i64) -> Vec<std::ops::Range<usize>> {
    let mut out = Vec::new();
    let mut start = 0;
    for i in 1..=times.len() {
        if i == times.len() || times[i] - times[i - 1] > gap_ms {
            if i > start {
                out.push(start..i);
            }
            start = i;
        }
    }
    out
}

/// Index of the first play after warm-up: the first play whose UR is within
/// 10% of the session's settled level (median of the second half). `None`
/// when the session is too short or never had a warm-up.
pub fn warmup_end(urs: &[Option<f64>]) -> Option<usize> {
    let known: Vec<(usize, f64)> = urs.iter().enumerate().filter_map(|(i, u)| u.map(|u| (i, u))).collect();
    if known.len() < 4 {
        return None;
    }
    let mut second: Vec<f64> = known[known.len() / 2..].iter().map(|x| x.1).collect();
    let settled = median(&mut second)?;
    let first_ok = known.iter().position(|(_, u)| *u <= settled * 1.10)?;
    (first_ok > 0).then(|| known[first_ok].0)
}

/// UR rising over the session: the last third is 12%+ above the best third.
pub fn ur_rising(urs: &[Option<f64>]) -> bool {
    let k: Vec<f64> = urs.iter().flatten().copied().collect();
    if k.len() < 6 {
        return false;
    }
    let t = k.len() / 3;
    let thirds = [mean(&k[..t]), mean(&k[t..2 * t]), mean(&k[2 * t..])];
    match thirds {
        [Some(a), Some(b), Some(c)] => c > a.min(b) * 1.12,
        _ => false,
    }
}

/// Current and longest run of consecutive days, from sorted unique day numbers.
pub fn streaks(days: &[i64], today: i64) -> Streak {
    let mut longest = 0u32;
    let mut run = 0u32;
    for (i, d) in days.iter().enumerate() {
        run = if i > 0 && *d == days[i - 1] + 1 { run + 1 } else { 1 };
        longest = longest.max(run);
    }
    let played_today = days.last() == Some(&today);
    // the current streak survives until the end of today
    let current = match days.last() {
        Some(&l) if l == today || l == today - 1 => run,
        _ => 0,
    };
    Streak { current_days: current, longest_days: longest, played_today }
}

impl Core {
    /// Rebuilds sessions from all scores. Cheap: one pass over play times.
    pub fn assign_sessions(&self) -> AppResult<()> {
        let gap = i64::from(self.get_settings()?.session_gap_minutes.max(5)) * 60_000;
        let mut store = self.db();
        let tx = store.conn.transaction()?;
        let rows: Vec<(String, i64, Option<f64>)> = {
            let mut st =
                tx.prepare("SELECT s.id, s.played_at, a.ur FROM score s LEFT JOIN analysis a ON a.score_id = s.id ORDER BY s.played_at")?;
            let v = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<Result<_, _>>()?;
            v
        };
        tx.execute("UPDATE score SET session_id = NULL", [])?;
        tx.execute("DELETE FROM session", [])?;
        let times: Vec<i64> = rows.iter().map(|r| r.1).collect();
        for range in group(&times, gap) {
            let plays = &rows[range.clone()];
            let urs: Vec<Option<f64>> = plays.iter().map(|p| p.2).collect();
            let warm = warmup_end(&urs).map(|i| plays[i].1);
            tx.execute(
                "INSERT INTO session(start_at, end_at, warmup_end_at, play_count) VALUES (?1, ?2, ?3, ?4)",
                params![plays[0].1, plays[plays.len() - 1].1, warm, plays.len() as i64],
            )?;
            let sid = tx.last_insert_rowid();
            let mut up = tx.prepare("UPDATE score SET session_id = ?1 WHERE id = ?2")?;
            for p in plays {
                up.execute(params![sid, p.0])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn list_sessions(&self, from_ms: i64, to_ms: i64) -> AppResult<Vec<Session>> {
        let db = self.db();
        let mut st = db.conn.prepare(
            "SELECT id, start_at, end_at, warmup_end_at FROM session WHERE end_at >= ?1 AND start_at < ?2 ORDER BY start_at DESC LIMIT 200",
        )?;
        let heads: Vec<(i64, i64, i64, Option<i64>)> =
            st.query_map(params![from_ms, to_ms], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?.collect::<Result<_, _>>()?;
        let mut pst = db.conn.prepare(
            "SELECT s.id, s.played_at, COALESCE(b.title, '(unknown map)'), s.accuracy, a.ur, s.nmiss
             FROM score s LEFT JOIN beatmap b ON b.md5 = s.beatmap_md5 LEFT JOIN analysis a ON a.score_id = s.id
             WHERE s.session_id = ?1 ORDER BY s.played_at",
        )?;
        let mut out = Vec::with_capacity(heads.len());
        for (id, start_at, end_at, warmup_end_at) in heads {
            let plays: Vec<SessionPlay> = pst
                .query_map([id], |r| {
                    Ok(SessionPlay {
                        score_id: r.get(0)?,
                        played_at: r.get(1)?,
                        title: r.get(2)?,
                        accuracy: r.get(3)?,
                        ur: r.get(4)?,
                        misses: r.get(5)?,
                    })
                })?
                .collect::<Result<_, _>>()?;
            let urs: Vec<Option<f64>> = plays.iter().map(|p| p.ur).collect();
            out.push(Session {
                id,
                start_at,
                end_at,
                warmup_end_at,
                avg_ur: mean(&urs.iter().flatten().copied().collect::<Vec<_>>()),
                avg_accuracy: mean(&plays.iter().map(|p| p.accuracy).collect::<Vec<_>>()).unwrap_or(0.0),
                ur_rising: ur_rising(&urs),
                plays,
            });
        }
        Ok(out)
    }

    fn play_days(&self, tz: i32) -> AppResult<Vec<i64>> {
        let db = self.db();
        let mut st = db.conn.prepare("SELECT played_at FROM score ORDER BY played_at")?;
        let mut days: Vec<i64> = st.query_map([], |r| r.get::<_, i64>(0))?.filter_map(Result::ok).map(|t| day_number(t, tz)).collect();
        days.dedup();
        Ok(days)
    }

    pub fn get_streak(&self, tz_offset_min: i32) -> AppResult<Streak> {
        Ok(streaks(&self.play_days(tz_offset_min)?, day_number(now_ms(), tz_offset_min)))
    }

    /// Plays per day for the last `days` days (calendar heatmap), oldest first.
    pub fn get_activity(&self, days: u32, tz_offset_min: i32) -> AppResult<Vec<DayActivity>> {
        let today = day_number(now_ms(), tz_offset_min);
        let first = today - i64::from(days.clamp(1, 800)) + 1;
        let from_ms = first * DAY - i64::from(tz_offset_min) * 60_000;
        let mut counts: BTreeMap<i64, u32> = (first..=today).map(|d| (d, 0)).collect();
        let db = self.db();
        let mut st = db.conn.prepare("SELECT played_at FROM score WHERE played_at >= ?1")?;
        for t in st.query_map([from_ms], |r| r.get::<_, i64>(0))?.flatten() {
            if let Some(c) = counts.get_mut(&day_number(t, tz_offset_min)) {
                *c += 1;
            }
        }
        Ok(counts.into_iter().map(|(d, plays)| DayActivity { date: date_string(d), plays }).collect())
    }

    /// Report for the week (Monday start) containing `day_ms`.
    pub fn get_weekly_report(&self, day_ms: i64, tz_offset_min: i32) -> AppResult<WeeklyReport> {
        let day = day_number(day_ms, tz_offset_min);
        // 1970-01-01 was a Thursday: Monday-based weekday = (day + 3) mod 7
        let monday = day - (day + 3).rem_euclid(7);
        let from = monday * DAY - i64::from(tz_offset_min) * 60_000;
        let to = from + 7 * DAY;
        let db = self.db();
        let (plays, avg_acc): (u32, Option<f64>) = db.conn.query_row(
            "SELECT COUNT(*), AVG(accuracy) FROM score WHERE played_at >= ?1 AND played_at < ?2",
            params![from, to],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let avg_ur: Option<f64> = db.conn.query_row(
            "SELECT AVG(a.ur) FROM analysis a JOIN score s ON s.id = a.score_id WHERE s.played_at >= ?1 AND s.played_at < ?2",
            params![from, to],
            |r| r.get(0),
        )?;
        let minutes_ms: i64 = db.conn.query_row(
            "SELECT COALESCE(SUM(end_at - start_at + ?3), 0) FROM session WHERE start_at >= ?1 AND start_at < ?2",
            params![from, to, TAIL_MS],
            |r| r.get(0),
        )?;
        let best_play = db
            .conn
            .query_row(
                &format!(
                    "SELECT {SCORE_COLS} FROM score s LEFT JOIN beatmap b ON b.md5 = s.beatmap_md5
                     WHERE s.played_at >= ?1 AND s.played_at < ?2 ORDER BY s.pp DESC NULLS LAST, s.accuracy DESC LIMIT 1"
                ),
                params![from, to],
                score_from_row,
            )
            .optional()?;
        let top_cause: Option<String> = db
            .conn
            .query_row(
                "SELECT m.cause FROM mistake m JOIN score s ON s.id = m.score_id
                 WHERE m.cause IS NOT NULL AND s.played_at >= ?1 AND s.played_at < ?2 GROUP BY m.cause ORDER BY COUNT(*) DESC LIMIT 1",
                params![from, to],
                |r| r.get(0),
            )
            .optional()?;
        Ok(WeeklyReport {
            week_start: date_string(monday),
            plays,
            practice_minutes: (minutes_ms / 60_000) as u32,
            avg_ur,
            avg_accuracy: avg_acc,
            best_play,
            top_cause: top_cause.and_then(|c| serde_json::from_value(serde_json::Value::String(c)).ok()),
        })
    }

    // ---- goals ---------------------------------------------------------

    pub fn add_goal(&self, g: &NewGoal) -> AppResult<Goal> {
        let unit = match g.kind.as_str() {
            "plays" => "plays",
            "practice_days" => "days",
            "ur_below" => "UR",
            "accuracy_above" => "%",
            "pp" => "pp",
            _ => return Err(AppError::new(ErrorCode::InvalidInput, "unknown goal kind")),
        };
        if !["week", "month"].contains(&g.period.as_str()) || !g.target.is_finite() || g.target <= 0.0 {
            return Err(AppError::new(ErrorCode::InvalidInput, "goal needs a positive target and a week or month period"));
        }
        let id = {
            let db = self.db();
            db.conn.execute(
                "INSERT INTO goal(kind, target, unit, period, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![g.kind, g.target, unit, g.period, now_ms()],
            )?;
            db.conn.last_insert_rowid()
        };
        self.list_goals(0)?.into_iter().find(|x| x.id == id).ok_or_else(|| AppError::new(ErrorCode::Internal, "goal vanished"))
    }

    pub fn delete_goal(&self, id: i64) -> AppResult<()> {
        self.db().conn.execute("DELETE FROM goal WHERE id = ?1", [id])?;
        Ok(())
    }

    /// Goals with progress over their current period.
    pub fn list_goals(&self, tz_offset_min: i32) -> AppResult<Vec<Goal>> {
        let rows: Vec<(i64, String, f64, String, String)> = {
            let db = self.db();
            let mut st = db.conn.prepare("SELECT id, kind, target, unit, period FROM goal ORDER BY id")?;
            let v = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))?.collect::<Result<_, _>>()?;
            v
        };
        let now = now_ms();
        let today = day_number(now, tz_offset_min);
        let mut out = Vec::new();
        for (id, kind, target, unit, period) in rows {
            let first_day = if period == "week" { today - (today + 3).rem_euclid(7) } else { first_of_month(today) };
            let from = first_day * DAY - i64::from(tz_offset_min) * 60_000;
            let db = self.db();
            let current: f64 = match kind.as_str() {
                "plays" => db.conn.query_row("SELECT COUNT(*) FROM score WHERE played_at >= ?1", [from], |r| r.get::<_, i64>(0))? as f64,
                "practice_days" => {
                    let mut st = db.conn.prepare("SELECT played_at FROM score WHERE played_at >= ?1")?;
                    let mut d: Vec<i64> =
                        st.query_map([from], |r| r.get::<_, i64>(0))?.flatten().map(|t| day_number(t, tz_offset_min)).collect();
                    d.sort_unstable();
                    d.dedup();
                    d.len() as f64
                }
                "ur_below" => db
                    .conn
                    .query_row("SELECT AVG(a.ur) FROM analysis a JOIN score s ON s.id = a.score_id WHERE s.played_at >= ?1", [from], |r| {
                        r.get::<_, Option<f64>>(0)
                    })?
                    .unwrap_or(0.0),
                "accuracy_above" => db
                    .conn
                    .query_row("SELECT AVG(accuracy) FROM score WHERE played_at >= ?1", [from], |r| r.get::<_, Option<f64>>(0))?
                    .unwrap_or(0.0),
                "pp" => db
                    .conn
                    .query_row("SELECT pp FROM profile_snapshot ORDER BY date DESC LIMIT 1", [], |r| r.get::<_, Option<f64>>(0))
                    .optional()?
                    .flatten()
                    .unwrap_or(0.0),
                _ => 0.0,
            };
            let done = match kind.as_str() {
                "ur_below" => current > 0.0 && current <= target,
                _ => current >= target,
            };
            out.push(Goal { id, kind, target, unit, period, current: (current * 100.0).round() / 100.0, done });
        }
        Ok(out)
    }

    // ---- progress ------------------------------------------------------

    /// Daily points: profile snapshots (from the API) joined with local plays and UR.
    pub fn get_progress(&self, days: u32, tz_offset_min: i32) -> AppResult<Vec<ProgressPoint>> {
        let today = day_number(now_ms(), tz_offset_min);
        let first = today - i64::from(days.clamp(1, 3650)) + 1;
        let from_ms = first * DAY - i64::from(tz_offset_min) * 60_000;
        let db = self.db();
        let mut local: HashMap<i64, (u32, Vec<f64>)> = HashMap::new();
        let mut st =
            db.conn.prepare("SELECT s.played_at, a.ur FROM score s LEFT JOIN analysis a ON a.score_id = s.id WHERE s.played_at >= ?1")?;
        for row in st.query_map([from_ms], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Option<f64>>(1)?)))?.flatten() {
            let e = local.entry(day_number(row.0, tz_offset_min)).or_default();
            e.0 += 1;
            if let Some(u) = row.1 {
                e.1.push(u);
            }
        }
        let mut snaps: HashMap<String, Snap> = HashMap::new();
        let mut st = db.conn.prepare("SELECT date, pp, global_rank, accuracy, play_count FROM profile_snapshot WHERE date >= ?1")?;
        for r in
            st.query_map([date_string(first)], |r| Ok((r.get::<_, String>(0)?, (r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))))?.flatten()
        {
            snaps.insert(r.0, r.1);
        }
        Ok((first..=today)
            .filter_map(|d| {
                let date = date_string(d);
                let s = snaps.get(&date);
                let l = local.get(&d);
                if s.is_none() && l.is_none() {
                    return None;
                }
                Some(ProgressPoint {
                    pp: s.and_then(|s| s.0),
                    global_rank: s.and_then(|s| s.1),
                    accuracy: s.and_then(|s| s.2),
                    play_count: s.and_then(|s| s.3),
                    avg_ur: l.and_then(|l| mean(&l.1)),
                    plays: l.map_or(0, |l| l.0),
                    date,
                })
            })
            .collect())
    }
}

/// pp, global rank, accuracy, play count from one profile snapshot.
type Snap = (Option<f64>, Option<i64>, Option<f64>, Option<i64>);

/// Day number of the first day of the month containing `day`.
fn first_of_month(day: i64) -> i64 {
    let s = date_string(day);
    let dom: i64 = s[8..10].parse().unwrap_or(1);
    day - (dom - 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grouping() {
        let t = [0, 60_000, 120_000, 10_000_000, 10_060_000];
        let g = group(&t, 30 * 60_000);
        assert_eq!(g, vec![0..3, 3..5]);
        assert!(group(&[], 1).is_empty());
    }

    #[test]
    fn warmup_and_fatigue() {
        let urs = [Some(160.0), Some(140.0), Some(110.0), Some(105.0), Some(100.0), Some(102.0)];
        assert_eq!(warmup_end(&urs), Some(2));
        assert_eq!(warmup_end(&[Some(100.0); 5]), None);
        assert!(ur_rising(&[Some(100.0), Some(100.0), Some(101.0), Some(99.0), Some(125.0), Some(130.0)]));
        assert!(!ur_rising(&[Some(100.0); 6]));
    }

    #[test]
    fn streak_counts() {
        let s = streaks(&[1, 2, 3, 7, 8], 9);
        assert_eq!((s.current_days, s.longest_days, s.played_today), (2, 3, false));
        let s = streaks(&[1, 2, 3, 7, 8], 10);
        assert_eq!(s.current_days, 0);
        let s = streaks(&[9], 9);
        assert_eq!((s.current_days, s.played_today), (1, true));
    }

    #[test]
    fn month_start() {
        // 2025-12-16 -> 2025-12-01
        let d = day_number(1_765_843_200_000, 0);
        assert_eq!(date_string(first_of_month(d)), "2025-12-01");
    }

    #[test]
    fn goals_validate() {
        let (c, _d) = crate::testutil::core();
        assert!(c.add_goal(&NewGoal { kind: "nope".into(), target: 1.0, period: "week".into() }).is_err());
        let g = c.add_goal(&NewGoal { kind: "plays".into(), target: 20.0, period: "week".into() }).unwrap();
        assert_eq!((g.unit.as_str(), g.current, g.done), ("plays", 0.0, false));
        c.delete_goal(g.id).unwrap();
        assert!(c.list_goals(0).unwrap().is_empty());
    }
}
