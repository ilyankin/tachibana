//! Source-preserving Yomitan import, exact lookup and bounded Japanese deinflection.
//!
//! ```no_run
//! use jp_dictionary::Engine;
//!
//! # fn main() -> Result<(), jp_dictionary::Error> {
//! // Install once; subsequent processes only need Engine::open and a session.
//! # #[cfg(feature = "import")]
//! # {
//! use jp_dictionary::{Importer, ImportOptions};
//! Importer::new("data/dictionaries")?.import_yomitan(
//!     "../jp-ru-kolobok-400k-v1.0.1-yomitan.zip", &ImportOptions::default(),
//! )?;
//! # }
//! let mut session = Engine::open("data/dictionaries")?.session()?;
//! for hit in session.lookup_exact("食べる", 20)?.hits {
//!     let entry = session.load_article(&hit.entry)?;
//!     println!("{} [{}]: {:?}", entry.term(), entry.reading(), entry.meanings());
//! }
//! # Ok(())
//! # }
//! ```

#![forbid(unsafe_code)]

pub mod content;
mod context;
pub mod contract;
#[cfg(feature = "import")]
mod dictionary;
mod engine;
mod error;
#[cfg(feature = "import")]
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
pub mod meta;
pub mod model;
mod ranking;
mod storage;
#[cfg(feature = "sudachi")]
mod sudachi;
mod text;

pub use context::{
    AnalysisMode, AnalyzedToken, AnalyzedUnit, ContextAnalysis, ContextAnalyzer, ContextFallback,
    ContextPromotion, ContextRanking,
};
#[cfg(feature = "import")]
pub use dictionary::Dictionary;
pub use engine::{Engine, LookupSession};
pub use error::Error;
pub use form_of::{
    FormOfLimit, FormOfLink, FormOfOptions, FormOfOutcome, FormOfPath, FormOfResolution, FormOfStep,
};
pub use frequency::{FrequencyDictionary, FrequencyInfo, FrequencyMode};
#[cfg(feature = "import")]
pub use importer::Importer;
pub use installation::*;
pub use japanese_lookup::{
    JapaneseLookupHit, JapaneseLookupLimit, JapaneseLookupOptions, JapaneseLookupResults,
    JapaneseRanking,
};
pub use language::cost::TransformationRanking;
pub use language::deinflect::{DeinflectionStep, Inflection, InflectionClass};
pub use language::normalize::{NormalizationOptions, NormalizationRule, NormalizationStep};
pub use lookup::{LookupAtLimit, LookupAtOptions, LookupAtResults, TextLookupHit};
pub use model::{Entry, Metadata};
#[cfg(feature = "sudachi")]
pub use sudachi::SudachiAnalyzer;
pub use text::{
    TextCoordinateMap, Utf8Offset, Utf8Span, Utf16Offset, Utf16Span, decode_utf16_strict,
    encode_utf16_units,
};
