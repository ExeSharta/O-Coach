//! Scores, replay analysis and post-play reports.

use ocoach_analysis::analysis::{Analysis, AnalysisOptions};
use ocoach_analysis::judge::Judgement;
use ocoach_analysis::patterns::Pattern;
use ocoach_readers::install::Client;
use ocoach_readers::{osr, safe_fs};
use ocoach_store::rusqlite::{params, OptionalExtension, Row};

use crate::contract::*;
use crate::util::{mean, now_ms};
use crate::Core;

pub(crate) const SCORE_COLS: &str = "s.id, s.client, s.beatmap_md5, COALESCE(b.title, '(unknown map)'), COALESCE(b.version, ''),
    COALESCE(b.artist, ''), s.played_at, s.mods, s.accuracy, s.grade, s.max_combo, s.nmiss, s.pp,
    (SELECT a.ur FROM analysis a WHERE a.score_id = s.id), b.stars, s.replay_ref IS NOT NULL,
    EXISTS (SELECT 1 FROM analysis a WHERE a.score_id = s.id)";

pub(crate) fn score_from_row(r: &Row<'_>) -> ocoach_store::rusqlite::Result<ScoreSummary> {
    let client: String = r.get(1)?;
    let mods: u32 = r.get(7)?;
    Ok(ScoreSummary {
        id: r.get(0)?,
        client: Client::parse(&client).unwrap_or(Client::Stable),
        beatmap_md5: r.get(2)?,
        title: r.get(3)?,
        version: r.get(4)?,
        artist: r.get(5)?,
        played_at: r.get(6)?,
        mods: ocoach_readers::mods::Mods(mods).acronyms(),
        accuracy: r.get(8)?,
        grade: r.get(9)?,
        max_combo: r.get(10)?,
        misses: r.get(11)?,
        pp: r.get(12)?,
        ur: r.get(13)?,
        stars: r.get(14)?,
        has_replay: r.get(15)?,
        analyzed: r.get(16)?,
    })
}

impl Core {
    pub fn list_scores(&self, q: &ScoreQuery) -> AppResult<ScorePage> {
        let mut where_ = vec!["1".to_string()];
        let mut ps: Vec<Box<dyn ocoach_store::rusqlite::ToSql>> = Vec::new();
        if let Some(m) = &q.beatmap_md5 {
            where_.push("s.beatmap_md5 = ?".into());
            ps.push(Box::new(m.clone()));
        }
        if let Some(f) = q.from_ms {
            where_.push("s.played_at >= ?".into());
            ps.push(Box::new(f));
        }
        if let Some(t) = q.to_ms {
            where_.push("s.played_at < ?".into());
            ps.push(Box::new(t));
        }
        if let Some(c) = q.client {
            where_.push("s.client = ?".into());
            ps.push(Box::new(c.as_str().to_string()));
        }
        let w = where_.join(" AND ");
        let db = self.db();
        let refs: Vec<&dyn ocoach_store::rusqlite::ToSql> = ps.iter().map(|b| b.as_ref()).collect();
        let total: u32 = db.conn.query_row(&format!("SELECT COUNT(*) FROM score s WHERE {w}"), refs.as_slice(), |r| r.get(0))?;
        let sql = format!(
            "SELECT {SCORE_COLS} FROM score s LEFT JOIN beatmap b ON b.md5 = s.beatmap_md5 WHERE {w}
             ORDER BY s.played_at DESC LIMIT {} OFFSET {}",
            q.page.limit(),
            q.page.offset()
        );
        let mut st = db.conn.prepare(&sql)?;
        let items: Vec<ScoreSummary> = st.query_map(refs.as_slice(), score_from_row)?.collect::<Result<_, _>>()?;
        let next = q.page.offset() + items.len() as u32;
        Ok(ScorePage { next_cursor: (next < total).then_some(next), total, items })
    }

    pub fn get_score(&self, id: &str) -> AppResult<ScoreSummary> {
        let db = self.db();
        db.conn
            .query_row(
                &format!("SELECT {SCORE_COLS} FROM score s LEFT JOIN beatmap b ON b.md5 = s.beatmap_md5 WHERE s.id = ?1"),
                [id],
                score_from_row,
            )
            .optional()?
            .ok_or_else(|| AppError::new(ErrorCode::NotFound, format!("score {id} not found")))
    }

