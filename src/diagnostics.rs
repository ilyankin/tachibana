//! Observations from the execution of a native reader query.

use crate::{
    ContextFallback, ContextPromotion, ContextStatus, EntryRef, JapaneseLookupHit, LimitReason,
    MatchOrigin, OwnedResolution, Utf8Span, resolution::WordGroup,
};
use std::collections::{HashMap, VecDeque};

/// Stage views borrow the live data. The ordinary path stores no trace.
pub(crate) trait Observer {
    fn trace(&mut self) -> Option<&mut Trace> {
        None
    }
    fn analysis(&mut self, _event: crate::query::AnalysisEvent) {}
    fn hits(&mut self, _hits: &[JapaneseLookupHit]) {}
    fn groups(&mut self, _groups: &[WordGroup]) {}
    fn recovery(&mut self, _groups: &[WordGroup]) {}
}
impl Observer for () {}

/// Identifies one candidate or evidence node within an explanation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CandidateId(usize);

/// The point in the query where an observation was made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Stage {
    /// Primary or secondary morphological analysis.
    Analysis,
    /// Source spans, transformations and dictionary matches.
    Retrieval,
    /// Dictionary and contextual ordering.
    Ranking,
    /// Word groups and their evidence.
    Grouping,
    /// Reading agreement and displayed bounds.
    Ruby,
    /// Headword lookups from analyzer forms.
    Recovery,
    /// Evidence rejected by a rule or budget.
    Filtering,
    /// The final highlight.
    SpanSelection,
}

/// Why the query produced, moved or removed a candidate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Reason {
    /// Outcome of primary analysis for the original text.
    PrimaryAnalysis(ContextStatus),
    /// A secondary spelling comparison could not be analyzed.
    SpellingAnalysisFailed,
    /// A hit retained in the bounded direct pool.
    DictionaryHit,
    /// A hit ranked within its source span using dictionary and spelling preferences.
    LexicalRanking,
    /// A hit ranked within its source span using the configured frequency prior.
    FrequencyRanking,
    /// The analyzer proposed an order for existing hits.
    ContextProposal,
    /// A guard restored the dictionary order.
    ContextFallback(ContextFallback),
    /// An analyzer policy promoted a hit or group of hits.
    ContextPromotion(ContextPromotion),
    /// A normalized spelling comparison promoted an adjective.
    TappedAdjective,
    /// A dictionary spelling confirmed an adjective followed by a noun.
    AdjectiveNounBoundary,
    /// An entry was added from another dictionary for a word in the bounded pool.
    WordHitExpansion,
    /// A higher-ranked path already represents this entry in the same source span.
    RejectedDuplicatePath,
    /// Analyzer-confirmed name suppressed a katakana-to-hiragana path.
    RejectedKatakanaName,
    /// A lookup, lemma or display budget was exhausted.
    Limit(LimitReason),
    /// Hits of a headword and reading were grouped.
    WordGroup,
    /// Ruby confirmed the reading and may have extended its span.
    RubyConfirmed,
    /// Ruby contradicted the reading.
    RubyContradicted,
    /// Ruby agreement changed the relative order of groups.
    RubyReordered,
    /// The analyzer token available to reader selection.
    TappedToken,
    /// An exact headword probe was requested from the tapped token.
    RecoveryProbe(MatchOrigin),
    /// A dictionary row was retrieved by a recovery probe.
    RecoveredHit(MatchOrigin),
    /// A recovered group moved according to the preferred reading.
    RecoveryReading,
    /// Dictionary part of speech conflicted with the analyzer’s auxiliary.
    RejectedAuxiliaryPartOfSpeech,
    /// An inflected group conflicted with the tapped closed-class token.
    RejectedInflectedClosedClass,
    /// The analyzer supplied no matching finer unit for the fragment.
    RejectedTokenFragment,
    /// A group was incompatible with the tapped grammatical token.
    RejectedParticleHomophone,
    /// A compatible spelling of the grammatical token moved ahead of conflicting groups.
    DemotedParticleHomophone,
    /// The eligible polite auxiliary was moved ahead of other groups.
    PreferredAuxiliary,
    /// Analyzer-derived matches were placed ahead of remaining fragments.
    RecoveredWordFirst,
    /// A later group contributed evidence to an existing word.
    MergedWordEvidence,
    /// A second path was retained on an existing dictionary entry.
    RepeatedEntryEvidence,
    /// A group created a word in the selection.
    SelectedWord,
    /// The first displayed word provided the highlight.
    HighlightWord,
    /// The analyzer token provided the highlight.
    HighlightToken,
}

