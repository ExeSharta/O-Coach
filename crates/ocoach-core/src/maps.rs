//! Map library: search, facets, detail pages and the background
//! difficulty/tagging pass.

use ocoach_analysis::map::prepare;
use ocoach_analysis::patterns::{self, MapTag, Pattern, PatternSection};
use ocoach_analysis::pp::{MapAttrs, PpMap};
use ocoach_readers::mods::Mods;
use ocoach_store::rusqlite::{params, OptionalExtension, Row, ToSql};

use crate::contract::*;
use crate::query::{self, Value};
use crate::scores::{score_from_row, SCORE_COLS};
use crate::Core;

pub(crate) const MAP_COLS: &str = "b.md5, b.set_id, b.online_id, b.title, b.artist, b.creator, b.version, b.status, b.stars,
    b.ar, b.cs, b.od, b.hp, b.bpm, b.length_ms,
    (SELECT s.grade FROM score s WHERE s.beatmap_md5 = b.md5 ORDER BY s.accuracy DESC LIMIT 1),
    (SELECT MAX(s.pp) FROM score s WHERE s.beatmap_md5 = b.md5),
    (SELECT COUNT(*) FROM score s WHERE s.beatmap_md5 = b.md5),
    b.in_stable, b.in_lazer,
    (SELECT group_concat(tag, ',') FROM (SELECT DISTINCT t.tag FROM map_tag t WHERE t.md5 = b.md5 ORDER BY t.confidence DESC LIMIT 4))";

pub(crate) fn map_from_row(r: &Row<'_>) -> ocoach_store::rusqlite::Result<MapSummary> {
    let md5: String = r.get(0)?;
    let tags: Option<String> = r.get(20)?;
    Ok(MapSummary {
        cover_key: md5.clone(),
        md5,
        set_id: r.get(1)?,
        beatmap_id: r.get(2)?,
        title: r.get(3)?,
        artist: r.get(4)?,
        mapper: r.get(5)?,
        version: r.get(6)?,
        status: r.get(7)?,
        stars: r.get(8)?,
        ar: r.get(9)?,
        cs: r.get(10)?,
        od: r.get(11)?,
        hp: r.get(12)?,
        bpm: r.get(13)?,
        length_ms: r.get(14)?,
        best_grade: r.get(15)?,
        best_pp: r.get(16)?,
        play_count: r.get(17)?,
        in_stable: r.get(18)?,
        in_lazer: r.get(19)?,
        tags: tags.map(|t| t.split(',').map(String::from).collect()).unwrap_or_default(),
    })
}

fn sort_sql(sort: Option<&str>, desc: bool) -> String {
    let col = match sort.unwrap_or("title") {
        "stars" => "b.stars",
        "bpm" => "b.bpm",
        "ar" => "b.ar",
        "length" => "b.length_ms",
        "played" => "b.last_played_at",
        "artist" => "b.artist COLLATE NOCASE",
        "creator" => "b.creator COLLATE NOCASE",
        _ => "b.title COLLATE NOCASE",
    };
    format!("{col} {} NULLS LAST, b.title COLLATE NOCASE, b.stars", if desc { "DESC" } else { "ASC" })
}

fn to_sql_params(ps: &[Value]) -> Vec<Box<dyn ToSql>> {
    ps.iter()
        .map(|p| -> Box<dyn ToSql> {
            match p {
                Value::Num(n) => Box::new(*n),
                Value::Text(t) => Box::new(t.clone()),
            }
        })
        .collect()
}

impl Core {
    pub fn list_maps(&self, q: &MapQuery) -> AppResult<MapList> {
        let c = query::compile(&q.text);
        let ps = to_sql_params(&c.params);
        let refs: Vec<&dyn ToSql> = ps.iter().map(|b| b.as_ref()).collect();
        let db = self.db();
        let total: u32 =
            db.conn.query_row(&format!("SELECT COUNT(*) FROM beatmap b WHERE {}", c.where_sql), refs.as_slice(), |r| r.get(0))?;
        let sql = format!(
            "SELECT {MAP_COLS} FROM beatmap b WHERE {} ORDER BY {} LIMIT {} OFFSET {}",
            c.where_sql,
            sort_sql(q.sort.as_deref(), q.descending.unwrap_or(false)),
            q.page.limit(),
            q.page.offset()
        );
        let items: Vec<MapSummary> = db.conn.prepare(&sql)?.query_map(refs.as_slice(), map_from_row)?.collect::<Result<_, _>>()?;

        // facets over the filtered set: top tags, status, client
        let mut facets = Vec::new();
        let mut st = db.conn.prepare(&format!(
            "SELECT t.tag, COUNT(DISTINCT t.md5) n FROM map_tag t JOIN beatmap b ON b.md5 = t.md5 WHERE {} GROUP BY t.tag ORDER BY n DESC LIMIT 12",
            c.where_sql
        ))?;
        for f in st.query_map(refs.as_slice(), |r| Ok((r.get::<_, String>(0)?, r.get::<_, u32>(1)?)))? {
            let (tag, n) = f?;
            facets.push(Facet { key: format!("tag={}", quote(&tag)), label: tag, count: n });
        }
        let mut st = db
            .conn
            .prepare(&format!("SELECT b.status, COUNT(*) FROM beatmap b WHERE {} GROUP BY b.status ORDER BY 2 DESC", c.where_sql))?;
        for f in st.query_map(refs.as_slice(), |r| Ok((r.get::<_, String>(0)?, r.get::<_, u32>(1)?)))? {
            let (s, n) = f?;
            facets.push(Facet { key: format!("status={s}"), label: s, count: n });
        }
        let next = q.page.offset() + items.len() as u32;
        Ok(MapList { page: Page { next_cursor: (next < total).then_some(next), total, items }, facets, query_errors: c.errors })
    }

