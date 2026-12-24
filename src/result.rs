//! A reader decision owns its evidence and keeps article bodies out of the selection.
use crate::{
    AnalyzedToken, ContextRanking, ContextStatus, EntryRef, Error, JapaneseLookupHit,
    JapaneseLookupLimit, LookupSession, Utf8Span,
    diagnostics::{Observer, Reason, Stage, TraceEvent},
    engine::SessionIdentity,
    resolution::WordGroup,
};
use std::sync::atomic::{AtomicU64, Ordering};
use std::{collections::HashMap, sync::Arc};

/// Stage that produced a retained match.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum MatchOrigin {
    /// Bounded lookup over the original source.
    Direct,
    /// Headword recovered from the analyzer's normalized spelling.
    Normalized,
    /// Headword recovered from the dictionary form of the token.
    Lemma,
    /// Polite auxiliary recovered on the tapped stem.
    AuxiliaryLemma,
}

/// A budget that omitted candidates, entries or displayed words.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum LimitReason {
    /// A direct lookup budget.
    Lookup(JapaneseLookupLimit),
    /// At least one recovery probe found more rows than it could return.
    LemmaHits,
    /// The display cap omitted one or more selected words.
    MaxWords,
}

/// Ranked dictionary hits before reader grouping and selection, with their retrieval limits.
#[derive(Debug, Clone)]
pub struct CandidateSet {
    pub(crate) hits: Vec<JapaneseLookupHit>,
    pub(crate) limits: Vec<LimitReason>,
    pub(crate) status: ContextStatus,
}

impl CandidateSet {
    pub(crate) fn new(
        hits: Vec<JapaneseLookupHit>,
        limits: Vec<JapaneseLookupLimit>,
        status: ContextStatus,
    ) -> Self {
        Self {
            hits,
            limits: limits.into_iter().map(LimitReason::Lookup).collect(),
            status,
        }
    }

    /// Raw ranked hits in retrieval order, including their original source spans.
    pub fn hits(&self) -> &[JapaneseLookupHit] {
        &self.hits
    }
    /// Budgets that cut candidate generation, retrieval or expansion.
    pub fn limits_reached(&self) -> &[LimitReason] {
        &self.limits
    }
    /// Whether a budget cut the hit pool.
    pub fn is_truncated(&self) -> bool {
        !self.limits.is_empty()
    }
    /// Outcome of primary analysis. Whole-text queries always return `Disabled`.
    pub fn context_status(&self) -> ContextStatus {
        self.status
    }
}

/// One path to a dictionary row, including the original span and the full transformation chain.
#[derive(Debug, Clone)]
pub struct MatchEvidence {
    hit: JapaneseLookupHit,
    origin: MatchOrigin,
    rank: usize,
}

impl MatchEvidence {
    /// How the row entered this word.
    pub fn origin(&self) -> MatchOrigin {
        self.origin
    }
    /// Original source bounds before ruby extension.
    pub fn span(&self) -> Utf8Span {
        self.hit.span
    }
    /// Zero-based order among surviving matches of this word, before dictionary section ordering.
    pub fn rank(&self) -> usize {
        self.rank
    }
    /// Original hit with its normalizations, deinflections and explicit FormOf paths.
    pub fn hit(&self) -> &JapaneseLookupHit {
        &self.hit
    }
}

/// A single snapshot-qualified dictionary row with all its surviving matches.
#[derive(Debug, Clone)]
pub struct MatchedEntry {
    evidence: Vec<MatchEvidence>,
}

impl MatchedEntry {
    /// The identity of the row across all paths to it.
    pub fn entry(&self) -> &EntryRef {
        &self.evidence[0].hit.hit.entry
    }
    /// Nonempty list in match order.
    pub fn evidence(&self) -> &[MatchEvidence] {
        &self.evidence
    }
}

/// Identifies a word only within its original resolution and detached copies.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct WordId {
    scope: u64,
    index: usize,
}

/// One selected headword and reading. Its entries are in dictionary section order.
#[derive(Debug, Clone)]
pub struct OwnedWord(Arc<WordData>);

#[derive(Debug)]
struct WordData {
    id: WordId,
    term: String,
    reading: String,
    span: Utf8Span,
    entries: Vec<MatchedEntry>,
    uses_token_tags: bool,
}

impl OwnedWord {
    /// The ID accepted by a selective load of this decision.
    pub fn id(&self) -> WordId {
        self.0.id
    }

