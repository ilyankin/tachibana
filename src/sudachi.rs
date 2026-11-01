use crate::{
    AnalysisMode, AnalyzedToken, AnalyzedUnit, ContextAnalysis, ContextAnalyzer, Error, Utf8Span,
};
use std::{
    cell::RefCell,
    fmt,
    path::Path,
    sync::{
        Arc, Weak,
        atomic::{AtomicU64, Ordering},
    },
};
use sudachi::{
    analysis::{Mode, stateful_tokenizer::StatefulTokenizer},
    config::Config,
    dic::{
        dictionary::JapaneseDictionary,
        storage::{Storage, SudachiDicData},
    },
    prelude::MorphemeList,
};

type AnalyzerState = (
    u64,
    Weak<()>,
    StatefulTokenizer<Arc<JapaneseDictionary>>,
    MorphemeList<Arc<JapaneseDictionary>>,
    MorphemeList<Arc<JapaneseDictionary>>,
);

static NEXT_ANALYZER_ID: AtomicU64 = AtomicU64::new(1);

thread_local! {
    static THREAD_STATE: RefCell<Vec<AnalyzerState>> = const { RefCell::new(Vec::new()) };
}

/// Sudachi split mode C over a system dictionary with the embedded default configuration.
/// Context ranking was validated with SudachiDict small 20261015.
pub struct SudachiAnalyzer {
    id: u64,
    alive: Arc<()>,
    dictionary: Arc<JapaneseDictionary>,
    source: String,
}

impl SudachiAnalyzer {
    pub fn open(system_dictionary: impl AsRef<Path>) -> Result<Self, Error> {
        let path = system_dictionary.as_ref().to_path_buf();
        let config = Config::new(None, None, Some(path.clone()))
            .map_err(|e| Error::ContextAnalysis(e.into()))?;
        let dictionary = Arc::new(
            JapaneseDictionary::from_cfg(&config).map_err(|e| Error::ContextAnalysis(e.into()))?,
        );
        Ok(Self {
            id: NEXT_ANALYZER_ID.fetch_add(1, Ordering::Relaxed),
            alive: Arc::new(()),
            dictionary,
            source: path.display().to_string(),
        })
    }

    /// Opens the bytes of a `system.dic`, for a host without file paths such as the browser, which reads the file from
    /// OPFS. The bytes stay in memory for the life of the analyzer: 115 MB for SudachiDict small.
    pub fn from_bytes(system_dictionary: Vec<u8>) -> Result<Self, Error> {
        let source = format!("{} bytes", system_dictionary.len());
        let config = Config::new_embedded().map_err(|e| Error::ContextAnalysis(e.into()))?;
        let data = SudachiDicData::new(Storage::Owned(system_dictionary));
        let dictionary = Arc::new(
            JapaneseDictionary::from_cfg_storage(&config, data)
                .map_err(|e| Error::ContextAnalysis(e.into()))?,
        );
        Ok(Self {
            id: NEXT_ANALYZER_ID.fetch_add(1, Ordering::Relaxed),
            alive: Arc::new(()),
            dictionary,
            source,
        })
    }
}

impl Drop for SudachiAnalyzer {
    fn drop(&mut self) {
        let _ = THREAD_STATE.try_with(|cell| {
            if let Ok(mut list) = cell.try_borrow_mut() {
                list.retain(|(id, alive, _, _, _)| *id != self.id && alive.strong_count() > 0);
            }
        });
    }
}

impl fmt::Debug for SudachiAnalyzer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SudachiAnalyzer")
            .field("source", &self.source)
            .finish()
    }
}

impl SudachiAnalyzer {
    fn analyze_impl(&self, text: &str, nested: bool) -> Result<ContextAnalysis, Error> {
        THREAD_STATE.with_borrow_mut(|list| {
            list.retain(|(_, alive, _, _, _)| alive.strong_count() > 0);
            let idx = if let Some(idx) = list.iter().position(|(id, _, _, _, _)| *id == self.id) {
                idx
            } else {
                if list.len() >= 4 {
                    list.remove(0);
                }
                let tokenizer = StatefulTokenizer::new(Arc::clone(&self.dictionary), Mode::C);
                let morphemes = MorphemeList::empty(Arc::clone(&self.dictionary));
                let split = MorphemeList::empty(Arc::clone(&self.dictionary));
                list.push((
                    self.id,
                    Arc::downgrade(&self.alive),
                    tokenizer,
                    morphemes,
                    split,
                ));
                list.len() - 1
            };
            let (_, _, tokenizer, morphemes, split) = &mut list[idx];
            tokenizer.reset().push_str(text);
            tokenizer
                .do_tokenize()
                .map_err(|e| Error::ContextAnalysis(e.into()))?;
            morphemes
                .collect_results(tokenizer)
                .map_err(|e| Error::ContextAnalysis(e.into()))?;
            let convert = |m: sudachi::analysis::morpheme::Morpheme<
                '_,
                Arc<JapaneseDictionary>,
            >|
             -> Result<AnalyzedToken, Error> {
                Ok(AnalyzedToken {
                    surface: m.surface().to_string(),
                    lemma: m.dictionary_form().to_owned(),
                    normalized: m.normalized_form().to_owned(),
                    reading: m.reading_form().to_owned(),
                    pos: m.part_of_speech().to_vec(),
                    span: Utf8Span::new(text, m.begin()..m.end())?,
                    oov: m.is_oov(),
                })
            };
            let tokens = morphemes
                .iter()
                .map(convert)
                .collect::<Result<Vec<_>, _>>()?;
            let mut units = Vec::new();
            if nested {
                for m in morphemes.iter().filter(|m| !m.is_oov()) {
                    for (mode, label) in [(Mode::B, AnalysisMode::B), (Mode::A, AnalysisMode::A)] {
                        split.clear();
                        if m.split_into(mode, split)
                            .map_err(|e| Error::ContextAnalysis(e.into()))?
                            && split.len() > 1
                        {
                            units.push(AnalyzedUnit {
                                parent: Utf8Span::new(text, m.begin()..m.end())?,
                                mode: label,
                                tokens: split.iter().map(convert).collect::<Result<Vec<_>, _>>()?,
                            });
                        }
                    }
                }
            }
            // The reusable split list borrows the primary input; release its nodes before
            // the next tokenization while retaining allocation capacity.
            split.clear();
            Ok(ContextAnalysis { tokens, units })
        })
    }
}

impl ContextAnalyzer for SudachiAnalyzer {
    /// Fails for inputs longer than Sudachi's limit (49 149 UTF-8 bytes).
    fn analyze(&self, text: &str) -> Result<Vec<AnalyzedToken>, Error> {
        Ok(self.analyze_impl(text, false)?.tokens)
    }

    fn analyze_with_units(&self, text: &str) -> Result<ContextAnalysis, Error> {
        self.analyze_impl(text, true)
    }
}
