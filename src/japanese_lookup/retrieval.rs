//! Enumerate and admit bounded dictionary hits before contextual ordering.
use super::lexical_ranking::{
    SpanGroups, demote_polite_prefix, promote_final_particle_tail, promote_nested_compound_word,
    promote_over_particle_capture, rank_span,
};
use super::{
    JapaneseLookupHit, JapaneseLookupLimit, JapaneseLookupOptions, JapaneseLookupResults,
    JapaneseLookupStats, JapaneseRanking,
};
use crate::diagnostics::Observer;
use crate::diagnostics::{Reason, Stage, Trace, TraceEvent};
use crate::language::{deinflect, japanese};
use crate::ranking::{RankedHit, Score};
use crate::storage::filter::{FxHashMap, FxHashSet};
use crate::{
    CancellationToken, Error, FormOfLimit, FormOfPath, InflectionClass, LookupHit, LookupSession,
    TransformationRanking, Utf8Offset, Utf8Span, context, form_of,
};
use std::cmp::Reverse;
use std::collections::VecDeque;

const SQL_BATCH_CANDIDATES: usize = 64;

pub(super) fn collect(
    session: &LookupSession,
    text: &str,
    position: Option<Utf8Offset>,
    options: &JapaneseLookupOptions,
    cancellation: &CancellationToken,
    analysis: Option<&crate::Analysis>,
    observer: &mut dyn Observer,
) -> Result<(JapaneseLookupResults, Vec<Utf8Span>), Error> {
    let limit = options.limit as usize;
    let max_word_chars = options.max_word_chars as usize;
    let max_source_candidates = options.max_source_candidates as usize;
    let max_candidates = options.max_candidates as usize;
    let mut result = JapaneseLookupResults {
        hits: Vec::new(),
        limits_reached: Vec::new(),
        stats: JapaneseLookupStats::default(),
        context: None,
    };
    let mut units = if let (true, Some(position), Some(analysis)) =
        (options.context.nested_units, position, analysis)
    {
        context::unit_spans(position, analysis)
    } else {
        Vec::new()
    };
    // A nested unit must obey the same number boundaries as a generated source span.
    units.retain(|span| {
        !japanese::splits_number(text, span.start().get())
            && !japanese::splits_number(text, span.end().get())
    });
    let mut spans = if let Some(position) = position {
        let found = japanese::candidates(
            text,
            position,
            max_word_chars,
            max_source_candidates,
            options
                .normalization
                .as_ref()
                .is_some_and(|n| n.emphatic_sequences || n.nfkc),
            cancellation,
        )?;
        if found.word_length_limited {
            result.limits_reached.push(JapaneseLookupLimit::WordLength);
        }
        if found.candidate_limited {
            result
                .limits_reached
                .push(JapaneseLookupLimit::SourceCandidates);
        }
        found.spans
    } else if text.is_empty() {
        Vec::new()
    } else if text.chars().take(max_word_chars + 1).count() > max_word_chars {
        result.limits_reached.push(JapaneseLookupLimit::WordLength);
        Vec::new()
    } else {
        vec![Utf8Span::new(text, 0..text.len())?]
    };
    for &span in units.iter().rev() {
        if text[span.range()].chars().count() > max_word_chars {
            continue;
        }
        if let Some(index) = spans.iter().position(|item| *item == span) {
            spans.remove(index);
        } else if spans.len() == max_source_candidates {
            spans.pop();
        }
        spans.insert(0, span);
    }
    result.stats.source_candidates = u32::try_from(spans.len()).unwrap_or(u32::MAX);
    let generated = deinflect::generate(
        text,
        spans,
        options.normalization.as_ref(),
        deinflect::RuleSet {
            extended: options.morphology.extended,
            stem: options.morphology.stem,
            connective: options.morphology.connective,
            auxiliary: options.morphology.auxiliary,
            kansai: options.morphology.kansai,
            weighted: options.transformation_ranking != TransformationRanking::PathLength,
        },
        options.max_depth as usize,
        max_candidates,
        cancellation,
    )?;
    if generated.candidate_limited {
        result.limits_reached.push(JapaneseLookupLimit::Candidates);
    }
    if generated.depth_limited {
        result.limits_reached.push(JapaneseLookupLimit::Depth);
    }
    result.stats.candidates_generated = u32::try_from(generated.len()).unwrap_or(u32::MAX);
    let ranked = options.ranking != JapaneseRanking::SourceOrder;
    let names = analysis
        .filter(|_| options.context.filter_katakana_names)
        .map(context::katakana_name_spans);
    // Most candidates are in no dictionary. The ranked lookup drops them before the sort, unless the name filter has to
    // count and trace them first.
    let mut candidates =
        generated.items(|word| !ranked || names.is_some() || session.may_contain(word));
    let mut total = generated.len();
    if let Some(names) = names {
        cancellation.check()?;
        candidates.retain(|candidate| {
            let keep = !is_filtered_name(candidate, &names);
            if !keep && let Some(trace) = observer.trace() {
                let mut event = TraceEvent::new(Stage::Filtering, Reason::RejectedKatakanaName);
                event.old_span = Some(candidate.span);
                event.term = Some(candidate.word.clone());
                trace.create(event);
            }
            keep
        });
        result.stats.katakana_name_candidates_filtered =
            u32::try_from(total - candidates.len()).unwrap_or(u32::MAX);
        total = candidates.len();
    }
    sort_candidates(&mut candidates, options, &units);
    let mut form_of_budget = form_of::FormOfBudget::default();
    if ranked {
        let mut pool = ranked_pool(session, &candidates, options, cancellation)?;
        if pool.limited && candidates.len() < total {
            // Where the budget cuts depends on the batches of all candidates, also those no dictionary has.
            candidates = generated.items(|_| true);
            sort_candidates(&mut candidates, options, &units);
            pool = ranked_pool(session, &candidates, options, cancellation)?;
        }
        if pool.limited {
            result
                .limits_reached
                .push(JapaneseLookupLimit::RankingCandidates);
        } else {
            pool.searched = total;
        }
        result.stats.candidates_searched = u32::try_from(pool.searched).unwrap_or(u32::MAX);
        lookup_ranked(
            session,
            text,
            position,
            pool.hits,
            options,
            &units,
            cancellation,
            &mut form_of_budget,
            &mut result,
            observer.trace(),
        )?;
    } else {
        let mut cached: FxHashMap<(&str, Option<InflectionClass>), Vec<LookupHit>> =
            FxHashMap::default();
        'batches: for batch in candidates.chunks(SQL_BATCH_CANDIDATES) {
            cancellation.check()?;
            let initial_remaining = (limit - result.hits.len()).max(1);
            let mut new_keys = Vec::new();
            for candidate in batch {
                let key = (candidate.word.as_str(), candidate.class);
                if !cached.contains_key(&key) && !new_keys.contains(&key) {
                    new_keys.push(key);
                }
            }
            if !new_keys.is_empty() {
                for (key, found) in new_keys
                    .iter()
                    .copied()
                    .zip(session.lookup_conditioned_batch(&new_keys, initial_remaining)?)
                {
                    cached.insert(key, found);
                }
            }
            for candidate in batch {
                cancellation.check()?;
                let remaining = limit - result.hits.len();
                let found = &cached[&(candidate.word.as_str(), candidate.class)];
                result.stats.candidates_searched += 1;
                let overflow = found.len() > remaining;
                result
                    .hits
                    .extend(
                        found
                            .iter()
                            .take(remaining)
                            .cloned()
                            .map(|hit| JapaneseLookupHit {
                                hit,
                                span: candidate.span,
                                normalizations: candidate.normalizations.clone(),
                                transformations: candidate.steps(),
                                form_of: Vec::new(),
                            }),
                    );
                if overflow {
                    if let Some(trace) = observer.trace() {
                        for (rank, hit) in found.iter().enumerate().skip(remaining) {
                            let omitted = JapaneseLookupHit {
                                hit: hit.clone(),
                                span: candidate.span,
                                normalizations: candidate.normalizations.clone(),
                                transformations: candidate.steps(),
                                form_of: Vec::new(),
                            };
                            trace.omitted(
                                &omitted,
                                Some(limit - remaining + rank),
                                crate::LimitReason::Lookup(JapaneseLookupLimit::Results),
                            );
                        }
                    }
                    result.limits_reached.push(JapaneseLookupLimit::Results);
                    break 'batches;
                }
            }
        }
    }
    if let Some(form_of_options) = &options.form_of {
        for found in &mut result.hits {
            if !found.hit.has_form_of {
                cancellation.check()?;
                found.form_of = vec![FormOfPath {
                    steps: Vec::new(),
                    outcome: crate::FormOfOutcome::Terminal,
                }];
                continue;
            }
            found.form_of = form_of::resolve_with_budget(
                session,
                &found.hit.entry,
                form_of_options,
                cancellation,
                &mut form_of_budget,
            )?;
        }
        result.stats.form_of_links_read = form_of_budget.links_read;
        result.stats.form_of_targets_followed = form_of_budget.targets_followed;
        for limit in form_of_budget.limits_reached {
            result.limits_reached.push(match limit {
                FormOfLimit::Depth => JapaneseLookupLimit::FormOfDepth,
                FormOfLimit::Links => JapaneseLookupLimit::FormOfLinks,
                FormOfLimit::Targets => JapaneseLookupLimit::FormOfTargets,
            });
        }
    }
    if let Some(trace) = observer.trace() {
        trace.direct(&result.hits);
        for &limit in &result.limits_reached {
            trace.limit(Stage::Retrieval, crate::LimitReason::Lookup(limit));
        }
    }
    Ok((result, units))
}

