//! Little-endian reader for osu!'s legacy binary formats (.db and .osr).
//!
//! Format reference: <https://github.com/ppy/osu/wiki/Legacy-database-file-structure>

use crate::error::{ReadError, Result};

/// A cursor over a byte slice that reads osu! primitive types.
pub struct BinReader<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> BinReader<'a> {
    pub fn new(buf: &'a [u8]) -> Self {
        Self { buf, pos: 0 }
    }

    pub fn position(&self) -> usize {
        self.pos
    }

    pub fn remaining(&self) -> usize {
        self.buf.len() - self.pos
    }

    pub fn is_empty(&self) -> bool {
        self.remaining() == 0
    }

    pub fn take(&mut self, n: usize, what: &'static str) -> Result<&'a [u8]> {
        if self.remaining() < n {
            return Err(ReadError::Eof { what, offset: self.pos });
        }
        let s = &self.buf[self.pos..self.pos + n];
        self.pos += n;
        Ok(s)
    }

    pub fn skip(&mut self, n: usize, what: &'static str) -> Result<()> {
        self.take(n, what).map(|_| ())
    }

    fn array<const N: usize>(&mut self, what: &'static str) -> Result<[u8; N]> {
        let s = self.take(N, what)?;
        let mut a = [0u8; N];
        a.copy_from_slice(s);
        Ok(a)
    }

    pub fn u8(&mut self, what: &'static str) -> Result<u8> {
        Ok(self.array::<1>(what)?[0])
    }
    pub fn bool(&mut self, what: &'static str) -> Result<bool> {
        Ok(self.u8(what)? != 0)
    }
    pub fn i16(&mut self, what: &'static str) -> Result<i16> {
        Ok(i16::from_le_bytes(self.array(what)?))
    }
    pub fn u16(&mut self, what: &'static str) -> Result<u16> {
        Ok(u16::from_le_bytes(self.array(what)?))
    }
    pub fn i32(&mut self, what: &'static str) -> Result<i32> {
        Ok(i32::from_le_bytes(self.array(what)?))
    }
    pub fn i64(&mut self, what: &'static str) -> Result<i64> {
        Ok(i64::from_le_bytes(self.array(what)?))
    }
    pub fn f32(&mut self, what: &'static str) -> Result<f32> {
        Ok(f32::from_le_bytes(self.array(what)?))
    }
    pub fn f64(&mut self, what: &'static str) -> Result<f64> {
        Ok(f64::from_le_bytes(self.array(what)?))
    }

    /// Unsigned LEB128, as used for string lengths.
    pub fn uleb128(&mut self, what: &'static str) -> Result<u64> {
        let start = self.pos;
        let mut result: u64 = 0;
        let mut shift = 0u32;
        loop {
            let byte = self.u8(what)?;
            if shift >= 64 {
                return Err(ReadError::Malformed { what, offset: start, detail: "ULEB128 value overflows 64 bits".into() });
            }
            result |= u64::from(byte & 0x7f) << shift;
            if byte & 0x80 == 0 {
                return Ok(result);
            }
            shift += 7;
        }
    }

    /// osu! string: `0x00` = absent, `0x0b` + ULEB128 length + UTF-8 bytes.
    /// Absent strings are returned as empty strings.
    pub fn string(&mut self, what: &'static str) -> Result<String> {
        let start = self.pos;
        match self.u8(what)? {
            0x00 => Ok(String::new()),
            0x0b => {
                let len = self.uleb128(what)?;
                let len = usize::try_from(len).map_err(|_| ReadError::Malformed {
                    what,
                    offset: start,
                    detail: "string length too large".into(),
                })?;
                let bytes = self.take(len, what)?;
                // Old files occasionally hold invalid UTF-8; keep going lossily
                // rather than failing a whole library scan on one title.
                Ok(String::from_utf8_lossy(bytes).into_owned())
            }
            other => {
                Err(ReadError::Malformed { what, offset: start, detail: format!("string marker 0x{other:02x}, expected 0x00 or 0x0b") })
            }
        }
    }

    /// Length-checked count, so a corrupt file can't ask us to allocate
    /// billions of entries. `min_entry_size` is the smallest possible size of
    /// one entry in bytes.
    pub fn count(&mut self, what: &'static str, min_entry_size: usize) -> Result<usize> {
        let at = self.pos;
        let n = self.i32(what)?;
        if n < 0 {
            return Err(ReadError::Malformed { what, offset: at, detail: format!("negative count {n}") });
        }
        let n = n as usize;
        if n.saturating_mul(min_entry_size.max(1)) > self.remaining() {
            return Err(ReadError::Malformed {
                what,
                offset: at,
                detail: format!("count {n} does not fit in the remaining {} bytes", self.remaining()),
            });
        }
        Ok(n)
    }
}

