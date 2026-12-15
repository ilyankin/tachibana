use crate::{
    CancellationToken, CandidateSet, ContextStatus, Error, JapaneseLookupHit, JapaneseLookupLimit,
    JapaneseLookupOptions, LoadedResolution, LookupSession, Resolution, Utf8Span,
    diagnostics::{Explanation, Observer, Stage, Trace},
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
#[must_use = "call candidates, resolve, load or explain to run the lookup"]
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

    fn retrieve(&self, observer: &mut dyn Observer) -> Result<CandidateSet, Error> {
        limits::text(self.text)?;
        validate_max_words(self.max_words)?;
        self.cancel.check()?;
        let japanese = |options, observer: &mut dyn Observer| {
            crate::japanese_lookup::lookup_analyzed(
                self.session,
                self.text,
                None,
                &options,
                &self.cancel,
                None,
                observer,
            )
            .map(|lookup| (lookup.result.hits, lookup.result.limits_reached))
        };
        let (hits, limits) = match self.mode {
            MatchMode::Exact => {
                let (hits, limits) = self.retrieve_exact()?;
                if let Some(trace) = observer.trace() {
                    trace.direct(&hits);
                    for &limit in &limits {
                        trace.limit(Stage::Retrieval, crate::LimitReason::Lookup(limit));
                    }
                }
                (hits, limits)
            }
            MatchMode::Inflected => japanese(JapaneseLookupOptions::default(), observer)?,
            MatchMode::Extended => japanese(JapaneseLookupOptions::extended(), observer)?,
        };
        self.cancel.check()?;
        observer.hits(&hits);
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
        self.retrieve(&mut ())
    }

    /// Group hits into words, retaining evidence without loading article bodies.
    pub fn resolve(self) -> Result<Resolution<'s>, Error> {
        self.resolve_observed(&mut ())
    }

    fn resolve_observed(self, observer: &mut dyn Observer) -> Result<Resolution<'s>, Error> {
        let candidates = self.retrieve(observer)?;
        let mut selection = resolve_text(self.session, candidates, observer);
        selection.limit_words(self.max_words, observer);
        self.cancel.check()?;
        selection.observe_highlight(observer);
        Ok(Resolution::new(self.session, selection))
    }

    /// Resolve the whole-text query once and return the decision with its trace.
    pub fn explain(self) -> Result<Explanation, Error> {
        let mut trace = Trace::default();
        let selection = self.resolve_observed(&mut trace)?.into_owned();
        Ok(Explanation::new(selection, trace))
    }

    /// Resolve the query and load every selected word in the same operation.
    pub fn load(self) -> Result<LoadedResolution, Error> {
        let cancel = self.cancel.clone();
        self.resolve()?.load_with_cancellation(&cancel)
    }
}