fn is_filtered_name(candidate: &deinflect::Candidate, names: &FxHashSet<Utf8Span>) -> bool {
    names.contains(&candidate.span)
        && candidate
            .normalizations
            .iter()
            .any(|step| step.rule == crate::NormalizationRule::KatakanaToHiragana)
}

/// Stable sorting leaves rule/BFS order as the tie-breaker before installation and row order. This is an explicit
/// heuristic, not contextual ranking.
fn sort_candidates(
    candidates: &mut [deinflect::Candidate],
    options: &JapaneseLookupOptions,
    units: &[Utf8Span],
) {
    if options.transformation_ranking != TransformationRanking::PathLength {
        candidates.sort_by_key(|candidate| {
            (
                Reverse(candidate.source_chars),
                candidate.reverse_kana,
                candidate.cost,
                candidate.span.start(),
            )
        });
    } else {
        candidates.sort_by_key(|candidate| {
            (
                Reverse(candidate.source_chars),
                candidate.reverse_kana,
                candidate.depth != 0,
                candidate.depth,
                !candidate.normalizations.is_empty(),
                candidate.normalizations.len(),
                candidate.span.start(),
            )
        });
    }
    if !units.is_empty() {
        candidates.sort_by_key(|candidate| {
            units
                .iter()
                .position(|span| *span == candidate.span)
                .unwrap_or(usize::MAX)
        });
    }
}