    /// Dictionary headword.
    pub fn term(&self) -> &str {
        &self.0.term
    }
    /// Dictionary reading.
    pub fn reading(&self) -> &str {
        &self.0.reading
    }
    /// Displayed span, including any confirmed okurigana.
    pub fn span(&self) -> Utf8Span {
        self.0.span
    }
    /// Distinct rows, stable within each dictionary.
    pub fn entries(&self) -> &[MatchedEntry] {
        &self.0.entries
    }
    /// The leading match, independent of section order.
    pub fn primary_evidence(&self) -> &MatchEvidence {
        self.0
            .entries
            .iter()
            .map(|entry| &entry.evidence[0])
            .min_by_key(|e| e.rank)
            .expect("selected words have at least one entry")
    }
    /// Whether token annotations may fill missing dictionary tag categories.
    pub fn uses_token_tags(&self) -> bool {
        self.0.uses_token_tags
    }
}

/// An owned reader decision. The result contains references and evidence without loaded articles.
#[derive(Debug, Clone)]
pub struct OwnedResolution {
    pub(crate) identity: Arc<SessionIdentity>,
    words: Vec<OwnedWord>,
    token: Option<Arc<AnalyzedToken>>,
    status: ContextStatus,
    ranking: Option<ContextRanking>,
    limits: Vec<LimitReason>,
}

impl OwnedResolution {
    /// Words in final presentation order.
    pub fn words(&self) -> &[OwnedWord] {
        &self.words
    }
    /// The analyzer's word at the lookup position, including out-of-vocabulary words.
    pub fn token(&self) -> Option<&AnalyzedToken> {
        self.token.as_deref()
    }
    /// The leading word's displayed span, or the token if no dictionary word survived.
    pub fn highlight(&self) -> Option<Utf8Span> {
        self.words
            .first()
            .map(OwnedWord::span)
            .or_else(|| self.token().map(|t| t.span))
    }
    /// Outcome of primary analysis.
    pub fn context_status(&self) -> ContextStatus {
        self.status
    }
    /// Ordering decisions from direct lookup.
    pub fn context_ranking(&self) -> Option<&ContextRanking> {
        self.ranking.as_ref()
    }
    /// Budgets that cut this result.
    pub fn limits_reached(&self) -> &[LimitReason] {
        &self.limits
    }
    /// True if a budget cut the search, recovery or display.
    pub fn is_truncated(&self) -> bool {
        !self.limits.is_empty()
    }

    pub(crate) fn selected(&self, ids: &[WordId]) -> Result<Vec<&OwnedWord>, Error> {
        let mut selected = vec![false; self.words.len()];
        for id in ids {
            if self.words.get(id.index).map(OwnedWord::id) != Some(*id) {
                return Err(Error::InvalidWordId);
            }
            selected[id.index] = true;
        }
        Ok(self
            .words
            .iter()
            .zip(selected)
            .filter_map(|(word, keep)| keep.then_some(word))
            .collect())
    }

    pub(crate) fn limit_words(&mut self, max_words: Option<u32>, observer: &mut dyn Observer) {
        if let Some(max_words) = max_words
            && self.words.len() > max_words as usize
        {
            if let Some(trace) = observer.trace() {
                for (rank, word) in self.words.iter().enumerate().skip(max_words as usize) {
                    let mut event =
                        TraceEvent::new(Stage::Filtering, Reason::Limit(LimitReason::MaxWords));
                    event.candidate = Some(trace.words[rank]);
                    event.old_rank = Some(rank);
                    event.old_span = Some(word.span());
                    event.entries = word
                        .entries()
                        .iter()
                        .map(|entry| entry.entry().clone())
                        .collect();
                    trace.push(event);
                }
            }
            self.words.truncate(max_words as usize);
            self.limits.push(LimitReason::MaxWords);
        }
    }

    pub(crate) fn observe_highlight(&self, observer: &mut dyn Observer) {
        let Some(trace) = observer.trace() else {
            return;
        };
        if let Some(word) = self.words.first() {
            let primary = word.primary_evidence();
            let mut event = TraceEvent::new(Stage::SpanSelection, Reason::HighlightWord);
            event.candidate = Some(trace.words[0]);
            event.parents.push(trace.word_groups[0]);
            event.old_span = Some(primary.span());
            event.new_span = Some(word.span());
            event.entries.push(primary.hit().hit.entry.clone());
            trace.push(event);
        } else if let Some(token) = self.token() {
            let mut event = TraceEvent::new(Stage::SpanSelection, Reason::HighlightToken);
            event.candidate = trace.token;
            event.new_span = Some(token.span);
            trace.push(event);
        }
    }

