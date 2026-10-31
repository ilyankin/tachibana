//! Experimental additive costs; the values are hypotheses, not probabilities.

use super::{
    deinflect::{DeinflectionStep, Inflection},
    normalize::{NormalizationRule, NormalizationStep},
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
pub enum TransformationRanking {
    #[default]
    Legacy,
    /// Replace path-length tie-breakers, after score and frequency.
    WeightedTieBreak,
    /// Compare cost after dictionary, kana direction and MatchKind, before score.
    WeightedEarly,
}

pub(crate) fn normalization_cost(rule: NormalizationRule) -> u32 {
    match rule {
        NormalizationRule::HalfwidthKatakana
        | NormalizationRule::CombiningVoicing
        | NormalizationRule::Nfkc => 1,
        NormalizationRule::IterationMarks | NormalizationRule::KanjiVariant => 5,
        NormalizationRule::EmphaticSequence | NormalizationRule::ProlongedSound => 15,
        NormalizationRule::HiraganaToKatakana | NormalizationRule::KatakanaToHiragana => 25,
    }
}

pub(crate) fn normalizations(steps: &[NormalizationStep]) -> u32 {
    steps.iter().map(|step| normalization_cost(step.rule)).sum()
}

pub(crate) fn path(normalization: &[NormalizationStep], inflections: &[DeinflectionStep]) -> u32 {
    normalizations(normalization)
        + inflections
            .iter()
            .map(|step| match step.inflection {
                Inflection::SoundChange | Inflection::NContraction => 15,
                _ => 1,
            })
            .sum::<u32>()
}