/// A hit with its score, the order of its dictionary, and its frequency.
type PoolItem = (JapaneseLookupHit, Score, usize, Option<i64>);

struct Pool {
    hits: Vec<PoolItem>,
    /// Candidates looked up before the budget ended.
    searched: usize,
    /// The budget of headers or hits ended before the candidates did.
    limited: bool,
}

fn ranked_pool(
    session: &LookupSession,
    candidates: &[deinflect::Candidate],
    options: &JapaneseLookupOptions,
    cancellation: &CancellationToken,
) -> Result<Pool, Error> {
    let max_candidates = options.max_candidates as usize;
    let mut cached: FxHashMap<(&str, Option<InflectionClass>), Vec<RankedHit>> =
        FxHashMap::default();
    let mut header_budget = max_candidates;
    let mut pool = Pool {
        hits: Vec::new(),
        searched: 0,
        limited: false,
    };
    for batch in candidates.chunks(SQL_BATCH_CANDIDATES) {
        cancellation.check()?;
        let mut keys = Vec::new();
        for candidate in batch {
            let key = (candidate.word.as_str(), candidate.class);
            if !cached.contains_key(&key) && !keys.contains(&key) {
                keys.push(key);
            }
        }
        let mut exhausted = false;
        if !keys.is_empty() {
            let (found, truncated) = session.lookup_ranked_batch(
                &keys,
                header_budget,
                options.ranking.uses_frequency(),
            )?;
            exhausted = truncated;
            for (key, hits) in keys.into_iter().zip(found) {
                header_budget -= hits.len();
                cached.insert(key, hits);
            }
        }
        for candidate in batch {
            cancellation.check()?;
            pool.searched += 1;
            for found in &cached[&(candidate.word.as_str(), candidate.class)] {
                cancellation.check()?;
                if pool.hits.len() == max_candidates {
                    pool.limited = true;
                    return Ok(pool);
                }
                pool.hits.push((
                    JapaneseLookupHit {
                        hit: found.hit.clone(),
                        span: candidate.span,
                        normalizations: candidate.normalizations.clone(),
                        transformations: candidate.steps(),
                        form_of: Vec::new(),
                    },
                    found.score.clone(),
                    found.dictionary_order,
                    found.frequency,
                ));
            }
        }
        if exhausted {
            pool.limited = true;
            return Ok(pool);
        }
    }
    Ok(pool)
}

