//! Rule-based contextual reordering of a bounded Japanese lookup pool.
//!
//! Port of the fixed predictor `boundaries_refined.predict(..., "combined")` from
//! `09-experimental/context-retrieval` (see `docs/datasets/context-boundaries-v2`).
//! A morphological analyzer proposes the tapped token's boundaries and lemmas; the
//! rules promote matching hits and restore the lexical/frequency order whenever a
//! guard rejects the proposal. Hits are only permuted, never added or removed.
//!
//! [`rerank`] runs the stages in order: [`boundaries`] proposes where the tapped word ends and ranks the hits,
//! [`guards`] restore the lexical order when they distrust the proposal, and [`expression`] moves a dictionary
//! expression that starts at the tap to the front. [`pos`] names the UniDic parts of speech the stages ask about.

mod boundaries;
mod candidate;
mod expression;
mod guards;
mod katakana;
mod pos;

pub(crate) use katakana::name_spans as katakana_name_spans;

use crate::{Error, JapaneseLookupHit, Utf8Offset, Utf8Span};
use boundaries::{Context, extend_explained_tail, extend_negative, extend_polite_prefix};
use candidate::Candidate;
use expression::{prefer_expression_at_start, prefer_particle_pair};
use guards::{confidence_guarded, particle_inside_literal_word, whole_entry_protection};
use serde::{Deserialize, Serialize};
use std::fmt;

/// One analyzer morpheme over the original text. A host builds it with [`AnalyzedToken::new`] and the `with_` methods,
/// so a field added later does not break its analyzer.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct AnalyzedToken {
    pub surface: String,
    /// Dictionary form.
    pub lemma: String,
    pub normalized: String,
    /// Syllabary reading (katakana/hiragana) from the analyzer.
    pub reading: String,
    /// UniDic six-level part of speech, e.g. `["動詞", "一般", "*", "*", "下一段-バ行", "連用形-一般"]`.
    pub pos: Vec<String>,
    /// Original UTF-8 byte span; analyzer-inserted tokens may be empty.
    pub span: Utf8Span,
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

    pub fn with_lemma(mut self, lemma: impl Into<String>) -> Self {
        self.lemma = lemma.into();
        self
    }

    pub fn with_normalized(mut self, normalized: impl Into<String>) -> Self {
        self.normalized = normalized.into();
        self
    }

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
    pub parent: Utf8Span,
    pub mode: AnalysisMode,
    pub tokens: Vec<AnalyzedToken>,
}

impl AnalyzedUnit {
    pub fn new(parent: Utf8Span, mode: AnalysisMode, tokens: Vec<AnalyzedToken>) -> Self {
        Self {
            parent,
            mode,
            tokens,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum AnalysisMode {
    A,
    B,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct ContextAnalysis {
    pub tokens: Vec<AnalyzedToken>,
    pub units: Vec<AnalyzedUnit>,
}

impl ContextAnalysis {
    pub fn new(tokens: Vec<AnalyzedToken>) -> Self {
        Self {
            tokens,
            units: Vec::new(),
        }
    }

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
    fn analyze(&self, text: &str) -> Result<Vec<AnalyzedToken>, Error>;

    /// Existing analyzers have no nested units. Implementations must keep the primary
    /// tokens in source order and each split inside its stated parent. Normalization may insert zero-width tokens
    /// at split boundaries; they never supply a tapped unit. A reader tap whose word no card spans keeps
    /// the fragment cards that are one of these units (国際 of 国際連合) and drops the rest, so an analyzer without
    /// units drops every fragment.
    fn analyze_with_units(&self, text: &str) -> Result<ContextAnalysis, Error> {
        Ok(ContextAnalysis {
            tokens: self.analyze(text)?,
            units: Vec::new(),
        })
    }
}

/// Primary noun and the nested units under the tap, ordered for the reader.
pub(crate) fn unit_spans(
    text: &str,
    position: Utf8Offset,
    analysis: &ContextAnalysis,
) -> Result<Vec<Utf8Span>, Error> {
    validate_tokens(text, &analysis.tokens)?;
    for unit in &analysis.units {
        validate_tokens(text, &unit.tokens)?;
        if !analysis
            .tokens
            .iter()
            .any(|token| token.span == unit.parent)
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
                token.span.start() < unit.parent.start()
                    || token.span.end() > unit.parent.end()
                    || text[token.span.range()] != token.surface
            })
        {
            return Err(Error::InvalidLookupOptions(
                "nested analyzer units must partition a primary token",
            ));
        }
    }
    let tap = position.get();
    let Some(parent) = analysis.tokens.iter().find(|token| {
        token.begin() <= tap
            && tap < token.end()
            && !token.oov
            && token.word() == pos::Word::Noun
            && text[token.span.range()] == token.surface
    }) else {
        return Ok(Vec::new());
    };
    let mut spans = Vec::new();
    for mode in [AnalysisMode::A, AnalysisMode::B] {
        for unit in analysis
            .units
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
    Ok(spans)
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

/// Reorders `hits` in place by analyzer context. `tokens` must analyze `text`.
pub(crate) fn rerank(
    text: &str,
    position: Utf8Offset,
    tokens: &[AnalyzedToken],
    hits: &mut Vec<JapaneseLookupHit>,
    policies: &crate::ContextPolicies,
) -> Result<ContextRanking, Error> {
    validate_tokens(text, tokens)?;
    let candidates: Vec<_> = hits
        .iter()
        .map(|found| Candidate::new(text, found))
        .collect();
    let context = extend_polite_prefix(
        &candidates,
        &extend_explained_tail(
            &candidates,
            &extend_negative(&Context::new(position, tokens, policies.reading_ranking)),
        ),
    );
    let mut fallbacks = Vec::new();
    let mut order = confidence_guarded(
        text,
        &candidates,
        &context,
        policies.particle_capture,
        &mut fallbacks,
    );
    if particle_inside_literal_word(&candidates, &order, &context) {
        fallbacks.push(ContextFallback::ParticleInsideLiteralWord);
        order = (0..candidates.len()).collect();
    }
    let protection = whole_entry_protection(&candidates, &order, &context);
    if !protection.is_empty() {
        fallbacks.extend(protection);
        order = (0..candidates.len()).collect();
    }
    let mut promotions = Vec::new();
    if prefer_expression_at_start(
        text,
        &candidates,
        &context,
        &mut order,
        policies.particle_pairs,
        policies.kana_expressions,
    ) {
        promotions.push(ContextPromotion::DictionaryExpressionAtStart);
    } else if (policies.final_particle_pairs || policies.split_pairs)
        && let Some(promotion) = prefer_particle_pair(
            &candidates,
            &context,
            &mut order,
            policies.final_particle_pairs,
            policies.split_pairs,
        )
    {
        promotions.push(promotion);
    }
    let reordered = order.iter().enumerate().any(|(slot, &index)| slot != index);
    if reordered {
        let mut slots: Vec<_> = hits.drain(..).map(Some).collect();
        hits.extend(order.into_iter().filter_map(|index| slots[index].take()));
    }
    Ok(ContextRanking {
        reordered,
        fallbacks,
        promotions,
    })
}

pub(crate) fn validate_tokens(text: &str, tokens: &[AnalyzedToken]) -> Result<(), Error> {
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
    }
    Ok(())
}
