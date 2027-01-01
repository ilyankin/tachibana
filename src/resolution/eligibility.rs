//! Evaluate eligibility before recovery and retain failure provenance.
use super::{Observer, WordGroup, grammar};
use crate::{
    Analysis, AnalyzedToken, EntryRef, Utf8Span,
    diagnostics::{Reason, Stage, TraceEvent, group_ids},
    installation::EntryHeader,
};

pub(super) fn retain_groups(
    groups: &mut Vec<WordGroup>,
    observer: &mut dyn Observer,
    reason: Reason,
    mut keep: impl FnMut(&WordGroup) -> bool,
) {
    let mut rank = 0;
    groups.retain(|group| {
        let retained = keep(group);
        if !retained && let Some(trace) = observer.trace() {
            let mut event = trace.group_event(group, Stage::Filtering, reason);
            event.parents.extend(trace.token);
            event.old_rank = Some(rank);
            trace.push(event);
        }
        rank += 1;
        retained
    });
}

pub(super) fn supports_fragment(
    g: &WordGroup,
    token: &AnalyzedToken,
    analysis: &Analysis,
    text: &str,
) -> bool {
    g.leading.confirmed_noun
        || grammar::crossing_volitional(g, token)
        || grammar::crossing_noun(g, token, analysis.tokens(), text)
        || analysis
            .units()
            .iter()
            .filter(|u| u.parent == token.span)
            .any(|u| grammar::matches_unit(g, token, &u.tokens, text))
}

pub(super) fn filter_auxiliary(
    groups: &mut Vec<WordGroup>,
    lemma: &str,
    headers: &std::collections::HashMap<EntryRef, EntryHeader>,
    observer: &mut dyn Observer,
) {
    for group in groups.iter_mut().filter(|g| g.term == lemma) {
        let trace = observer.trace();
        if let Some(trace) = trace {
            let evidence = group.trace.as_mut().expect("observed group");
            let mut index = 0;
            group.hits.retain(|hit| {
                let allowed = grammar::allows_auxiliary(&headers[&hit.hit.entry]);
                if allowed {
                    index += 1;
                } else {
                    let mut event =
                        TraceEvent::new(Stage::Filtering, Reason::RejectedAuxiliaryPartOfSpeech);
                    event.candidate = Some(evidence.hits.remove(index));
                    event.parents.push(evidence.id);
                    event.parents.extend(trace.token);
                    event.entries.push(hit.hit.entry.clone());
                    event.old_span = Some(hit.span);
                    event.term = Some(hit.hit.term.clone());
                    trace.push(event);
                }
                allowed
            });
        } else {
            group
                .hits
                .retain(|hit| grammar::allows_auxiliary(&headers[&hit.hit.entry]));
        }
    }
    groups.retain(|group| !group.hits.is_empty());
}

pub(super) fn filter_closed_class(
    groups: &mut Vec<WordGroup>,
    token: &AnalyzedToken,
    text: &str,
    observer: &mut dyn Observer,
) {
    if token.is_closed_class() {
        retain_groups(
            groups,
            observer,
            Reason::RejectedInflectedClosedClass,
            |g| {
                g.hits.iter().any(|h| h.transformations.is_empty())
                    || grammar::bare_imperative(g, token, text)
                    || grammar::crossing_volitional(g, token)
                    || g.torn_predicate
            },
        );
    }
}

pub(super) fn expression_first(groups: &[WordGroup]) -> bool {
    groups.first().is_some_and(|g| g.leading.expression)
}

pub(super) fn filter_particles(
    groups: &mut Vec<WordGroup>,
    token: &AnalyzedToken,
    analysis: &Analysis,
    text: &str,
    observer: &mut dyn Observer,
) {
    let before = observer.trace().map(|_| group_ids(groups));
    let expression_first = expression_first(groups);
    let demoted = grammar::filter_particle_homophones(
        groups,
        text,
        token,
        analysis.tokens(),
        expression_first,
        |rank, group| {
            if let Some(trace) = observer.trace() {
                let mut event =
                    trace.group_event(group, Stage::Filtering, Reason::RejectedParticleHomophone);
                event.parents.extend(trace.token);
                event.old_rank = Some(rank);
                trace.push(event);
            }
        },
    );
    if demoted && let (Some(trace), Some(before)) = (observer.trace(), before) {
        trace.group_order(
            &before,
            groups,
            Stage::Filtering,
            Reason::DemotedParticleHomophone,
        );
    }
}

/// Decide which evidence is missing without querying the dictionary.
pub(super) enum Probe {
    Word,
    Reading(String),
    None,
}

pub(super) fn probe(
    groups: &[WordGroup],
    token: &AnalyzedToken,
    ending: Option<&AnalyzedToken>,
    span: Utf8Span,
    polite: bool,
) -> Probe {
    if !polite
        && !groups.iter().any(|g| {
            crate::context::alignment::SpanAlignment::new(g.span.range(), token.span).covers_token()
        })
    {
        return Probe::Word;
    }
    // A conjugation rule can be present on only one reading of a lemma.
    if ending.is_some_and(|next| matches!(next.surface.as_str(), "て" | "た"))
        && let Some(reading) = grammar::godan_sokuon_reading(token)
        && groups
            .first()
            .is_some_and(|g| g.term == token.lemma && g.span == span)
        && !groups
            .iter()
            .any(|g| g.term == token.lemma && g.reading == reading)
    {
        return Probe::Reading(reading);
    }
    Probe::None
}
