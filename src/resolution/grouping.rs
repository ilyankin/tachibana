//! Group paths by dictionary word and order words using ruby evidence.
use super::Observer;
use crate::{
    Error, JapaneseLookupHit, MatchOrigin, Utf8Span,
    diagnostics::{GroupTrace, Reason, Stage, group_ids},
    language::ruby,
};

pub(crate) struct WordGroup {
    pub(super) leading: crate::context::LeadingEvidence,
    pub(crate) term: String,
    pub(crate) reading: String,
    pub(crate) span: Utf8Span,
    pub(crate) hits: Vec<JapaneseLookupHit>,
    pub(crate) origin: MatchOrigin,
    pub(crate) trace: Option<GroupTrace>,
    pub(crate) preferred_articles: Vec<crate::EntryRef>,
    /// A predicate whose first kana the analyzer took for the particle か.
    pub(super) torn_predicate: bool,
}

impl WordGroup {
    /// The first retained hit supplies the primary evidence. Ruby only changes the display span.
    pub(crate) fn paths(&self) -> &[JapaneseLookupHit] {
        &self.hits
    }
}

/// Preserve first appearance and the order of every hit, including repeated spans of a row.
fn group_hits<H>(hits: Vec<H>, key: fn(&H) -> (&str, &str)) -> Vec<Vec<H>> {
    let mut groups: Vec<Vec<H>> = Vec::new();
    for hit in hits {
        let id = key(&hit);
        if let Some(group) = groups.iter_mut().find(|group| key(&group[0]) == id) {
            group.push(hit);
        } else {
            groups.push(vec![hit]);
        }
    }
    groups
}

pub(super) fn grouped(hits: Vec<JapaneseLookupHit>, origin: MatchOrigin) -> Vec<WordGroup> {
    group_hits(hits, |h| (&h.hit.term, &h.hit.reading))
        .into_iter()
        .map(|hits| WordGroup {
            leading: Default::default(),
            term: hits[0].hit.term.clone(),
            reading: hits[0].hit.reading.clone(),
            span: hits[0].span,
            hits,
            origin,
            trace: None,
            preferred_articles: Vec::new(),
            torn_predicate: false,
        })
        .collect()
}

pub(super) fn apply_ruby(
    groups: Vec<WordGroup>,
    text: &str,
    bases: &[ruby::Ruby<'_>],
    observer: &mut dyn Observer,
) -> Result<Vec<WordGroup>, Error> {
    if bases.is_empty() {
        return Ok(groups);
    }
    let before = observer.trace().map(|_| group_ids(&groups));
    let groups = ruby::order(groups, |word| {
        let first = &word.paths()[0];
        let inflected = !first.normalizations.is_empty() || !first.transformations.is_empty();
        let previous = word.span;
        let agreement = ruby::agreement(text, word.span.range(), &word.reading, inflected, bases);
        if let ruby::Agreement::Agrees { end } = agreement {
            word.span = Utf8Span::new(text, word.span.start().get()..end)?;
        }
        if let Some(trace) = observer.trace() {
            let reason = match agreement {
                ruby::Agreement::Agrees { .. } => Some(Reason::RubyConfirmed),
                ruby::Agreement::Contradicts => Some(Reason::RubyContradicted),
                ruby::Agreement::Unknown => None,
            };
            if let Some(reason) = reason {
                let mut event = trace.group_event(word, Stage::Ruby, reason);
                event.old_span = Some(previous);
                event.new_span = Some(word.span);
                trace.push(event);
            }
        }
        Ok::<_, Error>(agreement)
    })?;
    if let (Some(trace), Some(before)) = (observer.trace(), before) {
        trace.group_order(&before, &groups, Stage::Ruby, Reason::RubyReordered);
    }
    Ok(groups)
}
