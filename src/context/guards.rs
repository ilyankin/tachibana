//! When the proposal is not trusted: each guard restores the lexical/frequency order and names its reason as a
//! [`ContextFallback`].

use super::{
    AnalyzedToken, ContextFallback,
    boundaries::{Context, proposal, repair_particle_boundary, starts_at_boundary},
    candidate::Candidate,
    pos::Word,
};
use crate::InflectionClass;
use std::ops::Range;

fn conflicting_shortening(candidates: &[Candidate], order: &[usize], context: &Context) -> bool {
    let Some(&first) = order.first() else {
        return false;
    };
    let (baseline, proposed) = (&candidates[0], &candidates[first]);
    let Some(last) = baseline.steps.last() else {
        return false;
    };
    if first == 0
        || context.start != Some(baseline.span.start)
        || baseline.span.start != proposed.span.start
        || !(baseline.span.start < proposed.span.end && proposed.span.end < baseline.span.end)
    {
        return false;
    }
    let expected = match last.required_class {
        InflectionClass::Godan
        | InflectionClass::Ichidan
        | InflectionClass::Suru
        | InflectionClass::Zuru
        | InflectionClass::Kuru => Word::Verb,
        InflectionClass::IAdjective => Word::Adjective,
    };
    // The guard distrusts the analyzer on open-class words (かさんできた: Sudachi reads かさん as an adverb). It does not
    // second-guess a particle or an auxiliary: a verb form that starts inside one (薙いでください inside the ない of
    // 食べないでください) is a homophone.
    context
        .target()
        .is_some_and(|target| target.word() != expected && !target.is_grammatical())
}

/// The proposal keeps at least the common stem of the inflected surface and its lemma.
fn reaches_stem(baseline: &Candidate, proposed: &Candidate) -> bool {
    let (Some(first), Some(last)) = (baseline.steps.first(), baseline.steps.last()) else {
        return false;
    };
    if !baseline.normalizations.is_empty() || first.from != baseline.surface {
        return false;
    }
    let common: usize = baseline
        .surface
        .chars()
        .zip(last.to.chars())
        .take_while(|(a, b)| a == b)
        .map(|(a, _)| a.len_utf8())
        .sum();
    common > 0 && proposed.span.end >= baseline.span.start + common
}

/// Context order with the particle repair; `true` when the POS guard vetoed it.
fn stem_guarded(text: &str, candidates: &[Candidate], context: &Context) -> (Vec<usize>, bool) {
    let repaired = repair_particle_boundary(text, context);
    let order = proposal(candidates, &repaired);
    if conflicting_shortening(candidates, &order, &repaired)
        && reaches_stem(&candidates[0], &candidates[order[0]])
    {
        return ((0..candidates.len()).collect(), true);
    }
    (order, false)
}

/// The analyzer confirms a normalized proposal at a repaired boundary with a literal lemma.
fn supported(text: &str, candidate: &Candidate, context: &Context) -> bool {
    if context.target().is_none_or(|target| target.oov) || candidate.normalizations.is_empty() {
        return false;
    }
    let Some(word) = candidate.normalization_target() else {
        return false;
    };
    if candidate
        .steps
        .first()
        .is_some_and(|step| step.from != word)
    {
        return false;
    }
    let repaired = repair_particle_boundary(text, context);
    starts_at_boundary(candidate, &repaired)
        && candidate
            .entries
            .iter()
            .any(|(term, _)| repaired.lemmas.contains(term))
}

/// The proposal, or the lexical order when the POS guard, an OOV tap or an unsupported normalized span rejects it.
pub(super) fn confidence_guarded(
    text: &str,
    candidates: &[Candidate],
    context: &Context,
    particle_capture: bool,
    fallbacks: &mut Vec<ContextFallback>,
) -> Vec<usize> {
    let (order, vetoed) = stem_guarded(text, candidates, context);
    if vetoed {
        fallbacks.push(ContextFallback::InflectionPosConflict);
    }
    let Some(&first) = order.first() else {
        return order;
    };
    let oov = context.target().is_some_and(|target| target.oov);
    let normalized_span_changed =
        !candidates[0].normalizations.is_empty() && candidates[first].span != candidates[0].span;
    if !oov
        && (!normalized_span_changed
            || supported(text, &candidates[first], context)
            || (particle_capture && captures_particle(&candidates[0], context)))
    {
        return order;
    }
    if oov {
        fallbacks.push(ContextFallback::AnalyzerOov);
    }
    if normalized_span_changed {
        fallbacks.push(ContextFallback::UnsupportedNormalizedSpan);
    }
    (0..candidates.len()).collect()
}

