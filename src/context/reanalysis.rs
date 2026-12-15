//! Confirm alternative boundaries with one spelling probe per eligible rule.
//! All returned positions refer to candidates from the original analysis.
use super::{
    AnalyzedToken, SpellingProbe, boundaries::Context, candidate::Candidate, hiragana, is_kana,
    pos::Word,
};
use crate::{Error, NormalizationRule, Utf8Offset};
use std::ops::Range;

/// Reanalyze a spelling for confirmation only. The original spans and the candidate pool stay unchanged.
fn analyze_spelling(
    text: &str,
    span: Range<usize>,
    spelling: &str,
    analyzer: &mut SpellingProbe<'_>,
) -> Result<Vec<AnalyzedToken>, Error> {
    let normalized = format!("{}{spelling}{}", &text[..span.start], &text[span.end..]);
    analyzer.analyze(&normalized)
}

/// A noun before the split and a copula after it distinguish 素人みてーな顔 from 映画をみてーな.
/// Only reanalyze when the stem or the copula may have merged with a neighbor (夢み + てー, なこ + と).
pub(super) fn prefer_split_comparison(
    text: &str,
    candidates: &[Candidate],
    context: &Context,
    order: &mut [usize],
    analyzer: &mut SpellingProbe<'_>,
) -> Result<bool, Error> {
    let Some(index) = context.target_index() else {
        return Ok(false);
    };
    let tokens = context.tokens;
    let start = if tokens[index].is_te() {
        index.saturating_sub(1)
    } else {
        index
    };
    let Some([stem, te, right]) = tokens.get(start..start + 3) else {
        return Ok(false);
    };
    let copula = |t: &AnalyzedToken| t.word() == Word::Auxiliary && t.lemma == "だ";
    if stem.word() != Word::Verb
        || !te.is_te()
        || stem.end() != te.begin()
        || te.end() != right.begin()
        || [stem, te, right].iter().any(|t| t.oov)
        || !(copula(right)
            || (right.surface.starts_with('な') && right.surface.len() > 'な'.len_utf8()))
    {
        return Ok(false);
    }
    let Some(slot) = order.iter().position(|&i| {
        let c = &candidates[i];
        c.span.end == te.end()
            && stem.span.range().contains(&c.span.start)
            && c.steps.is_empty()
            && crate::language::normalize::is_auxiliary_spelling(c.normalizations, c.term)
    }) else {
        return Ok(false);
    };
    let candidate = &candidates[order[slot]];
    let noun_before =
        |t: &AnalyzedToken| !t.oov && t.word() == Word::Noun && t.end() == candidate.span.start;
    if candidate.span.start == stem.begin() && copula(right) {
        if !start
            .checked_sub(1)
            .is_some_and(|i| noun_before(&tokens[i]))
        {
            return Ok(false);
        }
    } else {
        let repaired = analyze_spelling(text, candidate.span.clone(), candidate.term, analyzer)?;
        let end = candidate.span.start + candidate.term.len();
        if !repaired.windows(3).any(|group| {
            let (left, aux, after) = (&group[0], &group[1], &group[2]);
            noun_before(left)
                && !aux.oov
                && aux.is_auxiliary_stem()
                && aux.span.range() == (candidate.span.start..end)
                && aux.surface == candidate.term
                && !after.oov
                && after.begin() == end
                && copula(after)
        }) {
            return Ok(false);
        }
    }
    order[..=slot].rotate_right(1);
    Ok(true)
}

