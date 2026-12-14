//! Measure host v2 including card conversion, then trace a separate execution.
//! The replay session has its own one-text analyzer cache and cannot prime the timed session.
use super::{Case, Target, Variant, invalid, metrics, score, summarize_latencies};
use crate::{
    ContextMode, Engine, JapaneseLookupHit, JapaneseLookupOptions, LookupSession, OwnedResolution,
    TextCoordinateMap,
    contract::{
        CardsResponse, ContractError, CoordinateUnit, DictionaryInfo, DualOffset, HostEngine,
        ReaderCard, ReaderWord, ResolveRequest, convert_japanese_hit, convert_offset,
        map_dual_span, v2_project,
    },
    eval::parity::{canonicalize, write_row},
};
use serde_json::json;
use std::{io::Write, time::Instant};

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

// Compare full native decision metadata, ignoring fresh resolution-scoped word IDs.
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

fn replay_cards(
    session: &LookupSession,
    map: &TextCoordinateMap,
    selection: &OwnedResolution,
) -> Result<Vec<ReaderCard>, ContractError> {
    let ids = selection
        .words()
        .iter()
        .map(|word| word.id())
        .collect::<Vec<_>>();
    let loaded = session.load_selected(selection, &ids)?;
    loaded
        .cards()
        .iter()
        .map(|card| {
            Ok(v2_project::card(
                card,
                v2_project::word(map, card.word())?.0,
            ))
        })
        .collect()
}

pub(super) fn run(
    engine: &Engine,
    dictionaries: &[DictionaryInfo],
    targets: &[Target],
    profile_name: &str,
    options: &JapaneseLookupOptions,
    check_utf16: bool,
    parity: &mut Option<&mut dyn Write>,
) -> Result<Variant, ContractError> {
    let timed = HostEngine::from(engine.clone()).session()?;
    if timed.dictionaries() != dictionaries {
        return Err(crate::Error::InvalidStore(
            "dictionary snapshots changed during host v2 evaluation".into(),
        )
        .into());
    }
    let diagnostics = pinned(engine, dictionaries)?;
    let mode = if options.context.rerank {
        ContextMode::Automatic
    } else {
        ContextMode::Disabled
    };
    let mut times = Vec::new();
    let mut cases = Vec::with_capacity(targets.len());
    let mut id = 0u64;
    for target in targets {
        let text = &target.case.source_text;
        let map = TextCoordinateMap::new(text);
        let mut taps = Vec::with_capacity(target.positions.len());
        for &byte in &target.positions {
            id += 1;
            let offset =
                u32::try_from(byte).map_err(|_| invalid(target.case, "tap exceeds host range"))?;
            let position = convert_offset(text, offset, CoordinateUnit::Utf8Bytes)?;
            let mut request = ResolveRequest::new(id, text, offset, CoordinateUnit::Utf8Bytes);
            request.context = Some(mode);
            let cancel = crate::CancellationToken::default();
            let start = Instant::now();
            // The same host operation backs lookup_cards. Retain the unprojected decision for rank checks.
            let (wire, selection) = timed.lookup_cards_inner(&request, &cancel, Some(options))?;
            times.push(start.elapsed().as_secs_f64() * 1000.0);
            if wire.decision.resolved_position != position {
                return Err(invalid(target.case, "incorrect resolved position"));
            }
            if wire.decision != v2_project::decision(&map, position, &selection)? {
                return Err(invalid(
                    target.case,
                    "host decision differs from native selection",
                ));
            }
            let trace = diagnostics
                .at_utf8(text, byte)
                .context(mode)
                .explain_with_options(options)?;
            let observed = trace.resolution();
            let replayed_decision = v2_project::decision(&map, position, observed)?;
            let replayed_cards = replay_cards(&diagnostics, &map, observed)?;
            let diverged = wire.decision != replayed_decision
                || wire.cards != replayed_cards
                || !same_decision(&selection, observed);
            if check_utf16 {
                check_coordinates(
                    &diagnostics,
                    options,
                    &map,
                    text,
                    position,
                    mode,
                    &replayed_cards,
                    observed,
                )?;
                request.position = position.utf16;
                request.unit = CoordinateUnit::Utf16CodeUnits;
                let (other, decision) =
                    timed.lookup_cards_inner(&request, &cancel, Some(options))?;
                if other.decision != replayed_decision
                    || other.cards != replayed_cards
                    || !same_decision(&decision, observed)
                {
                    return Err(invalid(
                        target.case,
                        "host UTF-16 and native replay disagree",
                    ));
                }
            }
            if let Some(out) = parity.as_deref_mut() {
                write_parity_row(
                    out,
                    profile_name,
                    &target.case.id,
                    offset,
                    &map,
                    &trace,
                    &wire,
                    dictionaries,
                )?;
            }
            let mut tap = score::measure(target, wire, &selection)?;
            tap.resolved_rank = target.resolved_rank(&selection);
            if tap.resolved_rank != tap.card_rank {
                return Err(invalid(
                    target.case,
                    &format!("native selection and loaded card ranks disagree at byte {byte}"),
                ));
            }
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
            id: target.case.id.clone(),
            split: target.case.split,
            negative: target.case.is_negative(),
            in_dictionary: target.case.in_dictionary(),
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

#[allow(clippy::too_many_arguments)]
fn write_parity_row(
    out: &mut dyn Write,
    profile: &str,
    case_id: &str,
    byte: u32,
    map: &TextCoordinateMap,
    trace: &crate::diagnostics::Explanation,
    wire: &CardsResponse,
    dictionaries: &[DictionaryInfo],
) -> Result<(), ContractError> {
    let direct_hits = trace
        .direct_hits()
        .iter()
        .map(|h| convert_japanese_hit(map, h, None))
        .collect::<Result<Vec<_>, _>>()?;
    let grouped_words = trace
        .pre_filter_groups()
        .iter()
        .map(|group| {
            let hits = group
                .hits()
                .iter()
                .map(|h| convert_japanese_hit(map, h, None))
                .collect::<Result<Vec<_>, _>>()?;
            Ok(ReaderWord {
                term: group.term().to_owned(),
                reading: group.reading().to_owned(),
                span: map_dual_span(map, group.span(), None)?,
                hits,
            })
        })
        .collect::<Result<Vec<_>, ContractError>>()?;
    write_row(
        out,
        json!({
            "profile": profile,
            "case": case_id,
            "byte": byte,
            "direct": canonicalize(json!({"hits": direct_hits}), dictionaries)?,
            "grouped": canonicalize(json!({"words": grouped_words}), dictionaries)?,
            "reader": canonicalize(json!(wire), dictionaries)?,
        }),
    )?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn check_coordinates(
    session: &LookupSession,
    options: &JapaneseLookupOptions,
    map: &TextCoordinateMap,
    text: &str,
    position: DualOffset,
    mode: ContextMode,
    expected_cards: &[ReaderCard],
    observed: &OwnedResolution,
) -> Result<(), ContractError> {
    let other = session
        .at_utf16(text, position.utf16 as usize)
        .context(mode)
        .resolve_with_options(options)?
        .into_owned();
    if !same_decision(&other, observed) || replay_cards(session, map, &other)? != expected_cards {
        return Err(crate::Error::InvalidStore(format!(
            "native UTF-16 and UTF-8 disagree at byte {}",
            position.utf8
        ))
        .into());
    }
    Ok(())
}
