//! Choose the primary path within a word before ruby adjusts its display bounds.
use super::WordGroup;
use crate::{Analysis, Inflection, Utf8Offset};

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
    // With an explicit object, carrying it away is a competing interpretation.
    // Require a dictionary path spanning the object and the first predicate.
    if let Some(marker) = boundary.object_marker
        && !groups.iter().any(|g| {
            g.term.ends_with(&verb.lemma)
                && g.hits.iter().any(|h| {
                    h.span.start() < marker && h.span.end() == end && h.normalizations.is_empty()
                })
        })
    {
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
