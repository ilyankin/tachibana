//! Owned integration contract for native bindings, WebAssembly and command-line clients.
//!
//! This module acts as an anti-corruption layer between the core engine and
//! foreign-language runtimes (UniFFI, JNI, C-ABI):
//! - On native targets, [`HostEngine`] and [`HostSession`] implement `Send + Sync` so they can be
//!   shared safely across host threads, including Kotlin Coroutines and Swift Concurrency tasks.
//! - All DTOs are owned, lifetime-free, and use fixed-width integer types
//!   (`u32`, `u64`, `i64`) instead of platform-dependent `usize` or borrowed
//!   `RawValue` / SQLite handles.
//! - Text lookups accept explicit [`CoordinateUnit`] (`Utf8Bytes` or
//!   `Utf16CodeUnits`) and return [`DualSpan`] (both UTF-8 byte ranges and
//!   UTF-16 code-unit ranges) on every hit.
//! - Every request/response carries a `request_id: u64` for asynchronous UI
//!   correlation and cooperative out-of-band cancellation via [`HostSession::cancel`].

mod analysis;
mod cancellation;
mod coordinates;
mod error;
#[cfg(feature = "import")]
mod installer;
mod limits;
mod model;
mod reader;
mod requests;
mod ruby;
mod runtime;

/// Version of the serialized contract. Additive fields retain this version; incompatible changes require a new one.
pub const CONTRACT_SCHEMA_VERSION: u32 = 1;

pub use coordinates::{
    ContractSpan, CoordinateUnit, DualOffset, DualSpan, convert_offset, convert_span,
};
pub use error::{ContractError, ContractErrorCode, ContractInstallConflict};
#[cfg(feature = "import")]
pub use installer::{
    ContractImportPhase, ContractImportProgress, ContractInstalledDictionary, HostInstaller,
    ImportJob, ImportRequest,
};
pub use limits::{MAX_LOOKUP_RUBY_COUNT, MAX_LOOKUP_RUBY_READING_BYTES, MAX_LOOKUP_TEXT_BYTES};
pub use model::{
    ContractArticle, ContractDictionaryInfo, ContractDictionaryKind, ContractEntryRef,
    ContractFormOfLink, ContractFormOfOutcome, ContractFormOfPath, ContractFormOfStep,
    ContractFrequency, ContractGlossaryItem, ContractIpa, ContractJapaneseLookupHit,
    ContractLookupHit, ContractMetaSource, ContractMetadata, ContractPitch, ContractPitchAccent,
    ContractSourceLocation, ContractTag, ContractTermMeta, ContractTextLookupHit, TermKey,
};
pub use reader::{
    AnalyzeTextRequest, AnalyzeTextResponse, ContractReaderCard, ContractReaderSection,
    ContractReaderWord, ContractRuby, ContractTokenInfo, ReaderCardsResponse, ReaderLookupConfig,
    ReaderLookupProfile, ReaderLookupRequest, ReaderLookupResponse,
};
pub use requests::{
    ArticleRequest, ArticleResponse, ArticlesRequest, ArticlesResponse, ExactLookupRequest,
    ExactLookupResponse, FormOfRequest, FormOfResponse, JapanesePositionLookupRequest,
    JapanesePositionLookupResponse, JapaneseQueryLookupRequest, JapaneseQueryLookupResponse,
    MetadataRequest, MetadataResponse, ResourceRequest, ResourceResponse, TagsRequest,
    TagsResponse, TermMetaRequest, TermMetaResponse, TextPositionLookupRequest,
    TextPositionLookupResponse,
};
pub use runtime::{HostEngine, HostEngineConfig, HostFrequency, HostSession};