    /// Bytes of a score's replay, from stable's folders or lazer's file store.
    pub fn load_replay_bytes(&self, score_id: &str) -> AppResult<Vec<u8>> {
        let r: Option<String> =
            self.db().conn.query_row("SELECT replay_ref FROM score WHERE id = ?1", [score_id], |r| r.get(0)).optional()?.flatten();
        let r = r.ok_or_else(|| AppError::new(ErrorCode::ReplayNotFound, "this score has no saved replay"))?;
        self.read_ref(&r).map_err(|e| AppError::new(ErrorCode::ReplayNotFound, e.message))
    }

    /// Reads a `file:<path>` or `lazer:<sha256>` reference, read-only.
    pub(crate) fn read_ref(&self, r: &str) -> AppResult<Vec<u8>> {
        let path = if let Some(p) = r.strip_prefix("file:") {
            std::path::PathBuf::from(p)
        } else if let Some(h) = r.strip_prefix("lazer:") {
            self.lazer_paths()?.file_by_hash(h).ok_or_else(|| AppError::new(ErrorCode::NotFound, "bad file hash"))?
        } else {
            return Err(AppError::new(ErrorCode::NotFound, format!("unknown reference {r}")));
        };
        safe_fs::read_all(&path).map_err(|e| AppError::new(ErrorCode::Io, e.to_string()))
    }