impl Reason {
    /// Stable reason code. Event details and ordering can evolve.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::PrimaryAnalysis(ContextStatus::Disabled) => "AnalysisDisabled",
            Self::PrimaryAnalysis(ContextStatus::Unavailable) => "AnalysisUnavailable",
            Self::PrimaryAnalysis(ContextStatus::Failed) => "AnalysisFailed",
            Self::PrimaryAnalysis(ContextStatus::Applied) => "AnalysisApplied",
            Self::SpellingAnalysisFailed => "SpellingAnalysisFailed",
            Self::DictionaryHit => "DictionaryHit",
            Self::LexicalRanking => "LexicalRanking",
            Self::FrequencyRanking => "FrequencyRanking",
            Self::ContextProposal => "ContextProposal",
            Self::ContextFallback(reason) => reason.as_str(),
            Self::ContextPromotion(reason) => reason.as_str(),
            Self::AdjectiveNounBoundary => "AdjectiveNounBoundary",
            Self::TappedAdjective => "TappedAdjective",
            Self::WordHitExpansion => "WordHitExpansion",
            Self::RejectedDuplicatePath => "RejectedDuplicatePath",
            Self::RejectedKatakanaName => "RejectedKatakanaName",
            Self::Limit(LimitReason::Lookup(limit)) => limit.as_str(),
            Self::Limit(LimitReason::LemmaHits) => "LemmaHits",
            Self::Limit(LimitReason::MaxWords) => "MaxWords",
            Self::WordGroup => "WordGroup",
            Self::RubyConfirmed => "RubyConfirmed",
            Self::RubyContradicted => "RubyContradicted",
            Self::RubyReordered => "RubyReordered",
            Self::TappedToken => "TappedToken",
            Self::RecoveryProbe(MatchOrigin::Normalized) => "NormalizedRecoveryProbe",
            Self::RecoveryProbe(MatchOrigin::Lemma) => "LemmaRecoveryProbe",
            Self::RecoveryProbe(MatchOrigin::AuxiliaryLemma) => "AuxiliaryRecoveryProbe",
            Self::RecoveryProbe(MatchOrigin::Direct) => "DirectRecoveryProbe",
            Self::RecoveredHit(MatchOrigin::Normalized) => "NormalizedRecoveryHit",
            Self::RecoveredHit(MatchOrigin::Lemma) => "LemmaRecoveryHit",
            Self::RecoveredHit(MatchOrigin::AuxiliaryLemma) => "AuxiliaryRecoveryHit",
            Self::RecoveredHit(MatchOrigin::Direct) => "DirectRecoveryHit",
            Self::RecoveryReading => "RecoveryReading",
            Self::RejectedAuxiliaryPartOfSpeech => "RejectedAuxiliaryPartOfSpeech",
            Self::RejectedInflectedClosedClass => "RejectedInflectedClosedClass",
            Self::RejectedTokenFragment => "RejectedTokenFragment",
            Self::RejectedParticleHomophone => "RejectedParticleHomophone",
            Self::DemotedParticleHomophone => "DemotedParticleHomophone",
            Self::PreferredAuxiliary => "PreferredAuxiliary",
            Self::RecoveredWordFirst => "RecoveredWordFirst",
            Self::MergedWordEvidence => "MergedWordEvidence",
            Self::RepeatedEntryEvidence => "RepeatedEntryEvidence",
            Self::SelectedWord => "SelectedWord",
            Self::HighlightWord => "HighlightWord",
            Self::HighlightToken => "HighlightToken",
        }
    }
}

/// A decision and the candidates it affected. Ranks are zero-based within the stage's pool.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct TraceEvent {
    /// Where this decision was made.
    pub stage: Stage,
    /// Stable reason for the decision.
    pub reason: Reason,
    /// Candidate affected or created, when the decision applies to one candidate.
    pub candidate: Option<CandidateId>,
    /// Evidence that the decision used. Each ID refers to an earlier event.
    pub parents: Vec<CandidateId>,
    /// Affected dictionary references, including their snapshots.
    pub entries: Vec<EntryRef>,
    /// Rank before the decision, when observed.
    pub old_rank: Option<usize>,
    /// Rank after the decision, when observed.
    pub new_rank: Option<usize>,
    /// Source bounds before the decision, when observed.
    pub old_span: Option<Utf8Span>,
    /// Source bounds after the decision, when observed.
    pub new_span: Option<Utf8Span>,
    /// Headword or normalized spelling being considered, when available.
    pub term: Option<String>,
}

