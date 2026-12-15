//! Bounded recovery and companion probes on the original session.
use super::{LEMMA_LOOKUP_HITS, Selection, WordGroup, grammar, grouped};
use crate::{
    Analysis, AnalyzedToken, Error, JapaneseLookupHit, LimitReason, MatchOrigin, Utf8Span,
    diagnostics::{Reason, Stage, TraceEvent, group_ids},
};

impl Selection<'_> {
    pub(super) fn recover(
        &mut self,
        term: &str,
        preferred: &str,
        span: Utf8Span,
        origin: MatchOrigin,
    ) -> Result<Vec<WordGroup>, Error> {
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
        Ok(groups)
    }

    pub(super) fn recover_word(
        &mut self,
        token: &AnalyzedToken,
        span: Utf8Span,
    ) -> Result<Vec<WordGroup>, Error> {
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
            let words = self.recover(term, &reading, span, origin)?;
            if !words.is_empty() {
                return Ok(words);
            }
        }
        Ok(vec![])
    }

    // Only restore a single literal component when no analyzer unit or recovered word survives.
    pub(super) fn name_fallback(
        &self,
        groups: &[WordGroup],
        token: &AnalyzedToken,
        analysis: &Analysis,
        text: &str,
    ) -> Result<Option<(Utf8Span, String, String)>, Error> {
        for group in groups {
            let mut parts = analysis
                .units()
                .iter()
                .filter(|u| u.parent == token.span)
                .flat_map(|u| &u.tokens)
                .peekable();
            let boundary = if parts.peek().is_some() {
                parts.find_map(|part| grammar::name_boundary(group, part, text))
            } else {
                grammar::name_boundary(group, token, text)
            };
            match boundary {
                None => continue,
                Some(grammar::NameBoundary::Companion(other)) => {
                    self.cancel.check()?;
                    if self.session.lookup_headword(other, 1)?.hits.is_empty() {
                        continue;
                    }
                }
                Some(grammar::NameBoundary::Hyphen) => {}
            }
            return Ok(Some((
                group.span,
                group.term.clone(),
                group.reading.clone(),
            )));
        }
        Ok(None)
    }
}
