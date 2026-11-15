//! Stable error categories and request correlation for host callers.

use crate::Error;
use serde::{Deserialize, Serialize};
use std::fmt;

/// Stable error category shared by native bindings, WebAssembly and CLI clients.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
pub enum ContractErrorCode {
    #[serde(rename = "InvalidPosition")]
    InvalidPosition,
    #[serde(rename = "InvalidSpan")]
    InvalidSpan,
    #[serde(rename = "InvalidLimit")]
    InvalidLimit,
    #[serde(rename = "InvalidLookupOptions")]
    InvalidLookupOptions,
    #[serde(rename = "InvalidId")]
    InvalidId,
    #[serde(rename = "SnapshotUnavailable")]
    SnapshotUnavailable,
    #[serde(rename = "EntryNotFound")]
    EntryNotFound,
    #[serde(rename = "UnknownDictionary")]
    UnknownDictionary,
    #[serde(rename = "Cancelled")]
    Cancelled,
    #[serde(rename = "CorruptData")]
    CorruptData,
    #[serde(rename = "Storage")]
    Storage,
    #[serde(rename = "Io")]
    Io,
    #[serde(rename = "ContextAnalysis")]
    ContextAnalysis,
    /// The file is not a usable Yomitan archive (not a ZIP, no banks, a broken metadata row).
    #[serde(rename = "InvalidArchive")]
    InvalidArchive,
    #[serde(rename = "UnsupportedFormat")]
    UnsupportedFormat,
    #[serde(rename = "LimitExceeded")]
    LimitExceeded,
    #[serde(rename = "DiskFull")]
    DiskFull,
}

impl ContractErrorCode {
    /// Stable identifier shared by serialized results and foreign-language adapters.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::InvalidPosition => "InvalidPosition",
            Self::InvalidSpan => "InvalidSpan",
            Self::InvalidLimit => "InvalidLimit",
            Self::InvalidLookupOptions => "InvalidLookupOptions",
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
        }
    }
}

/// Structured FFI-friendly error preserving error category, human-readable details
/// and optional `request_id` correlation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
pub struct ContractError {
    pub code: ContractErrorCode,
    pub message: String,
    pub request_id: Option<u64>,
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
        let code = match error {
            Error::InvalidPosition { .. } | Error::InvalidUtf16Position { .. } => {
                ContractErrorCode::InvalidPosition
            }
            Error::InvalidSpan { .. } | Error::InvalidUtf16Span { .. } => {
                ContractErrorCode::InvalidSpan
            }
            Error::InvalidLimit => ContractErrorCode::InvalidLimit,
            Error::InvalidLookupOptions(_) => ContractErrorCode::InvalidLookupOptions,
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
                if source
                    .downcast_ref::<rusqlite::Error>()
                    .and_then(rusqlite::Error::sqlite_error_code)
                    == Some(rusqlite::ErrorCode::DiskFull) =>
            {
                ContractErrorCode::DiskFull
            }
            Error::Storage(ref source)
                if matches!(
                    source
                        .downcast_ref::<rusqlite::Error>()
                        .and_then(rusqlite::Error::sqlite_error_code),
                    Some(rusqlite::ErrorCode::DatabaseCorrupt | rusqlite::ErrorCode::NotADatabase)
                ) =>
            {
                ContractErrorCode::CorruptData
            }
            Error::Storage(_) => ContractErrorCode::Storage,
            Error::ContextAnalysis(_) => ContractErrorCode::ContextAnalysis,
            #[cfg(feature = "import")]
            Error::Zip(_) => ContractErrorCode::InvalidArchive,
            Error::MissingTermBanks | Error::InvalidMeta { .. } | Error::InvalidArchive(_) => {
                ContractErrorCode::InvalidArchive
            }
            Error::UnsupportedFormat(_) => ContractErrorCode::UnsupportedFormat,
            Error::LimitExceeded { .. } => ContractErrorCode::LimitExceeded,
            Error::Json { .. } | Error::InvalidEntry { .. } | Error::InvalidStore(_) => {
                ContractErrorCode::CorruptData
            }
        };
        Self {
            code,
            message,
            request_id,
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