// The token is a separate parameter of every pipeline stage, which takes this one over the lint's limit.
#[allow(clippy::too_many_arguments)]
fn lookup_ranked(
    session: &LookupSession,
    text: &str,
    position: Option<Utf8Offset>,
    pool: Vec<PoolItem>,
    options: &JapaneseLookupOptions,
    units: &[Utf8Span],
    cancellation: &CancellationToken,
    form_of_budget: &mut form_of::FormOfBudget,
    result: &mut JapaneseLookupResults,
    mut trace: Option<&mut Trace>,
) -> Result<(), Error> {
    let limit = options.limit as usize;
    // Keep the original span slots: lexical preferences must not promote a
    // different, equally long fragment across a particle or normalization boundary.
    let mut positions: Vec<_> = pool
        .iter()
        .map(|(h, _, _, _)| (h.span.start(), h.span.end()))
        .collect();
    if let Some(tap) = position.filter(|_| options.forward_span_chars > 0) {
        let tap = tap.get();
        let long_forward = positions.iter().any(|&(start, end)| {
            start.get() == tap
                && text[start.get()..end.get()].chars().count()
                    >= options.forward_span_chars as usize
        });
        if long_forward {
            // Stable: the order inside the forward spans and inside the earlier spans does not change.
            positions.sort_by_key(|&(start, _)| start.get() != tap);
        }
    }
    if !units.is_empty() {
        positions.sort_by_key(|&(start, end)| {
            units
                .iter()
                .position(|span| span.start() == start && span.end() == end)
                .unwrap_or(usize::MAX)
        });
    }
    let mut groups: FxHashMap<_, Vec<_>> = FxHashMap::default();
    for item in pool {
        groups
            .entry((item.0.span.start(), item.0.span.end()))
            .or_default()
            .push(item);
    }
    if let Some(form_of_options) = options.form_of.as_ref().filter(|fo| fo.max_depth > 0) {
        // Spend the shared FormOf budget in candidate order, independent of the span map's iteration order.
        let mut seen = FxHashSet::default();
        for span in positions.iter().filter(|&&span| seen.insert(span)) {
            let group = groups.get_mut(span).expect("span has a group");
            if group.len() > 1
                && group
                    .iter()
                    .skip(1)
                    .any(|item| item.0.hit.entry != group[0].0.hit.entry)
            {
                for (hit, score, _, frequency) in
                    group.iter_mut().filter(|item| item.0.hit.has_form_of)
                {
                    cancellation.check()?;
                    let (target_score, target_frequency) = form_of_budget.rank_one_hop(
                        session,
                        &hit.hit.entry,
                        form_of_options,
                        options.ranking.uses_frequency(),
                        cancellation,
                    )?;
                    if let Some(target_score) = target_score
                        && target_score > *score
                    {
                        *score = target_score;
                    }
                    if let Some(target_frequency) = target_frequency
                        && frequency.is_none_or(|current| target_frequency < current)
                    {
                        *frequency = Some(target_frequency);
                    }
                }
            }
        }
    }
    for group in groups.values_mut() {
        cancellation.check()?;
        rank_span(text, group, options, trace.as_deref_mut());
        group.reverse();
    }
    let mut remaining: FxHashMap<_, _> = groups
        .iter()
        .map(|(span, hits)| (*span, hits.len()))
        .collect();
    positions.retain(|span| {
        let count = remaining.get_mut(span).expect("span has a group");
        let keep = *count > 0;
        *count = count.saturating_sub(1);
        keep
    });
    if options.morphology.auxiliary {
        demote_polite_prefix(text, position, &groups, &mut positions);
    }
    let hit_limit = positions.len() > limit;
    if hit_limit {
        result.limits_reached.push(JapaneseLookupLimit::Results);
    }
    // Reserve one hit per supported unit before homophones spend the hit limit. A word that starts at the tap and is
    // longer than the primary token (日本語教育 when the analyzer splits it) is reserved before the units.
    let mut reserved = Vec::new();
    let mut longer: Vec<_> = groups
        .keys()
        .filter(|&&(start, end)| context::outranks_units(units, position, start, end))
        .copied()
        .collect();
    longer.sort_by_key(|&(_, end)| Reverse(end));
    for key in longer {
        if reserved.len() == limit {
            break;
        }
        if let Some((hit, _, _, _)) = groups.get_mut(&key).and_then(Vec::pop) {
            reserved.push(hit);
            if let Some(index) = positions.iter().position(|span| *span == key) {
                positions.remove(index);
            }
        }
    }
    for unit in units {
        if reserved.len() == limit {
            break;
        }
        let key = (unit.start(), unit.end());
        if let Some((hit, _, _, _)) = groups.get_mut(&key).and_then(Vec::pop) {
            reserved.push(hit);
            if let Some(index) = positions.iter().position(|span| *span == key) {
                positions.remove(index);
            }
        }
    }
    let remaining_limit = limit - reserved.len();
    result.hits.extend(reserved);
    if options.diversify_spans {
        let mut seen = FxHashSet::default();
        let spans: Vec<_> = positions
            .iter()
            .copied()
            .filter(|span| seen.insert(*span))
            .collect();
        let mut selected: FxHashMap<_, VecDeque<_>> = FxHashMap::default();
        let mut count = 0;
        while count < remaining_limit {
            let before = count;
            for span in &spans {
                cancellation.check()?;
                if let Some((hit, _, _, _)) = groups.get_mut(span).and_then(Vec::pop) {
                    selected.entry(*span).or_default().push_back(hit);
                    count += 1;
                    if count == remaining_limit {
                        break;
                    }
                }
            }
            if count == before {
                break;
            }
        }
        for position in positions {
            if let Some(hit) = selected.get_mut(&position).and_then(VecDeque::pop_front) {
                result.hits.push(hit);
            }
        }
    } else {
        for position in positions.into_iter().take(remaining_limit) {
            if let Some((hit, _, _, _)) = groups.get_mut(&position).and_then(Vec::pop) {
                result.hits.push(hit);
            }
        }
    }
    if !options.context.rerank
        && options.forward_span_chars > 0
        && let Some(position) = position
    {
        promote_over_particle_capture(text, position.get(), &mut result.hits);
        promote_nested_compound_word(&mut result.hits);
        promote_final_particle_tail(text, position.get(), &mut result.hits);
    }
    if options.word_hits > 0
        && add_word_hits(
            &mut result.hits,
            &mut groups,
            options.word_hits as usize,
            trace.as_deref_mut(),
        )
    {
        result.limits_reached.push(JapaneseLookupLimit::WordHits);
    }
    if hit_limit && let Some(trace) = trace {
        let mut leftover = groups.into_iter().collect::<Vec<_>>();
        leftover.sort_unstable_by_key(|(span, _)| *span);
        for (_, group) in leftover {
            for (hit, ..) in group.into_iter().rev() {
                trace.omitted(
                    &hit,
                    None,
                    crate::LimitReason::Lookup(JapaneseLookupLimit::Results),
                );
            }
        }
    }
    Ok(())
}

