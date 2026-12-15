//! Stable lexical order and path preferences within the bounded hit pool.
use super::{JapaneseLookupHit, JapaneseLookupOptions, JapaneseRanking};
use crate::diagnostics::{Reason, Trace};
use crate::language::deinflect;
use crate::storage::filter::{FxHashMap, FxHashSet};
use crate::{
    DeinflectionStep, Inflection, MatchKind, NormalizationRule, TransformationRanking, Utf8Offset,
    Utf8Span,
};

pub(super) fn rank_span(
    text: &str,
    group: &mut Vec<(JapaneseLookupHit, crate::ranking::Score, usize, Option<i64>)>,
    options: &JapaneseLookupOptions,
    mut trace: Option<&mut Trace>,
) {
    group.sort_by(
        |(a, score_a, dict_a, freq_a), (b, score_b, dict_b, freq_b)| {
            dict_a
                .cmp(dict_b)
                .then_with(|| reverse_kana(a).cmp(&reverse_kana(b)))
                .then_with(|| polite_prefix(a).cmp(&polite_prefix(b)))
                .then_with(|| colloquial_spelling(a).cmp(&colloquial_spelling(b)))
                .then_with(|| middle_dot(a).cmp(&middle_dot(b)))
                .then_with(|| iteration_marks(a).cmp(&iteration_marks(b)))
                .then_with(|| {
                    (a.hit.matched_as == MatchKind::Reading)
                        .cmp(&(b.hit.matched_as == MatchKind::Reading))
                })
                .then_with(|| score_b.cmp(score_a))
                .then_with(|| {
                    if options.ranking == JapaneseRanking::FrequencyGuarded {
                        auxiliary_depth(a).cmp(&auxiliary_depth(b))
                    } else {
                        std::cmp::Ordering::Equal
                    }
                })
                .then_with(|| freq_a.is_none().cmp(&freq_b.is_none()))
                .then_with(|| freq_a.cmp(freq_b))
                .then_with(|| {
                    if options.transformation_ranking == TransformationRanking::WeightedTieBreak {
                        a.transformation_cost().cmp(&b.transformation_cost())
                    } else {
                        std::cmp::Ordering::Equal
                    }
                })
                .then_with(|| a.transformations.len().cmp(&b.transformations.len()))
                .then_with(|| a.normalizations.len().cmp(&b.normalizations.len()))
        },
    );
    prefer_desire_trace(text, group);
    // Morphological states must stay distinct during generation because their admissible inner rules differ.
    // Once resolved, keep the best ranked trace of each article in this source span before spending the limit.
    // Stable sorting preserves rule order when alternative traces have equal rank.
    let mut seen = FxHashSet::default();
    let mut rank = 0;
    group.retain(|item| {
        let retained = seen.insert((item.0.hit.entry.snapshot().clone(), item.0.hit.entry.id()));
        if let Some(trace) = trace.as_deref_mut() {
            let reason = if options.ranking.uses_frequency() {
                Reason::FrequencyRanking
            } else {
                Reason::LexicalRanking
            };
            trace.ranked(&item.0, rank, reason, retained);
        }
        rank += 1;
        retained
    });
    preserve_auxiliary_alternative(group);
}

/// Ranked hits of one lookup keyed by their source span, with the score, dictionary order and frequency of each.
pub(super) type SpanGroups<S, D, F> =
    FxHashMap<(Utf8Offset, Utf8Offset), Vec<(JapaneseLookupHit, S, D, F)>>;

/// Stripping a polite prefix (お/ご/御) supplies words missing with the prefix (ご家族, お忙しい, お薬) without
/// displacing lexicalized entries starting at the same position (お茶, お名前, ご連絡) or a tapped base word
/// (ご［家］族, お［薬］).
pub(super) fn demote_polite_prefix<S, D, F>(
    text: &str,
    position: Option<Utf8Offset>,
    groups: &SpanGroups<S, D, F>,
    positions: &mut Vec<(Utf8Offset, Utf8Offset)>,
) {
    let mut long_starts: FxHashSet<Utf8Offset> = FxHashSet::default();
    let mut has_at_tap = false;
    for (&(start, end), group) in groups {
        if !group.iter().any(|item| !polite_prefix(&item.0)) {
            continue;
        }
        if text[start.get()..end.get()].chars().count() >= 2 {
            long_starts.insert(start);
        }
        if position == Some(start) {
            has_at_tap = true;
        }
    }
    let demoted: FxHashMap<_, usize> = groups
        .iter()
        .filter_map(|(&span, group)| {
            let count = group.iter().filter(|item| polite_prefix(&item.0)).count();
            if count == 0 {
                return None;
            }
            let overshadowed = long_starts.contains(&span.0)
                || (has_at_tap && position.is_some_and(|tap| span.0 < tap));
            overshadowed.then_some((span, count))
        })
        .collect();
    if demoted.is_empty() {
        return;
    }
    let mut left: FxHashMap<_, usize> = FxHashMap::default();
    for span in positions.iter() {
        *left.entry(*span).or_default() += 1;
    }
    let (mut front, mut back) = (Vec::new(), Vec::new());
    for &span in positions.iter() {
        let remaining = left.get_mut(&span).expect("counted");
        *remaining -= 1;
        if demoted.get(&span).is_some_and(|&count| *remaining < count) {
            back.push(span);
        } else {
            front.push(span);
        }
    }
    front.extend(back);
    *positions = front;
}

