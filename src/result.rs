//! A reader decision owns its evidence and keeps article bodies out of the selection.
use crate::{
    AnalyzedToken, ContextRanking, ContextStatus, EntryRef, JapaneseLookupHit, JapaneseLookupLimit,
    SnapshotId, Utf8Span, resolution::Group,
};
use std::collections::HashMap;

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

/// A budget that omitted candidates or entries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum LimitReason {
    /// A direct lookup budget.
    Lookup(JapaneseLookupLimit),
    /// At least one recovery probe found more rows than it could return.
    LemmaHits,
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

/// One selected headword and reading. Its entries are in dictionary section order.
#[derive(Debug, Clone)]
pub struct ResolvedWord {
    term: String,
    reading: String,
    span: Utf8Span,
    entries: Vec<MatchedEntry>,
    uses_token_tags: bool,
}

impl ResolvedWord {
    /// Dictionary headword.
    pub fn term(&self) -> &str {
        &self.term
    }
    /// Dictionary reading.
    pub fn reading(&self) -> &str {
        &self.reading
    }
    /// Displayed span, including any confirmed okurigana.
    pub fn span(&self) -> Utf8Span {
        self.span
    }
    /// Distinct rows, stable within each dictionary.
    pub fn entries(&self) -> &[MatchedEntry] {
        &self.entries
    }
    /// The leading match, independent of section order.
    pub fn primary_evidence(&self) -> &MatchEvidence {
        self.entries
            .iter()
            .map(|entry| &entry.evidence[0])
            .min_by_key(|e| e.rank)
            .expect("selected words have at least one entry")
    }
    /// Whether token annotations may fill missing dictionary tag categories.
    pub fn uses_token_tags(&self) -> bool {
        self.uses_token_tags
    }
}

/// An owned reader decision. The result contains references and evidence without loaded articles.
#[derive(Debug, Clone)]
pub struct OwnedResolution {
    words: Vec<ResolvedWord>,
    token: Option<AnalyzedToken>,
    status: ContextStatus,
    ranking: Option<ContextRanking>,
    limits: Vec<LimitReason>,
}

impl OwnedResolution {
    /// Words in final presentation order.
    pub fn words(&self) -> &[ResolvedWord] {
        &self.words
    }
    /// The analyzer's word at the tap, including out-of-vocabulary words.
    pub fn token(&self) -> Option<&AnalyzedToken> {
        self.token.as_ref()
    }
    /// The leading word's displayed span, or the token if no dictionary word survived.
    pub fn highlight(&self) -> Option<Utf8Span> {
        self.words
            .first()
            .map(ResolvedWord::span)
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
    /// True if a budget cut the search or recovery.
    pub fn is_truncated(&self) -> bool {
        !self.limits.is_empty()
    }

    pub(crate) fn from_groups<'a>(
        groups: Vec<Group>,
        token: Option<AnalyzedToken>,
        status: ContextStatus,
        ranking: Option<ContextRanking>,
        limits: Vec<LimitReason>,
        dictionaries: impl Iterator<Item = &'a SnapshotId>,
    ) -> Self {
        let sections: HashMap<_, _> = dictionaries.enumerate().map(|(i, id)| (id, i)).collect();
        let mut words: Vec<ResolvedWord> = Vec::new();
        for group in groups {
            let word = match words
                .iter_mut()
                .find(|w| w.term == group.term && w.reading == group.reading)
            {
                Some(word) => word,
                None => words.push_mut(ResolvedWord {
                    term: group.term,
                    reading: group.reading,
                    span: group.span,
                    entries: Vec::new(),
                    uses_token_tags: token.as_ref().is_some_and(|t| {
                        !t.oov
                            && group.span.start() <= t.span.start()
                            && group.span.end() >= t.span.end()
                    }),
                }),
            };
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
                    entry.evidence.push(evidence);
                } else {
                    word.entries.push(MatchedEntry {
                        evidence: vec![evidence],
                    });
                }
            }
        }
        for word in &mut words {
            word.entries.sort_by_key(|e| sections[e.entry().snapshot()]);
        }
        Self {
            words,
            token,
            status,
            ranking,
            limits,
        }
    }
}
