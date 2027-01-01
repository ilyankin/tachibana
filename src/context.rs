//! Rule-based contextual reordering of a bounded Japanese lookup pool.
//!
//! A morphological analyzer proposes the tapped token's boundaries and lemmas; the
//! rules promote matching hits and restore the lexical/frequency order whenever a
//! guard rejects the proposal. Hits are only permuted, never added or removed.
//!
//! [`rerank`] runs the stages in order: [`boundaries`] proposes where the tapped word ends and ranks the hits,
//! [`guards`] restore the lexical order when they distrust the proposal, and [`expression`] moves a dictionary
//! expression that starts at the tap to the front. [`pos`] names the UniDic parts of speech the stages ask about.

pub(crate) mod alignment;
mod boundaries;
mod candidate;
mod expression;
mod guards;
mod katakana;
mod pos;
mod reanalysis;
pub(crate) use boundaries::before_negative_motion;
pub(crate) use pos::Word;

pub(crate) use katakana::FoldedSpans;

use crate::{Error, JapaneseLookupHit, Utf8Offset, Utf8Span};
use boundaries::{Context, extend_explained_tail, extend_negative, extend_polite_prefix};
use candidate::Candidate;
use expression::{prefer_expression_at_start, prefer_particle_pair};
use guards::{confidence_guarded, particle_inside_literal_word, whole_entry_protection};
use reanalysis::prefer_tapped_adjective;
use serde::{Deserialize, Serialize};
use std::fmt;

/// One analyzer morpheme over the original text. A host builds it with [`AnalyzedToken::new`] and the `with_` methods,
/// so a field added later does not break its analyzer.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct AnalyzedToken {
    /// Exact slice of the input text covered by this token (empty for analyzer-inserted tokens).
    pub surface: String,
    /// Dictionary form.
    pub lemma: String,
    /// Orthographically normalized form produced by the analyzer.
    pub normalized: String,
    /// Syllabary reading (katakana/hiragana) from the analyzer.
    pub reading: String,
    /// UniDic six-level part of speech, e.g. `["動詞", "一般", "*", "*", "下一段-バ行", "連用形-一般"]`.
    pub pos: Vec<String>,
    /// Original UTF-8 byte span; analyzer-inserted tokens may be empty.
    pub span: Utf8Span,
    /// True when the token was not found in the analyzer's dictionary.
    pub oov: bool,
}

impl AnalyzedToken {
    /// A known word whose lemma and normalized form are its surface, with no reading and no part of speech; the
    /// `with_` methods set the rest.
    pub fn new(surface: impl Into<String>, span: Utf8Span) -> Self {
        let surface = surface.into();
        Self {
            lemma: surface.clone(),
            normalized: surface.clone(),
            surface,
            reading: String::new(),
            pos: Vec::new(),
            span,
            oov: false,
        }
    }

    /// Sets the dictionary form ([`Self::lemma`]).
    pub fn with_lemma(mut self, lemma: impl Into<String>) -> Self {
        self.lemma = lemma.into();
        self
    }

    /// Sets the orthographically normalized form ([`Self::normalized`]).
    pub fn with_normalized(mut self, normalized: impl Into<String>) -> Self {
        self.normalized = normalized.into();
        self
    }

    /// Sets the UniDic part-of-speech tag sequence ([`Self::pos`]).
    pub fn with_pos(mut self, pos: Vec<String>) -> Self {
        self.pos = pos;
        self
    }

    /// Marks a word the analyzer's dictionary does not know.
    pub fn with_oov(mut self, oov: bool) -> Self {
        self.oov = oov;
        self
    }

    /// The analyzer's reading of the surface form, in katakana or hiragana.
    pub fn with_reading(mut self, reading: impl Into<String>) -> Self {
        self.reading = reading.into();
        self
    }
}

/// A split stored separately from the non-overlapping primary C analysis.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct AnalyzedUnit {
    /// UTF-8 byte span of the primary C-mode token partitioned by this split.
    pub parent: Utf8Span,
    /// Granularity mode of the nested split.
    pub mode: AnalysisMode,
    /// Contiguous sub-tokens that partition `parent` in source order.
    pub tokens: Vec<AnalyzedToken>,
}

