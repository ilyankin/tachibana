//! Reader selection over native hits, before any article bodies are loaded.
use crate::{
    Analysis, AnalyzedToken, CancellationToken, CandidateSet, ContextMode, ContextPromotion, Error,
    JapaneseLookupHit, JapaneseLookupOptions, JapaneseLookupResults, LimitReason, LookupSession,
    MatchOrigin, OwnedResolution, Utf8Offset, Utf8Span,
    diagnostics::{GroupTrace, Reason, Stage, Trace, TraceEvent, group_ids},
    language::ruby,
    query::{AnalysisEvent, PreparedAnalysis, ReaderContext},
};

pub(crate) mod grammar;

pub(crate) const LEMMA_LOOKUP_HITS: u32 = 64;

pub(crate) struct TapInput<'a> {
    pub(crate) text: &'a str,
    pub(crate) position: Utf8Offset,
    pub(crate) prepared: Option<&'a PreparedAnalysis>,
    pub(crate) ruby: &'a [(Utf8Span, &'a str)],
    pub(crate) mode: ContextMode,
    pub(crate) cancel: &'a CancellationToken,
}

impl<'a> TapInput<'a> {
    pub(crate) fn retrieve(
        &self,
        session: &LookupSession,
        options: Option<&JapaneseLookupOptions>,
        observer: &mut dyn Observer,
    ) -> Result<
        (
            Vec<ruby::Ruby<'a>>,
            ReaderContext,
            JapaneseLookupResults,
            bool,
        ),
        Error,
    > {
        // Invalid tap positions take precedence over cancellation and ruby errors.
        let position = crate::TextPosition::from(self.position).to_utf8(self.text)?;
        self.cancel.check()?;
        let bases = self
            .ruby
            .iter()
            .map(|&(span, reading)| {
                let base = Utf8Span::new(self.text, span.range())?.range();
                Ok(ruby::Ruby { base, reading })
            })
            .collect::<Result<Vec<_>, Error>>()?;
        let (context, lookup, filter_particles) = session.reader_candidates(
            self.text,
            position,
            self.mode,
            self.cancel,
            self.prepared,
            options,
            observer,
        )?;
        observer.hits(&lookup.hits);
        self.cancel.check()?;
        Ok((bases, context, lookup, filter_particles))
    }
}

/// Stage views borrow the live data. The ordinary path stores no trace.
pub(crate) trait Observer {
    fn trace(&mut self) -> Option<&mut Trace> {
        None
    }
    fn analysis(&mut self, _event: AnalysisEvent) {}
    fn hits(&mut self, _hits: &[JapaneseLookupHit]) {}
    fn groups(&mut self, _groups: &[Group]) {}
    fn recovery(&mut self, _groups: &[Group]) {}
}
impl Observer for () {}

pub(crate) struct Group {
    pub(crate) term: String,
    pub(crate) reading: String,
    pub(crate) span: Utf8Span,
    pub(crate) hits: Vec<JapaneseLookupHit>,
    pub(crate) origin: MatchOrigin,
    pub(crate) trace: Option<GroupTrace>,
}

