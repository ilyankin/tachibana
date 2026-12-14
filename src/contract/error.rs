//! Stable error categories and request correlation for host callers.

use crate::{AlreadyInstalled, Error};
use serde::{Deserialize, Serialize};
use std::fmt;

/// Stable error category shared by native bindings, WebAssembly and CLI clients.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[non_exhaustive]
pub enum ContractErrorCode {
    /// Text cursor or tap offset is out of bounds or not on a character boundary.
    InvalidPosition,
    /// Text span bounds are inverted, out of bounds, or not on character boundaries.
    InvalidSpan,
    /// Lookup limit is invalid (for example, zero when at least one hit is required).
    InvalidLimit,
    /// Lookup option combination is invalid or requires an unavailable capability.
    InvalidLookupOptions,
    /// Caller passed an invalid request argument.
    InvalidArgument,
    /// Dictionary or snapshot identifier failed parsing.
    InvalidId,
    /// Requested snapshot is not pinned in the current session.
    SnapshotUnavailable,
    /// Referenced dictionary entry does not exist in its snapshot.
    EntryNotFound,
    /// Dictionary identifier does not match any installed dictionary.
    UnknownDictionary,
    /// Operation was cancelled via cooperative cancellation.
    Cancelled,
    /// Stored catalog or snapshot data is corrupt or malformed.
    CorruptData,
    /// Underlying SQLite storage error.
    Storage,
    /// Filesystem or stream I/O error.
    Io,
    /// Attached context analyzer failed while analyzing text.
    ContextAnalysis,
    /// The file is not a usable Yomitan archive (not a ZIP, no banks, a broken metadata row).
    InvalidArchive,
    /// Archive declares an unsupported Yomitan format version.
    UnsupportedFormat,
    /// Input or archive exceeded a configured size or count limit.
    LimitExceeded,
    /// Storage device ran out of free space.
    DiskFull,
    /// An import without `replace` found its dictionary installed already; [`ContractError::conflict`] names it.
    AlreadyInstalled,
    /// The installation was written by a library with another storage schema; the host installs the dictionaries
    /// again.
    SchemaVersion,
    /// Unsupported host request version.
    UnsupportedContractVersion,
    /// Word does not belong to the selected resolution.
    InvalidWordId,
    /// Handle belongs to another session or worker generation.
    ForeignResolution,
    /// Resolution was released or is unavailable.
    StaleResolution,
    /// Release a resolution before admitting another.
    ResolutionCapacity,
    /// The whole response exceeds the host budget.
    ResponseTooLarge,
}

impl ContractErrorCode {
    /// Stable identifier shared by serialized results and foreign-language adapters.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::InvalidPosition => "InvalidPosition",
            Self::InvalidSpan => "InvalidSpan",
            Self::InvalidLimit => "InvalidLimit",
            Self::InvalidLookupOptions => "InvalidLookupOptions",
            Self::InvalidArgument => "InvalidArgument",
            Self::InvalidId => "InvalidId",
            Self::SnapshotUnavailable => "SnapshotUnavailable",
            Self::EntryNotFound => "EntryNotFound",
            Self::UnknownDictionary => "UnknownDictionary",
            Self::Cancelled => "Cancelled",
            Self::CorruptData => "CorruptData",
            Self::Storage => "Storage",
            Self::Io => "Io",
            Self::ContextAnalysis => "ContextAnalysis",
            Self::InvalidArchive => "InvalidArchive",
            Self::UnsupportedFormat => "UnsupportedFormat",
            Self::LimitExceeded => "LimitExceeded",
            Self::DiskFull => "DiskFull",
            Self::AlreadyInstalled => "AlreadyInstalled",
            Self::SchemaVersion => "SchemaVersion",
            Self::UnsupportedContractVersion => "UnsupportedContractVersion",
            Self::InvalidWordId => "InvalidWordId",
            Self::ForeignResolution => "ForeignResolution",
            Self::StaleResolution => "StaleResolution",
            Self::ResolutionCapacity => "ResolutionCapacity",
            Self::ResponseTooLarge => "ResponseTooLarge",
        }
    }
}

/// Structured FFI-friendly error preserving error category, human-readable details
/// and optional `request_id` correlation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "typescript", tsify(large_number_types_as_bigints))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[non_exhaustive]
pub struct ContractError {
    /// Machine-readable error category.
    pub code: ContractErrorCode,
    /// Human-readable error details.
    pub message: String,
    /// Request identifier associated with this error, if any.
    pub request_id: Option<u64>,
    /// Set with [`ContractErrorCode::AlreadyInstalled`] and only then, so that a host offers the replacement from typed
    /// fields instead of parsing `message`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "uniffi", uniffi(default = None))]
    pub conflict: Option<Box<InstallConflict>>,
}