    pub(crate) fn from_groups(
        groups: Vec<WordGroup>,
        token: Option<AnalyzedToken>,
        status: ContextStatus,
        ranking: Option<ContextRanking>,
        limits: Vec<LimitReason>,
        session: &LookupSession,
        observer: &mut dyn Observer,
    ) -> Self {
        let dictionaries = session.dictionaries().map(|d| &d.snapshot_id);
        // `WordId` never leaves the process, so a counter tells resolutions apart without asking for entropy per tap.
        static NEXT_SCOPE: AtomicU64 = AtomicU64::new(0);
        let scope = NEXT_SCOPE.fetch_add(1, Ordering::Relaxed);
        let sections: HashMap<_, _> = dictionaries.enumerate().map(|(i, id)| (id, i)).collect();
        let mut words: Vec<WordData> = Vec::new();
        for group in groups {
            let index = words.len();
            let word = match words
                .iter_mut()
                .find(|w| w.term == group.term && w.reading == group.reading)
            {
                Some(word) => word,
                None => words.push_mut(WordData {
                    id: WordId { scope, index },
                    term: group.term,
                    reading: group.reading,
                    span: group.span,
                    entries: Vec::new(),
                    uses_token_tags: token.as_ref().is_some_and(|t| {
                        !t.oov
                            && crate::context::alignment::SpanAlignment::new(
                                group.span.range(),
                                t.span,
                            )
                            .covers_token()
                    }),
                }),
            };
            if let (Some(trace), Some(group_trace)) = (observer.trace(), group.trace.as_ref()) {
                let mut event = TraceEvent::new(
                    Stage::Grouping,
                    if index == word.id.index {
                        Reason::SelectedWord
                    } else {
                        Reason::MergedWordEvidence
                    },
                );
                event.parents.push(group_trace.id);
                // Group identity alone cannot distinguish paths with different source bounds.
                event.parents.push(group_trace.hits[0]);
                event.new_rank = Some(word.id.index);
                event.old_span = Some(group.hits[0].span);
                event.new_span = Some(word.span);
                event.term = Some(word.term.clone());
                event.entries = group.hits.iter().map(|hit| hit.hit.entry.clone()).collect();
                if index == word.id.index {
                    let id = trace.create(event);
                    trace.words.push(id);
                    trace.word_groups.push(group_trace.id);
                } else {
                    event.candidate = Some(trace.words[word.id.index]);
                    trace.push(event);
                }
            }
            let start: usize = word.entries.iter().map(|e| e.evidence.len()).sum();
            for (i, hit) in group.hits.into_iter().enumerate() {
                let evidence = MatchEvidence {
                    hit,
                    origin: group.origin,
                    rank: start + i,
                };
                if let Some(entry) = word
                    .entries
                    .iter_mut()
                    .find(|e| e.entry() == &evidence.hit.hit.entry)
                {
                    if let (Some(trace), Some(group_trace)) =
                        (observer.trace(), group.trace.as_ref())
                    {
                        let candidate = group_trace.hits[i];
                        let mut event =
                            TraceEvent::new(Stage::Grouping, Reason::RepeatedEntryEvidence);
                        event.candidate = Some(candidate);
                        event.parents.push(trace.words[word.id.index]);
                        event
                            .parents
                            .push(trace.entry_evidence[&(word.id.index, entry.entry().clone())]);
                        event.entries.push(entry.entry().clone());
                        event.new_rank = Some(evidence.rank());
                        event.new_span = Some(evidence.span());
                        trace.push(event);
                    }
                    entry.evidence.push(evidence);
                } else {
                    if let (Some(trace), Some(group_trace)) =
                        (observer.trace(), group.trace.as_ref())
                    {
                        trace.entry_evidence.insert(
                            (word.id.index, evidence.hit.hit.entry.clone()),
                            group_trace.hits[i],
                        );
                    }
                    word.entries.push(MatchedEntry {
                        evidence: vec![evidence],
                    });
                }
            }
            // Prefer explicit auxiliary senses within each section. Keep the original evidence ranks.
            if !group.preferred_articles.is_empty() {
                word.entries
                    .sort_by_key(|e| !group.preferred_articles.contains(e.entry()));
            }
        }
        for word in &mut words {
            word.entries.sort_by_key(|e| sections[e.entry().snapshot()]);
        }
        Self {
            identity: session.identity.clone(),
            words: words
                .into_iter()
                .map(|word| OwnedWord(Arc::new(word)))
                .collect(),
            token: token.map(Arc::new),
            status,
            ranking,
            limits,
        }
    }
}

