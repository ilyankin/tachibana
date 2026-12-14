//! Reader selection over native hits, before any article bodies are loaded.
use crate::{
    Analysis, AnalyzedToken, CancellationToken, CandidateSet, ContextMode, ContextPromotion, Error,
    JapaneseLookupHit, JapaneseLookupResults, LimitReason, LookupSession, MatchOrigin,
    OwnedResolution, Utf8Offset, Utf8Span,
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
        observer: &mut dyn Observer,
    ) -> Result<(Vec<ruby::Ruby<'a>>, ReaderContext, JapaneseLookupResults), Error> {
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
        let (context, lookup) = session.reader_candidates(
            self.text,
            position,
            self.mode,
            self.cancel,
            self.prepared,
            &mut |event| observer.analysis(event),
        )?;
        observer.hits(&lookup.hits);
        self.cancel.check()?;
        Ok((bases, context, lookup))
    }
}

/// Stage views borrow the live data. The ordinary path stores no trace.
pub(crate) trait Observer {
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
        })
        .collect()
}

fn apply_ruby(
    groups: Vec<Group>,
    text: &str,
    bases: &[ruby::Ruby<'_>],
) -> Result<Vec<Group>, Error> {
    if bases.is_empty() {
        return Ok(groups);
    }
    ruby::order(groups, |word| {
        let first = &word.hits[0];
        let inflected = !first.normalizations.is_empty() || !first.transformations.is_empty();
        let agreement = ruby::agreement(text, word.span.range(), &word.reading, inflected, bases);
        if let ruby::Agreement::Agrees { end } = agreement {
            word.span = Utf8Span::new(text, word.span.start().get()..end)?;
        }
        Ok(agreement)
    })
}

/// Keep the same operation scope across the initial lookup and any exact headword probes.
struct Selection<'a> {
    session: &'a LookupSession,
    cancel: &'a CancellationToken,
    observer: &'a mut dyn Observer,
    limits: Vec<LimitReason>,
}

impl Selection<'_> {
    fn filter_auxiliary(&self, groups: &mut Vec<Group>, lemma: &str) -> Result<(), Error> {
        let refs: Vec<_> = groups
            .iter()
            .filter(|g| g.term == lemma)
            .flat_map(|g| g.hits.iter().map(|h| h.hit.entry.clone()))
            .collect();
        let headers = self.session.entry_headers(&refs, self.cancel)?;
        for group in groups.iter_mut().filter(|g| g.term == lemma) {
            group
                .hits
                .retain(|h| grammar::allows_auxiliary(&headers[&h.hit.entry]));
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
        let lookup = self.session.lookup_headword(term, LEMMA_LOOKUP_HITS)?;
        self.cancel.check()?;
        if lookup.truncated && !self.limits.contains(&LimitReason::LemmaHits) {
            self.limits.push(LimitReason::LemmaHits);
        }
        let hits = lookup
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
        let mut groups = grouped(hits, origin);
        groups.sort_by_key(|g| g.reading != preferred);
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
    ) -> Result<Vec<Group>, Error> {
        let polite = !expression_first && token.is_polite_stem();
        if polite {
            self.filter_auxiliary(&mut groups, &token.lemma)?;
        }
        if token.is_closed_class() {
            groups.retain(|g| g.hits.iter().any(|h| h.transformations.is_empty()));
        }
        if !polite
            && !groups
                .iter()
                .any(|g| g.span.start() <= token.span.start() && g.span.end() >= token.span.end())
        {
            // Keep fragments only when a finer split identifies exactly this unit.
            groups.retain(|g| {
                analysis
                    .units()
                    .iter()
                    .filter(|u| u.parent == token.span)
                    .any(|u| u.tokens.iter().any(|part| part.span == g.span))
            });
            let mut own = self.recover_word(token)?;
            own.append(&mut groups);
            groups = own;
        }
        if token.is_grammatical() {
            grammar::drop_particle_homophones(
                &mut groups,
                text,
                token,
                analysis.tokens(),
                expression_first,
            );
            if polite {
                if let Some(index) = groups
                    .iter()
                    .position(|g| g.term == token.lemma && g.span == token.span)
                {
                    groups[..=index].rotate_right(1);
                } else {
                    let mut own = self.recover(
                        &token.lemma,
                        &token.lemma,
                        token.span,
                        MatchOrigin::AuxiliaryLemma,
                    )?;
                    own.append(&mut groups);
                    groups = own;
                }
            }
        }
        Ok(groups)
    }
}

pub(crate) fn resolve_tap(
    session: &LookupSession,
    input: TapInput<'_>,
    observer: &mut dyn Observer,
) -> Result<OwnedResolution, Error> {
    let (bases, context, lookup) = input.retrieve(session, observer)?;
    let TapInput {
        text,
        position,
        cancel,
        ..
    } = input;
    let mut groups = apply_ruby(grouped(lookup.hits, MatchOrigin::Direct), text, &bases)?;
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
    if let (Some(analysis), Some(token)) = (analysis, token)
        && !token.oov
    {
        groups = selection.select(groups, text, token, analysis, expression_first)?;
    }
    cancel.check()?;
    let result = OwnedResolution::from_groups(
        groups,
        token.cloned(),
        context.status(),
        lookup.context,
        selection.limits,
        session,
    );
    cancel.check()?;
    Ok(result)
}

pub(crate) fn resolve_text(session: &LookupSession, candidates: CandidateSet) -> OwnedResolution {
    OwnedResolution::from_groups(
        grouped(candidates.hits, MatchOrigin::Direct),
        None,
        candidates.status,
        None,
        candidates.limits,
        session,
    )
}

#[cfg(all(test, feature = "import", not(target_family = "wasm")))]
mod reader_resolution;