/// The installed dictionary an import collides with, and the version the archive holds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[non_exhaustive]
pub struct InstallConflict {
    /// Pass it as `ImportRequest::replace` to install the archive over this dictionary.
    pub dictionary_id: String,
    /// `title` of the installed version's `index.json`.
    pub title: String,
    /// The user's name for the installed dictionary; the host shows it instead of `title` when set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "uniffi", uniffi(default = None))]
    pub custom_title: Option<String>,
    /// `revision` of the installed version.
    pub revision: String,
    /// `title` of the archive's `index.json`; it may differ from `title` by the build date in brackets.
    pub archive_title: String,
    /// `revision` of the archive's `index.json`; equal to `revision` when the same version is installed.
    pub archive_revision: String,
}

impl From<AlreadyInstalled> for InstallConflict {
    fn from(found: AlreadyInstalled) -> Self {
        Self {
            dictionary_id: found.dictionary_id.to_string(),
            title: found.title,
            custom_title: found.custom_title,
            revision: found.revision,
            archive_title: found.archive_title,
            archive_revision: found.archive_revision,
        }
    }
}

impl ContractError {
    /// Creates a contract error with `code`, `message`, and optional `request_id`.
    pub fn new(
        code: ContractErrorCode,
        message: impl Into<String>,
        request_id: Option<u64>,
    ) -> Self {
        Self {
            code,
            message: message.into(),
            request_id,
            conflict: None,
        }
    }

    /// The same error answered to `request_id`; [`super::convert_span`] and the other free helpers know no request.
    pub(super) fn for_request(mut self, request_id: u64) -> Self {
        self.request_id = Some(request_id);
        self
    }

    pub(crate) fn from_engine(request_id: Option<u64>, error: Error) -> Self {
        let message = error.to_string();
        let mut conflict = None;
        let code = match error {
            Error::InvalidPosition { .. } | Error::InvalidUtf16Position { .. } => {
                ContractErrorCode::InvalidPosition
            }
            Error::InvalidSpan { .. } | Error::InvalidUtf16Span { .. } => {
                ContractErrorCode::InvalidSpan
            }
            Error::InvalidLimit => ContractErrorCode::InvalidLimit,
            Error::InvalidLookupOptions(_) => ContractErrorCode::InvalidLookupOptions,
            Error::InvalidWordId => ContractErrorCode::InvalidWordId,
            Error::StaleResolution => ContractErrorCode::StaleResolution,
            Error::InvalidArgument(_) => ContractErrorCode::InvalidArgument,
            Error::InvalidId(_) => ContractErrorCode::InvalidId,
            Error::SnapshotUnavailable(_) => ContractErrorCode::SnapshotUnavailable,
            Error::EntryNotFound(_) => ContractErrorCode::EntryNotFound,
            Error::UnknownDictionary(_) => ContractErrorCode::UnknownDictionary,
            Error::Cancelled => ContractErrorCode::Cancelled,
            Error::Io(source) if source.kind() == std::io::ErrorKind::StorageFull => {
                ContractErrorCode::DiskFull
            }
            Error::Io(_) => ContractErrorCode::Io,
            Error::Storage(ref source)
                if let Some(code) = source
                    .downcast_ref::<rusqlite::Error>()
                    .and_then(rusqlite::Error::sqlite_error_code) =>
            {
                match code {
                    rusqlite::ErrorCode::DiskFull => ContractErrorCode::DiskFull,
                    rusqlite::ErrorCode::DatabaseCorrupt | rusqlite::ErrorCode::NotADatabase => {
                        ContractErrorCode::CorruptData
                    }
                    _ => ContractErrorCode::Storage,
                }
            }
            Error::Storage(_) => ContractErrorCode::Storage,
            Error::ContextUnavailable | Error::ContextAnalysis(_) => {
                ContractErrorCode::ContextAnalysis
            }
            Error::Zip(_) => ContractErrorCode::InvalidArchive,
            // Only archives give malformed JSON and term rows: stored JSON fails as `InvalidStore`.
            Error::MissingTermBanks
            | Error::InvalidMeta { .. }
            | Error::InvalidArchive(_)
            | Error::Json { .. }
            | Error::InvalidEntry { .. } => ContractErrorCode::InvalidArchive,
            Error::UnsupportedFormat(_) => ContractErrorCode::UnsupportedFormat,
            Error::LimitExceeded { .. } => ContractErrorCode::LimitExceeded,
            Error::InvalidStore(_) => ContractErrorCode::CorruptData,
            Error::AlreadyInstalled(found) => {
                conflict = Some(Box::new(InstallConflict::from(*found)));
                ContractErrorCode::AlreadyInstalled
            }
            Error::SchemaVersion { .. } => ContractErrorCode::SchemaVersion,
        };
        Self {
            code,
            message,
            request_id,
            conflict,
        }
    }
}

/// An engine error outside any request, such as one the host met while opening an engine itself.
impl From<Error> for ContractError {
    fn from(error: Error) -> Self {
        Self::from_engine(None, error)
    }
}

impl fmt::Display for ContractError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(request_id) = self.request_id {
            write!(f, "[{:?} req={request_id}] {}", self.code, self.message)
        } else {
            write!(f, "[{:?}] {}", self.code, self.message)
        }
    }
}

impl std::error::Error for ContractError {}
