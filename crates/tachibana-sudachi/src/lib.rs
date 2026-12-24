//! The [Sudachi](https://github.com/WorksApplications/sudachi.rs) morphological analyzer as a
//! [`ContextAnalyzer`] of tachibana: a host attaches it with `Engine::with_context_analyzer` or
//! `HostEngine::with_context_analyzer`, and the contextual reader profiles rank by its tokens.
//!
//! The crate builds Sudachi from the patched copy in `third_party/sudachi-rs` of the tachibana repository, which
//! also builds for Android and `wasm32-unknown-unknown`. The system dictionary (`system_*.dic` of SudachiDict) is
//! not bundled: the host opens it by path or from bytes.

// A panic aborts the whole WebAssembly module, so the library reports errors instead.
#![cfg_attr(
    not(test),
    warn(clippy::panic, clippy::unreachable, clippy::unwrap_used)
)]

use std::{
    fmt,
    path::Path,
    sync::{Arc, Mutex},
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
use tachibana::{
    AnalysisMode, AnalyzedToken, AnalyzedUnit, ContextAnalysis, ContextAnalyzer, Error, Utf8Span,
};

/// Sudachi split mode C over a system dictionary with the embedded default configuration.
/// Context ranking was validated with SudachiDict small 20261015.
pub struct SudachiAnalyzer {
    dictionary: Arc<JapaneseDictionary>,
    tokenizers: Mutex<Vec<StatefulTokenizer<Arc<JapaneseDictionary>>>>,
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
            dictionary,
            tokenizers: Mutex::new(Vec::new()),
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
            dictionary,
            tokenizers: Mutex::new(Vec::new()),
            source,
        })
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
        // Own idle states here so dropping the analyzer releases them even while pool threads stay alive.
        // The mutex protects only checkout and return; concurrent calls tokenize independently.
        let mut tokenizer = self
            .tokenizers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .pop()
            .unwrap_or_else(|| StatefulTokenizer::new(Arc::clone(&self.dictionary), Mode::C));
        // Morpheme lists contain Rc and stay on the calling thread; caching them in TLS would retain the dictionary.
        let mut morphemes = MorphemeList::empty(Arc::clone(&self.dictionary));
        let mut split = MorphemeList::empty(Arc::clone(&self.dictionary));
        let result = (|| {
            tokenizer.reset().push_str(text);
            tokenizer
                .do_tokenize()
                .map_err(|e| Error::ContextAnalysis(e.into()))?;
            morphemes
                .collect_results(&mut tokenizer)
                .map_err(|e| Error::ContextAnalysis(e.into()))?;
            let convert = |m: sudachi::analysis::morpheme::Morpheme<
                '_,
                Arc<JapaneseDictionary>,
            >|
             -> Result<AnalyzedToken, Error> {
                Ok(AnalyzedToken::new(
                    m.surface().to_string(),
                    Utf8Span::new(text, m.begin()..m.end())?,
                )
                .with_lemma(m.dictionary_form())
                .with_normalized(m.normalized_form())
                .with_reading(m.reading_form())
                .with_pos(m.part_of_speech().to_vec())
                .with_oov(m.is_oov()))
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
                        if m.split_into(mode, &mut split)
                            .map_err(|e| Error::ContextAnalysis(e.into()))?
                            && split.len() > 1
                        {
                            units.push(AnalyzedUnit::new(
                                Utf8Span::new(text, m.begin()..m.end())?,
                                label,
                                split.iter().map(convert).collect::<Result<Vec<_>, _>>()?,
                            ));
                        }
                    }
                }
            }
            Ok(ContextAnalysis::new(tokens).with_units(units))
        })();
        // Drop MorphemeLists before returning the tokenizer: each list holds an Rc to its tokenizer, and capping the
        // pool at 4 avoids retaining dictionary Arc references inside thread-local storage after dropping the analyzer.
        drop(split);
        drop(morphemes);
        let mut tokenizers = self.tokenizers.lock().unwrap_or_else(|e| e.into_inner());
        if tokenizers.len() < 4 {
            tokenizers.push(tokenizer);
        }
        result
    }
}

impl ContextAnalyzer for SudachiAnalyzer {
    /// Fails above 49 149 input UTF-8 bytes or 65 535 UTF-8 bytes after normalization.
    fn analyze(&self, text: &str) -> Result<Vec<AnalyzedToken>, Error> {
        Ok(self.analyze_impl(text, false)?.tokens)
    }

    fn analyze_with_units(&self, text: &str) -> Result<ContextAnalysis, Error> {
        self.analyze_impl(text, true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires SudachiDict small (TACHIBANA_SUDACHI_DICTIONARY)"]
    fn dropping_an_analyzer_releases_its_dictionary_while_worker_threads_stay_alive() {
        use std::{sync::mpsc, thread, time::Duration};
        let path = std::env::var_os("TACHIBANA_SUDACHI_DICTIONARY")
            .expect("TACHIBANA_SUDACHI_DICTIONARY names the system.dic of SudachiDict small");
        let analyzer = Arc::new(SudachiAnalyzer::from_bytes(std::fs::read(path).unwrap()).unwrap());
        let dictionary = Arc::downgrade(&analyzer.dictionary);
        let expected = analyzer.analyze_with_units("国家公務員です").unwrap();
        let mut workers = Vec::new();
        let mut releases = Vec::new();
        let (done_tx, done_rx) = mpsc::channel();
        for _ in 0..4 {
            let analyzer = analyzer.clone();
            let done = done_tx.clone();
            let (release_tx, release_rx) = mpsc::channel::<()>();
            releases.push(release_tx);
            workers.push(thread::spawn(move || {
                let result = analyzer.analyze_with_units("国家公務員です");
                drop(analyzer);
                done.send(result).unwrap();
                let _ = release_rx.recv();
            }));
        }
        for _ in 0..4 {
            assert_eq!(
                done_rx
                    .recv_timeout(Duration::from_secs(5))
                    .unwrap()
                    .unwrap(),
                expected
            );
        }
        // Failed inputs must also return a reusable tokenizer without retaining thread-local dictionary handles.
        assert!(analyzer.analyze(&"あ".repeat(16_384)).is_err());
        assert_eq!(
            analyzer.analyze_with_units("国家公務員です").unwrap(),
            expected
        );
        drop(analyzer);
        let retained = dictionary.strong_count();
        drop(releases);
        for worker in workers {
            worker.join().unwrap();
        }
        assert_eq!(retained, 0, "an idle worker must not retain the dictionary");
    }
}
