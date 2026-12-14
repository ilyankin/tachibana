use crate::{
    CancellationToken, CandidateSet, Cards, ContextStatus, Error, JapaneseLookupHit,
    JapaneseLookupLimit, JapaneseLookupOptions, LookupSession, Resolution, Utf8Span,
    resolution::resolve_text,
};

use super::{limits, validate_max_words};

/// Matching profile for a whole-text dictionary query.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum MatchMode {
    /// Match the query as a dictionary headword or reading.
    Exact,
    /// Match directly and through standard Japanese deinflection.
    Inflected,
    /// Include the extended Japanese lookup profile with normalization and FormOf traversal.
    #[default]
    Extended,
}

/// A whole-text dictionary query. Resolving the query reads no article bodies.
#[must_use = "call candidates, resolve or load_cards to run the lookup"]
#[derive(Debug)]
pub struct TextQuery<'s, 't> {
    session: &'s LookupSession,
    text: &'t str,
    mode: MatchMode,
    max_words: Option<u32>,
    cancel: CancellationToken,
}

impl LookupSession {
    /// Search for matches covering the entire input with the extended profile.
    pub fn search<'s, 't>(&'s self, text: &'t str) -> TextQuery<'s, 't> {
        TextQuery {
            session: self,
            text,
            mode: MatchMode::default(),
            max_words: None,
            cancel: CancellationToken::default(),
        }
    }
}

impl<'s> TextQuery<'s, '_> {
    /// Choose the profile for matching the entire query.
    pub fn matching(mut self, mode: MatchMode) -> Self {
        self.mode = mode;
        self
    }

    /// Match only an exact headword or reading.
    pub fn exact(self) -> Self {
        self.matching(MatchMode::Exact)
    }

    /// Cap the number of displayed words after grouping. Terminals reject zero.
    ///
    /// By default, all words found within the retrieval budgets are kept.
    pub fn max_words(mut self, max_words: u32) -> Self {
        self.max_words = Some(max_words);
        self
    }

    /// Cancel this query, including articles loaded by its own terminal.
    pub fn cancellation(mut self, cancel: &CancellationToken) -> Self {
        self.cancel = cancel.clone();
        self
    }

    fn retrieve(&self) -> Result<CandidateSet, Error> {
        limits::text(self.text)?;
        validate_max_words(self.max_words)?;
        self.cancel.check()?;
        let japanese = |options| {
            self.session
                .lookup_japanese(self.text, &options, &self.cancel)
                .map(|lookup| (lookup.hits, lookup.limits_reached))
        };
        let (hits, limits) = match self.mode {
            MatchMode::Exact => self.retrieve_exact()?,
            MatchMode::Inflected => japanese(JapaneseLookupOptions::default())?,
            MatchMode::Extended => japanese(JapaneseLookupOptions::extended())?,
        };
        self.cancel.check()?;
        Ok(CandidateSet::new(hits, limits, ContextStatus::Disabled))
    }

    fn retrieve_exact(&self) -> Result<(Vec<JapaneseLookupHit>, Vec<JapaneseLookupLimit>), Error> {
        let lookup = self
            .session
            .lookup_exact(self.text, JapaneseLookupOptions::default().limit)?;
        let span = Utf8Span::new(self.text, 0..self.text.len())?;
        let hits = lookup
            .hits
            .into_iter()
            .map(|hit| JapaneseLookupHit {
                hit,
                span,
                normalizations: Vec::new(),
                transformations: Vec::new(),
                form_of: Vec::new(),
            })
            .collect();
        let limits = if lookup.truncated {
            vec![JapaneseLookupLimit::Results]
        } else {
            Vec::new()
        };
        Ok((hits, limits))
    }

    /// Retrieve ranked hits before grouping. The display cap leaves the hit pool intact.
    pub fn candidates(self) -> Result<CandidateSet, Error> {
        self.retrieve()
    }

    /// Group hits into words, retaining evidence without loading article bodies.
    pub fn resolve(self) -> Result<Resolution<'s>, Error> {
        let mut selection = resolve_text(self.session, self.retrieve()?);
        selection.limit_words(self.max_words);
        self.cancel.check()?;
        Ok(Resolution::new(self.session, selection))
    }

    /// Resolve the query and load every selected word in the same operation.
    pub fn load_cards(self) -> Result<Cards, Error> {
        let cancel = self.cancel.clone();
        self.resolve()?.load_cards_with_cancellation(&cancel)
    }
}
