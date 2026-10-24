use crate::{AnalyzedToken, ContextAnalyzer, Error, Utf8Span};
use std::{
    fmt,
    path::{Path, PathBuf},
};
use sudachi::{
    analysis::{Mode, stateful_tokenizer::StatefulTokenizer},
    config::Config,
    dic::dictionary::JapaneseDictionary,
    prelude::MorphemeList,
};

/// Sudachi split mode C over a system dictionary with the embedded default configuration.
/// Context ranking was validated with SudachiDict small 20261015.
pub struct SudachiAnalyzer {
    dictionary: JapaneseDictionary,
    path: PathBuf,
}

impl SudachiAnalyzer {
    pub fn open(system_dictionary: impl AsRef<Path>) -> Result<Self, Error> {
        let path = system_dictionary.as_ref().to_path_buf();
        let config = Config::new(None, None, Some(path.clone()))
            .map_err(|e| Error::ContextAnalysis(e.into()))?;
        let dictionary =
            JapaneseDictionary::from_cfg(&config).map_err(|e| Error::ContextAnalysis(e.into()))?;
        Ok(Self { dictionary, path })
    }
}

impl fmt::Debug for SudachiAnalyzer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SudachiAnalyzer")
            .field("path", &self.path)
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
