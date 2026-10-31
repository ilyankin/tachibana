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
mod pos;

use crate::{Error, JapaneseLookupHit, Utf8Offset, Utf8Span};
use boundaries::{Context, extend_explained_tail, extend_negative};
use candidate::Candidate;
use expression::prefer_expression_at_start;
use guards::{confidence_guarded, particle_inside_literal_word, whole_entry_protection};
use serde::{Deserialize, Serialize};
use std::fmt;

/// One analyzer morpheme over the original text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnalyzedToken {
    pub surface: String,
    /// Dictionary form.
    pub lemma: String,
    pub normalized: String,
    /// UniDic six-level part of speech, e.g. `["動詞", "一般", "*", "*", "下一段-バ行", "連用形-一般"]`.
    pub pos: Vec<String>,
    /// Original UTF-8 byte span; analyzer-inserted tokens may be empty.
    pub span: Utf8Span,
    pub oov: bool,
}

/// Morphological analysis of the whole lookup text, tokens in text order.
/// The rules were validated with Sudachi split mode C and SudachiDict small.
pub trait ContextAnalyzer: fmt::Debug + Send + Sync {
    fn analyze(&self, text: &str) -> Result<Vec<AnalyzedToken>, Error>;
}

/// A guard that kept the lexical/frequency order instead of the context proposal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[non_exhaustive]
pub enum ContextFallback {
    /// The tapped token's part of speech contradicts the inflection of a longer first hit (a particle or an
    /// auxiliary under the tap never triggers it).
    #[serde(rename = "InflectionPosConflict")]
    InflectionPosConflict,
    /// The tapped analyzer token is out of vocabulary.
    #[serde(rename = "AnalyzerOov")]
    AnalyzerOov,
    /// A normalized first hit would be replaced by another span without analyzer support.
    #[serde(rename = "UnsupportedNormalizedSpan")]
    UnsupportedNormalizedSpan,
    /// The proposal truncates a literal dictionary word at a particle or auxiliary.
    #[serde(rename = "ParticleInsideLiteralWord")]
    ParticleInsideLiteralWord,
    /// The tap is on a suffix inside a literal dictionary word aligned to lexical tokens.
    #[serde(rename = "SuffixInsideLiteralWord")]
    SuffixInsideLiteralWord,
    /// The proposal is a fragment of a literal FormOf entry aligned to lexical tokens.
    #[serde(rename = "LiteralFormOfFragment")]
    LiteralFormOfFragment,
    /// The same article through a shorter fragment with the same normalized key.
    #[serde(rename = "SameArticleNormalization")]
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
#[non_exhaustive]
pub enum ContextPromotion {
    /// The tap is on the first token of a dictionary expression, so the expression comes first instead of its first
    /// word.
    #[serde(rename = "DictionaryExpressionAtStart")]
    DictionaryExpressionAtStart,
}

impl ContextPromotion {
    /// Stable identifier shared by serialized results and foreign-language adapters.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::DictionaryExpressionAtStart => "DictionaryExpressionAtStart",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
pub struct ContextRanking {
    /// The returned order differs from the lexical/frequency order.
    pub reordered: bool,
    /// The guards that restored the lexical/frequency order.
    pub fallbacks: Vec<ContextFallback>,
    /// The rules that then moved a hit to the front.
    #[serde(default)]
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
) -> Result<ContextRanking, Error> {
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
    let candidates: Vec<_> = hits
        .iter()
        .map(|found| Candidate::new(text, found))
        .collect();
    let context = extend_explained_tail(
        &candidates,
        &extend_negative(&Context::new(position, tokens)),
    );
    let mut fallbacks = Vec::new();
    let mut order = confidence_guarded(text, &candidates, &context, &mut fallbacks);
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
    if prefer_expression_at_start(text, &candidates, &context, &mut order) {
        promotions.push(ContextPromotion::DictionaryExpressionAtStart);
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
