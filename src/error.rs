use crate::{DictionaryId, EntryRef, SnapshotId, model::SourceLocation};
use std::{fmt, io};

cfg_select! {
    feature = "import" => {
        /// The failure of the ZIP reader, opaque so that the `zip` crate, which changes its major version often, stays
        /// out of the public API.
        #[derive(Debug)]
        pub struct ZipError(zip::result::ZipError);

        impl fmt::Display for ZipError {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                self.0.fmt(f)
            }
        }

        impl std::error::Error for ZipError {
            fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
                Some(&self.0)
            }
        }

        impl Error {
            /// `.map_err(Error::zip)` for the errors of the ZIP reader.
            pub(crate) fn zip(source: zip::result::ZipError) -> Self {
                Self::Zip(ZipError(source))
            }
        }
    }
    _ => {
        /// Without the `import` feature the crate reads no ZIP: the variant exists in every build and cannot be built.
        pub type ZipError = !;
    }
}

#[derive(Debug)]
#[non_exhaustive]
pub enum Error {
    Io(io::Error),
    /// A ZIP archive that cannot be read. Without the `import` feature no archive is read and this cannot occur.
    Zip(ZipError),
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
    UnknownDictionary(DictionaryId),
    SnapshotUnavailable(SnapshotId),
    EntryNotFound(EntryRef),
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
    InvalidArgument(&'static str),
    InvalidArchive(String),
    LimitExceeded {
        what: &'static str,
        limit: u64,
    },
    Cancelled,
    ContextAnalysis(Box<dyn std::error::Error + Send + Sync>),
    /// An import without a dictionary to replace found the archive's dictionary installed already.
    AlreadyInstalled(Box<AlreadyInstalled>),
    /// The catalog or a snapshot was written with another schema; the dictionaries are installed again.
    SchemaVersion {
        /// `catalog` or `snapshot`.
        store: &'static str,
        found: i64,
        expected: i64,
    },
}

/// The installed dictionary an import collides with, and what the archive says about itself. The two `title`s name
/// the same dictionary; see `Importer::import_reader` for how they are compared.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct AlreadyInstalled {
    pub dictionary_id: DictionaryId,
    /// `title` of the installed version's `index.json`.
    pub title: String,
    /// The name the user gave the installed dictionary, if any.
    pub custom_title: Option<String>,
    /// `revision` of the installed version.
    pub revision: String,
    /// `title` of the archive's `index.json`.
    pub archive_title: String,
    /// `revision` of the archive's `index.json`.
    pub archive_revision: String,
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
            Self::UnknownDictionary(id) => write!(f, "unknown dictionary: {id}"),
            Self::SnapshotUnavailable(id) => write!(f, "snapshot is not in this session: {id}"),
            Self::EntryNotFound(entry) => {
                write!(
                    f,
                    "entry not found: {} in {}",
                    entry.id().get(),
                    entry.snapshot()
                )
            }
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
            Self::InvalidArgument(message) => write!(f, "invalid argument: {message}"),
            Self::InvalidArchive(message) => write!(f, "invalid archive: {message}"),
            Self::LimitExceeded { what, limit } => {
                write!(f, "limit exceeded: {what} ({limit})")
            }
            Self::Cancelled => write!(f, "operation cancelled"),
            Self::ContextAnalysis(source) => write!(f, "context analysis failed: {source}"),
            Self::AlreadyInstalled(found) => write!(
                f,
                "dictionary {:?} (revision {:?}) is already installed as {} (revision {:?})",
                found.archive_title, found.archive_revision, found.dictionary_id, found.revision
            ),
            Self::SchemaVersion {
                store,
                found,
                expected,
            } => write!(
                f,
                "the {store} has schema version {found}, this library reads {expected}; install the dictionaries again"
            ),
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

impl Error {
    /// A failure of SQLite. The conversion is explicit so that the version of `rusqlite` stays out of the public API.
    pub(crate) fn storage(source: rusqlite::Error) -> Self {
        Self::Storage(Box::new(source))
    }
}

impl From<io::Error> for Error {
    fn from(source: io::Error) -> Self {
        Self::Io(source)
    }
}