impl AnalyzedUnit {
    /// Creates a nested split over `parent` in `mode` with its constituent `tokens`.
    pub fn new(parent: Utf8Span, mode: AnalysisMode, tokens: Vec<AnalyzedToken>) -> Self {
        Self {
            parent,
            mode,
            tokens,
        }
    }
}

/// Sub-token split granularity below primary C-mode tokens (matching Sudachi split modes).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum AnalysisMode {
    /// Shortest unit split (Sudachi mode A).
    A,
    /// Intermediate unit split (Sudachi mode B).
    B,
}

/// Primary token stream and optional nested sub-token splits for a lookup text.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct ContextAnalysis {
    /// Non-overlapping primary tokens in source order.
    pub tokens: Vec<AnalyzedToken>,
    /// Nested A/B splits partitioning selected primary tokens.
    pub units: Vec<AnalyzedUnit>,
}

impl ContextAnalysis {
    /// Creates an analysis containing only primary `tokens` and no nested units.
    pub fn new(tokens: Vec<AnalyzedToken>) -> Self {
        Self {
            tokens,
            units: Vec::new(),
        }
    }

    /// Attaches nested A/B `units` to this analysis.
    pub fn with_units(mut self, units: Vec<AnalyzedUnit>) -> Self {
        self.units = units;
        self
    }
}

/// Morphological analysis of the whole lookup text, tokens in text order.
/// The rules were validated with Sudachi split mode C and SudachiDict small, and read `AnalyzedToken::pos` as the
/// UniDic part-of-speech scheme; an analyzer with another scheme maps it to UniDic's names before it returns tokens.
/// Lookup falls back to dictionary order on [`Error::ContextAnalysis`]; other errors and invalid spans still fail.
pub trait ContextAnalyzer: fmt::Debug + Send + Sync {
    /// Analyzes `text` into primary tokens in source order.
    fn analyze(&self, text: &str) -> Result<Vec<AnalyzedToken>, Error>;

    /// Analyzes `text` into the same primary tokens as [`Self::analyze`], with optional nested units.
    /// Keep each split inside its stated parent. Normalization may insert zero-width tokens
    /// at split boundaries; they never supply a tapped unit. A position lookup whose word no entry spans keeps
    /// the fragment words that are one of these units (国際 of 国際連合) and drops the rest, so an analyzer without
    /// units drops every fragment.
    fn analyze_with_units(&self, text: &str) -> Result<ContextAnalysis, Error> {
        Ok(ContextAnalysis {
            tokens: self.analyze(text)?,
            units: Vec::new(),
        })
    }
}

/// Validate the full stream before publishing it to the session cache, even for untapped units.
pub(crate) fn validate_analysis(text: &str, analysis: &ContextAnalysis) -> Result<(), Error> {
    validate_tokens(text, &analysis.tokens)?;
    for unit in &analysis.units {
        validate_tokens(text, &unit.tokens)?;
        // Validated, non-overlapping tokens are ordered by both span endpoints.
        let parent = (unit.parent.start(), unit.parent.end());
        if analysis
            .tokens
            .binary_search_by_key(&parent, |token| (token.span.start(), token.span.end()))
            .is_err()
            || unit.tokens.len() < 2
            || unit
                .tokens
                .first()
                .is_none_or(|token| token.span.start() != unit.parent.start())
            || unit
                .tokens
                .last()
                .is_none_or(|token| token.span.end() != unit.parent.end())
            || unit
                .tokens
                .windows(2)
                .any(|pair| pair[0].span.end() != pair[1].span.start())
            || unit.tokens.iter().any(|token| {
                token.span.start() < unit.parent.start() || token.span.end() > unit.parent.end()
            })
        {
            return Err(Error::InvalidLookupOptions(
                "nested analyzer units must partition a primary token",
            ));
        }
    }
    Ok(())
}