/// Give both readings of a contracted auxiliary a chance to reach reranking before duplicate verb
/// articles spend the limit. Keep the leading hit, dictionary priority and all literal headwords intact.
fn preserve_auxiliary_alternative<S, D: Eq, F>(group: &mut [(JapaneseLookupHit, S, D, F)]) {
    if group.len() < 3 {
        return;
    }
    let Some(aux) = group.iter().position(|(hit, ..)| {
        hit.transformations.is_empty()
            && crate::language::normalize::is_auxiliary_spelling(&hit.normalizations, &hit.hit.term)
    }) else {
        return;
    };
    let slot = group[..aux]
        .iter()
        .rposition(|(hit, _, dict, _)| {
            *dict != group[aux].2
                || (hit.normalizations.is_empty() && hit.transformations.is_empty())
        })
        .map_or(1, |index| index + 1);
    if slot < aux {
        group[slot..=aux].rotate_right(1);
    }
}

/// A cheaper て trace can mask a contracted たい. Move the preferred trace into the same article's
/// slot before deduplication, preserving the article order and keeping both lookup paths analyzer-independent.
fn prefer_desire_trace<S, D, F>(text: &str, group: &mut [(JapaneseLookupHit, S, D, F)]) {
    if !group
        .first()
        .is_some_and(|(hit, ..)| deinflect::desire_before_final_na(text, hit.span))
    {
        return;
    }
    let mut te = FxHashMap::default();
    for index in 0..group.len() {
        let hit = &group[index].0;
        let key = (hit.hit.entry.snapshot().clone(), hit.hit.entry.id());
        match hit.transformations.as_slice() {
            [first, ..] if first.inflection == Inflection::Te => {
                te.entry(key).or_insert(index);
            }
            [first, second, ..]
                if first.inflection == Inflection::SoundChange
                    && second.inflection == Inflection::Desiderative =>
            {
                if let Some(slot) = te.remove(&key) {
                    group.swap(slot, index);
                }
            }
            _ => {}
        }
    }
}

/// A hit reached by stripping お/ご/御 never outranks a literal hit of the same span.
fn polite_prefix(hit: &JapaneseLookupHit) -> bool {
    hit.normalizations
        .iter()
        .any(|s| s.rule == crate::NormalizationRule::PolitePrefix)
}

/// An emphatic spelling reduction (dropping っ/ッ or stretching) never outranks a direct hit of the same span.
fn colloquial_spelling(hit: &JapaneseLookupHit) -> bool {
    hit.normalizations.iter().any(|s| {
        matches!(
            s.rule,
            NormalizationRule::EmphaticSequence | NormalizationRule::ColloquialAuxiliary
        )
    })
}

/// Stripping ・/゠ never outranks a headword that keeps the separator in the same span.
fn middle_dot(hit: &JapaneseLookupHit) -> bool {
    hit.normalizations
        .iter()
        .any(|s| s.rule == crate::NormalizationRule::MiddleDot)
}

/// Expanding 々/ゝ/ゞ/ヽ/ヾ never outranks a headword that keeps the iteration mark in the same span.
fn iteration_marks(hit: &JapaneseLookupHit) -> bool {
    hit.normalizations
        .iter()
        .any(|s| s.rule == crate::NormalizationRule::IterationMarks)
}

fn reverse_kana(hit: &JapaneseLookupHit) -> bool {
    hit.normalizations
        .iter()
        .any(|s| s.rule == crate::NormalizationRule::HiraganaToKatakana)
}

