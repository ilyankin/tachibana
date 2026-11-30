//! Conservative, analyzer-free preferences between already found source spans.

use crate::{
    JapaneseLookupHit, Utf8Offset, Utf8Span,
    storage::filter::{FxHashMap, FxHashSet},
};

fn particle(text: &str) -> bool {
    matches!(
        text,
        "は" | "が" | "を" | "に" | "と" | "で" | "も" | "へ" | "の"
    )
}

pub(crate) fn penalties<'a>(
    text: &str,
    tap: Utf8Offset,
    hits: impl Iterator<Item = &'a JapaneseLookupHit>,
) -> FxHashSet<(Utf8Offset, Utf8Offset)> {
    // A literal expression protects its entire span, including readings of other articles.
    let mut spans: FxHashMap<Utf8Span, (bool, bool)> = FxHashMap::default();
    for hit in hits {
        let flags = spans.entry(hit.span).or_default();
        flags.0 |= hit.transformations.is_empty()
            && hit.normalizations.iter().all(|step| {
                matches!(
                    step.rule,
                    crate::NormalizationRule::HalfwidthKatakana
                        | crate::NormalizationRule::CombiningVoicing
                        | crate::NormalizationRule::Nfkc
                        | crate::NormalizationRule::FullwidthAlphanumeric
                        | crate::NormalizationRule::KanjiVariant
                        | crate::NormalizationRule::KanjiNumeral
                        | crate::NormalizationRule::MiddleDot
                        | crate::NormalizationRule::IterationMarks
                )
            })
            && (hit.hit.term == text[hit.span.range()]
                || hit
                    .normalizations
                    .last()
                    .is_some_and(|step| step.to == hit.hit.term));
        flags.1 |= !hit.transformations.is_empty();
    }
    let mut penalties = FxHashSet::default();
    for (&span, &(literal, inflected)) in &spans {
        if literal {
            continue;
        }
        let start = span.start().get();
        let end = span.end().get();
        let tap = tap.get();
        if start < tap
            && particle(&text[start..tap])
            && text[tap..end].chars().count() >= 2
            && Utf8Span::new(text, tap..end)
                .ok()
                .is_some_and(|other| spans.contains_key(&other))
        {
            penalties.insert((span.start(), span.end()));
        }
        // A grammatical tail is only a weak clue for an orthographic match. Never
        // split a deinflected predicate: -ても and similar tails belong to its chain.
        if start == tap
            && !inflected
            && text[start..end]
                .char_indices()
                .next_back()
                .is_some_and(|(last, _)| {
                    let split = start + last;
                    particle(&text[split..end])
                        && text[start..split].chars().count() >= 2
                        && Utf8Span::new(text, start..split)
                            .ok()
                            .is_some_and(|other| spans.contains_key(&other))
                })
        {
            penalties.insert((span.start(), span.end()));
        }
    }
    penalties
}
