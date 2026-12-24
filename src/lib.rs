//! Offline Japanese dictionary engine: Yomitan import, immutable SQLite snapshots, and reader lookup.
//!
//! ```no_run
//! use tachibana::Engine;
//!
//! # fn main() -> Result<(), tachibana::Error> {
//! // Install once; subsequent processes only need Engine::open and a session.
//! # #[cfg(feature = "import")]
//! # {
//! use tachibana::{Catalog, ImportOptions};
//! Catalog::open("data/dictionaries")?.import_file(
//!     "dictionary.zip", &ImportOptions::default(),
//! )?;
//! # }
//! let session = Engine::open("data/dictionaries")?.session()?;
//! let loaded = session.at_utf16("日本語を習っている。", 4).load()?;
//! if let Some(word) = loaded.first() {
//!     println!("{} [{}]", word.word().term(), word.word().reading());
//! }
//! # Ok(())
//! # }
//! ```

#![forbid(unsafe_code)]
#![warn(missing_docs)]
// A panic aborts the whole WebAssembly module, so the library reports errors instead.
#![cfg_attr(
    not(test),
    warn(clippy::panic, clippy::unreachable, clippy::unwrap_used)
)]
#![cfg_attr(docsrs, feature(doc_cfg))]

// Records and enums of the contract derive their UniFFI types; host crates reference them as external types.
#[cfg(feature = "uniffi")]
uniffi::setup_scaffolding!();

#[cfg(feature = "import")]
mod archive;
#[cfg(feature = "import")]
mod catalog;
mod content;
mod context;
pub mod contract;
pub mod diagnostics;
mod engine;
mod error;
// The evaluation harness serves the `eval` command, examples and tests; it changes with the evaluation protocol and
// is not covered by semver.
#[cfg(feature = "eval")]
#[doc(hidden)]
#[allow(missing_docs)]
pub mod eval;
mod form_of;
mod frequency;
#[cfg(feature = "import")]
mod import;
mod installation;
mod japanese_lookup;
mod language;
mod loaded;
mod lookup;
mod meta;
mod model;
mod query;
mod ranking;
mod resolution;
mod result;
pub mod search;
mod storage;
mod text;

/// How `tachibana-wasm` spreads an import over Web Workers. Not covered by semver.
#[cfg(feature = "import")]
#[doc(hidden)]
pub mod import_workers {
    pub use crate::import::workers::{BankPreparer, BankWorkers};
}

#[cfg(feature = "import")]
pub use archive::YomitanArchive;
#[cfg(feature = "import")]
pub use catalog::{Catalog, InstalledDictionary};
pub use context::{AnalysisMode, AnalyzedToken, AnalyzedUnit, ContextAnalysis, ContextAnalyzer};
pub use engine::{Engine, FrequencySource, LookupSession};
pub use error::{AlreadyInstalled, Error, ZipError};
pub use frequency::{FrequencyDictionary, FrequencyInfo, FrequencyMode};
pub use installation::{
    CancellationToken, DictionaryId, DictionaryInfo, DictionaryKind, EntryId, EntryRef, FileStore,
    HostStore, ImportLimits, ImportOptions, ImportPhase, ImportProgress, SnapshotId,
};
pub use loaded::{Article, DictionarySection, LoadedResolution, LoadedWord};
pub use meta::{
    FrequencyValue, MetaSource, Pitch, PitchAccent, PitchPosition, SourcedFrequency, SourcedIpa,
    SourcedPitch, Tag, TermKey, TermMeta,
};
pub use model::{
    DictionaryMetadata, Entry, FormOf, Glossary, GlossaryKind, SourceLocation, TermEntry,
};
pub use query::limits::{
    MAX_LOOKUP_RUBY_COUNT, MAX_LOOKUP_RUBY_READING_BYTES, MAX_LOOKUP_TEXT_BYTES,
};
pub use query::{
    Analysis, ContextMode, ContextStatus, MatchMode, PositionQuery, PreparedText, Ruby, TextQuery,
};
pub use result::{
    CandidateSet, FoundOutcome, LimitReason, LookupOutcome, MatchEvidence, MatchOrigin,
    MatchedEntry, OwnedResolution, OwnedWord, Resolution, Word, WordId,
};
pub use text::{TextCoordinateMap, TextPosition, Utf8Offset, Utf8Span, Utf16Offset, Utf16Span};

pub(crate) use search::*;