/// If a literal interjection crosses the tap from the left (はは in 新幹線ははやーい), offer the literal
/// adjective at the tap second. Retokenizing its ordinary spelling can confirm the alternative particle
/// boundary, but the original interjection can also be valid in unpunctuated dialogue.
pub(super) fn prefer_tapped_adjective(
    text: &str,
    position: Utf8Offset,
    candidates: &[Candidate<'_>],
    context: &Context<'_>,
    order: &mut [usize],
    analyzer: &mut SpellingProbe<'_>,
) -> Result<(), Error> {
    let tap = position.get();
    let (Some(&first @ 1..), Some(token)) = (order.first(), context.target()) else {
        return Ok(());
    };
    let (baseline, proposed) = (&candidates[0], &candidates[first]);
    if token.oov
        || token.word() != Word::Interjection
        || !proposed.literal()
        || proposed.span != token.span.range()
        || !baseline.literal()
        || !baseline.has_form_of
        || baseline.term == proposed.term
        || baseline.span.start != tap
        || !(proposed.span.start < tap
            && tap < proposed.span.end
            && proposed.span.end < baseline.span.end)
    {
        return Ok(());
    }
    let Some(slot @ 2..) = order.iter().position(|&index| index == 0) else {
        return Ok(());
    };
    let Some(spelling) = candidates.iter().find_map(|candidate| {
        if candidate.span != baseline.span
            || candidate
                .normalizations
                .iter()
                .any(|step| step.rule != NormalizationRule::ProlongedSound)
        {
            return None;
        }
        let spelling = candidate.canonical_normalization()?;
        baseline.entries[1..]
            .contains(&(candidate.term, spelling))
            .then_some(spelling)
    }) else {
        return Ok(());
    };

    let tokens = analyze_spelling(text, baseline.span.clone(), spelling, analyzer)?;
    let particle_start = proposed.span.start;
    let adjective_end = tap + spelling.len();
    let confirmed = tokens.windows(2).any(|pair| {
        let (particle, adjective) = (&pair[0], &pair[1]);
        !particle.oov
            && particle.word() == Word::Particle
            && particle.span.range() == (particle_start..tap)
            && particle.surface == text[particle_start..tap]
            && !adjective.oov
            && adjective.word() == Word::Adjective
            && adjective.span.range() == (tap..adjective_end)
            && adjective.surface == spelling
    });
    if confirmed {
        order[1..=slot].rotate_right(1);
    }
    Ok(())
}

/// A token may absorb the final い of an adjective into a following kana noun.
/// Probe only the first dictionary spelling at that cut. The replacement can
/// change byte length, so compare its end in the probe's own coordinates.
pub(super) fn adjective_noun(
    text: &str,
    candidates: &[Candidate<'_>],
    context: &Context<'_>,
    order: &[usize],
    analyzer: &mut SpellingProbe<'_>,
) -> Result<Option<usize>, Error> {
    let Some(&leader) = order.first() else {
        return Ok(None);
    };
    let leading_start = candidates[leader].span.start;
    let Some(index) = context.target_index() else {
        return Ok(None);
    };
    let tokens = context.tokens;
    let head = if tokens[index].is_nominal_suffix() {
        index.saturating_sub(1)
    } else {
        index
    };
    let Some(previous) = head.checked_sub(1).map(|i| &tokens[i]) else {
        return Ok(None);
    };
    let token = &tokens[head];
    let start = token.begin();
    if token.oov || token.word() != Word::Noun || previous.end() != start || previous.oov {
        return Ok(None);
    }
    // A prefix analysis may leave part of the adjective stem inside the kana noun.
    // Use one cut only, and require the probe to reconstruct the entire adjective.
    let cut = if previous.is_common_noun() && token.surface.starts_with('い') {
        start + 'い'.len_utf8()
    } else if previous.word() == Word::Prefix && is_kana(&token.surface) {
        let Some((stem, _)) = token.surface.split_once('い') else {
            return Ok(None);
        };
        start + stem.len() + 'い'.len_utf8()
    } else {
        return Ok(None);
    };
    if !(start..=cut).contains(&leading_start)
        && !(head < index && leading_start == tokens[index].begin())
    {
        return Ok(None);
    }
    let tail = if tokens
        .get(head + 1)
        .is_some_and(|next| next.is_nominal_suffix() && !next.oov && next.begin() == token.end())
    {
        head + 1
    } else {
        head
    };
    let end = tokens[tail].end();
    if index > tail
        || cut >= end
        || !tokens
            .get(tail + 1)
            .is_some_and(|t| !t.oov && t.begin() == end && t.is_particle())
    {
        return Ok(None);
    }
    let Some(slot) = order.iter().position(|&i| {
        let c = &candidates[i];
        c.span == (cut..end)
            && c.exact()
            && is_kana(c.surface)
            && c.term.chars().any(crate::language::normalize::is_kanji)
    }) else {
        return Ok(None);
    };
    let noun = &candidates[order[slot]];
    let probe = analyze_spelling(text, noun.span.clone(), noun.term, analyzer)?;
    let confirmed = probe.windows(2).any(|pair| {
        let (adj, n) = (&pair[0], &pair[1]);
        !adj.oov
            && adj.word() == Word::Adjective
            && adj.span.range() == (previous.begin()..cut)
            && !n.oov
            && n.is_common_noun()
            && n.span.range() == (cut..cut + noun.term.len())
            && n.surface == noun.term
            && hiragana(&n.reading) == hiragana(noun.surface)
    });
    Ok(confirmed.then_some(slot))
}