/// A particle token lies at the start or the end of the candidate's span and the span reaches past it, while no
/// headword of the candidate spells that particle at the same edge, so the candidate reads the particle as part of a
/// word: `は` + `いつ` as `ハイツ`, `ある` + `と` as `アルト`, sentence-final `ね` in `なったね` as `菜種`. A headword that keeps the particle (`二度と` for
/// `２度と`) is a word with it. A conjunctive `て` closing a deinflected expression counts as captured too: on a tap
/// on `言っ` in `ハッキリ言って` the analyzer's `言う` leads, as it does for `はっきり言って`. The particle must be
/// spelled as its normalized form: Sudachi reads an elongated `しー` in `肉々しー` as a particle, and there the
/// normalized word is right.
fn captures_particle(candidate: &Candidate, context: &Context) -> bool {
    let span = &candidate.span;
    context.tokens.iter().any(|token| {
        if token.word() != Word::Particle
            || token.surface != token.normalized
            || token.begin() >= token.end()
            || token.begin() < span.start
            || token.end() > span.end
            || token.end() - token.begin() == span.len()
        {
            return false;
        }
        let surface = token.surface.as_str();
        let spelled = |edge: fn(&str, &str) -> bool| {
            candidate
                .entries
                .iter()
                .any(|(term, _)| edge(term, surface))
        };
        (token.begin() == span.start && !spelled(|term, particle| term.starts_with(particle)))
            || (token.end() == span.end && !spelled(|term, particle| term.ends_with(particle)))
    })
}

pub(super) fn particle_inside_literal_word(
    candidates: &[Candidate],
    order: &[usize],
    context: &Context,
) -> bool {
    let Some(&first) = order.first().filter(|&&first| first != 0) else {
        return false;
    };
    let (baseline, proposed) = (&candidates[0], &candidates[first]);
    // Only a run of particles and auxiliaries reads as one word (には, のだ, だけど). A word that ends inside a token
    // (があ in 基準があるが) or takes in a content word (はし over は+し in 私はしない) is a homophone.
    let covered: Vec<_> = context
        .tokens
        .iter()
        .filter(|token| baseline.span.contains(&token.begin()))
        .collect();
    baseline.literal()
        && baseline.span.start == proposed.span.start
        && proposed.span.end < baseline.span.end
        && context.target().is_some_and(AnalyzedToken::is_grammatical)
        && covered
            .last()
            .is_some_and(|last| last.end() == baseline.span.end)
        && covered.iter().all(|token| token.is_grammatical())
}

/// Non-empty tokens exactly covering `span`, contiguous and free of grammatical tokens.
fn literal_token_group(context: &Context, span: &Range<usize>) -> bool {
    let group: Vec<_> = context
        .tokens
        .iter()
        .filter(|token| token.begin() < token.end() && span.contains(&token.begin()))
        .collect();
    let (Some(first), Some(last)) = (group.first(), group.last()) else {
        return false;
    };
    first.begin() == span.start
        && last.end() == span.end
        && group
            .windows(2)
            .all(|pair| pair[0].end() == pair[1].begin())
        && group.iter().all(|token| {
            !(token.is_grammatical() || matches!(token.word(), Word::Symbol | Word::Blank))
        })
}

