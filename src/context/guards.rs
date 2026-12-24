//! When the proposal is not trusted: each guard restores the lexical/frequency order and names its reason as a
//! [`ContextFallback`].

use super::{
    AnalyzedToken, ContextFallback,
    boundaries::{Context, proposal, repair_particle_boundary, starts_at_boundary},
    candidate::Candidate,
    pos::Word,
};
use crate::{NormalizationRule, language::normalize::is_vowel_stretch};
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
    // The guard distrusts the analyzer on open-class words (かさんできた: Sudachi reads かさん as an adverb). It does not
    // second-guess a particle or an auxiliary: a verb form that starts inside one (薙いでください inside the ない of
    // 食べないでください) is a homophone.
    context.target().is_some_and(|target| {
        !target.matches_class(last.required_class) && !target.is_grammatical()
    })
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
fn stem_guarded(
    text: &str,
    candidates: &[Candidate],
    context: &Context,
    observe: &mut impl FnMut(&[usize], Option<ContextFallback>),
) -> (Vec<usize>, bool) {
    let repaired = repair_particle_boundary(text, context);
    let order = proposal(candidates, &repaired);
    observe(&order, None);
    if conflicting_shortening(candidates, &order, &repaired)
        && reaches_stem(&candidates[0], &candidates[order[0]])
    {
        let restored: Vec<_> = (0..candidates.len()).collect();
        observe(&restored, Some(ContextFallback::InflectionPosConflict));
        return (restored, true);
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
    // The analyzer reads the elongated spelling as one token of its own (いー of いーんじゃ for いい): both edges of
    // the word are the analyzer's, whatever lemma it gives the colloquial form.
    if candidate.steps.is_empty()
        && candidate.surface.chars().any(is_vowel_stretch)
        && candidate.normalizations.iter().all(|step| {
            matches!(
                step.rule,
                NormalizationRule::ProlongedSound | NormalizationRule::EmphaticSequence
            )
        })
        && context.target().is_some_and(|target| {
            super::alignment::SpanAlignment::new(candidate.span.clone(), target.span).is_exact()
        })
    {
        return true;
    }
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
    mut observe: impl FnMut(&[usize], Option<ContextFallback>),
) -> Vec<usize> {
    let (order, vetoed) = stem_guarded(text, candidates, context, &mut observe);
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
            || spells_target(&candidates[0], &candidates[first], context)
            || (particle_capture && captures_particle(&candidates[0], context)))
    {
        return order;
    }
    let restored: Vec<_> = (0..candidates.len()).collect();
    if oov {
        let reason = ContextFallback::AnalyzerOov;
        observe(&restored, Some(reason));
        fallbacks.push(reason);
    }
    if normalized_span_changed {
        let reason = ContextFallback::UnsupportedNormalizedSpan;
        observe(&restored, Some(reason));
        fallbacks.push(reason);
    }
    restored
}

/// The candidate is written exactly as the tapped content word, and the analyzer knows the neighbor too.
fn keeps_whole_word(
    candidate: &Candidate,
    target: &AnalyzedToken,
    neighbor: &AnalyzedToken,
) -> bool {
    candidate.exact()
        && candidate.span == target.span.range()
        && target.is_content_word()
        && !neighbor.oov
}

/// Katakana read as another word by dropping ー or folding to hiragana.
fn folds_katakana(candidate: &Candidate) -> bool {
    candidate.normalizations.iter().any(|step| {
        matches!(
            step.rule,
            NormalizationRule::KatakanaToHiragana | NormalizationRule::ProlongedSound
        )
    })
}

/// A short hiragana run read as a loanword by coincidence. A longer match is more likely a loanword the author wrote
/// in hiragana and the analyzer split (ほてるまん for ホテルマン).
fn short_katakana_coincidence(candidate: &Candidate) -> bool {
    const LONGEST: usize = 4;
    candidate.surface.chars().count() <= LONGEST
        && candidate
            .normalizations
            .iter()
            .any(|step| step.rule == NormalizationRule::HiraganaToKatakana)
}