    /// Bytes of a map's `.osu` file from whichever client has it.
    pub fn load_osu_bytes(&self, md5: &str) -> AppResult<Vec<u8>> {
        let row: Option<(Option<String>, Option<String>)> = self
            .db()
            .conn
            .query_row("SELECT stable_path, lazer_hash FROM beatmap WHERE md5 = ?1", [md5], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?;
        let (stable, lazer) = row.ok_or_else(|| AppError::new(ErrorCode::MapNotFound, "map is not in your library"))?;
        if let Some(p) = stable {
            if let Ok(b) = safe_fs::read_all(std::path::Path::new(&p)) {
                return Ok(b);
            }
        }
        if let Some(h) = lazer {
            return self.read_ref(&format!("lazer:{h}"));
        }
        Err(AppError::new(ErrorCode::MapNotFound, "the map's .osu file could not be found"))
    }

    /// Analyses a score's replay (cached unless `force` or the engine changed).
    pub fn analyze_score(&self, score_id: &str, force: bool) -> AppResult<Analysis> {
        if !force {
            if let Some(a) = self.cached_analysis(score_id)? {
                return Ok(a);
            }
        }
        let score = self.get_score(score_id)?;
        let replay_bytes = self.load_replay_bytes(score_id)?;
        let replay = osr::parse(&replay_bytes, true).map_err(|e| AppError::new(ErrorCode::AnalysisFailed, e.to_string()))?;
        let osu = self.load_osu_bytes(&score.beatmap_md5)?;
        let a = ocoach_analysis::analyze(&replay, &osu, &AnalysisOptions::default()).map_err(|e| {
            let code = match e {
                ocoach_analysis::AnalysisError::NotStandard => ErrorCode::NotStandard,
                _ => ErrorCode::AnalysisFailed,
            };
            AppError::new(code, e.to_string())
        })?;
        self.store_analysis(score_id, &a)?;
        Ok(a)
    }

    fn cached_analysis(&self, score_id: &str) -> AppResult<Option<Analysis>> {
        let row: Option<(u32, String)> = self
            .db()
            .conn
            .query_row("SELECT engine_version, json FROM analysis WHERE score_id = ?1", [score_id], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?;
        match row {
            Some((v, json)) if v == ocoach_analysis::ENGINE_VERSION => Ok(serde_json::from_str(&json).ok()),
            _ => Ok(None),
        }
    }

    fn store_analysis(&self, score_id: &str, a: &Analysis) -> AppResult<()> {
        let json = serde_json::to_string(a).map_err(|e| AppError::new(ErrorCode::Internal, e.to_string()))?;
        let mut store = self.db();
        let tx = store.conn.transaction()?;
        tx.execute(
            "INSERT INTO analysis(score_id, engine_version, ur, ur_converted, mean_offset, judged_match, slider_breaks, if_fc_pp, created_at, json)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
             ON CONFLICT(score_id) DO UPDATE SET engine_version = excluded.engine_version, ur = excluded.ur,
               ur_converted = excluded.ur_converted, mean_offset = excluded.mean_offset, judged_match = excluded.judged_match,
               slider_breaks = excluded.slider_breaks, if_fc_pp = excluded.if_fc_pp, created_at = excluded.created_at, json = excluded.json",
            params![
                score_id,
                a.engine_version,
                a.ur,
                a.ur_converted,
                a.mean_offset_ms,
                a.judged_match,
                a.slider_breaks,
                a.pp.if_fc_pp,
                now_ms(),
                json
            ],
        )?;
        tx.execute("UPDATE score SET pp = COALESCE(pp, ?2) WHERE id = ?1", params![score_id, a.pp.pp])?;
        tx.execute(
            "UPDATE beatmap SET stars = COALESCE(stars, ?2) WHERE md5 = (SELECT beatmap_md5 FROM score WHERE id = ?1) AND ?3 = 'NM'",
            params![score_id, a.map.stars, a.mods],
        )?;
        tx.execute("DELETE FROM aim_point WHERE score_id = ?1", [score_id])?;
        tx.execute("DELETE FROM mistake WHERE score_id = ?1", [score_id])?;
        {
            let patterns: Vec<Pattern> = a.objects.iter().map(|o| o.pattern).collect();
            let mut ins =
                tx.prepare("INSERT INTO aim_point(score_id, dx, dy, judgement, jump_px, pattern) VALUES (?1, ?2, ?3, ?4, ?5, ?6)")?;
            // aim points are in object order for objects that had a press; recover pattern by matching index order
            let pressed: Vec<&ocoach_analysis::analysis::ObjectResult> =
                a.objects.iter().filter(|o| o.kind != ObjectKind::Spinner).collect();
            for (i, p) in a.aim_points.iter().enumerate() {
                let pat = pressed.get(i).map(|o| o.pattern).or(patterns.first().copied()).unwrap_or(Pattern::Single);
                ins.execute(params![score_id, p.dx, p.dy, judgement_str(p.judgement), p.jump_px, pat.as_str()])?;
            }
            let mut ins = tx.prepare("INSERT INTO mistake(score_id, kind, cause, pattern) VALUES (?1, ?2, ?3, ?4)")?;
            for m in &a.mistakes {
                let kind = serde_json::to_value(&m.kind).ok().and_then(|v| v.as_str().map(String::from)).unwrap_or_default();
                let cause = m.cause.and_then(|c| serde_json::to_value(c).ok()).and_then(|v| v.as_str().map(String::from));
                ins.execute(params![score_id, kind, cause, m.pattern.as_str()])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn get_report(&self, score_id: &str) -> AppResult<PlayReport> {
        let a = self.analyze_score(score_id, false)?;
        let score = self.get_score(score_id)?;
        let db = self.db();
        // personal rank on this map by accuracy then date
        let personal_rank: u32 = db.conn.query_row(
            "SELECT 1 + COUNT(*) FROM score WHERE beatmap_md5 = ?1 AND (accuracy > ?2 OR (accuracy = ?2 AND played_at < ?3))",
            params![score.beatmap_md5, score.accuracy, score.played_at],
            |r| r.get(0),
        )?;
        let best_ur: Option<f64> = db.conn.query_row(
            "SELECT MIN(a.ur) FROM analysis a JOIN score s ON s.id = a.score_id WHERE s.beatmap_md5 = ?1",
            [&score.beatmap_md5],
            |r| r.get(0),
        )?;
        let recent: Vec<(f64, Option<f64>)> = db
            .conn
            .prepare("SELECT s.accuracy, a.ur FROM score s LEFT JOIN analysis a ON a.score_id = s.id WHERE s.id != ?1 ORDER BY s.played_at DESC LIMIT 50")?
            .query_map([score_id], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<_, _>>()?;
        drop(db);
        let avg_acc = mean(&recent.iter().map(|x| x.0).collect::<Vec<_>>());
        let avg_ur = mean(&recent.iter().filter_map(|x| x.1).collect::<Vec<_>>());
        let rate = a.rate;
        let fixes = crate::coach::fixes_for(&a, score.stars.unwrap_or(a.map.stars));
        Ok(PlayReport {
            client: score.client,
            mods: a.mods.clone(),
            rate,
            ar: a.map.ar,
            od: a.map.od,
            cs: a.map.cs,
            bpm: self.map_bpm(&score.beatmap_md5).unwrap_or(0.0) * rate,
            stars: a.map.stars,
            grade: a.grade.clone(),
            accuracy: a.accuracy,
            personal_rank,
            deltas: Deltas {
                accuracy: avg_acc.map(|m| a.accuracy - m),
                ur: match (a.ur, avg_ur) {
                    (Some(u), Some(m)) => Some(u - m),
                    _ => None,
                },
            },
            best_ur_on_map: best_ur,
            ur: a.ur,
            ur_converted: a.ur_converted,
            mean_offset_ms: a.mean_offset_ms,
            hit_error_histogram: a.hit_error_histogram.clone(),
            counts: a.counts.clone(),
            judged_match: a.judged_match,
            slider_breaks: a.slider_breaks,
            mistakes: a.mistakes.clone(),
            cause_summary: a.cause_summary.iter().map(|(c, n)| CauseCount { cause: *c, count: *n }).collect(),
            pattern_mistakes: a.pattern_mistakes.iter().map(|(p, n)| PatternCount { pattern: *p, count: *n }).collect(),
            pp: a.pp.pp,
            if_fc_pp: a.pp.if_fc_pp,
            strains: a.strains.clone(),
            sections: a.sections.clone(),
            fixes,
            score,
        })
    }

    fn map_bpm(&self, md5: &str) -> Option<f64> {
        self.db().conn.query_row("SELECT bpm FROM beatmap WHERE md5 = ?1", [md5], |r| r.get(0)).optional().ok().flatten()
    }

    /// Objects and mistakes for the replay viewer (frames come separately, as binary).
    pub fn get_replay_meta(&self, score_id: &str) -> AppResult<ReplayMeta> {
        let a = self.analyze_score(score_id, false)?;
        let bytes = self.load_replay_bytes(score_id)?;
        let rep = osr::parse(&bytes, true).map_err(|e| AppError::new(ErrorCode::AnalysisFailed, e.to_string()))?;
        Ok(ReplayMeta {
            score_id: score_id.into(),
            duration_ms: rep.frames.last().map(|f| f.time_ms).unwrap_or(0.0),
            frame_count: rep.frames.len() as u32,
            radius: 54.4 - 4.48 * a.map.cs,
            hard_rock: rep.header.mods.hard_rock(),
            objects: a.objects,
            mistakes: a.mistakes,
        })
    }

    /// Cursor frames packed for the viewer: little-endian records of
    /// `f32 time_ms, f32 x, f32 y, u32 keys` (16 bytes each), limited to
    /// `[from_ms, to_ms]` when given.
    pub fn get_replay_frames_bin(&self, score_id: &str, from_ms: Option<f64>, to_ms: Option<f64>) -> AppResult<Vec<u8>> {
        let bytes = self.load_replay_bytes(score_id)?;
        let rep = osr::parse(&bytes, true).map_err(|e| AppError::new(ErrorCode::AnalysisFailed, e.to_string()))?;
        Ok(pack_frames(&rep.frames, from_ms, to_ms))
    }

    /// Imports one `.osr` (from the watcher or a drag-and-drop) and analyses it.
    pub fn import_replay_file(&self, path: &std::path::Path) -> AppResult<AnalysisReady> {
        let bytes = safe_fs::read_all(path).map_err(|e| AppError::new(ErrorCode::Io, e.to_string()))?;
        let h = osr::peek_header(&bytes).map_err(|e| AppError::new(ErrorCode::AnalysisFailed, e.to_string()))?;
        if h.mode != 0 {
            return Err(AppError::new(ErrorCode::NotStandard, "only osu!standard replays are analysed"));
        }
        let full = osr::parse(&bytes, false).map_err(|e| AppError::new(ErrorCode::AnalysisFailed, e.to_string()))?;
        let id = format!("stable:{}", h.replay_md5);
        {
            let mut store = self.db();
            let tx = store.conn.transaction()?;
            crate::library::insert_score(&tx, &id, Client::Stable, &full.header, Some(&format!("file:{}", path.to_string_lossy())))?;
            tx.commit()?;
        }
        let score = self.get_score(&id)?;
        self.emit(events::NEW_SCORE, &score);
        self.assign_sessions()?;
        let a = self.analyze_score(&id, false)?;
        let ready = AnalysisReady {
            score_id: id,
            title: score.title,
            version: score.version,
            grade: a.grade.clone(),
            accuracy: a.accuracy,
            pp: Some(a.pp.pp),
            ur: a.ur,
            misses: a.counts.miss,
        };
        self.emit(events::ANALYSIS_READY, &ready);
        Ok(ready)
    }

    /// Aim heatmap for one play or across recent plays.
    pub fn get_heatmap(&self, q: &HeatmapQuery) -> AppResult<Heatmap> {
        let max_points = q.max_points.unwrap_or(2000) as usize;
        let min_jump = q.min_jump_px.unwrap_or(0.0);
        let db = self.db();
        let (sql, param): (String, Vec<String>) = match &q.score_id {
            Some(id) => ("SELECT dx, dy, judgement, jump_px, pattern FROM aim_point WHERE score_id = ?1".into(), vec![id.clone()]),
            None => (
                format!(
                    "SELECT dx, dy, judgement, jump_px, pattern FROM aim_point WHERE score_id IN
                     (SELECT score_id FROM analysis a JOIN score s ON s.id = a.score_id ORDER BY s.played_at DESC LIMIT {})",
                    q.last_n.unwrap_or(50).clamp(1, 1000)
                ),
                vec![],
            ),
        };
        let mut st = db.conn.prepare(&sql)?;
        let pat = q.pattern.map(|p| p.as_str());
        let points: Vec<AimPoint> = st
            .query_map(ocoach_store::rusqlite::params_from_iter(param.iter()), |r| {
                Ok((r.get::<_, f64>(0)?, r.get::<_, f64>(1)?, r.get::<_, String>(2)?, r.get::<_, f64>(3)?, r.get::<_, String>(4)?))
            })?
            .filter_map(Result::ok)
            .filter(|(_, _, _, _, p)| pat.map_or(true, |want| want == p))
            .map(|(dx, dy, j, jump, _)| AimPoint { dx: dx as f32, dy: dy as f32, judgement: parse_judgement(&j), jump_px: jump as f32 })
            .collect();
        Ok(ocoach_analysis::heatmap::build(&points, min_jump, max_points))
    }
}

pub fn pack_frames(frames: &[osr::Frame], from_ms: Option<f64>, to_ms: Option<f64>) -> Vec<u8> {
    let lo = from_ms.unwrap_or(f64::MIN);
    let hi = to_ms.unwrap_or(f64::MAX);
    let mut out = Vec::with_capacity(frames.len() * 16);
    for f in frames.iter().filter(|f| f.time_ms >= lo && f.time_ms <= hi) {
        out.extend_from_slice(&(f.time_ms as f32).to_le_bytes());
        out.extend_from_slice(&f.x.to_le_bytes());
        out.extend_from_slice(&f.y.to_le_bytes());
        out.extend_from_slice(&u32::from(f.keys).to_le_bytes());
    }
    out
}

pub(crate) fn judgement_str(j: Judgement) -> &'static str {
    match j {
        Judgement::Great => "great",
        Judgement::Ok => "ok",
        Judgement::Meh => "meh",
        Judgement::Miss => "miss",
    }
}

fn parse_judgement(s: &str) -> Judgement {
    match s {
        "great" => Judgement::Great,
        "ok" => Judgement::Ok,
        "meh" => Judgement::Meh,
        _ => Judgement::Miss,
    }
}