    pub fn get_map_summary(&self, md5: &str) -> AppResult<MapSummary> {
        self.db()
            .conn
            .query_row(&format!("SELECT {MAP_COLS} FROM beatmap b WHERE b.md5 = ?1"), [md5], map_from_row)
            .optional()?
            .ok_or_else(|| AppError::new(ErrorCode::MapNotFound, "map is not in your library"))
    }

    /// Full detail page: attributes with mods, tags, sections, density, pp table and your scores.
    pub fn get_map(&self, md5: &str, mods: Option<&str>) -> AppResult<MapDetail> {
        let summary = self.get_map_summary(md5)?;
        let mods = Mods::from_acronyms(mods.unwrap_or(""));
        let bytes = self.load_osu_bytes(md5)?;
        let pp = PpMap::from_bytes(&bytes).map_err(|e| AppError::new(ErrorCode::NotStandard, e.to_string()))?;
        let attrs = pp.attrs(mods).ok_or_else(|| AppError::new(ErrorCode::NotStandard, "not an osu!standard map"))?;
        let prepared = prepare(&bytes, mods).map_err(|e| AppError::new(ErrorCode::AnalysisFailed, e.to_string()))?;
        let labels = patterns::label_objects(&prepared);
        let sections = patterns::sections(&prepared, &labels);
        let tags = patterns::tags(&prepared, &labels, summary.bpm * mods.clock_rate());
        let hardest_section = hardest(&sections, &pp.strains(mods));
        let density = density(&prepared.objects.iter().map(|o| o.start_time).collect::<Vec<_>>(), 1000.0);
        let strains = pp.strains(mods);
        let pp_table = pp.pp_table(mods, &[95.0, 97.0, 98.0, 99.0, 100.0]);
        let scores = {
            let db = self.db();
            let mut st = db.conn.prepare(&format!(
                "SELECT {SCORE_COLS} FROM score s LEFT JOIN beatmap b ON b.md5 = s.beatmap_md5 WHERE s.beatmap_md5 = ?1 ORDER BY s.accuracy DESC LIMIT 50"
            ))?;
            let v: Vec<ScoreSummary> = st.query_map([md5], score_from_row)?.collect::<Result<_, _>>()?;
            v
        };
        if mods.0 == 0 {
            self.store_map_derived(md5, &attrs, &tags)?;
        }
        Ok(MapDetail { summary, attrs, tags, sections, hardest_section, density, strains, pp_table, scores })
    }