/// Preserve first appearance and the order of every hit, including repeated spans of a row.
pub(crate) fn group_hits<H>(hits: Vec<H>, key: fn(&H) -> (&str, &str)) -> Vec<Vec<H>> {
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

fn grouped(hits: Vec<JapaneseLookupHit>, origin: MatchOrigin) -> Vec<Group> {
    group_hits(hits, |h| (&h.hit.term, &h.hit.reading))
        .into_iter()
        .map(|hits| Group {
            term: hits[0].hit.term.clone(),
            reading: hits[0].hit.reading.clone(),
            span: hits[0].span,
            hits,
            origin,
            trace: None,
        })
        .collect()
}

fn apply_ruby(
    groups: Vec<Group>,
    text: &str,
    bases: &[ruby::Ruby<'_>],
    observer: &mut dyn Observer,
) -> Result<Vec<Group>, Error> {
    if bases.is_empty() {
        return Ok(groups);
    }
    let before = observer.trace().map(|_| group_ids(&groups));
    let groups = ruby::order(groups, |word| {
        let first = &word.hits[0];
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

fn retain_groups(
    groups: &mut Vec<Group>,
    observer: &mut dyn Observer,
    reason: Reason,
    mut keep: impl FnMut(&Group) -> bool,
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

/// Keep the same operation scope across the initial lookup and any exact headword probes.
struct Selection<'a> {
    session: &'a LookupSession,
    cancel: &'a CancellationToken,
    observer: &'a mut dyn Observer,
    limits: Vec<LimitReason>,
}

impl Selection<'_> {
    fn filter_auxiliary(&mut self, groups: &mut Vec<Group>, lemma: &str) -> Result<(), Error> {
        let refs: Vec<_> = groups
            .iter()
            .filter(|g| g.term == lemma)
            .flat_map(|g| g.hits.iter().map(|h| h.hit.entry.clone()))
            .collect();
        let headers = self.session.entry_headers(&refs, self.cancel)?;
        for group in groups.iter_mut().filter(|g| g.term == lemma) {
            let trace = self.observer.trace();
            if let Some(trace) = trace {
                let evidence = group.trace.as_mut().expect("observed group");
                let mut index = 0;
                group.hits.retain(|hit| {
                    let allowed = grammar::allows_auxiliary(&headers[&hit.hit.entry]);
                    if allowed {
                        index += 1;
                    } else {
                        let mut event = TraceEvent::new(
                            Stage::Filtering,
                            Reason::RejectedAuxiliaryPartOfSpeech,
                        );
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
        Ok(())
    }

    fn recover(
        &mut self,
        term: &str,
        preferred: &str,
        span: Utf8Span,
        origin: MatchOrigin,
    ) -> Result<Vec<Group>, Error> {
        self.cancel.check()?;
        let probe = self.observer.trace().map(|trace| {
            let mut event = TraceEvent::new(Stage::Recovery, Reason::RecoveryProbe(origin));
            event.parents.extend(trace.token);
            event.new_span = Some(span);
            event.term = Some(term.to_owned());
            trace.create(event)
        });
        let lookup = self.session.lookup_headword(term, LEMMA_LOOKUP_HITS)?;
        self.cancel.check()?;
        if lookup.truncated && !self.limits.contains(&LimitReason::LemmaHits) {
            self.limits.push(LimitReason::LemmaHits);
        }
        if lookup.truncated
            && let Some(trace) = self.observer.trace()
        {
            let mut event = TraceEvent::new(Stage::Recovery, Reason::Limit(LimitReason::LemmaHits));
            event.candidate = probe;
            event.new_span = Some(span);
            trace.push(event);
        }
        let hits: Vec<_> = lookup
            .hits
            .into_iter()
            .map(|hit| JapaneseLookupHit {
                hit,
                span,
                normalizations: vec![],
                transformations: vec![],
                form_of: vec![],
            })
            .collect();
        if let (Some(trace), Some(probe)) = (self.observer.trace(), probe) {
            trace.recovered(&hits, origin, probe);
        }
        let mut groups = grouped(hits, origin);
        let before = self.observer.trace().map(|trace| {
            trace.match_ids(&mut groups);
            group_ids(&groups)
        });
        groups.sort_by_key(|g| g.reading != preferred);
        if let (Some(trace), Some(before)) = (self.observer.trace(), before) {
            trace.group_order(&before, &groups, Stage::Recovery, Reason::RecoveryReading);
        }
        self.observer.recovery(&groups);
        if origin == MatchOrigin::AuxiliaryLemma {
            self.filter_auxiliary(&mut groups, term)?;
        }
        Ok(groups)
    }

    fn recover_word(&mut self, token: &AnalyzedToken) -> Result<Vec<Group>, Error> {
        let reading = grammar::form_reading(token);
        for (term, origin) in [
            (&token.normalized, MatchOrigin::Normalized),
            (&token.lemma, MatchOrigin::Lemma),
        ] {
            if term.is_empty()
                || *term == token.surface
                || (origin == MatchOrigin::Lemma && *term == token.normalized)
            {
                continue;
            }
            let words = self.recover(term, &reading, token.span, origin)?;
            if !words.is_empty() {
                return Ok(words);
            }
        }
        Ok(vec![])
    }

    fn select(
        &mut self,
        mut groups: Vec<Group>,
        text: &str,
        token: &AnalyzedToken,
        analysis: &Analysis,
        expression_first: bool,
        filter_particles: bool,
    ) -> Result<Vec<Group>, Error> {
        let polite = filter_particles && !expression_first && token.is_polite_stem();
        if polite {
            self.filter_auxiliary(&mut groups, &token.lemma)?;
        }
        if token.is_closed_class() {
            retain_groups(
                &mut groups,
                self.observer,
                Reason::RejectedInflectedClosedClass,
                |g| g.hits.iter().any(|h| h.transformations.is_empty()),
            );
        }
        if !polite
            && !groups
                .iter()
                .any(|g| g.span.start() <= token.span.start() && g.span.end() >= token.span.end())
        {
            // Keep fragments only when a finer split identifies exactly this unit.
            retain_groups(
                &mut groups,
                self.observer,
                Reason::RejectedTokenFragment,
                |g| {
                    analysis
                        .units()
                        .iter()
                        .filter(|u| u.parent == token.span)
                        .any(|u| u.tokens.iter().any(|part| part.span == g.span))
                },
            );
            let own = self.recover_word(token)?;
            self.prepend(&mut groups, own, Reason::RecoveredWordFirst);
        }
        if filter_particles && token.is_grammatical() {
            let before = self.observer.trace().map(|_| group_ids(&groups));
            let demoted = grammar::filter_particle_homophones(
                &mut groups,
                text,
                token,
                analysis.tokens(),
                expression_first,
                |rank, group| {
                    if let Some(trace) = self.observer.trace() {
                        let mut event = trace.group_event(
                            group,
                            Stage::Filtering,
                            Reason::RejectedParticleHomophone,
                        );
                        event.parents.extend(trace.token);
                        event.old_rank = Some(rank);
                        trace.push(event);
                    }
                },
            );
            if demoted && let (Some(trace), Some(before)) = (self.observer.trace(), before) {
                trace.group_order(
                    &before,
                    &groups,
                    Stage::Filtering,
                    Reason::DemotedParticleHomophone,
                );
            }
            if polite {
                if let Some(index) = groups
                    .iter()
                    .position(|g| g.term == token.lemma && g.span == token.span)
                {
                    let before = self.observer.trace().map(|_| group_ids(&groups));
                    groups[..=index].rotate_right(1);
                    if let (Some(trace), Some(before)) = (self.observer.trace(), before) {
                        trace.group_order(
                            &before,
                            &groups,
                            Stage::Recovery,
                            Reason::PreferredAuxiliary,
                        );
                    }
                } else {
                    let own = self.recover(
                        &token.lemma,
                        &token.lemma,
                        token.span,
                        MatchOrigin::AuxiliaryLemma,
                    )?;
                    self.prepend(&mut groups, own, Reason::PreferredAuxiliary);
                }
            }
        }
        Ok(groups)
    }

    fn prepend(&mut self, groups: &mut Vec<Group>, mut own: Vec<Group>, reason: Reason) {
        let before = self.observer.trace().map(|_| group_ids(groups));
        own.append(groups);
        *groups = own;
        if let (Some(trace), Some(before)) = (self.observer.trace(), before) {
            trace.group_order(&before, groups, Stage::Recovery, reason);
        }
    }
}

pub(crate) fn resolve_tap(
    session: &LookupSession,
    input: TapInput<'_>,
    options: Option<&JapaneseLookupOptions>,
    observer: &mut dyn Observer,
) -> Result<OwnedResolution, Error> {
    let (bases, context, lookup, filter_particles) = input.retrieve(session, options, observer)?;
    let TapInput {
        text,
        position,
        cancel,
        ..
    } = input;
    let mut groups = grouped(lookup.hits, MatchOrigin::Direct);
    if let Some(trace) = observer.trace() {
        trace.match_ids(&mut groups);
    }
    let mut groups = apply_ruby(groups, text, &bases, observer)?;
    observer.groups(&groups);
    cancel.check()?;
    let expression_first = lookup.context.as_ref().is_some_and(|ranking| {
        ranking
            .promotions
            .contains(&ContextPromotion::DictionaryExpressionAtStart)
    });
    let mut selection = Selection {
        session,
        cancel,
        observer,
        limits: lookup
            .limits_reached
            .into_iter()
            .map(LimitReason::Lookup)
            .collect(),
    };
    let analysis = context.analysis();
    let token = analysis
        .and_then(|a| a.token_at(position))
        .filter(|t| t.has_word());
    if let (Some(trace), Some(token)) = (selection.observer.trace(), token) {
        let mut event = TraceEvent::new(Stage::Analysis, Reason::TappedToken);
        event.new_span = Some(token.span);
        event.term = Some(token.surface.clone());
        trace.token = Some(trace.create(event));
    }
    if let (Some(analysis), Some(token)) = (analysis, token)
        && !token.oov
    {
        groups = selection.select(
            groups,
            text,
            token,
            analysis,
            expression_first,
            filter_particles,
        )?;
    }
    cancel.check()?;
    let result = OwnedResolution::from_groups(
        groups,
        token.cloned(),
        context.status(),
        lookup.context,
        selection.limits,
        session,
        selection.observer,
    );
    cancel.check()?;
    Ok(result)
}

pub(crate) fn resolve_text(
    session: &LookupSession,
    candidates: CandidateSet,
    observer: &mut dyn Observer,
) -> OwnedResolution {
    let mut groups = grouped(candidates.hits, MatchOrigin::Direct);
    if let Some(trace) = observer.trace() {
        trace.match_ids(&mut groups);
    }
    observer.groups(&groups);
    OwnedResolution::from_groups(
        groups,
        None,
        candidates.status,
        None,
        candidates.limits,
        session,
        observer,
    )
}

#[cfg(all(test, feature = "import", not(target_family = "wasm")))]
mod reader_resolution;