/// A decision pinned to its original session. The source text can be dropped after resolution.
#[derive(Debug)]
pub struct Resolution<'s> {
    pub(crate) session: &'s LookupSession,
    pub(crate) selection: OwnedResolution,
    words: Vec<Word<'s>>,
}

/// A selected word that can load its articles from the original session.
#[derive(Debug)]
pub struct Word<'s> {
    pub(crate) session: &'s LookupSession,
    pub(crate) data: OwnedWord,
    pub(crate) token: Option<Arc<AnalyzedToken>>,
}

impl Word<'_> {
    /// Use this ID for selective loading.
    pub fn id(&self) -> WordId {
        self.data.id()
    }
    /// Dictionary headword.
    pub fn term(&self) -> &str {
        self.data.term()
    }
    /// Dictionary reading.
    pub fn reading(&self) -> &str {
        self.data.reading()
    }
    /// Displayed source span.
    pub fn span(&self) -> Utf8Span {
        self.data.span()
    }
    /// Distinct rows in dictionary order.
    pub fn entries(&self) -> &[MatchedEntry] {
        self.data.entries()
    }
    /// Leading match in selection order.
    pub fn primary_evidence(&self) -> &MatchEvidence {
        self.data.primary_evidence()
    }
}

/// Borrowed view of a successful lookup, including successful empty results.
#[derive(Debug)]
#[non_exhaustive]
pub enum LookupOutcome<'r, 's> {
    /// At least one dictionary word survived.
    Found(FoundOutcome<'r, 's>),
    /// The tap covers a token without a dictionary match.
    TokenOnly(&'r AnalyzedToken),
    /// Neither a dictionary word nor an analyzer token covers the tap.
    NoMatch,
}

/// A nonempty result with a guaranteed first word.
#[derive(Debug)]
pub struct FoundOutcome<'r, 's> {
    first: &'r Word<'s>,
    alternatives: &'r [Word<'s>],
}

impl<'r, 's> FoundOutcome<'r, 's> {
    /// Highest-ranked word.
    pub fn first(&self) -> &'r Word<'s> {
        self.first
    }
    /// Other selected words in rank order.
    pub fn alternatives(&self) -> &'r [Word<'s>] {
        self.alternatives
    }
}

impl<'s> Resolution<'s> {
    pub(crate) fn new(session: &'s LookupSession, selection: OwnedResolution) -> Self {
        let words = selection
            .words()
            .iter()
            .map(|data| Word {
                session,
                data: data.clone(),
                token: selection.token.clone(),
            })
            .collect();
        Self {
            session,
            selection,
            words,
        }
    }
    /// All words in final presentation order.
    pub fn words(&self) -> &[Word<'s>] {
        &self.words
    }
    /// Highest-ranked dictionary word, if any.
    pub fn first(&self) -> Option<&Word<'s>> {
        self.words.first()
    }
    /// Distinguish dictionary matches, token-only results and misses.
    pub fn outcome(&self) -> LookupOutcome<'_, 's> {
        match self.words.split_first() {
            Some((first, alternatives)) => LookupOutcome::Found(FoundOutcome {
                first,
                alternatives,
            }),
            None => self
                .token()
                .map_or(LookupOutcome::NoMatch, LookupOutcome::TokenOnly),
        }
    }
    /// Analyzer token at the tap.
    pub fn token(&self) -> Option<&AnalyzedToken> {
        self.selection.token()
    }
    /// Source span of the leading word, falling back to the token.
    pub fn highlight(&self) -> Option<Utf8Span> {
        self.selection.highlight()
    }
    /// Outcome of primary analysis.
    pub fn context_status(&self) -> ContextStatus {
        self.selection.context_status()
    }
    /// Ordering decisions from direct lookup.
    pub fn context_ranking(&self) -> Option<&ContextRanking> {
        self.selection.context_ranking()
    }
    /// Budgets that cut the search, recovery or display.
    pub fn limits_reached(&self) -> &[LimitReason] {
        self.selection.limits_reached()
    }
    /// Whether any budget was reached.
    pub fn is_truncated(&self) -> bool {
        self.selection.is_truncated()
    }
    /// Release the session borrow. A compatible session can load selected words later.
    pub fn into_owned(self) -> OwnedResolution {
        self.selection
    }
}