impl TraceEvent {
    pub(crate) fn new(stage: Stage, reason: Reason) -> Self {
        Self {
            stage,
            reason,
            candidate: None,
            parents: Vec::new(),
            entries: Vec::new(),
            old_rank: None,
            new_rank: None,
            old_span: None,
            new_span: None,
            term: None,
        }
    }
}

/// A word group after applying ruby and before reader filtering or recovery.
#[derive(Debug, Clone)]
pub struct ObservedGroup {
    id: CandidateId,
    term: String,
    reading: String,
    span: Utf8Span,
    hits: Vec<JapaneseLookupHit>,
}

impl ObservedGroup {
    /// Trace identity of the group.
    pub fn id(&self) -> CandidateId {
        self.id
    }
    /// Dictionary headword.
    pub fn term(&self) -> &str {
        &self.term
    }
    /// Dictionary reading.
    pub fn reading(&self) -> &str {
        &self.reading
    }
    /// Group bounds after ruby agreement.
    pub fn span(&self) -> Utf8Span {
        self.span
    }
    /// Original evidence in match order, including pre-ruby bounds.
    pub fn hits(&self) -> &[JapaneseLookupHit] {
        &self.hits
    }
}

/// The decision from this execution and the observations that led to it.
#[derive(Debug)]
pub struct Explanation {
    resolution: OwnedResolution,
    events: Vec<TraceEvent>,
    direct_hits: Vec<JapaneseLookupHit>,
    pre_filter_groups: Vec<ObservedGroup>,
}

impl Explanation {
    pub(crate) fn new(resolution: OwnedResolution, trace: Trace) -> Self {
        Self {
            resolution,
            events: trace.events,
            direct_hits: trace.direct_hits,
            pre_filter_groups: trace.pre_filter_groups,
        }
    }

    /// The owned selection, ready for selective loading by its original session.
    pub fn resolution(&self) -> &OwnedResolution {
        &self.resolution
    }
    /// Move out the owned selection.
    pub fn into_resolution(self) -> OwnedResolution {
        self.resolution
    }
    /// Hits in direct retrieval order, after ranking and before reader selection.
    pub fn direct_hits(&self) -> &[JapaneseLookupHit] {
        &self.direct_hits
    }
    /// Groups after ruby and before any filtering or recovery.
    pub fn pre_filter_groups(&self) -> &[ObservedGroup] {
        &self.pre_filter_groups
    }
    /// Decision events in execution order.
    pub fn events(&self) -> &[TraceEvent] {
        &self.events
    }
}

type EvidenceKey = (EntryRef, Utf8Span);

#[derive(Debug, Default)]
pub(crate) struct Trace {
    events: Vec<TraceEvent>,
    direct_hits: Vec<JapaneseLookupHit>,
    pre_filter_groups: Vec<ObservedGroup>,
    next_id: usize,
    direct_ids: Vec<CandidateId>,
    ranked_ids: HashMap<EvidenceKey, CandidateId>,
    evidence: HashMap<EvidenceKey, VecDeque<CandidateId>>,
    pub(crate) token: Option<CandidateId>,
    pub(crate) words: Vec<CandidateId>,
    pub(crate) word_groups: Vec<CandidateId>,
    pub(crate) entry_evidence: HashMap<(usize, EntryRef), CandidateId>,
}

