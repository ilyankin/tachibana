//! Choose the primary path within a word before ruby adjusts its display bounds.
use super::{WordGroup, grammar};
use crate::{Analysis, Inflection, Utf8Offset};

/// A predicate that opens on a torn か (二枚+か+って+あげる) can carry several paths. Lead with the longest one, so that
/// homophones cover the same text and keep their order.
pub(super) fn select_torn_paths(
    groups: &mut [WordGroup],
    analysis: &Analysis,
    position: Utf8Offset,
) {
    let tokens = analysis.tokens();
    let Some(token) = analysis
        .token_at(position)
        .filter(|token| grammar::cannot_ask(token, tokens))
    else {
        return;
    };
    for group in groups {
        let Some((index, hit)) = group
            .hits
            .iter()
            .enumerate()
            .filter(|(_, hit)| grammar::is_torn_path(hit, token, tokens))
            .max_by_key(|&(index, hit)| (hit.span.end(), std::cmp::Reverse(index)))
        else {
            continue;
        };
        group.span = hit.span;
        group.hits[..=index].rotate_right(1);
    }
}

/// A negative potential of written motion modifying a noun can describe a trip
/// prevented by the preceding action. Keep directional evidence as an alternative.
/// Restrict the cut to a known verb under the tap and a matching path of the same entry.
pub(super) fn select_paths(groups: &mut [WordGroup], analysis: &Analysis, position: Utf8Offset) {
    let Some(verb) = analysis.token_at(position) else {
        return;
    };
    let Some(boundary) = crate::context::before_negative_motion(verb, analysis.tokens()) else {
        return;
    };
    let end = boundary.end;
    // Negation also allows directional motion. Require independent phrase evidence.
    if !groups.iter().any(|g| {
        g.term.ends_with(&verb.lemma)
            && g.hits.iter().any(|h| {
                h.span.start() < boundary.object_marker
                    && h.span.end() == end
                    && h.normalizations.is_empty()
            })
    }) {
        return;
    }
    for group in groups {
        let first = &group.hits[0];
        if first.span.start() != verb.span.start()
            || first.span.end() <= end
            || group.term != verb.lemma
        {
            continue;
        }
        let has = |form| first.transformations.iter().any(|s| s.inflection == form);
        if !has(Inflection::DirectionalAway)
            || !has(Inflection::Potential)
            || !has(Inflection::Negative)
        {
            continue;
        }
        if let Some(index) = group.hits.iter().position(|h| {
            h.hit.entry == first.hit.entry
                && h.span.start() == first.span.start()
                && h.span.end() == end
        }) {
            group.hits[..=index].rotate_right(1);
            group.span = group.hits[0].span;
        }
    }
}
