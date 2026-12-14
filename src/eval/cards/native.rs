//! Measure host v2 including card conversion, then trace a separate execution.
//! The replay session has its own one-text analyzer cache and cannot prime the timed session.
use super::{Case, Target, Variant, invalid, metrics, score, summarize_latencies};
use crate::{
    ContextMode, Engine, JapaneseLookupHit, JapaneseLookupOptions, LimitReason, LookupSession,
    OwnedResolution, TextCoordinateMap,
    contract::{
        ContractError, CoordinateUnit, DictionaryInfo, DualOffset, HostEngine, ReaderCardsResponse,
        ResolveRequest,
        evaluation::{matches_decision, measured, project},
    },
};
use std::time::Instant;

fn pinned(
    engine: &Engine,
    dictionaries: &[DictionaryInfo],
) -> Result<LookupSession, ContractError> {
    let session = engine.session()?;
    if session
        .dictionaries()
        .map(DictionaryInfo::from)
        .ne(dictionaries.iter().cloned())
    {
        return Err(crate::Error::InvalidStore(
            "dictionary snapshots changed during native evaluation".into(),
        )
        .into());
    }
    Ok(session)
}

impl Target<'_> {
    fn accepts_hit(&self, found: &JapaneseLookupHit) -> bool {
        let hit = &found.hit;
        self.accepts(
            hit.entry.snapshot().as_str(),
            &hit.source.into(),
            &hit.term,
            &hit.reading,
        )
    }

    fn native_span(&self, span: crate::Utf8Span) -> bool {
        self.case
            .accepted_spans
            .contains(&[span.start().get(), span.end().get()])
    }

    // Use selected entries here. Card rank is computed independently from actual article bodies in score::measure.
    fn resolved_rank(&self, resolution: &OwnedResolution) -> Option<usize> {
        resolution
            .words()
            .iter()
            .position(|word| {
                self.native_span(word.span())
                    && word
                        .entries()
                        .iter()
                        .any(|entry| self.accepts_hit(entry.evidence()[0].hit()))
            })
            .map(|index| index + 1)
    }
}

// The v1 projection omits native context status, recovery limits and evidence origins.
// Compare those separately and ignore the fresh resolution-scoped word IDs.
fn same_decision(a: &OwnedResolution, b: &OwnedResolution) -> bool {
    a.context_status() == b.context_status()
        && a.limits_reached() == b.limits_reached()
        && a.token() == b.token()
        && a.words().len() == b.words().len()
        && a.words().iter().zip(b.words()).all(|(first, second)| {
            first.uses_token_tags() == second.uses_token_tags()
                && first.entries().len() == second.entries().len()
                && first
                    .entries()
                    .iter()
                    .zip(second.entries())
                    .all(|(left, right)| {
                        left.entry() == right.entry()
                            && left
                                .evidence()
                                .iter()
                                .map(|e| (e.origin(), e.rank()))
                                .eq(right.evidence().iter().map(|e| (e.origin(), e.rank())))
                    })
        })
}

fn replay(
    session: &LookupSession,
    map: &TextCoordinateMap,
    position: DualOffset,
    selection: &OwnedResolution,
) -> Result<ReaderCardsResponse, ContractError> {
    let ids = selection
        .words()
        .iter()
        .map(|word| word.id())
        .collect::<Vec<_>>();
    let cards = session.load_selected(selection, &ids)?;
    project(map, position, &cards, selection.context_ranking())
}

