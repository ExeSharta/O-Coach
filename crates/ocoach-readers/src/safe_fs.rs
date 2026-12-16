//! The only way O!Coach opens files that belong to a game install.
//!
//! Every function here opens for reading only. On Windows the file is opened
//! with full sharing (read, write and delete), so osu! can keep writing its
//! own files while we read them and is never blocked by us.

use std::fs::{File, OpenOptions};
use std::io::Read;
use std::path::{Path, PathBuf};

use crate::error::{ReadError, Result};

fn io_err(path: &Path, source: std::io::Error) -> ReadError {
    ReadError::Io { path: path.to_path_buf(), source }
}

/// Opens a file read-only with shared access.
pub fn open_read_only(path: &Path) -> Result<File> {
    let mut opts = OpenOptions::new();
    opts.read(true).write(false).append(false).truncate(false).create(false);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE
        opts.share_mode(0x1 | 0x2 | 0x4);
    }
    opts.open(path).map_err(|e| io_err(path, e))
}

/// Reads a whole file into memory, read-only.
pub fn read_all(path: &Path) -> Result<Vec<u8>> {
    let mut f = open_read_only(path)?;
    let mut buf = Vec::new();
    f.read_to_end(&mut buf).map_err(|e| io_err(path, e))?;
    Ok(buf)
}

/// Copies a game file into O!Coach's own cache folder so it can be read
/// without holding the original open. The destination must not be inside
/// `game_root`, so this can never be used to write into a game folder.
pub fn snapshot_copy(src: &Path, game_root: &Path, dest_dir: &Path) -> Result<PathBuf> {
    let dest_dir_abs = absolute(dest_dir);
    if dest_dir_abs.starts_with(absolute(game_root)) {
        return Err(ReadError::PathNotAllowed(dest_dir.to_path_buf()));
    }
    std::fs::create_dir_all(dest_dir).map_err(|e| io_err(dest_dir, e))?;
    let name = src.file_name().ok_or_else(|| ReadError::PathNotAllowed(src.to_path_buf()))?;
    let dest = dest_dir.join(name);
    let bytes = read_all(src)?;
    std::fs::write(&dest, bytes).map_err(|e| io_err(&dest, e))?;
    Ok(dest)
}

/// Resolves `p` to one canonical absolute form, even when it does not exist
/// yet: the nearest existing ancestor is canonicalized (so on Windows both
/// sides get the same `\\?\` prefix and long names) and the rest is joined
/// on after removing `.` and `..`.
fn absolute(p: &Path) -> PathBuf {
    use std::path::Component;
    let abs =
        if p.is_absolute() { p.to_path_buf() } else { std::env::current_dir().map(|d| d.join(p)).unwrap_or_else(|_| p.to_path_buf()) };
    let mut lexical = PathBuf::new();
    for c in abs.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                lexical.pop();
            }
            other => lexical.push(other.as_os_str()),
        }
    }
    let mut base = lexical.as_path();
    let mut rest: Vec<&std::ffi::OsStr> = Vec::new();
    loop {
        if let Ok(c) = std::fs::canonicalize(base) {
            let mut out = c;
            for part in rest.iter().rev() {
                out.push(part);
            }
            return out;
        }
        match (base.parent(), base.file_name()) {
            (Some(parent), Some(name)) => {
                rest.push(name);
                base = parent;
            }
            _ => return lexical,
        }
    }
}

/// Reads at most `max` bytes from the start of a file, read-only.
pub fn read_prefix(path: &Path, max: usize) -> Result<Vec<u8>> {
    let f = open_read_only(path)?;
    let mut buf = Vec::with_capacity(max);
    f.take(max as u64).read_to_end(&mut buf).map_err(|e| io_err(path, e))?;
    Ok(buf)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshot_refuses_to_write_into_game_root() {
        let game = tempfile::tempdir().unwrap();
        let f = game.path().join("client.realm");
        std::fs::write(&f, b"data").unwrap();
        let inside = game.path().join("cache");
        assert!(matches!(snapshot_copy(&f, game.path(), &inside), Err(ReadError::PathNotAllowed(_))));
        let nested = game.path().join("a").join("..").join("Songs").join("x");
        assert!(matches!(snapshot_copy(&f, game.path(), &nested), Err(ReadError::PathNotAllowed(_))));
        let outside = tempfile::tempdir().unwrap();
        let copied = snapshot_copy(&f, game.path(), outside.path()).unwrap();
        assert_eq!(std::fs::read(copied).unwrap(), b"data");
        // the original is untouched
        assert_eq!(std::fs::read(&f).unwrap(), b"data");
    }
}