/// A normalized hit starting inside a token can swallow both sides of a boundary (チョーしたら
/// in カンチョーしたら). Trust the literal word on the left, or the confirmed inflection on the right.
/// A hit starting at a token boundary can still be a whole word the analyzer split (はぁーやく).
fn spells_target(baseline: &Candidate, candidate: &Candidate, context: &Context) -> bool {
    let Some(index) = context.target_index() else {
        return false;
    };
    let target = &context.tokens[index];
    if target.oov || target.begin() != candidate.span.start {
        return false;
    }
    // A trailing emphasis mark can produce a longer hit for exactly the same inflection.
    if baseline.article == candidate.article
        && baseline.span.start == candidate.span.start
        && !candidate.steps.is_empty()
        && candidate.normalizations.is_empty()
        && candidate.span.end < baseline.span.end
        && baseline.surface.strip_prefix(candidate.surface) == Some("~")
        && context.tokens[index + 1..]
            .iter()
            .any(|t| t.begin() == candidate.span.end && t.word() == Word::Symbol)
    {
        return true;
    }
    // A normalized spelling can consume an adjacent token even when both words start together.
    if candidate.literal()
        && candidate.span.end == target.end()
        && baseline.span.start == target.begin()
        && baseline
            .normalizations
            .iter()
            .any(|s| s.rule == NormalizationRule::EmphaticSequence)
        && context.tokens.get(index + 1).is_some_and(|next| {
            next.begin() == target.end()
                && ((target.is_common_noun()
                    && next.end() == baseline.span.end
                    && next.is_grammatical())
                    || (!next.oov
                        && target.end() < baseline.span.end
                        && baseline.span.end < next.end()))
        })
    {
        return true;
    }
    // A kana fold that ends inside the next token leaves that word without its start (ふたりど as
    // フタリド in ふたりどこ, シーカース as 敷く in シーカーストーン).
    if baseline.span.start == target.begin()
        && context.tokens.get(index + 1).is_some_and(|next| {
            next.begin() == target.end()
                && target.end() < baseline.span.end
                && baseline.span.end < next.end()
                && keeps_whole_word(candidate, target, next)
        })
        && (folds_katakana(baseline) || short_katakana_coincidence(baseline))
    {
        return true;
    }
    if target.begin() < baseline.span.start {
        return candidate.literal()
            && target.end() == candidate.span.end
            && baseline.span.start < target.end()
            && baseline.span.end > target.end();
    }
    let Some(previous) = index.checked_sub(1).map(|i| &context.tokens[i]) else {
        return false;
    };
    // Dropping long vowel marks across two katakana nouns can turn リースー in ギリースーツ
    // into りす. Keep the literal noun when the competing span cuts through both tokens.
    if candidate.literal()
        && candidate.span.end == target.end()
        && target.is_common_noun()
        && previous.is_common_noun()
        && previous.end() == target.begin()
        && previous.begin() < baseline.span.start
        && baseline.span.start < target.begin()
        && target.begin() < baseline.span.end
        && baseline.span.end < target.end()
        && baseline
            .surface
            .chars()
            .all(|c| c == 'ー' || crate::language::normalize::is_katakana(c))
        && baseline
            .normalizations
            .iter()
            .any(|s| s.rule == NormalizationRule::ProlongedSound)
    {
        return true;
    }
    // The same fold can start with the previous token and end inside this one (シーカース as 敷く
    // for a tap on ストーン in シーカーストーン).
    if previous.end() == target.begin()
        && baseline.span.start == previous.begin()
        && target.begin() < baseline.span.end
        && baseline.span.end < target.end()
        && keeps_whole_word(candidate, target, previous)
        && folds_katakana(baseline)
    {
        return true;
    }
    // Sudachi marks numbers OOV. A width-folded number plus part of a unit (25時 in 25時間)
    // cannot justify rejecting the exact unit proposed at the tap.
    if previous.is_numeral()
        && previous.end() == target.begin()
        && previous.begin() == baseline.span.start
        && target.begin() < baseline.span.end
        && baseline.span.end < target.end()
        && target.is_common_noun()
        && candidate.literal()
        && candidate.span.end == target.end()
        && baseline
            .normalizations
            .iter()
            .all(|s| s.rule == NormalizationRule::FullwidthAlphanumeric)
    {
        return true;
    }
    !previous.oov
        && previous.end() == target.begin()
        && previous.begin() < baseline.span.start
        && baseline.span.start < previous.end()
        && candidate.normalizations.is_empty()
        && starts_at_boundary(candidate, context)
        && candidate.steps.last().is_some_and(|last| {
            target.matches_class(last.required_class) && last.to == target.lemma
        })
}

/// A candidate captures an edge particle when none of its headwords spells it there (は + いつ as
/// ハイツ, ある + と as アルト, なった + ね as 菜種). 二度と keeps と. A conjunctive て can also be
/// captured, so 言う leads a tap on 言っ in ハッキリ言って. Use the actual spelling of a contraction
/// (ない + ん as ナイン), but ignore vowel stretches tagged as particles (しー in 肉々しー).
fn captures_particle(candidate: &Candidate, context: &Context) -> bool {
    let span = &candidate.span;
    context.tokens.iter().any(|token| {
        if token.word() != Word::Particle
            || token.surface.chars().any(is_vowel_stretch)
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
        let context = Context::new(
            Utf8Offset::new(text, tap).unwrap(),
            tokens,
            &crate::ContextPolicies::default(),
        );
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