/// Surface tense, polarity and politeness do not change the lexical predicate.
/// An additional auxiliary interpretation needs stronger evidence than frequency.
fn auxiliary_depth(hit: &JapaneseLookupHit) -> usize {
    use crate::Inflection::*;
    hit.transformations
        .iter()
        .filter(|step| {
            matches!(
                step.inflection,
                Potential
                    | Passive
                    | Causative
                    | CausativePassive
                    | Desiderative
                    | ApparentDesire
                    | Progressive
                    | Completion
                    | Preparation
                    | Excessive
                    | ShortCausative
                    | Contemptuous
                    | Attempt
                    | DirectionalAway
                    | DirectionalToward
                    | Benefactive
                    | FavorReceived
                    | FavorAsked
                    | Resultative
                    | Easy
                    | Hard
                    | Obligation
                    | Degree
                    | Tendency
                    | LeftAsIs
                    | Honorific
                    | Humble
            )
        })
        .count()
}

const PARTICLE_CAPTURE_SUFFIXES: &str = "はがをにでともねよのて";

fn is_kana_folded_hit(hit: &JapaneseLookupHit) -> bool {
    hit.normalizations.iter().any(|step| {
        matches!(
            step.rule,
            NormalizationRule::HiraganaToKatakana | NormalizationRule::KatakanaToHiragana
        )
    })
}

fn promote_word_hits(
    hits: &mut [JapaneseLookupHit],
    term: &str,
    reading: &str,
    preferred_span: Utf8Span,
) {
    let mut next_front = 0;
    for index in 0..hits.len() {
        if hits[index].hit.term == term
            && hits[index].hit.reading == reading
            && hits[index].span == preferred_span
        {
            if index != next_front {
                hits[next_front..=index].rotate_right(1);
            }
            next_front += 1;
        }
    }
    let tail_start = next_front;
    for index in tail_start..hits.len() {
        if hits[index].hit.term == term && hits[index].hit.reading == reading {
            if index != next_front {
                hits[next_front..=index].rotate_right(1);
            }
            next_front += 1;
        }
    }
}

/// When a kana-folded forward hit swallows a trailing particle (`ランが` → `蘭画`, `あると` → `アルト`), promote the
/// exact full katakana word when the tap sits inside continuous katakana (`プラン`), or otherwise the literal word
/// before the particle (`有る`), without extra dictionary queries.
pub(super) fn promote_over_particle_capture(
    text: &str,
    tap: usize,
    hits: &mut [JapaneseLookupHit],
) {
    let Some(first) = hits.first() else {
        return;
    };
    let start = first.span.start().get();
    let end = first.span.end().get();
    if start != tap {
        return;
    }
    let lead_is_kana_folded = hits
        .iter()
        .filter(|hit| hit.hit.term == first.hit.term && hit.hit.reading == first.hit.reading)
        .all(is_kana_folded_hit);
    if !lead_is_kana_folded {
        return;
    }
    let Some(fragment) = text.get(start..end) else {
        return;
    };
    let Some((edge, suffix)) = fragment.char_indices().next_back() else {
        return;
    };
    if !PARTICLE_CAPTURE_SUFFIXES.contains(suffix) || fragment[..edge].chars().count() < 2 {
        return;
    }
    let literal = &fragment[..edge];
    let short_end = start + edge;
    let full_katakana = text
        .get(..short_end)
        .and_then(|prefix| {
            prefix
                .char_indices()
                .rev()
                .take_while(
                    |&(_, ch)| matches!(ch, '\u{30a1}'..='\u{30fa}' | '\u{30fc}'..='\u{30fe}'),
                )
                .last()
        })
        .map(|(index, _)| index)
        .filter(|&run_start| run_start < tap)
        .and_then(|run_start| {
            let surface = text.get(run_start..short_end)?;
            hits.iter().find_map(|hit| {
                let is_exact = hit.span.start().get() == run_start
                    && hit.span.end().get() == short_end
                    && hit.hit.term == surface
                    && hit.normalizations.is_empty()
                    && hit.transformations.is_empty();
                is_exact.then(|| (hit.hit.term.clone(), hit.hit.reading.clone(), hit.span))
            })
        });
    let target = full_katakana.or_else(|| {
        hits.iter().skip(1).find_map(|hit| {
            let is_exact = hit.span.start().get() == tap
                && hit.span.end().get() == short_end
                && hit.normalizations.is_empty()
                && hit.transformations.is_empty()
                && (hit.hit.term == literal || hit.hit.reading == literal);
            is_exact.then(|| (hit.hit.term.clone(), hit.hit.reading.clone(), hit.span))
        })
    });
    if let Some((term, reading, span)) = target {
        promote_word_hits(hits, &term, &reading, span);
    }
}

fn is_compound_auxiliary(inflection: Inflection) -> bool {
    matches!(
        inflection,
        Inflection::Excessive
            | Inflection::Attempt
            | Inflection::DirectionalAway
            | Inflection::DirectionalToward
            | Inflection::Benefactive
            | Inflection::FavorReceived
            | Inflection::FavorAsked
            | Inflection::Resultative
            | Inflection::Easy
            | Inflection::Hard
            | Inflection::Tendency
            | Inflection::LeftAsIs
            | Inflection::Completion
            | Inflection::Preparation
    )
}