/// Primary noun and the nested units under the tap, ordered for the reader.
pub(crate) fn unit_spans(position: Utf8Offset, analysis: &crate::Analysis) -> Vec<Utf8Span> {
    let tap = position.get();
    let Some(parent) = analysis
        .token_at(position)
        .filter(|token| !token.oov && token.word() == pos::Word::Noun)
    else {
        return Vec::new();
    };
    let mut spans = Vec::new();
    for mode in [AnalysisMode::A, AnalysisMode::B] {
        for unit in analysis
            .units()
            .iter()
            .filter(|unit| unit.parent == parent.span && unit.mode == mode)
        {
            if let Some(token) = unit.tokens.iter().find(|token| {
                token.begin() <= tap && tap < token.end() && !token.oov && token.is_content_word()
            }) && !spans.contains(&token.span)
            {
                spans.push(token.span);
            }
        }
    }
    if !spans.is_empty() {
        if parent.begin() == tap {
            // At the start of the word the longest component comes first: 神奈川県 before 神奈川. The sort is
            // stable, so equally long components keep the A before B order.
            spans.sort_by_key(|span| std::cmp::Reverse(span.end().get() - span.start().get()));
            spans.insert(0, parent.span);
        } else {
            spans.insert(1.min(spans.len()), parent.span);
        }
    }
    spans
}

/// A guard that kept the lexical/frequency order instead of the context proposal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[non_exhaustive]
pub enum ContextFallback {
    /// The tapped token's part of speech contradicts the inflection of a longer first hit (a particle or an
    /// auxiliary under the tap never triggers it).
    InflectionPosConflict,
    /// The tapped analyzer token is out of vocabulary.
    AnalyzerOov,
    /// A normalized first hit would be replaced by another span without analyzer support.
    UnsupportedNormalizedSpan,
    /// The proposal truncates a literal dictionary word at a particle or auxiliary.
    ParticleInsideLiteralWord,
    /// The tap is on a suffix inside a literal dictionary word aligned to lexical tokens.
    SuffixInsideLiteralWord,
    /// The proposal is a fragment of a literal FormOf entry aligned to lexical tokens.
    LiteralFormOfFragment,
    /// The same article through a shorter fragment with the same normalized key.
    SameArticleNormalization,
}

impl ContextFallback {
    /// Stable identifier shared by serialized results and foreign-language adapters.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::InflectionPosConflict => "InflectionPosConflict",
            Self::AnalyzerOov => "AnalyzerOov",
            Self::UnsupportedNormalizedSpan => "UnsupportedNormalizedSpan",
            Self::ParticleInsideLiteralWord => "ParticleInsideLiteralWord",
            Self::SuffixInsideLiteralWord => "SuffixInsideLiteralWord",
            Self::LiteralFormOfFragment => "LiteralFormOfFragment",
            Self::SameArticleNormalization => "SameArticleNormalization",
        }
    }
}

/// A rule that moved a hit to the front after the proposal and the guards.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[non_exhaustive]
pub enum ContextPromotion {
    /// The tap is on the first token of a dictionary expression, so the expression comes first instead of its first
    /// word.
    DictionaryExpressionAtStart,
    /// Separately represented C/A/B noun units were restored after the flat C proposal.
    NestedUnitsAtTap,
    /// The tap is on the first of two particles that the analyzer keeps apart (`か` + `な`), so the tapped particle
    /// comes first and the pair (`かな`) second, ahead of homophones.
    ParticleBeforeSplitPair,
}

impl ContextPromotion {
    /// Stable identifier shared by serialized results and foreign-language adapters.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::DictionaryExpressionAtStart => "DictionaryExpressionAtStart",
            Self::NestedUnitsAtTap => "NestedUnitsAtTap",
            Self::ParticleBeforeSplitPair => "ParticleBeforeSplitPair",
        }
    }
}

/// Diagnostic summary returned when contextual reranking ran on a lookup.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[non_exhaustive]
pub struct ContextRanking {
    /// The returned order differs from the lexical/frequency order.
    pub reordered: bool,
    /// The guards that restored the lexical/frequency order.
    pub fallbacks: Vec<ContextFallback>,
    /// The rules that then moved a hit to the front.
    #[serde(default)]
    #[cfg_attr(feature = "uniffi", uniffi(default = []))]
    pub promotions: Vec<ContextPromotion>,
}

fn is_kana(word: &str) -> bool {
    word.chars().all(crate::language::kana::is_kana)
}

use crate::language::kana::to_hiragana as hiragana;

/// A normalized spelling may confirm a boundary. It never replaces the primary analysis.
pub(crate) struct SpellingProbe<'a> {
    pub(crate) analyzer: &'a dyn ContextAnalyzer,
    pub(crate) cancellation: &'a crate::CancellationToken,
    pub(crate) observer: &'a mut dyn crate::diagnostics::Observer,
}

