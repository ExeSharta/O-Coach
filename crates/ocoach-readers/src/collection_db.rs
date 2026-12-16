//! osu!stable `collection.db` reader.

use serde::{Deserialize, Serialize};

use crate::binary::BinReader;
use crate::error::Result;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct StableCollection {
    pub name: String,
    pub beatmap_md5s: Vec<String>,
}

pub fn parse(bytes: &[u8]) -> Result<Vec<StableCollection>> {
    let mut r = BinReader::new(bytes);
    let _version = r.i32("collection.db version")?;
    let n = r.count("collection count", 5)?;
    let mut out = Vec::with_capacity(n);
    for _ in 0..n {
        let name = r.string("collection name")?;
        let m = r.count("collection size", 1)?;
        let mut beatmap_md5s = Vec::with_capacity(m);
        for _ in 0..m {
            beatmap_md5s.push(r.string("collection md5")?);
        }
        out.push(StableCollection { name, beatmap_md5s });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::binary::test_writer::BinWriter;

    #[test]
    fn parses() {
        let mut w = BinWriter::default();
        w.i32(20150203).i32(2).string("Aim").i32(2).string("a").string("b").string("Empty").i32(0);
        let c = parse(&w.0).unwrap();
        assert_eq!(c.len(), 2);
        assert_eq!(c[0].beatmap_md5s, vec!["a", "b"]);
        assert!(c[1].beatmap_md5s.is_empty());
    }
}
