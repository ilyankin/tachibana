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
    InvalidPosition,
    InvalidSpan,
    InvalidLimit,
    InvalidLookupOptions,
    InvalidArgument,
    InvalidId,
    SnapshotUnavailable,
    EntryNotFound,
    UnknownDictionary,
    Cancelled,
    CorruptData,
    Storage,
    Io,
    ContextAnalysis,
    /// The file is not a usable Yomitan archive (not a ZIP, no banks, a broken metadata row).
    InvalidArchive,
    UnsupportedFormat,
    LimitExceeded,
    DiskFull,
    /// An import without `replace` found its dictionary installed already; [`ContractError::conflict`] names it.
    AlreadyInstalled,
    /// The installation was written by a library with another storage schema; the host installs the dictionaries
    /// again.
    SchemaVersion,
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
        }
    }
}

/// Structured FFI-friendly error preserving error category, human-readable details
/// and optional `request_id` correlation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct ContractError {
    pub code: ContractErrorCode,
    pub message: String,
    pub request_id: Option<u64>,
    /// Set with [`ContractErrorCode::AlreadyInstalled`] and only then, so that a host offers the replacement from typed
    /// fields instead of parsing `message`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "uniffi", uniffi(default = None))]
    pub conflict: Option<Box<ContractInstallConflict>>,
}

/// The installed dictionary an import collides with, and the version the archive holds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct ContractInstallConflict {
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

impl From<AlreadyInstalled> for ContractInstallConflict {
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

    /// Classifies an import failure, where malformed JSON and term rows come from the input archive.
    pub fn from_import(error: Error) -> Self {
        let invalid_archive = matches!(error, Error::Json { .. } | Error::InvalidEntry { .. });
        let mut error = Self::from_engine(None, error);
        if invalid_archive {
            error.code = ContractErrorCode::InvalidArchive;
        }
        error
    }

    pub fn from_engine(request_id: Option<u64>, error: Error) -> Self {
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
            Error::ContextAnalysis(_) => ContractErrorCode::ContextAnalysis,
            Error::Zip(_) => ContractErrorCode::InvalidArchive,
            Error::MissingTermBanks | Error::InvalidMeta { .. } | Error::InvalidArchive(_) => {
                ContractErrorCode::InvalidArchive
            }
            Error::UnsupportedFormat(_) => ContractErrorCode::UnsupportedFormat,
            Error::LimitExceeded { .. } => ContractErrorCode::LimitExceeded,
            Error::Json { .. } | Error::InvalidEntry { .. } | Error::InvalidStore(_) => {
                ContractErrorCode::CorruptData
            }
            Error::AlreadyInstalled(found) => {
                conflict = Some(Box::new(ContractInstallConflict::from(*found)));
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