/// Adds the hits left in `groups` for the words already in `hits`, but only from dictionaries that have no hit of the
/// word yet, by rank within their dictionary, until a word has `per_word` hits. A word is a headword and a reading at
/// one source span; its added hits follow all the chosen ones, in the order of the words' first hits. Returns whether
/// some word had more such hits than its budget.
fn add_word_hits<S, D, F>(
    hits: &mut Vec<JapaneseLookupHit>,
    groups: &mut SpanGroups<S, D, F>,
    per_word: usize,
    mut trace: Option<&mut Trace>,
) -> bool {
    struct Word {
        first: usize,
        span: (Utf8Offset, Utf8Offset),
        term: String,
        reading: String,
        /// Snapshots with a hit of the word in the result.
        dictionaries: Vec<String>,
        count: usize,
    }
    let mut words: Vec<Word> = Vec::new();
    for (first, hit) in hits.iter().enumerate() {
        let span = (hit.span.start(), hit.span.end());
        let snapshot = hit.hit.entry.snapshot().as_str();
        let word = words.iter_mut().find(|word| {
            word.span == span && word.term == hit.hit.term && word.reading == hit.hit.reading
        });
        match word {
            Some(word) => {
                word.count += 1;
                if !word.dictionaries.iter().any(|known| known == snapshot) {
                    word.dictionaries.push(snapshot.to_owned());
                }
            }
            None => words.push(Word {
                first,
                span,
                term: hit.hit.term.clone(),
                reading: hit.hit.reading.clone(),
                dictionaries: vec![snapshot.to_owned()],
                count: 1,
            }),
        }
    }
    let mut added = Vec::new();
    // Some word had more candidates than the budget left it.
    let mut left_out = false;
    for word in &mut words {
        let Some(group) = groups.get_mut(&word.span) else {
            continue;
        };
        // The best hit is last, so the group is walked backwards. The candidates are the hits of the word from the
        // dictionaries that have none of it in the result, each ranked within its dictionary; taking them by rank
        // gives every dictionary its best hit before any gets a second, so one dictionary's homophones cannot use the
        // whole budget.
        let mut candidates: Vec<(usize, usize)> = Vec::new();
        {
            let mut seen: Vec<(&str, usize)> = Vec::new();
            for (index, item) in group.iter().enumerate().rev() {
                let hit = &item.0.hit;
                let snapshot = hit.entry.snapshot().as_str();
                if hit.term != word.term
                    || hit.reading != word.reading
                    || word.dictionaries.iter().any(|known| known == snapshot)
                {
                    continue;
                }
                let rank = match seen.iter_mut().find(|(known, _)| *known == snapshot) {
                    Some((_, count)) => {
                        *count += 1;
                        *count - 1
                    }
                    None => {
                        seen.push((snapshot, 1));
                        0
                    }
                };
                candidates.push((rank, index));
            }
        }
        // Stable: within a rank the hits keep their order, best first.
        candidates.sort_by_key(|&(rank, _)| rank);
        let room = per_word.saturating_sub(word.count);
        left_out |= candidates.len() > room;
        if let Some(trace) = trace.as_deref_mut() {
            for &(_, index) in candidates.iter().skip(room) {
                trace.omitted(
                    &group[index].0,
                    None,
                    crate::LimitReason::Lookup(JapaneseLookupLimit::WordHits),
                );
            }
        }
        candidates.truncate(room);
        // The chosen hits join the result best first; what is not taken keeps its place.
        let mut chosen: Vec<usize> = candidates.into_iter().map(|(_, index)| index).collect();
        chosen.sort_unstable_by(|a, b| b.cmp(a));
        for index in chosen {
            let hit = group.remove(index).0;
            if let Some(trace) = trace.as_deref_mut() {
                trace.expands(&hit, &hits[word.first], hits.len() + added.len());
            }
            added.push(hit);
            word.count += 1;
        }
    }
    hits.extend(added);
    left_out
}
