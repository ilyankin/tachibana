//! When the proposal is not trusted: each guard restores the lexical/frequency order and names its reason as a
//! [`ContextFallback`].

use super::{
    AnalyzedToken, ContextFallback,
    boundaries::{Context, proposal, repair_particle_boundary, starts_at_boundary},
    candidate::Candidate,
    pos::{Particle, Word},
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
/// word: `は` + `いつ` as `ハイツ`, `ある` + `と` as `アルト`. A headword that keeps the particle (`二度と` for
/// `２度と`) is a word with it. A conjunctive `て` or `ば` right after a verb closes the inflection of a deinflected
/// headword that ends with that verb (`ハッキリ言って` for `はっきり言う`). The light verb
/// `する` is left out: `カットして` read as `可とする` is a misread noun, not an expression. The particle must be
/// spelled as its normalized form: Sudachi reads an elongated `しー` in `肉々しー` as a particle, and there the
/// normalized word is right.
fn captures_particle(candidate: &Candidate, context: &Context) -> bool {
    let span = &candidate.span;
    context.tokens.iter().any(|token| {
        if token.particle().is_none()
            || token.surface != token.normalized
            || token.begin() >= token.end()
            || token.begin() < span.start
            || token.end() > span.end
            || token.end() - token.begin() == span.len()
        {
            return false;
        }
        let surface = token.surface.as_str();
        let at_start = token.begin() == span.start
            && !candidate
                .entries
                .iter()
                .any(|(term, _)| term.starts_with(surface));
        // The verb right before the particle, tapped or not: `クジを引いて` keeps `くじを引く` on a tap on `クジ`.
        let inflection = !candidate.steps.is_empty()
            && token.particle() == Some(Particle::Conjunctive)
            && context.tokens.iter().any(|verb| {
                verb.end() == token.begin()
                    && verb.begin() < verb.end()
                    && verb.normalized != "為る"
                    && candidate.entries.iter().any(|(term, _)| {
                        term.ends_with(verb.lemma.as_str())
                            || term.ends_with(verb.normalized.as_str())
                    })
            });
        let at_end = token.end() == span.end
            && !inflection
            && !candidate
                .entries
                .iter()
                .any(|(term, _)| term.ends_with(surface));
        at_start || at_end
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
    baseline.literal()
        && baseline.span.start == proposed.span.start
        && proposed.span.end < baseline.span.end
        && context.target().is_some_and(AnalyzedToken::is_grammatical)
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
    use crate::{
        DeinflectionStep, EntryId, EntryRef, Inflection, SnapshotId, Utf8Offset, Utf8Span,
    };
    use std::str::FromStr;

    /// Consecutive tokens of `text`, each given as surface, lemma (also its normalized form) and two POS levels.
    fn tokens(text: &str, pieces: &[(&str, &str, &str, &str)]) -> Vec<AnalyzedToken> {
        let mut start = 0;
        pieces
            .iter()
            .map(|&(surface, lemma, pos0, pos1)| {
                let end = start + surface.len();
                let pos = [pos0, pos1, "*", "*", "*", "*"].map(String::from).to_vec();
                let token = AnalyzedToken::new(
                    surface,
                    lemma,
                    lemma,
                    pos,
                    Utf8Span::new(text, start..end).unwrap(),
                    false,
                );
                start = end;
                token
            })
            .collect()
    }

    fn captures(
        text: &str,
        pieces: &[(&str, &str, &str, &str)],
        tap: usize,
        span: Range<usize>,
        term: &str,
        steps: &[DeinflectionStep],
    ) -> bool {
        let tokens = tokens(text, pieces);
        let context = Context::new(Utf8Offset::new(text, tap).unwrap(), &tokens, false);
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
            steps,
            normalizations: &[],
        };
        captures_particle(&candidate, &context)
    }

    const NOUN: (&str, &str) = ("名詞", "普通名詞");
    const BINDING: (&str, &str) = ("助詞", "係助詞");
    const CASE: (&str, &str) = ("助詞", "格助詞");
    const CONJUNCTIVE: (&str, &str) = ("助詞", "接続助詞");
    const VERB: (&str, &str) = ("動詞", "一般");

    #[test]
    fn a_normalized_word_over_a_particle_captures_it() {
        // 彼はいつ: ハイツ reads は + いつ; あると: アルト reads ある + と.
        let text = "彼はいつ";
        let pieces = [
            ("彼", "彼", NOUN.0, NOUN.1),
            ("は", "は", BINDING.0, BINDING.1),
            ("いつ", "いつ", NOUN.0, NOUN.1),
        ];
        assert!(captures(text, &pieces, 6, 3..12, "ハイツ", &[]));
        let text = "あると";
        let pieces = [
            ("ある", "ある", VERB.0, VERB.1),
            ("と", "と", CASE.0, CASE.1),
        ];
        assert!(captures(text, &pieces, 0, 0..9, "アルト", &[]));
    }

    #[test]
    fn a_headword_that_spells_the_particle_keeps_it() {
        // ２度と: 二度と ends with the particle と, so the word holds it.
        let text = "２度と";
        let pieces = [
            ("２", "２", NOUN.0, NOUN.1),
            ("度", "度", NOUN.0, NOUN.1),
            ("と", "と", CASE.0, CASE.1),
        ];
        assert!(!captures(text, &pieces, 3, 0..9, "二度と", &[]));
    }

    #[test]
    fn a_particle_respelled_by_the_analyzer_is_not_captured() {
        // 肉々しー: Sudachi reads しー as a particle normalized to し; the normalized 肉々しい is right.
        let text = "肉々しー";
        let mut pieces = tokens(
            text,
            &[
                ("肉", "肉", NOUN.0, NOUN.1),
                ("々", "々", "補助記号", "一般"),
                ("しー", "しー", CONJUNCTIVE.0, CONJUNCTIVE.1),
            ],
        );
        pieces[2].normalized = "し".into();
        let context = Context::new(Utf8Offset::new(text, 0).unwrap(), &pieces, false);
        let article = EntryRef {
            snapshot: SnapshotId::from_str("00000000-0000-0000-0000-000000000000").unwrap(),
            entry: EntryId(1),
        };
        let candidate = Candidate {
            span: 0..text.len(),
            surface: text,
            term: "肉々しい",
            entries: vec![("肉々しい", "")],
            has_form_of: false,
            article: &article,
            steps: &[],
            normalizations: &[],
        };
        assert!(!captures_particle(&candidate, &context));
    }

    #[test]
    fn a_te_form_ending_its_verb_is_inflection() {
        // ハッキリ言って: はっきり言う conjugates to the te-form, so て belongs to the hit; カットして read as 可とする
        // ends with the light verb する and still captures て.
        let step = DeinflectionStep {
            from: "て".into(),
            to: "う".into(),
            inflection: Inflection::Te,
            required_class: InflectionClass::Godan,
        };
        let text = "ハッキリ言って";
        let pieces = [
            ("ハッキリ", "はっきり", "副詞", "*"),
            ("言っ", "言う", VERB.0, VERB.1),
            ("て", "て", CONJUNCTIVE.0, CONJUNCTIVE.1),
        ];
        assert!(!captures(
            text,
            &pieces,
            12,
            0..text.len(),
            "はっきり言う",
            std::slice::from_ref(&step)
        ));
        let text = "カットして";
        let mut pieces = tokens(
            text,
            &[
                ("カット", "カット", NOUN.0, NOUN.1),
                ("し", "する", VERB.0, "非自立可能"),
                ("て", "て", CONJUNCTIVE.0, CONJUNCTIVE.1),
            ],
        );
        pieces[1].normalized = "為る".into();
        let context = Context::new(Utf8Offset::new(text, 0).unwrap(), &pieces, false);
        let article = EntryRef {
            snapshot: SnapshotId::from_str("00000000-0000-0000-0000-000000000000").unwrap(),
            entry: EntryId(1),
        };
        let candidate = Candidate {
            span: 0..text.len(),
            surface: text,
            term: "可とする",
            entries: vec![("可とする", "")],
            has_form_of: false,
            article: &article,
            steps: std::slice::from_ref(&step),
            normalizations: &[],
        };
        assert!(captures_particle(&candidate, &context));
    }
}