impl SpellingProbe<'_> {
    fn analyze(&mut self, spelling: &str) -> Result<Vec<AnalyzedToken>, Error> {
        self.cancellation.check()?;
        let output = self.analyzer.analyze(spelling);
        self.cancellation.check()?;
        match output {
            Ok(tokens) => {
                validate_tokens(spelling, &tokens)?;
                Ok(tokens)
            }
            Err(Error::ContextAnalysis(_)) => {
                self.observer
                    .analysis(crate::query::AnalysisEvent::SpellingFailed);
                Ok(Vec::new())
            }
            Err(error) => Err(error),
        }
    }
}

/// Keep dictionary compounds longer than the analyzer's widest unit ahead of nested units at compound start.
///
/// Sudachi Core omits rare full compounds (`日本語教育`) and emits their primary splits (`日本語`, `教育`), so a
/// dictionary entry starting at the tap and exceeding the widest unit must stay above its parts. Under the same start
/// offset, components still run long-to-short (`神奈川県` before `神奈川`) while mid-compound taps stay short-first.
pub(crate) fn outranks_units(
    units: &[Utf8Span],
    tap: Option<Utf8Offset>,
    start: Utf8Offset,
    end: Utf8Offset,
) -> bool {
    let Some(tap) = tap else {
        return false;
    };
    units
        .iter()
        .max_by_key(|unit| unit.end().get() - unit.start().get())
        .is_some_and(|widest| widest.start() == tap && start == tap && end > widest.end())
}

// Reserve and promote with the same precedence. Keep indices until the final permutation
// so a later promotion cannot inherit an earlier winner's expression protection.
fn promote_units(
    units: &[Utf8Span],
    tap: Utf8Offset,
    hits: &[JapaneseLookupHit],
    order: &mut [usize],
) -> bool {
    let mut front = 0;
    let mut moved = false;
    for index in 0..order.len() {
        let span = hits[order[index]].span;
        if outranks_units(units, Some(tap), span.start(), span.end()) {
            moved |= index != front;
            order[front..=index].rotate_right(1);
            front += 1;
        }
    }
    for &unit in units {
        if let Some(offset) = order[front..].iter().position(|&i| hits[i].span == unit) {
            moved |= offset != 0;
            order[front..=front + offset].rotate_right(1);
            front += 1;
        }
    }
    moved
}

/// Evidence for the first hit after all context permutations.
#[derive(Default)]
pub(crate) struct LeadingEvidence {
    pub(crate) expression: bool,
    pub(crate) confirmed_noun: bool,
}

