//! Reader selection over native hits, before any article bodies are loaded.
use crate::{
    Analysis, AnalyzedToken, CancellationToken, CandidateSet, ContextMode, Error,
    JapaneseLookupOptions, LimitReason, LookupSession, MatchOrigin, OwnedResolution, Utf8Offset,
    Utf8Span,
    diagnostics::{Observer, Reason, Stage, TraceEvent, group_ids},
    japanese_lookup::RankedLookup,
    language::ruby,
    query::{PreparedAnalysis, ReaderContext},
};

mod display;
mod eligibility;
pub(crate) mod grammar;
mod grouping;
mod recovery;

use eligibility::{retain_groups, supports_fragment};
pub(crate) use grouping::WordGroup;
use grouping::{apply_ruby, grouped};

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
    ) -> Result<(Vec<ruby::Ruby<'a>>, ReaderContext, RankedLookup, bool), Error> {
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
        observer.hits(&lookup.result.hits);
        self.cancel.check()?;
        Ok((bases, context, lookup, filter_particles))
    }
}

/// Keep the same operation scope across the initial lookup and any exact headword probes.
struct Selection<'a> {
    session: &'a LookupSession,
    cancel: &'a CancellationToken,
    observer: &'a mut dyn Observer,
    limits: Vec<LimitReason>,
}

