//! When the proposal is not trusted: each guard restores the lexical/frequency order and names its reason as a
//! [`ContextFallback`].

use super::{
    AnalyzedToken, ContextFallback,
    boundaries::{Context, proposal, repair_particle_boundary, starts_at_boundary},
    candidate::Candidate,
    pos::Word,
};
use crate::InflectionClass;
use std::ops::Range;

fn conflicting_shortening(candidates: &[Candidate], order: &[usize], context: &Context) -> bool {
    let Some(&first) = order.first() else {
        return false;
    };
    let (baseline, proposed) = (&candidates[0], &candidates[first]);
    let Some(last) = baseline.steps.last() else {
        return false;
    };
    if first == 0
        || context.start != Some(baseline.span.start)
        || baseline.span.start != proposed.span.start
        || !(baseline.span.start < proposed.span.end && proposed.span.end < baseline.span.end)
    {
        return false;
    }
    let expected = match last.required_class {
        InflectionClass::Godan
        | InflectionClass::Ichidan
        | InflectionClass::Suru
        | InflectionClass::Zuru
        | InflectionClass::Kuru => Word::Verb,
        InflectionClass::IAdjective => Word::Adjective,
    };
    // The guard distrusts the analyzer on open-class words (かさんできた: Sudachi reads かさん as an adverb). It does not
    // second-guess a particle or an auxiliary: a verb form that starts inside one (薙いでください inside the ない of
    // 食べないでください) is a homophone.
    context
        .target()
        .is_some_and(|target| target.word() != expected && !target.is_grammatical())
}

/// The proposal keeps at least the common stem of the inflected surface and its lemma.
fn reaches_stem(baseline: &Candidate, proposed: &Candidate) -> bool {
    let (Some(first), Some(last)) = (baseline.steps.first(), baseline.steps.last()) else {
        return false;
    };
    if !baseline.normalizations.is_empty() || first.from != baseline.surface {
        return false;
    }
    let common: usize = baseline
        .surface
        .chars()
        .zip(last.to.chars())
        .take_while(|(a, b)| a == b)
        .map(|(a, _)| a.len_utf8())
        .sum();
    common > 0 && proposed.span.end >= baseline.span.start + common
}

/// Context order with the particle repair; `true` when the POS guard vetoed it.
fn stem_guarded(text: &str, candidates: &[Candidate], context: &Context) -> (Vec<usize>, bool) {
    let repaired = repair_particle_boundary(text, context);
    let order = proposal(candidates, &repaired);
    if conflicting_shortening(candidates, &order, &repaired)
        && reaches_stem(&candidates[0], &candidates[order[0]])
    {
        return ((0..candidates.len()).collect(), true);
    }
    (order, false)
}

/// The analyzer confirms a normalized proposal at a repaired boundary with a literal lemma.
fn supported(text: &str, candidate: &Candidate, context: &Context) -> bool {
    if context.target().is_none_or(|target| target.oov) || candidate.normalizations.is_empty() {
        return false;
    }
    let Some(word) = candidate.normalization_target() else {
        return false;
    };
    if candidate
        .steps
        .first()
        .is_some_and(|step| step.from != word)
    {
        return false;
    }
    let repaired = repair_particle_boundary(text, context);
    starts_at_boundary(candidate, &repaired)
        && candidate
            .entries
            .iter()
            .any(|(term, _)| repaired.lemmas.contains(term))
}

/// The proposal, or the lexical order when the POS guard, an OOV tap or an unsupported normalized span rejects it.
pub(super) fn confidence_guarded(
    text: &str,
    candidates: &[Candidate],
    context: &Context,
    fallbacks: &mut Vec<ContextFallback>,
) -> Vec<usize> {
    let (order, vetoed) = stem_guarded(text, candidates, context);
    if vetoed {
        fallbacks.push(ContextFallback::InflectionPosConflict);
    }
    let Some(&first) = order.first() else {
        return order;
    };
    let oov = context.target().is_some_and(|target| target.oov);
    let normalized_span_changed =
        !candidates[0].normalizations.is_empty() && candidates[first].span != candidates[0].span;
    if !oov && (!normalized_span_changed || supported(text, &candidates[first], context)) {
        return order;
    }
    if oov {
        fallbacks.push(ContextFallback::AnalyzerOov);
    }
    if normalized_span_changed {
        fallbacks.push(ContextFallback::UnsupportedNormalizedSpan);
    }
    (0..candidates.len()).collect()
}

pub(super) fn particle_inside_literal_word(
    candidates: &[Candidate],
    order: &[usize],
    context: &Context,
) -> bool {
    let Some(&first) = order.first().filter(|&&first| first != 0) else {
        return false;
    };
    let (baseline, proposed) = (&candidates[0], &candidates[first]);
    baseline.literal()
        && baseline.span.start == proposed.span.start
        && proposed.span.end < baseline.span.end
        && context.target().is_some_and(AnalyzedToken::is_grammatical)
}

/// Non-empty tokens exactly covering `span`, contiguous and free of grammatical tokens.
fn literal_token_group(context: &Context, span: &Range<usize>) -> bool {
    let group: Vec<_> = context
        .tokens
        .iter()
        .filter(|token| token.begin() < token.end() && span.contains(&token.begin()))
        .collect();
    let (Some(first), Some(last)) = (group.first(), group.last()) else {
        return false;
    };
    first.begin() == span.start
        && last.end() == span.end
        && group
            .windows(2)
            .all(|pair| pair[0].end() == pair[1].begin())
        && group.iter().all(|token| {
            !(token.is_grammatical() || matches!(token.word(), Word::Symbol | Word::Blank))
        })
}

/// The reasons to keep a literal or normalized first hit whole instead of the fragment the proposal puts first.
pub(super) fn whole_entry_protection(
    candidates: &[Candidate],
    order: &[usize],
    context: &Context,
) -> Vec<ContextFallback> {
    let mut reasons = Vec::new();
    let Some(&first) = order.first().filter(|&&first| first != 0) else {
        return reasons;
    };
    let (baseline, proposed) = (&candidates[0], &candidates[first]);
    let (span, inner) = (&baseline.span, &proposed.span);
    if !(span.start <= inner.start
        && inner.start < inner.end
        && inner.end <= span.end
        && span != inner)
    {
        return reasons;
    }
    let literal = baseline.literal();
    if literal
        && context
            .target()
            .is_some_and(|target| target.word() == Word::Suffix)
        && context
            .start
            .is_some_and(|start| span.start < start && start == inner.start)
        && literal_token_group(context, span)
    {
        reasons.push(ContextFallback::SuffixInsideLiteralWord);
    }
    if literal && baseline.has_form_of && literal_token_group(context, span) {
        reasons.push(ContextFallback::LiteralFormOfFragment);
    }
    if inner.start == span.start
        && baseline
            .canonical_normalization()
            .is_some_and(|key| proposed.canonical_normalization() == Some(key))
        && baseline.article == proposed.article
    {
        reasons.push(ContextFallback::SameArticleNormalization);
    }
    reasons
}