    fn store_map_derived(&self, md5: &str, attrs: &MapAttrs, tags: &[MapTag]) -> AppResult<()> {
        let mut store = self.db();
        let tx = store.conn.transaction()?;
        let json = serde_json::to_string(attrs).unwrap_or_default();
        tx.execute("INSERT OR REPLACE INTO map_attrs(md5, mods, json) VALUES (?1, 0, ?2)", params![md5, json])?;
        tx.execute(
            "UPDATE beatmap SET stars = ?2, object_count = ?3 WHERE md5 = ?1",
            params![md5, attrs.stars, attrs.n_circles + attrs.n_sliders + attrs.n_spinners],
        )?;
        tx.execute("DELETE FROM map_tag WHERE md5 = ?1 AND source = 'local'", [md5])?;
        for t in tags {
            tx.execute(
                "INSERT OR REPLACE INTO map_tag(md5, tag, source, confidence) VALUES (?1, ?2, 'local', ?3)",
                params![md5, t.tag, t.confidence],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Computes stars and local tags for up to `limit` maps that lack them.
    /// Run in the background after a scan; returns how many were done.
    pub fn compute_missing_attrs(&self, limit: u32) -> AppResult<u32> {
        let todo: Vec<(String, f64)> = {
            let db = self.db();
            let mut st = db.conn.prepare(
                "SELECT md5, bpm FROM beatmap b WHERE NOT EXISTS (SELECT 1 FROM map_attrs a WHERE a.md5 = b.md5 AND a.mods = 0) LIMIT ?1",
            )?;
            let v = st.query_map([limit], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
            v
        };
        let mut done = 0;
        for (md5, bpm) in todo {
            let Ok(bytes) = self.load_osu_bytes(&md5) else {
                // remember the failure so we do not retry every pass
                self.db().conn.execute("INSERT OR REPLACE INTO map_attrs(md5, mods, json) VALUES (?1, 0, 'null')", [&md5])?;
                continue;
            };
            let derived = (|| {
                let pp = PpMap::from_bytes(&bytes).ok()?;
                let attrs = pp.attrs(Mods(0))?;
                let prepared = prepare(&bytes, Mods(0)).ok()?;
                let labels = patterns::label_objects(&prepared);
                Some((attrs, patterns::tags(&prepared, &labels, bpm)))
            })();
            match derived {
                Some((attrs, tags)) => self.store_map_derived(&md5, &attrs, &tags)?,
                None => {
                    self.db().conn.execute("INSERT OR REPLACE INTO map_attrs(md5, mods, json) VALUES (?1, 0, 'null')", [&md5])?;
                }
            }
            done += 1;
        }
        Ok(done)
    }

    /// Maps with a similar shape: same main tags, close stars/BPM/AR.
    pub fn find_similar(&self, md5: &str, limit: u32) -> AppResult<Vec<MapSummary>> {
        let base = self.get_map_summary(md5)?;
        let stars = base.stars.unwrap_or(0.0);
        let db = self.db();
        let sql = format!(
            "SELECT {MAP_COLS},
               (SELECT COUNT(*) FROM map_tag t1 JOIN map_tag t2 ON t1.tag = t2.tag WHERE t1.md5 = b.md5 AND t2.md5 = ?1) shared
             FROM beatmap b
             WHERE b.md5 != ?1 AND COALESCE(b.set_id, -1) != COALESCE(?5, -2)
               AND b.stars BETWEEN ?2 - 0.6 AND ?2 + 0.6 AND b.bpm BETWEEN ?3 * 0.85 AND ?3 * 1.15 AND ABS(b.ar - ?4) <= 1.0
             ORDER BY shared DESC, ABS(b.stars - ?2) ASC LIMIT ?6"
        );
        let mut st = db.conn.prepare(&sql)?;
        let v =
            st.query_map(params![md5, stars, base.bpm, base.ar, base.set_id, limit.min(100)], map_from_row)?.collect::<Result<_, _>>()?;
        Ok(v)
    }
}

fn quote(s: &str) -> String {
    if s.contains(' ') {
        format!("\"{s}\"")
    } else {
        s.to_string()
    }
}

/// Objects per second in `bucket_ms` windows.
pub fn density(times: &[f64], bucket_ms: f64) -> Vec<DensityPoint> {
    let Some(&last) = times.last() else { return vec![] };
    let first = times[0];
    let n = (((last - first) / bucket_ms).floor() as usize) + 1;
    let mut counts = vec![0u32; n];
    for t in times {
        counts[(((t - first) / bucket_ms) as usize).min(n - 1)] += 1;
    }
    counts
        .into_iter()
        .enumerate()
        .map(|(i, c)| DensityPoint { time_ms: first + i as f64 * bucket_ms, objects_per_sec: c as f64 * 1000.0 / bucket_ms })
        .collect()
}

/// The section with the highest combined strain.
fn hardest(sections: &[PatternSection], strains: &ocoach_analysis::pp::StrainSeries) -> Option<PatternSection> {
    if strains.section_ms <= 0.0 {
        return None;
    }
    let peak = |s: &PatternSection| {
        let a = (s.start_ms / strains.section_ms) as usize;
        let b = ((s.end_ms / strains.section_ms) as usize + 1).min(strains.aim.len());
        (a..b).map(|i| strains.aim.get(i).copied().unwrap_or(0.0) + strains.speed.get(i).copied().unwrap_or(0.0)).fold(0.0, f64::max)
    };
    sections.iter().filter(|s| s.pattern != Pattern::Spinner).max_by(|a, b| peak(a).total_cmp(&peak(b))).cloned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn density_buckets() {
        let d = density(&[0.0, 100.0, 900.0, 1500.0], 1000.0);
        assert_eq!(d.len(), 2);
        assert_eq!(d[0].objects_per_sec, 3.0);
        assert_eq!(d[1].objects_per_sec, 1.0);
        assert!(density(&[], 1000.0).is_empty());
    }
}