#[cfg(test)]
thread_local! {
    pub(crate) static COLLECTED_EVENTS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

impl Trace {
    pub(crate) fn push(&mut self, event: TraceEvent) {
        #[cfg(test)]
        COLLECTED_EVENTS.set(COLLECTED_EVENTS.get() + 1);
        self.events.push(event);
    }

    pub(crate) fn create(&mut self, mut event: TraceEvent) -> CandidateId {
        let id = CandidateId(self.next_id);
        self.next_id += 1;
        event.candidate = Some(id);
        self.push(event);
        id
    }

    pub(crate) fn limit(&mut self, stage: Stage, limit: LimitReason) {
        self.push(TraceEvent::new(stage, Reason::Limit(limit)));
    }

    pub(crate) fn direct(&mut self, hits: &[JapaneseLookupHit]) {
        for (rank, hit) in hits.iter().enumerate() {
            let id = if let Some(id) = self.ranked_id(hit) {
                let mut event = TraceEvent::new(Stage::Retrieval, Reason::DictionaryHit);
                event.candidate = Some(id);
                event.new_rank = Some(rank);
                event.entries.push(hit.hit.entry.clone());
                event.new_span = Some(hit.span);
                event.term = Some(hit.hit.term.clone());
                self.push(event);
                id
            } else {
                self.matched(hit, Stage::Retrieval, Reason::DictionaryHit, rank, None)
            };
            self.direct_ids.push(id);
        }
    }

    fn ranked_id(&self, hit: &JapaneseLookupHit) -> Option<CandidateId> {
        self.ranked_ids
            .get(&(hit.hit.entry.clone(), hit.span))
            .copied()
    }

    pub(crate) fn ranked(
        &mut self,
        hit: &JapaneseLookupHit,
        rank: usize,
        reason: Reason,
        retained: bool,
    ) {
        if retained {
            let id = self.matched(hit, Stage::Ranking, reason, rank, None);
            self.ranked_ids
                .insert((hit.hit.entry.clone(), hit.span), id);
        } else {
            let mut event = TraceEvent::new(Stage::Filtering, Reason::RejectedDuplicatePath);
            event.parents.extend(self.ranked_id(hit));
            event.entries.push(hit.hit.entry.clone());
            event.old_rank = Some(rank);
            event.old_span = Some(hit.span);
            event.term = Some(hit.hit.term.clone());
            self.create(event);
        }
    }

    pub(crate) fn omitted(
        &mut self,
        hit: &JapaneseLookupHit,
        rank: Option<usize>,
        reason: LimitReason,
    ) {
        let mut event = TraceEvent::new(Stage::Retrieval, Reason::Limit(reason));
        event.candidate = self.ranked_id(hit);
        event.old_rank = rank;
        event.old_span = Some(hit.span);
        event.entries.push(hit.hit.entry.clone());
        event.term = Some(hit.hit.term.clone());
        if event.candidate.is_none() {
            self.create(event);
        } else {
            self.push(event);
        }
    }

    pub(crate) fn expands(
        &mut self,
        hit: &JapaneseLookupHit,
        parent: &JapaneseLookupHit,
        rank: usize,
    ) {
        let mut event = TraceEvent::new(Stage::Retrieval, Reason::WordHitExpansion);
        event.candidate = self.ranked_id(hit);
        event.parents.extend(self.ranked_id(parent));
        event.entries.push(hit.hit.entry.clone());
        event.new_span = Some(hit.span);
        event.new_rank = Some(rank);
        self.push(event);
    }

    pub(crate) fn matched(
        &mut self,
        hit: &JapaneseLookupHit,
        stage: Stage,
        reason: Reason,
        rank: usize,
        parent: Option<CandidateId>,
    ) -> CandidateId {
        let mut event = TraceEvent::new(stage, reason);
        event.parents.extend(parent);
        event.entries.push(hit.hit.entry.clone());
        event.new_rank = Some(rank);
        event.new_span = Some(hit.span);
        event.term = Some(hit.hit.term.clone());
        self.create(event)
    }

    pub(crate) fn order(
        &mut self,
        hits: &[JapaneseLookupHit],
        before: &[usize],
        after: &[usize],
        reason: Reason,
    ) {
        let mut from = vec![0; before.len()];
        for (rank, &index) in before.iter().enumerate() {
            from[index] = rank;
        }
        let mut changed = false;
        for (rank, &index) in after.iter().enumerate() {
            if from[index] != rank {
                changed = true;
                let mut event = TraceEvent::new(Stage::Ranking, reason);
                event.candidate = Some(self.direct_ids[index]);
                event.old_rank = Some(from[index]);
                event.new_rank = Some(rank);
                event.entries.push(hits[index].hit.entry.clone());
                event.new_span = Some(hits[index].span);
                self.push(event);
            }
        }
        if !changed && matches!(reason, Reason::ContextFallback(_)) {
            let mut event = TraceEvent::new(Stage::Ranking, reason);
            if let Some(&index) = after.first() {
                event.candidate = Some(self.direct_ids[index]);
                event.old_rank = Some(0);
                event.new_rank = Some(0);
                event.entries.push(hits[index].hit.entry.clone());
                event.new_span = Some(hits[index].span);
            }
            self.push(event);
        }
    }

    pub(crate) fn commit_order(&mut self, order: &[usize]) {
        self.direct_ids = order.iter().map(|&index| self.direct_ids[index]).collect();
    }

    pub(crate) fn recovered(
        &mut self,
        hits: &[JapaneseLookupHit],
        origin: MatchOrigin,
        probe: CandidateId,
    ) {
        for (rank, hit) in hits.iter().enumerate() {
            let id = self.matched(
                hit,
                Stage::Recovery,
                Reason::RecoveredHit(origin),
                rank,
                Some(probe),
            );
            self.evidence
                .entry((hit.hit.entry.clone(), hit.span))
                .or_default()
                .push_back(id);
        }
    }

    pub(crate) fn match_ids(&mut self, groups: &mut [WordGroup]) {
        for group in groups {
            let ids = group
                .paths()
                .iter()
                .map(|hit| {
                    self.evidence
                        .get_mut(&(hit.hit.entry.clone(), hit.span))
                        .and_then(VecDeque::pop_front)
                        .expect("grouped hit was retrieved in this query")
                })
                .collect::<Vec<_>>();
            let mut event = TraceEvent::new(Stage::Grouping, Reason::WordGroup);
            event.parents.clone_from(&ids);
            event.entries = group.hits.iter().map(|hit| hit.hit.entry.clone()).collect();
            event.new_span = Some(group.span);
            event.term = Some(group.term.clone());
            group.trace = Some(GroupTrace {
                id: self.create(event),
                hits: ids,
            });
        }
    }

    pub(crate) fn group_event(
        &mut self,
        group: &WordGroup,
        stage: Stage,
        reason: Reason,
    ) -> TraceEvent {
        let evidence = group.trace.as_ref().expect("observed group");
        let mut event = TraceEvent::new(stage, reason);
        event.candidate = Some(evidence.id);
        event.parents.clone_from(&evidence.hits);
        event.entries = group.hits.iter().map(|hit| hit.hit.entry.clone()).collect();
        event.old_span = Some(group.span);
        event.term = Some(group.term.clone());
        event
    }

    pub(crate) fn group_order(
        &mut self,
        before: &[CandidateId],
        groups: &[WordGroup],
        stage: Stage,
        reason: Reason,
    ) {
        for (rank, group) in groups.iter().enumerate() {
            let id = group.trace.as_ref().expect("observed group").id;
            let old = before.iter().position(|&old| old == id);
            if old != Some(rank) {
                let mut event = self.group_event(group, stage, reason);
                event.old_rank = old;
                event.new_rank = Some(rank);
                self.push(event);
            }
        }
    }
}

pub(crate) struct GroupTrace {
    pub(crate) id: CandidateId,
    pub(crate) hits: Vec<CandidateId>,
}

pub(crate) fn group_ids(groups: &[WordGroup]) -> Vec<CandidateId> {
    groups
        .iter()
        .map(|g| g.trace.as_ref().expect("observed group").id)
        .collect()
}

impl Observer for Trace {
    fn trace(&mut self) -> Option<&mut Self> {
        Some(self)
    }

    fn analysis(&mut self, event: crate::query::AnalysisEvent) {
        let reason = match event {
            crate::query::AnalysisEvent::SpellingFailed => Reason::SpellingAnalysisFailed,
        };
        self.push(TraceEvent::new(Stage::Analysis, reason));
    }

    fn hits(&mut self, hits: &[JapaneseLookupHit]) {
        self.direct_hits = hits.to_vec();
        for (hit, &id) in hits.iter().zip(&self.direct_ids) {
            self.evidence
                .entry((hit.hit.entry.clone(), hit.span))
                .or_default()
                .push_back(id);
        }
    }

    fn groups(&mut self, groups: &[WordGroup]) {
        self.pre_filter_groups = groups
            .iter()
            .map(|group| ObservedGroup {
                id: group.trace.as_ref().expect("observed group").id,
                term: group.term.clone(),
                reading: group.reading.clone(),
                span: group.span,
                hits: group.hits.clone(),
            })
            .collect();
    }
}