/// The reasons to keep a literal or normalized first hit whole instead of the fragment the proposal puts first.
pub(super) fn whole_entry_protection(
    candidates: &[Candidate],
    order: &[usize],
    context: &Context,
) -> Vec<ContextFallback> {
    let mut reasons = Vec::new();
    let Some(&first) = order.first().filter(|&&first| first != 0) else {
        return reasons;
    };
    let (baseline, proposed) = (&candidates[0], &candidates[first]);
    let (span, inner) = (&baseline.span, &proposed.span);
    if !(span.start <= inner.start
        && inner.start < inner.end
        && inner.end <= span.end
        && span != inner)
    {
        return reasons;
    }
    let literal = baseline.literal();
    if literal
        && context
            .target()
            .is_some_and(|target| target.word() == Word::Suffix)
        && context
            .start
            .is_some_and(|start| span.start < start && start == inner.start)
        && literal_token_group(context, span)
    {
        reasons.push(ContextFallback::SuffixInsideLiteralWord);
    }
    if literal && baseline.has_form_of && literal_token_group(context, span) {
        reasons.push(ContextFallback::LiteralFormOfFragment);
    }
    if inner.start == span.start
        && baseline
            .canonical_normalization()
            .is_some_and(|key| proposed.canonical_normalization() == Some(key))
        && baseline.article == proposed.article
    {
        reasons.push(ContextFallback::SameArticleNormalization);
    }
    reasons
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{EntryId, EntryRef, SnapshotId, Utf8Offset, Utf8Span};
    use std::str::FromStr;

    const NOUN: [&str; 2] = ["名詞", "普通名詞"];
    const BINDING: [&str; 2] = ["助詞", "係助詞"];
    const CASE: [&str; 2] = ["助詞", "格助詞"];
    const CONJUNCTIVE: [&str; 2] = ["助詞", "接続助詞"];
    const VERB: [&str; 2] = ["動詞", "一般"];

    /// Consecutive tokens of `text`, each given as surface, lemma (also its normalized form) and two POS levels.
    fn tokens(text: &str, pieces: &[(&str, &str, [&str; 2])]) -> Vec<AnalyzedToken> {
        let mut start = 0;
        pieces
            .iter()
            .map(|&(surface, lemma, [pos0, pos1])| {
                let end = start + surface.len();
                let pos = [pos0, pos1, "*", "*", "*", "*"].map(String::from).to_vec();
                let span = Utf8Span::new(text, start..end).unwrap();
                start = end;
                AnalyzedToken::new(surface, span)
                    .with_lemma(lemma)
                    .with_normalized(lemma)
                    .with_pos(pos)
            })
            .collect()
    }

    /// Whether a candidate over `span` with headword `term` captures a particle of `tokens` for a tap at `tap`.
    fn captures(
        text: &str,
        tokens: &[AnalyzedToken],
        tap: usize,
        span: Range<usize>,
        term: &str,
    ) -> bool {
        let context = Context::new(Utf8Offset::new(text, tap).unwrap(), tokens, false);
        let article = EntryRef {
            snapshot: SnapshotId::from_str("00000000-0000-0000-0000-000000000000").unwrap(),
            entry: EntryId(1),
        };
        let candidate = Candidate {
            span: span.clone(),
            surface: &text[span],
            term,
            entries: vec![(term, "")],
            has_form_of: false,
            article: &article,
            steps: &[],
            normalizations: &[],
        };
        captures_particle(&candidate, &context)
    }

    #[test]
    fn a_normalized_word_over_a_particle_captures_it() {
        // 彼はいつ: ハイツ reads は + いつ; あると: アルト reads ある + と; 言って: て closes the inflection.
        let text = "彼はいつ";
        let pieces = tokens(
            text,
            &[
                ("彼", "彼", NOUN),
                ("は", "は", BINDING),
                ("いつ", "いつ", NOUN),
            ],
        );
        assert!(captures(text, &pieces, 6, 3..12, "ハイツ"));
        let text = "あると";
        let pieces = tokens(text, &[("ある", "ある", VERB), ("と", "と", CASE)]);
        assert!(captures(text, &pieces, 0, 0..9, "アルト"));
        let text = "言って";
        let pieces = tokens(text, &[("言っ", "言う", VERB), ("て", "て", CONJUNCTIVE)]);
        assert!(captures(text, &pieces, 0, 0..9, "言う"));
    }

    #[test]
    fn a_sentence_final_particle_is_captured_too() {
        // なったね: 菜種 reads なっ + た + ね.
        let text = "なったね";
        let pieces = tokens(
            text,
            &[
                ("なっ", "なる", VERB),
                ("た", "た", ["助動詞", "*"]),
                ("ね", "ね", ["助詞", "終助詞"]),
            ],
        );
        assert!(captures(text, &pieces, 0, 0..12, "菜種"));
    }

    #[test]
    fn a_headword_that_spells_the_particle_keeps_it() {
        // ２度と: 二度と ends with the particle と, so the word holds it.
        let text = "２度と";
        let pieces = tokens(
            text,
            &[("２", "２", NOUN), ("度", "度", NOUN), ("と", "と", CASE)],
        );
        assert!(!captures(text, &pieces, 3, 0..9, "二度と"));
    }

    #[test]
    fn a_particle_respelled_by_the_analyzer_is_not_captured() {
        // 肉々しー: Sudachi reads しー as a particle normalized to し; the normalized 肉々しい is right.
        let text = "肉々しー";
        let mut pieces = tokens(
            text,
            &[
                ("肉", "肉", NOUN),
                ("々", "々", ["補助記号", "一般"]),
                ("しー", "しー", CONJUNCTIVE),
            ],
        );
        pieces[2].normalized = "し".into();
        assert!(!captures(text, &pieces, 0, 0..text.len(), "肉々しい"));
    }
}