/// Reorders `hits` in place by analyzer context. `tokens` must analyze `text`.
pub(crate) fn rerank(
    text: &str,
    position: Utf8Offset,
    tokens: &[AnalyzedToken],
    units: &[Utf8Span],
    hits: &mut Vec<JapaneseLookupHit>,
    policies: &crate::ContextPolicies,
    analyzer: &mut SpellingProbe<'_>,
) -> Result<(ContextRanking, LeadingEvidence), Error> {
    let candidates: Vec<_> = hits
        .iter()
        .map(|found| Candidate::new(text, found))
        .collect();
    let context = extend_polite_prefix(
        &candidates,
        &extend_explained_tail(
            &candidates,
            &extend_negative(&Context::new(position, tokens, policies)),
        ),
    );
    use crate::diagnostics::Reason;

    let mut fallbacks = Vec::new();
    let mut remaining_order = analyzer
        .observer
        .trace()
        .map(|_| (0..hits.len()).collect::<Vec<_>>());
    let mut order = confidence_guarded(
        text,
        &candidates,
        &context,
        policies.particle_capture,
        &mut fallbacks,
        |proposed, fallback| {
            if let (Some(trace), Some(before)) =
                (analyzer.observer.trace(), remaining_order.as_mut())
            {
                let reason = fallback.map_or(Reason::ContextProposal, Reason::ContextFallback);
                trace.order(hits, before, proposed, reason);
                before.copy_from_slice(proposed);
            }
        },
    );
    if particle_inside_literal_word(&candidates, &order, &context) {
        let reason = ContextFallback::ParticleInsideLiteralWord;
        let restored: Vec<_> = (0..candidates.len()).collect();
        if let Some(trace) = analyzer.observer.trace() {
            trace.order(hits, &order, &restored, Reason::ContextFallback(reason));
        }
        fallbacks.push(reason);
        order = restored;
    }
    let protection = whole_entry_protection(&candidates, &order, &context);
    if !protection.is_empty() {
        let restored: Vec<_> = (0..candidates.len()).collect();
        if let Some(trace) = analyzer.observer.trace() {
            let mut before = order.as_slice();
            for &reason in &protection {
                trace.order(hits, before, &restored, Reason::ContextFallback(reason));
                before = &restored;
            }
        }
        fallbacks.extend(protection);
        order = restored;
    }
    let mut promotions = Vec::new();
    let before = analyzer.observer.trace().map(|_| order.clone());
    if reanalysis::prefer_split_comparison(text, &candidates, &context, &mut order, analyzer)?
        || prefer_expression_at_start(
            text,
            &candidates,
            &context,
            &mut order,
            policies.particle_pairs,
            policies.kana_expressions,
        )
    {
        promotions.push(ContextPromotion::DictionaryExpressionAtStart);
    } else if let Some(promotion) =
        prefer_particle_pair(&candidates, &context, &mut order, policies)
    {
        promotions.push(promotion);
    }
    if let (Some(trace), Some(before), Some(&promotion)) =
        (analyzer.observer.trace(), before, promotions.last())
    {
        trace.order(hits, &before, &order, Reason::ContextPromotion(promotion));
    }
    let before = analyzer.observer.trace().map(|_| order.clone());
    let expression = order
        .first()
        .copied()
        .filter(|_| promotions.last() == Some(&ContextPromotion::DictionaryExpressionAtStart));
    prefer_tapped_adjective(text, position, &candidates, &context, &mut order, analyzer)?;
    if let (Some(trace), Some(before)) = (analyzer.observer.trace(), before) {
        trace.order(hits, &before, &order, Reason::TappedAdjective);
    }
    if !units.is_empty() {
        let before = analyzer.observer.trace().map(|_| order.clone());
        if promote_units(units, position, hits, &mut order) {
            promotions.push(ContextPromotion::NestedUnitsAtTap);
        }
        if let (Some(trace), Some(before)) = (analyzer.observer.trace(), before) {
            trace.order(
                hits,
                &before,
                &order,
                Reason::ContextPromotion(ContextPromotion::NestedUnitsAtTap),
            );
        }
    }
    let noun = reanalysis::adjective_noun(text, &candidates, &context, &order, analyzer)?;
    if let Some(slot) = noun {
        let before = analyzer.observer.trace().map(|_| order.clone());
        order[..=slot].rotate_right(1);
        if let (Some(trace), Some(before)) = (analyzer.observer.trace(), before) {
            trace.order(hits, &before, &order, Reason::AdjectiveNounBoundary);
        }
    }
    let expression_first = expression.is_some_and(|i| order.first() == Some(&i));
    if let Some(trace) = analyzer.observer.trace() {
        trace.commit_order(&order);
    }
    let reordered = order.iter().enumerate().any(|(slot, &index)| slot != index);
    if reordered {
        let mut slots: Vec<_> = hits.drain(..).map(Some).collect();
        hits.extend(order.into_iter().filter_map(|index| slots[index].take()));
    }
    Ok((
        ContextRanking {
            reordered,
            fallbacks,
            promotions,
        },
        LeadingEvidence {
            expression: expression_first,
            confirmed_noun: noun.is_some(),
        },
    ))
}

fn validate_tokens(text: &str, tokens: &[AnalyzedToken]) -> Result<(), Error> {
    let mut end = 0;
    for token in tokens {
        let range = token.span.range();
        if range.end > text.len()
            || !text.is_char_boundary(range.start)
            || !text.is_char_boundary(range.end)
        {
            return Err(Error::InvalidSpan {
                start: range.start,
                end: range.end,
            });
        }
        if range.start < end || text[range.clone()] != token.surface {
            return Err(Error::InvalidLookupOptions(
                "analyzer tokens must match non-overlapping source slices in order",
            ));
        }
        end = range.end;
    }
    Ok(())
}
