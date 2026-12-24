//! Experimental additive costs; the values are hypotheses, not probabilities.

use super::{
    deinflect::{DeinflectionStep, Inflection},
    normalize::{NormalizationRule, NormalizationStep},
};
use serde::{Deserialize, Serialize};

/// How candidates that are equal on dictionary, match kind, score and frequency are ordered by their path.
///
/// The enum is `non_exhaustive`: later policies can be added without a major version bump.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[non_exhaustive]
pub enum TransformationRanking {
    /// Fewer transformation steps first, then fewer normalization steps. Remains the library default.
    #[default]
    PathLength,
    /// Weighted step cost used as a tie-breaker only after score and frequency match.
    ///
    /// Comparing step costs before score and frequency (`WeightedEarly`) degraded regression Top-1 and recall on forms
    /// such as `グレた`, `ツカレタ`, and `いこー`, so score and frequency stay invariant above transformation cost.
    WeightedTieBreak,
}

pub(crate) fn normalization_cost(rule: NormalizationRule) -> u32 {
    match rule {
        NormalizationRule::HalfwidthKatakana
        | NormalizationRule::CombiningVoicing
        | NormalizationRule::VariationSelector
        | NormalizationRule::Nfkc
        | NormalizationRule::FullwidthAlphanumeric => 1,
        NormalizationRule::IterationMarks
        | NormalizationRule::KanjiVariant
        | NormalizationRule::MiddleDot
        | NormalizationRule::KanjiNumeral => 5,
        NormalizationRule::EmphaticSequence
        | NormalizationRule::ColloquialAuxiliary
        | NormalizationRule::ProlongedSound
        | NormalizationRule::PolitePrefix => 15,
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
            .map(|step| inflection(step.inflection))
            .sum::<u32>()
}

pub(crate) fn inflection(inflection: Inflection) -> u32 {
    match inflection {
        Inflection::SoundChange | Inflection::NContraction => 15,
        _ => 1,
    }
}
