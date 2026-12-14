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
//!   correlation. V2 reader calls take an explicit [`crate::CancellationToken`]. Cancellation by
//!   request ID is limited to legacy operations.

mod analysis;
mod cancellation;
mod coordinates;
mod error;
#[cfg(feature = "eval")]
pub(crate) mod evaluation;
#[cfg(feature = "import")]
mod installer;
mod limits;
mod model;
mod reader;
mod requests;
mod ruby;
mod runtime;

/// Version of the serialized contract. Additive fields retain this version; incompatible changes require a new one.
pub const CONTRACT_SCHEMA_VERSION: u32 = 2;

mod v2;
pub use v2::*;

pub use coordinates::{CoordinateUnit, DualOffset, DualSpan, Span, convert_offset, convert_span};
pub use error::{ContractError, ContractErrorCode, InstallConflict};
#[cfg(feature = "import")]
pub use installer::{
    HostInstaller, ImportJob, ImportPhase, ImportProgress, ImportRequest, InstalledDictionary,
};
pub use limits::{MAX_LOOKUP_RUBY_COUNT, MAX_LOOKUP_RUBY_READING_BYTES, MAX_LOOKUP_TEXT_BYTES};
pub use model::{
    Article, DictionaryInfo, EntryRef, FormOfLink, FormOfOutcome, FormOfPath, FormOfStep,
    Frequency, GlossaryItem, Ipa, JapaneseLookupHit, LookupAtHit, LookupHit, MetaSource, Metadata,
    Pitch, PitchAccent, SourceLocation, Tag, TermMeta,
};
pub use reader::{
    AnalyzeTextRequest, AnalyzeTextResponse, ReaderCard, ReaderCardsResponse, ReaderLookupOptions,
    ReaderLookupProfile, ReaderLookupRequest, ReaderLookupResponse, ReaderSection, ReaderWord,
    Ruby, TokenInfo,
};
pub use requests::{
    ArticleRequest, ArticleResponse, ArticlesRequest, ArticlesResponse, ExactLookupRequest,
    ExactLookupResponse, FormOfRequest, FormOfResponse, JapaneseLookupAtRequest,
    JapaneseLookupAtResponse, JapaneseLookupRequest, JapaneseLookupResponse, LookupAtRequest,
    LookupAtResponse, MetadataRequest, MetadataResponse, ResourceRequest, ResourceResponse,
    TagsRequest, TagsResponse, TermMetaRequest, TermMetaResponse,
};
pub use runtime::{HostEngine, HostEngineOptions, HostFrequency, HostSession};

#[cfg(all(test, feature = "import", not(target_family = "wasm")))]
pub(crate) use runtime::convert_japanese_hit;

#[cfg(all(test, feature = "import", not(target_family = "wasm")))]
pub(crate) mod card_parity;
