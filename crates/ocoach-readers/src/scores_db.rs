//! osu!stable `scores.db` reader.

use serde::{Deserialize, Serialize};

use crate::binary::BinReader;
use crate::error::Result;
use crate::mods::Mods;
use crate::osr::{read_header_head, ScoreHeader};
use crate::time::ticks_to_unix_ms;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ScoresDb {
    pub version: i32,
    pub scores: Vec<ScoreHeader>,
}

/// Parses `scores.db`. Scores from all modes are returned; filter on `mode`.
pub fn parse(bytes: &[u8]) -> Result<ScoresDb> {
    let mut r = BinReader::new(bytes);
    let version = r.i32("scores.db version")?;
    let n_maps = r.count("beatmap count", 5)?;
    let mut scores = Vec::new();
    for _ in 0..n_maps {
        let _md5 = r.string("beatmap md5")?;
        let n = r.count("score count", 40)?;
        for _ in 0..n {
            let mut h = read_header_head(&mut r)?;
            let _life = r.string("life bar")?;
            h.played_at_ms = ticks_to_unix_ms(r.i64("timestamp")?);
            let _minus_one = r.i32("replay length")?;
            h.online_id = r.i64("online score id")?;
            if h.mods.has(Mods::TARGET) {
                r.f64("target practice accuracy")?;
            }
            scores.push(h);
        }
    }
    Ok(ScoresDb { version, scores })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::binary::test_writer::BinWriter;
    use crate::osr::fixture::write_header;

    #[test]
    fn parses_scores_including_target_practice() {
        let mut w = BinWriter::default();
        w.i32(20210520).i32(1).string("mapmd5").i32(2);
        write_header(&mut w, 20210520, [100, 2, 0, 0, 0, 1], 0);
        w.string("").i64(637_450_560_000_000_000).i32(-1).i64(99);
        write_header(&mut w, 20210520, [50, 0, 0, 0, 0, 0], Mods::TARGET as i32);
        w.string("").i64(0).i32(-1).i64(0).f64(97.5);
        let db = parse(&w.0).unwrap();
        assert_eq!(db.scores.len(), 2);
        assert_eq!(db.scores[0].online_id, 99);
        assert_eq!(db.scores[0].nmiss, 1);
        assert_eq!(db.scores[1].played_at_ms, None);
    }
}
