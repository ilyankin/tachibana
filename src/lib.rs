//! Offline Japanese dictionary engine: Yomitan import, immutable SQLite snapshots, and reader lookup.
//!
//! ```no_run
//! use tachibana::Engine;
//!
//! # fn main() -> Result<(), tachibana::Error> {
//! // Install once; subsequent processes only need Engine::open and a session.
//! # #[cfg(feature = "import")]
//! # {
//! use tachibana::{ImportOptions, Importer};
//! Importer::open("data/dictionaries")?.import_file(
//!     "dictionary.zip", &ImportOptions::default(),
//! )?;
//! # }
//! let session = Engine::open("data/dictionaries")?.session()?;
//! let popup = session.at_utf16("日本語を習っている。", 4).load_cards()?;
//! if let Some(card) = popup.first() {
//!     println!("{} [{}]", card.word().term(), card.word().reading());
//! }
//! # Ok(())
//! # }
//! ```

#![forbid(unsafe_code)]
#![warn(missing_docs)]
#![cfg_attr(docsrs, feature(doc_cfg))]

// Records and enums of the contract derive their UniFFI types; host crates reference them as external types.
#[cfg(feature = "uniffi")]
uniffi::setup_scaffolding!();

#[cfg(feature = "import")]
mod archive;
mod cards;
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
#[cfg(feature = "import")]
mod importer;
mod installation;
mod japanese_lookup;
mod language;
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

#[cfg(feature = "import")]
pub use archive::YomitanArchive;
pub use cards::{Article, Card, Cards, LoadedCards, Section};
pub use context::{AnalysisMode, AnalyzedToken, AnalyzedUnit, ContextAnalysis, ContextAnalyzer};
pub use engine::{Engine, FrequencySource, LookupSession};
pub use error::{AlreadyInstalled, Error, ZipError};
pub use frequency::{FrequencyDictionary, FrequencyInfo, FrequencyMode};
#[cfg(feature = "import")]
pub use importer::{Importer, InstalledDictionary};
pub use installation::{
    CancellationToken, DictionaryId, DictionaryInfo, DictionaryKind, EntryId, EntryRef, FileStore,
    HostStore, ImportLimits, ImportOptions, ImportPhase, ImportProgress, SnapshotId,
};
pub use meta::{
    FrequencyValue, MetaSource, Pitch, PitchAccent, PitchPosition, SourcedFrequency, SourcedIpa,
    SourcedPitch, Tag, TermKey, TermMeta,
};
pub use model::{Entry, FormOf, Glossary, GlossaryKind, Metadata, SourceLocation, TermEntry};
pub use query::limits::{
    MAX_LOOKUP_RUBY_COUNT, MAX_LOOKUP_RUBY_READING_BYTES, MAX_LOOKUP_TEXT_BYTES,
};
pub use query::{
    Analysis, ContextMode, ContextStatus, MatchMode, PreparedText, Ruby, TapQuery, TextQuery,
};
pub use result::{
    CandidateSet, FoundOutcome, LimitReason, LookupOutcome, MatchEvidence, MatchOrigin,
    MatchedEntry, OwnedResolution, Resolution, ResolvedWord, Word, WordId,
};
pub use text::{TextCoordinateMap, TextPosition, Utf8Offset, Utf8Span, Utf16Offset, Utf16Span};

pub(crate) use search::*;