impl Selection<'_> {
    fn filter_auxiliary(&mut self, groups: &mut Vec<WordGroup>, lemma: &str) -> Result<(), Error> {
        let refs: Vec<_> = groups
            .iter()
            .filter(|g| g.term == lemma)
            .flat_map(|g| g.hits.iter().map(|h| h.hit.entry.clone()))
            .collect();
        let headers = self.session.entry_headers(&refs, self.cancel)?;
        eligibility::filter_auxiliary(groups, lemma, &headers, self.observer);
        Ok(())
    }

    fn prefer_auxiliary(
        &mut self,
        groups: &mut Vec<WordGroup>,
        token: &AnalyzedToken,
    ) -> Result<(), Error> {
        if let Some(index) = groups
            .iter()
            .position(|g| g.term == token.lemma && g.span == token.span)
        {
            let before = self.observer.trace().map(|_| group_ids(groups));
            groups[..=index].rotate_right(1);
            if let (Some(trace), Some(before)) = (self.observer.trace(), before) {
                trace.group_order(&before, groups, Stage::Recovery, Reason::PreferredAuxiliary);
            }
        } else {
            let mut own = self.recover(
                &token.lemma,
                &token.lemma,
                token.span,
                MatchOrigin::AuxiliaryLemma,
            )?;
            self.filter_auxiliary(&mut own, &token.lemma)?;
            self.prepend(groups, own, Reason::PreferredAuxiliary);
        }
        Ok(())
    }

    fn prefer_articles(
        &self,
        groups: &mut [WordGroup],
        token: &AnalyzedToken,
        analysis: &Analysis,
    ) -> Result<(), Error> {
        if token.follows_te_as_auxiliary(analysis.tokens()) {
            for group in groups.iter_mut().filter(|g| {
                g.span.start() == token.span.start()
                    && g.span.end() >= token.span.end()
                    && (g.term == token.lemma || g.term == token.normalized)
                    && g.hits
                        .iter()
                        .skip(1)
                        .any(|h| h.hit.entry != g.hits[0].hit.entry)
            }) {
                let refs: Vec<_> = group.hits.iter().map(|h| h.hit.entry.clone()).collect();
                let headers = self.session.entry_headers(&refs, self.cancel)?;
                group.preferred_articles = refs
                    .into_iter()
                    .filter(|entry| grammar::explicit_auxiliary_verb(&headers[entry]))
                    .collect();
            }
        }
        Ok(())
    }

    /// An inflected path is a predicate. A dictionary form (かう, かつ) can also be a noun, so its entry decides.
    fn mark_torn_predicates(
        &self,
        groups: &mut [WordGroup],
        token: &AnalyzedToken,
        analysis: &Analysis,
    ) -> Result<(), Error> {
        if !grammar::cannot_ask(token, analysis.tokens()) {
            return Ok(());
        }
        for group in groups {
            let path = &group.hits[0];
            if !grammar::is_torn_path(path, token, analysis.tokens()) {
                continue;
            }
            group.torn_predicate = !path.transformations.is_empty() || {
                let refs: Vec<_> = group.hits.iter().map(|h| h.hit.entry.clone()).collect();
                let headers = self.session.entry_headers(&refs, self.cancel)?;
                headers.values().any(grammar::is_verb_entry)
            };
        }
        Ok(())
    }

    fn select(
        &mut self,
        mut groups: Vec<WordGroup>,
        text: &str,
        token: &AnalyzedToken,
        analysis: &Analysis,
        filter_particles: bool,
    ) -> Result<Vec<WordGroup>, Error> {
        let polite =
            filter_particles && !eligibility::expression_first(&groups) && token.is_polite_stem();
        if polite {
            self.filter_auxiliary(&mut groups, &token.lemma)?;
        }
        self.mark_torn_predicates(&mut groups, token, analysis)?;
        eligibility::filter_closed_class(&mut groups, token, text, self.observer);
        let ending = token.attached_verb_ending(analysis.tokens());
        let recovery_span = match ending {
            Some(next) => Utf8Span::new(text, token.span.start().get()..next.span.end().get())?,
            None => token.span,
        };
        match eligibility::probe(&groups, token, ending, recovery_span, polite) {
            eligibility::Probe::Word => {
                let supported = |g: &WordGroup| supports_fragment(g, token, analysis, text);
                let own = self.recover_word(token, recovery_span)?;
                let fallback = if token.is_proper_noun()
                    && !token.oov
                    && own.is_empty()
                    && !groups.iter().any(supported)
                {
                    self.name_fallback(&groups, token, analysis, text)?
                } else {
                    None
                };
                retain_groups(
                    &mut groups,
                    self.observer,
                    Reason::RejectedTokenFragment,
                    |g| {
                        supported(g)
                            || fallback.as_ref().is_some_and(|(span, term, reading)| {
                                g.span == *span && g.term == *term && g.reading == *reading
                            })
                    },
                );
                self.prepend(&mut groups, own, Reason::RecoveredWordFirst);
            }
            eligibility::Probe::Reading(reading) => {
                let mut own =
                    self.recover(&token.lemma, &reading, recovery_span, MatchOrigin::Lemma)?;
                own.retain(|g| g.reading == reading);
                self.prepend(&mut groups, own, Reason::RecoveredWordFirst);
            }
            eligibility::Probe::None => {}
        }
        if filter_particles && token.is_grammatical() {
            eligibility::filter_particles(&mut groups, token, analysis, text, self.observer);
            if polite {
                self.prefer_auxiliary(&mut groups, token)?;
            }
        }
        self.prefer_articles(&mut groups, token, analysis)?;
        Ok(groups)
    }

    fn prepend(&mut self, groups: &mut Vec<WordGroup>, mut own: Vec<WordGroup>, reason: Reason) {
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
    let (
        bases,
        context,
        RankedLookup {
            result: lookup,
            leading,
        },
        filter_particles,
    ) = input.retrieve(session, options, observer)?;
    let TapInput {
        text,
        position,
        cancel,
        ..
    } = input;
    let mut groups = grouped(lookup.hits, MatchOrigin::Direct);
    if let Some(analysis) = context.analysis() {
        display::select_paths(&mut groups, analysis, position);
        display::select_torn_paths(&mut groups, analysis, position);
    }
    if let Some(first) = groups.first_mut() {
        first.leading = leading;
    }
    if let Some(trace) = observer.trace() {
        trace.match_ids(&mut groups);
    }
    let mut groups = apply_ruby(groups, text, &bases, observer)?;
    observer.groups(&groups);
    cancel.check()?;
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
        groups = selection.select(groups, text, token, analysis, filter_particles)?;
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
