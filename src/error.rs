use crate::model::SourceLocation;
use std::{fmt, io};

#[derive(Debug)]
#[non_exhaustive]
pub enum Error {
    Io(io::Error),
    Zip(zip::result::ZipError),
    Json {
        file: String,
        source: serde_json::Error,
    },
    InvalidEntry {
        location: SourceLocation,
        source: serde_json::Error,
    },
    UnsupportedFormat(u32),
    MissingTermBanks,
    /// A `term_meta_bank` or `tag_bank` row that cannot be used; `row` is one-based.
    InvalidMeta {
        file: String,
        row: usize,
        message: String,
    },
    Storage(Box<dyn std::error::Error + Send + Sync>),
    InvalidStore(String),
    UnsupportedStorageVersion {
        kind: &'static str,
        version: i64,
    },
    UnknownDictionary(String),
    SnapshotUnavailable(String),
    EntryNotFound(i64),
    InvalidId(String),
    InvalidLimit,
    InvalidPosition {
        offset: usize,
    },
    InvalidSpan {
        start: usize,
        end: usize,
    },
    InvalidUtf16Position {
        offset: usize,
    },
    InvalidUtf16Span {
        start: usize,
        end: usize,
    },
    InvalidLookupOptions(&'static str),
    InvalidArchive(String),
    LimitExceeded {
        what: &'static str,
        limit: u64,
    },
    Cancelled,
    ContextAnalysis(Box<dyn std::error::Error + Send + Sync>),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(source) => write!(f, "dictionary I/O failed: {source}"),
            Self::Zip(source) => write!(f, "cannot read dictionary ZIP: {source}"),
            Self::Json { file, source } => write!(f, "invalid {file}: {source}"),
            Self::InvalidEntry { location, source } => {
                write!(
                    f,
                    "invalid {}, row {}: {source}",
                    location.bank_name(),
                    location.row
                )
            }
            Self::UnsupportedFormat(format) => write!(f, "expected Yomitan format 3, got {format}"),
            Self::MissingTermBanks => {
                write!(f, "dictionary has no term, term_meta or kanji banks")
            }
            Self::InvalidMeta { file, row, message } => {
                write!(f, "invalid {file}, row {row}: {message}")
            }
            Self::Storage(source) => write!(f, "storage error: {source}"),
            Self::InvalidStore(message) => write!(f, "invalid installed dictionary: {message}"),
            Self::UnsupportedStorageVersion { kind, version } => {
                write!(f, "unsupported {kind} schema version: {version}")
            }
            Self::UnknownDictionary(id) => write!(f, "unknown dictionary: {id}"),
            Self::SnapshotUnavailable(id) => write!(f, "snapshot is not in this session: {id}"),
            Self::EntryNotFound(id) => write!(f, "entry not found: {id}"),
            Self::InvalidId(id) => write!(f, "invalid identifier: {id}"),
            Self::InvalidLimit => write!(f, "result limit must be positive and fit in i64"),
            Self::InvalidPosition { offset } => {
                write!(f, "invalid UTF-8 lookup position: {offset}")
            }
            Self::InvalidSpan { start, end } => {
                write!(f, "invalid UTF-8 source span: {start}..{end}")
            }
            Self::InvalidUtf16Position { offset } => {
                write!(f, "invalid UTF-16 lookup position: {offset}")
            }
            Self::InvalidUtf16Span { start, end } => {
                write!(f, "invalid UTF-16 source span: {start}..{end}")
            }
            Self::InvalidLookupOptions(message) => write!(f, "invalid lookup options: {message}"),
            Self::InvalidArchive(message) => write!(f, "invalid archive: {message}"),
            Self::LimitExceeded { what, limit } => {
                write!(f, "import limit exceeded: {what} ({limit})")
            }
            Self::Cancelled => write!(f, "operation cancelled"),
            Self::ContextAnalysis(source) => write!(f, "context analysis failed: {source}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(source) => Some(source),
            Self::Zip(source) => Some(source),
            Self::Json { source, .. } | Self::InvalidEntry { source, .. } => Some(source),
            Self::Storage(source) | Self::ContextAnalysis(source) => Some(source.as_ref()),
            _ => None,
        }
    }
}

impl From<rusqlite::Error> for Error {
    fn from(source: rusqlite::Error) -> Self {
        Self::Storage(Box::new(source))
    }
}

impl From<io::Error> for Error {
    fn from(source: io::Error) -> Self {
        Self::Io(source)
    }
}
