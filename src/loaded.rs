//! Load the selected dictionary rows in one batch per snapshot and share bodies across words.
mod presentation;
use crate::{
    AnalyzedToken, CancellationToken, ContextStatus, Error, LimitReason, LookupSession,
    OwnedResolution, OwnedWord, Resolution, Utf8Span, Word, WordId,
};
#[cfg(test)]
pub(crate) use presentation::RULE;
pub(crate) use presentation::token_tags;
pub use presentation::{Article, DictionarySection, LoadedWord};
use std::collections::HashMap;

/// Owned loaded words with the original decision's highlight and analysis, even for an empty subset.
#[derive(Debug, Clone)]
pub struct LoadedResolution {
    words: Vec<LoadedWord>,
    highlight: Option<Utf8Span>,
    token: Option<AnalyzedToken>,
    status: ContextStatus,
    limits: Vec<LimitReason>,
}

impl LoadedResolution {
    /// First loaded word, if any.
    pub fn first(&self) -> Option<&LoadedWord> {
        self.words.first()
    }
    /// Selected loaded words in presentation order.
    pub fn words(&self) -> &[LoadedWord] {
        &self.words
    }
    /// Highlight of the original resolution.
    pub fn highlight(&self) -> Option<Utf8Span> {
        self.highlight
    }
    /// Analyzer token at the lookup position.
    pub fn token(&self) -> Option<&AnalyzedToken> {
        self.token.as_ref()
    }
    /// Outcome of primary analysis.
    pub fn context_status(&self) -> ContextStatus {
        self.status
    }
    /// Limits reached during selection.
    pub fn limits_reached(&self) -> &[LimitReason] {
        &self.limits
    }
    /// Whether any budget was reached.
    pub fn is_truncated(&self) -> bool {
        !self.limits.is_empty()
    }
}

impl Word<'_> {
    /// Load this word alone from its pinned snapshots.
    pub fn load(&self) -> Result<LoadedWord, Error> {
        self.load_with_cancellation(&CancellationToken::default())
    }
    /// Load this word with a fresh cancellation scope.
    pub fn load_with_cancellation(&self, cancel: &CancellationToken) -> Result<LoadedWord, Error> {
        let mut loaded = load(
            self.session,
            &[&self.data],
            self.token.as_deref(),
            false,
            cancel,
        )?;
        loaded
            .pop()
            .ok_or_else(|| Error::InvalidStore("missing selected word".into()))
    }
}

impl Resolution<'_> {
    /// Load all words as one atomic operation.
    pub fn load(&self) -> Result<LoadedResolution, Error> {
        self.load_with_cancellation(&CancellationToken::default())
    }
    /// Load every word with a fresh cancellation scope.
    pub fn load_with_cancellation(
        &self,
        cancel: &CancellationToken,
    ) -> Result<LoadedResolution, Error> {
        let words = self.selection.words().iter().collect::<Vec<_>>();
        self.selection.load(self.session, &words, cancel)
    }
    /// Load a subset once in presentation order. Foreign IDs fail before any reads.
    pub fn load_selected(&self, words: &[WordId]) -> Result<LoadedResolution, Error> {
        self.load_selected_with_cancellation(words, &CancellationToken::default())
    }
    /// Selectively load words with a fresh cancellation scope.
    pub fn load_selected_with_cancellation(
        &self,
        words: &[WordId],
        cancel: &CancellationToken,
    ) -> Result<LoadedResolution, Error> {
        cancel.check()?;
        self.selection
            .load(self.session, &self.selection.selected(words)?, cancel)
    }
}

impl LookupSession {
    /// Load selected words from a detached decision compatible with this session.
    pub fn load_selected(
        &self,
        selection: &OwnedResolution,
        words: &[WordId],
    ) -> Result<LoadedResolution, Error> {
        self.load_selected_with_cancellation(selection, words, &CancellationToken::default())
    }
    /// Validate the detached selection and load it with an independent cancellation scope.
    pub fn load_selected_with_cancellation(
        &self,
        selection: &OwnedResolution,
        words: &[WordId],
        cancel: &CancellationToken,
    ) -> Result<LoadedResolution, Error> {
        cancel.check()?;
        let words = selection.selected(words)?;
        if self.identity != selection.identity {
            return Err(Error::StaleResolution);
        }
        selection.load(self, &words, cancel)
    }
}

impl OwnedResolution {
    fn load(
        &self,
        session: &LookupSession,
        words: &[&OwnedWord],
        cancel: &CancellationToken,
    ) -> Result<LoadedResolution, Error> {
        let revalidate = !std::sync::Arc::ptr_eq(&session.identity, &self.identity);
        let words = load(session, words, self.token(), revalidate, cancel)?;
        Ok(LoadedResolution {
            words,
            highlight: self.highlight(),
            token: self.token().cloned(),
            status: self.context_status(),
            limits: self.limits_reached().to_vec(),
        })
    }
}

fn load(
    session: &LookupSession,
    words: &[&OwnedWord],
    token: Option<&AnalyzedToken>,
    revalidate: bool,
    cancel: &CancellationToken,
) -> Result<Vec<LoadedWord>, Error> {
    cancel.check()?;
    if words.is_empty() {
        return Ok(Vec::new());
    }
    let refs = words
        .iter()
        .flat_map(|w| w.entries())
        .map(|entry| entry.entry().clone())
        .collect::<Vec<_>>();
    if revalidate {
        let headers = session.entry_headers(&refs, cancel).map_err(|e| match e {
            Error::EntryNotFound(_) | Error::SnapshotUnavailable(_) => Error::StaleResolution,
            other => other,
        })?;
        for entry in words.iter().flat_map(|w| w.entries()) {
            let hit = &entry.evidence()[0].hit().hit;
            let header = &headers[entry.entry()];
            if hit.term != header.term
                || hit.reading != header.reading
                || hit.source != header.source
            {
                return Err(Error::StaleResolution);
            }
        }
    }
    let bodies = session.articles(&refs, cancel)?;
    let mut banks = HashMap::new();
    for reference in &refs {
        if let std::collections::hash_map::Entry::Vacant(slot) =
            banks.entry(reference.snapshot().clone())
        {
            cancel.check()?;
            slot.insert(session.tag_bank(reference.snapshot())?);
        }
    }
    let dictionaries = session
        .dictionaries()
        .map(|info| (info.snapshot_id.clone(), info))
        .collect();
    let keys = words
        .iter()
        .map(|word| (word.term(), word.reading()))
        .collect::<Vec<_>>();
    let metadata = session.metadata_for(&keys, cancel)?;
    let mut loaded = Vec::with_capacity(words.len());
    for (word, meta) in words.iter().zip(metadata) {
        cancel.check()?;
        loaded.push(presentation::assemble(
            word,
            token,
            meta,
            &bodies,
            &banks,
            &dictionaries,
        )?);
    }
    cancel.check()?;
    Ok(loaded)
}