fn is_suppletive_dekiru(step: &DeinflectionStep) -> bool {
    step.inflection == Inflection::Potential && step.from == "できる" && step.to == "する"
}

fn is_nested_compound_step(step: &DeinflectionStep) -> bool {
    is_compound_auxiliary(step.inflection) || is_suppletive_dekiru(step)
}

fn deinflection_steps_match(left: &[DeinflectionStep], right: &[DeinflectionStep]) -> bool {
    left.len() == right.len()
        && left.iter().zip(right.iter()).all(|(a, b)| {
            a.from == b.from
                && a.to == b.to
                && a.inflection == b.inflection
                && a.required_class == b.required_class
        })
}

/// When the leading deinflected hit passes through a lexicalized compound expression of the exact same span via
/// compound/auxiliary steps (`出て来ていた`: `出て来る` before `出る`), promote that expression while preserving the
/// relative order of all other hits.
pub(super) fn promote_nested_compound_word(hits: &mut [JapaneseLookupHit]) {
    let Some(lead) = hits.first() else {
        return;
    };
    if lead.transformations.is_empty() {
        return;
    }
    let span = lead.span;
    let mut best: Option<(usize, usize)> = None;
    for (index, hit) in hits.iter().enumerate().skip(1) {
        if hit.span != span {
            continue;
        }
        if hit.hit.term == lead.hit.term && hit.hit.reading == lead.hit.reading {
            continue;
        }
        let prefix_len = hit.transformations.len();
        if prefix_len >= lead.transformations.len() {
            continue;
        }
        if hit.normalizations != lead.normalizations && !hit.normalizations.is_empty() {
            continue;
        }
        if !deinflection_steps_match(&lead.transformations[..prefix_len], &hit.transformations) {
            continue;
        }
        let extra = &lead.transformations[prefix_len..];
        if !extra.iter().all(is_nested_compound_step) {
            continue;
        }
        let pivot = &extra[0].from;
        let matches_pivot = if prefix_len == 0 && !is_suppletive_dekiru(&extra[0]) {
            // Literal surface matches require exact headword spelling to avoid kanji homophones (e.g. 気安い).
            hit.hit.term == *pivot
        } else {
            hit.hit.term == *pivot || hit.hit.reading == *pivot
        };
        if !matches_pivot {
            continue;
        }
        if best.is_none_or(|(_, best_len)| prefix_len < best_len) {
            best = Some((index, prefix_len));
        }
    }
    if let Some((index, _)) = best {
        let term = hits[index].hit.term.clone();
        let reading = hits[index].hit.reading.clone();
        promote_word_hits(hits, &term, &reading, span);
    }
}

/// When a tap lands on the second particle of a sentence-final or quoted particle pair (`かな？`, `よね。`, `だよね。`,
/// `かなと思っ`), promote the literal local particle (`な`, `ね`, `よ`) over the enclosing pair.
pub(super) fn promote_final_particle_tail(text: &str, tap: usize, hits: &mut [JapaneseLookupHit]) {
    let Some(first) = hits.first() else {
        return;
    };
    let start = first.span.start().get();
    let end = first.span.end().get();
    if start >= tap || end <= tap {
        return;
    }
    let Some(tail) = text.get(tap..end) else {
        return;
    };
    if tail.chars().count() != 1 {
        return;
    }
    let Some(fragment) = text.get(start..end) else {
        return;
    };
    if !matches!(fragment, "かな" | "よね" | "かよ" | "かね" | "だよね")
        || first.hit.term != fragment
        || !first.normalizations.is_empty()
        || !first.transformations.is_empty()
    {
        return;
    }
    let after = text.get(end..).unwrap_or("");
    let at_clause_end = after.is_empty()
        || ["と思", "とおも"]
            .iter()
            .any(|quote| after.starts_with(quote))
        || after.starts_with("って")
        || after
            .chars()
            .next()
            .is_some_and(|ch| "。！？…「」』）\n、".contains(ch));
    if !at_clause_end {
        return;
    }
    let target = hits.iter().skip(1).find_map(|hit| {
        let is_exact = hit.span.start().get() == tap
            && hit.span.end().get() == end
            && hit.normalizations.is_empty()
            && hit.transformations.is_empty()
            && hit.hit.term == tail;
        is_exact.then(|| (hit.hit.term.clone(), hit.hit.reading.clone(), hit.span))
    });
    if let Some((term, reading, span)) = target {
        promote_word_hits(hits, &term, &reading, span);
    }
}