pub(super) fn run(
    engine: &Engine,
    dictionaries: &[DictionaryInfo],
    targets: &[Target],
    host: &Variant,
    check_utf16: bool,
) -> Result<Variant, ContractError> {
    let timed = HostEngine::from(engine.clone()).session()?;
    if timed.dictionaries() != dictionaries {
        return Err(crate::Error::InvalidStore(
            "dictionary snapshots changed during host v2 evaluation".into(),
        )
        .into());
    }
    let diagnostics = pinned(engine, dictionaries)?;
    let options = &host.reader_options;
    let mode = if options.context.rerank {
        ContextMode::Automatic
    } else {
        ContextMode::Disabled
    };
    let mut times = Vec::new();
    let mut cases = Vec::with_capacity(targets.len());
    for (target, reference) in targets.iter().zip(&host.cases) {
        let text = &target.case.source_text;
        let map = TextCoordinateMap::new(text);
        let mut taps = Vec::with_capacity(reference.taps.len());
        for prior in &reference.taps {
            let position = prior.position;
            let byte = position.utf8 as usize;
            let mut request = ResolveRequest::new(
                times.len() as u64,
                text,
                position.utf8,
                CoordinateUnit::Utf8Bytes,
            );
            request.context = Some(mode);
            let cancel = crate::CancellationToken::default();
            let start = Instant::now();
            // The same host operation backs lookup_cards. Retain the unprojected decision for rank checks.
            let (wire, selection) = timed.lookup_cards_inner(&request, &cancel, Some(options))?;
            times.push(start.elapsed().as_secs_f64() * 1000.0);
            if !matches_decision(&map, position, &wire.decision, &selection)? {
                return Err(invalid(
                    target.case,
                    "host decision differs from native selection",
                ));
            }
            let response = measured(wire, &selection);
            let trace = diagnostics
                .at_utf8(text, byte)
                .context(mode)
                .explain_with_options(options)?;
            let observed = trace.resolution();
            let replayed = replay(&diagnostics, &map, position, observed)?;
            let diverged = response != replayed || !same_decision(&selection, observed);
            if check_utf16 {
                check_coordinates(&diagnostics, options, &map, text, mode, &replayed, observed)?;
                request.position = position.utf16;
                request.unit = CoordinateUnit::Utf16CodeUnits;
                let (other, decision) =
                    timed.lookup_cards_inner(&request, &cancel, Some(options))?;
                if !matches_decision(&map, position, &other.decision, observed)?
                    || !same_decision(&decision, observed)
                    || measured(other, &decision) != replayed
                {
                    return Err(invalid(
                        target.case,
                        "host UTF-16 and native replay disagree",
                    ));
                }
            }
            let mut tap = score::measure(target, response)?;
            tap.context_status = Some(selection.context_status());
            tap.resolved_rank = target.resolved_rank(&selection);
            if tap.resolved_rank != tap.card_rank {
                return Err(invalid(
                    target.case,
                    &format!("native selection and loaded card ranks disagree at byte {byte}"),
                ));
            }
            tap.lemma_hits_exhausted = selection.limits_reached().contains(&LimitReason::LemmaHits);
            tap.replay_diverged = diverged;
            if !diverged {
                tap.hit_found = trace
                    .direct_hits()
                    .iter()
                    .any(|h| target.native_span(h.span) && target.accepts_hit(h));
                let groups = trace.pre_filter_groups();
                tap.first_word = groups.first().map(|group| group.term().to_owned());
                tap.word_rank = groups
                    .iter()
                    .position(|group| {
                        target.native_span(group.span())
                            && group.hits().iter().any(|h| target.accepts_hit(h))
                    })
                    .map(|index| index + 1);
            }
            taps.push(tap);
        }
        cases.push(Case {
            id: reference.id.clone(),
            split: reference.split,
            negative: reference.negative,
            in_dictionary: reference.in_dictionary,
            taps,
        });
    }
    Ok(metrics::summarize(
        options.clone(),
        summarize_latencies(times[0], &times[1..]),
        targets,
        cases,
    ))
}

fn check_coordinates(
    session: &LookupSession,
    options: &JapaneseLookupOptions,
    map: &TextCoordinateMap,
    text: &str,
    mode: ContextMode,
    response: &ReaderCardsResponse,
    observed: &OwnedResolution,
) -> Result<(), ContractError> {
    let position = response.resolved_position;
    let other = session
        .at_utf16(text, position.utf16 as usize)
        .context(mode)
        .resolve_with_options(options)?
        .into_owned();
    if !same_decision(&other, observed) || replay(session, map, position, &other)? != *response {
        return Err(crate::Error::InvalidStore(format!(
            "native UTF-16 and UTF-8 disagree at byte {}",
            position.utf8
        ))
        .into());
    }
    Ok(())
}