/// Little-endian writer, used only by tests to build fixture files in memory.
#[cfg(any(test, feature = "fixtures"))]
#[doc(hidden)]
pub mod test_writer {
    #[derive(Default)]
    pub struct BinWriter(pub Vec<u8>);

    impl BinWriter {
        pub fn u8(&mut self, v: u8) -> &mut Self {
            self.0.push(v);
            self
        }
        pub fn bool(&mut self, v: bool) -> &mut Self {
            self.u8(v as u8)
        }
        pub fn i16(&mut self, v: i16) -> &mut Self {
            self.0.extend(v.to_le_bytes());
            self
        }
        pub fn i32(&mut self, v: i32) -> &mut Self {
            self.0.extend(v.to_le_bytes());
            self
        }
        pub fn i64(&mut self, v: i64) -> &mut Self {
            self.0.extend(v.to_le_bytes());
            self
        }
        pub fn f32(&mut self, v: f32) -> &mut Self {
            self.0.extend(v.to_le_bytes());
            self
        }
        pub fn f64(&mut self, v: f64) -> &mut Self {
            self.0.extend(v.to_le_bytes());
            self
        }
        pub fn bytes(&mut self, v: &[u8]) -> &mut Self {
            self.0.extend_from_slice(v);
            self
        }
        pub fn string(&mut self, s: &str) -> &mut Self {
            if s.is_empty() {
                return self.u8(0);
            }
            self.u8(0x0b);
            let mut n = s.len() as u64;
            loop {
                let mut b = (n & 0x7f) as u8;
                n >>= 7;
                if n != 0 {
                    b |= 0x80;
                }
                self.u8(b);
                if n == 0 {
                    break;
                }
            }
            self.bytes(s.as_bytes())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::test_writer::BinWriter;
    use super::*;

    #[test]
    fn reads_strings_and_numbers() {
        let long = "x".repeat(300);
        let mut w = BinWriter::default();
        w.string("").string("héllo").string(&long).i32(-5).f64(1.5);
        let mut r = BinReader::new(&w.0);
        assert_eq!(r.string("a").unwrap(), "");
        assert_eq!(r.string("b").unwrap(), "héllo");
        assert_eq!(r.string("c").unwrap(), long);
        assert_eq!(r.i32("d").unwrap(), -5);
        assert_eq!(r.f64("e").unwrap(), 1.5);
        assert!(r.is_empty());
    }

    #[test]
    fn rejects_bad_marker_and_eof() {
        let mut r = BinReader::new(&[0x05]);
        assert!(matches!(r.string("s"), Err(ReadError::Malformed { .. })));
        let mut r = BinReader::new(&[1, 2]);
        assert!(matches!(r.i32("n"), Err(ReadError::Eof { .. })));
    }

    #[test]
    fn rejects_absurd_counts() {
        let mut w = BinWriter::default();
        w.i32(1_000_000);
        let mut r = BinReader::new(&w.0);
        assert!(r.count("n", 4).is_err());
    }
}
