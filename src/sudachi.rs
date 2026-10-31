use crate::{AnalyzedToken, ContextAnalyzer, Error, Utf8Span};
use std::{fmt, path::Path};
use sudachi::{
    analysis::{Mode, stateful_tokenizer::StatefulTokenizer},
    config::Config,
    dic::{
        dictionary::JapaneseDictionary,
        storage::{Storage, SudachiDicData},
    },
    prelude::MorphemeList,
};

/// Sudachi split mode C over a system dictionary with the embedded default configuration.
/// Context ranking was validated with SudachiDict small 20261015.
pub struct SudachiAnalyzer {
    dictionary: JapaneseDictionary,
    source: String,
}

impl SudachiAnalyzer {
    pub fn open(system_dictionary: impl AsRef<Path>) -> Result<Self, Error> {
        let path = system_dictionary.as_ref().to_path_buf();
        let config = Config::new(None, None, Some(path.clone()))
            .map_err(|e| Error::ContextAnalysis(e.into()))?;
        let dictionary =
            JapaneseDictionary::from_cfg(&config).map_err(|e| Error::ContextAnalysis(e.into()))?;
        Ok(Self {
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
        let dictionary = JapaneseDictionary::from_cfg_storage(&config, data)
            .map_err(|e| Error::ContextAnalysis(e.into()))?;
        Ok(Self { dictionary, source })
    }
}

impl fmt::Debug for SudachiAnalyzer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SudachiAnalyzer")
            .field("source", &self.source)
            .finish()
    }
}

impl ContextAnalyzer for SudachiAnalyzer {
    /// Fails for inputs longer than Sudachi's limit (49 149 UTF-8 bytes).
    fn analyze(&self, text: &str) -> Result<Vec<AnalyzedToken>, Error> {
        let mut tokenizer = StatefulTokenizer::new(&self.dictionary, Mode::C);
        tokenizer.reset().push_str(text);
        tokenizer
            .do_tokenize()
            .map_err(|e| Error::ContextAnalysis(e.into()))?;
        let mut morphemes = MorphemeList::empty(&self.dictionary);
        morphemes
            .collect_results(&mut tokenizer)
            .map_err(|e| Error::ContextAnalysis(e.into()))?;
        morphemes
            .iter()
            .map(|m| {
                Ok(AnalyzedToken {
                    surface: m.surface().to_string(),
                    lemma: m.dictionary_form().to_owned(),
                    normalized: m.normalized_form().to_owned(),
                    pos: m.part_of_speech().to_vec(),
                    span: Utf8Span::new(text, m.begin()..m.end())?,
                    oov: m.is_oov(),
                })
            })
            .collect()
    }
}
