use std::path::PathBuf;

/// Errors raised while reading game data.
#[derive(Debug, thiserror::Error)]
pub enum ReadError {
    #[error("i/o error on {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("unexpected end of data while reading {what} at byte {offset}")]
    Eof { what: &'static str, offset: usize },
    #[error("malformed {what} at byte {offset}: {detail}")]
    Malformed { what: &'static str, offset: usize, detail: String },
    #[error("unsupported {what} version {version}")]
    UnsupportedVersion { what: &'static str, version: i64 },
    #[error("replay data could not be decompressed: {0}")]
    Lzma(String),
    #[error("lazer database: {0}")]
    Lazer(String),
    #[error("refusing to open {0}: path is outside the allowed read roots")]
    PathNotAllowed(PathBuf),
}

pub type Result<T, E = ReadError> = std::result::Result<T, E>;
