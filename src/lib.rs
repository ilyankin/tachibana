//! Source-preserving Yomitan import, exact lookup and bounded Japanese deinflection.
//!
//! ```no_run
//! use jp_dictionary::{Engine, Importer, ImportOptions};
//!
//! # fn main() -> Result<(), jp_dictionary::Error> {
//! // Install once; subsequent processes only need Engine::open and a session.
//! Importer::new("data/dictionaries")?.import_yomitan(
//!     "../jp-ru-kolobok-400k-v1.0.1-yomitan.zip", &ImportOptions::default(),
//! )?;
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
mod contract_installer;
mod engine;
mod error;
pub mod eval;
mod form_of;
mod frequency;
mod import;
mod importer;
mod installation;
mod japanese_lookup;
mod language;
mod lookup;
pub mod meta;
pub mod model;
mod ranking;
mod ruby;
mod storage;
#[cfg(feature = "sudachi")]
mod sudachi;
mod text;

use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek};
use std::path::Path;

pub use context::{
    AnalyzedToken, ContextAnalyzer, ContextFallback, ContextPromotion, ContextRanking,
};
pub use engine::{Engine, LookupSession};
pub use error::Error;
pub use form_of::{
    FormOfLimit, FormOfLink, FormOfOptions, FormOfOutcome, FormOfPath, FormOfResolution, FormOfStep,
};
pub use frequency::{FrequencyDictionary, FrequencyInfo, FrequencyMode};
pub use importer::Importer;
pub use installation::*;
pub use japanese_lookup::{
    JapaneseLookupHit, JapaneseLookupLimit, JapaneseLookupOptions, JapaneseLookupResults,
    JapaneseRanking,
};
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

/// Legacy eager ZIP reader. Use [`Importer`] and [`Engine`] for persistent installations.
#[derive(Debug)]
pub struct Dictionary {
    metadata: Metadata,
    entries: Vec<Entry>,
    index: HashMap<String, Vec<usize>>,
}

impl Dictionary {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, Error> {
        Self::from_reader(File::open(path).map_err(Error::Io)?)
    }

    /// Reads source records directly from ZIP, retaining their complete glossary.
    pub fn from_reader(reader: impl Read + Seek) -> Result<Self, Error> {
        let mut entries = Vec::new();
        let mut index: HashMap<String, Vec<usize>> = HashMap::new();
        let metadata = import::yomitan::read_archive(reader, |location, record| {
            let meanings = content::kolobok_meanings(&record)
                .map_err(|source| Error::InvalidEntry { location, source })?;
            let id = entries.len();
            index.entry(record.term.clone()).or_default().push(id);
            let reading = record.effective_reading();
            if reading != record.term {
                index.entry(reading.to_owned()).or_default().push(id);
            }
            entries.push(Entry::new(location, record, meanings));
            Ok(())
        })?;
        Ok(Self {
            metadata,
            entries,
            index,
        })
    }

    pub fn metadata(&self) -> &Metadata {
        &self.metadata
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// Exact spelling or effective reading matches in numeric bank/row order.
    /// Does not normalize text, deinflect words, follow FormOf or rank results.
    pub fn lookup(&self, query: &str) -> impl Iterator<Item = &Entry> {
        self.index
            .get(query)
            .into_iter()
            .flatten()
            .map(|&id| &self.entries[id])
    }
}
