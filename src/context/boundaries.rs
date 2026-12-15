//! Where the tapped word may end: the analyzer token under the tap, the auxiliaries and て after it, and the
//! extensions for ては/では, the negative ない and ありません, and inflections whose tail the analyzer splits. The
//! proposal puts the hits that start at the tap and end at one of these boundaries first.

use super::{AnalyzedToken, candidate::Candidate, hiragana, is_kana, pos::Word};
use crate::{DeinflectionStep, Utf8Offset};
use std::cmp::Reverse;

#[derive(Clone)]
pub(super) struct Context<'t> {
    /// Empty when the tap is outside every token.
    pub tokens: &'t [AnalyzedToken],
    pub start: Option<usize>,
    pub ends: Vec<usize>,
    pub lemmas: Vec<&'t str>,
    /// Selected by containment at construction: an empty token may share this token's start.
    target_index: Option<usize>,
    /// Promote the entry whose reading matches the token reading after the boundary and lemma tiers.
    pub reading_ranking: bool,
    normalized_spelling: bool,
}

impl<'t> Context<'t> {
    pub(super) fn new(
        position: Utf8Offset,
        tokens: &'t [AnalyzedToken],
        policies: &crate::ContextPolicies,
    ) -> Self {
        let reading_ranking = policies.reading_ranking;
        let normalized_spelling = policies.normalized_spelling();
        let tap = position.get();
        let Some(target) = tokens
            .iter()
            .position(|token| token.begin() <= tap && tap < token.end())
        else {
            return Self {
                tokens: &[],
                start: None,
                ends: Vec::new(),
                lemmas: Vec::new(),
                target_index: None,
                reading_ranking,
                normalized_spelling,
            };
        };
        let token = &tokens[target];
        let mut ends = vec![token.end()];
        for next in &tokens[target + 1..] {
            if next.word() != Word::Auxiliary && !next.is_te() {
                break;
            }
            ends.push(next.end());
        }
        let mut lemmas = vec![token.lemma.as_str()];
        if token.normalized != token.lemma {
            lemmas.push(&token.normalized);
        }
        Self {
            tokens,
            start: Some(token.begin()),
            ends,
            lemmas,
            target_index: Some(target),
            reading_ranking,
            normalized_spelling,
        }
    }

    /// The non-empty token containing the tap, selected by [`Self::new`].
    pub(super) fn target(&self) -> Option<&'t AnalyzedToken> {
        self.target_index.map(|index| &self.tokens[index])
    }

    pub(super) fn target_index(&self) -> Option<usize> {
        self.target_index
    }

    fn with_ends(mut self, ends: impl IntoIterator<Item = usize>) -> Self {
        self.ends.extend(ends);
        self.ends.sort_unstable();
        self.ends.dedup();
        self
    }
}

/// Adds the boundary after て/で inside ては/では/ても/でも following a 連用形 predicate.
pub(super) fn repair_particle_boundary<'t>(text: &str, context: &Context<'t>) -> Context<'t> {
    let mut added = None;
    if let Some(target) = context.target_index() {
        for pair in context.tokens[target..].windows(2) {
            let (previous, token) = (&pair[0], &pair[1]);
            if previous.end() != token.begin() {
                break;
            }
            if matches!(token.surface.as_str(), "ては" | "では" | "ても" | "でも")
                && token.is_conjunctive_particle()
                && previous.is_predicate()
                && previous.is_renyokei()
            {
                let first = text[token.begin()..]
                    .chars()
                    .next()
                    .map_or(0, char::len_utf8);
                added = Some(token.begin() + first);
                break;
            }
            if token.word() != Word::Auxiliary && !token.is_te() {
                break;
            }
        }
    }
    context.clone().with_ends(added)
}

/// Continues a predicate chain across a negative adjective ない after a 連用形 auxiliary
/// and across the あり of the polite negative 高くありません, 食べたくありません.
pub(super) fn extend_negative<'t>(context: &Context<'t>) -> Context<'t> {
    let mut added = Vec::new();
    if let Some(target) = context.target_index()
        && context.tokens[target].is_predicate()
    {
        for pair in context.tokens[target..].windows(2) {
            let (before, token) = (&pair[0], &pair[1]);
            if before.end() != token.begin() {
                break;
            }
            let negative_adjective = token.continues_negative(before);
            let polite_negative = token.is_aru()
                && token.is_non_independent()
                && matches!(before.word(), Word::Adjective | Word::Auxiliary)
                && before.surface.ends_with('く');
            if !(negative_adjective
                || polite_negative
                || token.word() == Word::Auxiliary
                || token.is_te())
            {
                break;
            }
            added.push(token.end());
        }
    }
    context.clone().with_ends(added)
}

/// Inflections whose surface tail Sudachi splits into separate
/// grammatical tokens (書け|ば, 浴び|さす, 食べ|て|みる).
fn explains_tail(step: &DeinflectionStep) -> bool {
    use crate::Inflection::*;
    matches!(
        step.inflection,
        Appearance
            | Conditional
            | PastConditional
            | Representative
            | ContractedTeWa
            | Simultaneous
            | Excessive
            | ShortCausative
            | PoliteImperative
            | ClassicalNegative
            | NegativeVolitional
            | Nominalized
            | Seeming
            | Contemptuous
            | PoliteRequest
            | NegativeRequest
            | Attempt
            | DirectionalAway
            | DirectionalToward
            | Benefactive
            | FavorReceived
            | FavorAsked
            | Resultative
            | Progressive
            | Completion
            | Preparation
            | KansaiNegative
            | ContractedConditional
            | EmphaticNegative
            | Prohibitive
            | SoundChange
            | NContraction
            | ApparentDesire
            | Desiderative
            | PoliteNegativeTe
            | Easy
            | Hard
            | Obligation
            | Degree
            | Tendency
            | LeftAsIs
            | Honorific
            | Humble
            | AdjectivePolite
            | PolitePast
            | PoliteNegative
            | PoliteNegativePast
    )
}

/// A grammatical token that can close an inflected word: auxiliary, conjunctive particle,
/// たり, non-independent verb or adjective, nominal/adjectival/verbal suffix, the stem of そう, or a sokuon っ/ッ that
/// Sudachi leaves as a token of its own.
pub(super) fn tail_token(token: &AnalyzedToken) -> bool {
    match token.word() {
        Word::Auxiliary => true,
        Word::Particle => {
            token.is_conjunctive_particle()
                || (token.particle() == Some(super::pos::Particle::Adverbial)
                    && matches!(token.surface.as_str(), "たり" | "だり"))
        }
        Word::Verb => token.is_tail_verb(),
        Word::Adjective => token.is_non_independent(),
        Word::Suffix => {
            token.is_nominal_suffix() || token.is_adjectival_suffix() || token.is_verbal_suffix()
        }
        Word::AdjectivalNoun => token.is_auxiliary_stem(),
        _ => matches!(token.surface.as_str(), "っ" | "ッ"),
    }
}

pub(crate) struct MotionBoundary {
    pub(crate) end: crate::Utf8Offset,
    pub(crate) object_marker: crate::Utf8Offset,
}

/// End of the first predicate before a negated motion clause modifying a noun.
/// The path selector independently requires potential and directional morphology.
pub(crate) fn before_negative_motion(
    verb: &AnalyzedToken,
    tokens: &[AnalyzedToken],
) -> Option<MotionBoundary> {
    if verb.oov || verb.word() != Word::Verb {
        return None;
    }
    let start = tokens.iter().position(|token| token.span == verb.span)?;
    let marker = tokens[..start].last()?;
    if marker.oov || !marker.is_particle() || marker.surface != "を" || marker.end() != verb.begin()
    {
        return None;
    }
    let [_, te, motion, negative, rest @ ..] = &tokens[start..] else {
        return None;
    };
    if !te.is_te()
        || motion.word() != Word::Verb
        || !motion.surface.starts_with('行')
        || !negative.has_negative_lemma()
    {
        return None;
    }
    let tail = rest
        .iter()
        .take_while(|t| t.word() == Word::Auxiliary)
        .count();
    let noun = rest.get(tail)?;
    let chain = &tokens[start..=start + 4 + tail];
    (noun.word() == Word::Noun
        && chain.iter().all(|t| !t.oov)
        && chain
            .windows(2)
            .all(|pair| pair[0].end() == pair[1].begin()))
    .then_some(MotionBoundary {
        end: te.span.end(),
        object_marker: marker.span.start(),
    })
}

// 風邪を引く names a condition, so a following 行く expresses a separate trip.
// The object particle can be omitted in speech. Keep directional readings elsewhere.
pub(super) fn separate_motion(context: &Context, candidate: &Candidate) -> bool {
    if !candidate
        .steps
        .iter()
        .any(|s| s.inflection == crate::Inflection::DirectionalAway)
    {
        return false;
    }
    let Some(target) = context.target_index() else {
        return false;
    };
    let tokens = context.tokens;
    let (before, rest) = tokens.split_at(target);
    let [verb, te, motion, ..] = rest else {
        return false;
    };
    let noun = match before {
        [.., noun, particle]
            if particle.surface == "を"
                && noun.end() == particle.begin()
                && particle.end() == verb.begin() =>
        {
            noun
        }
        [.., noun] if noun.end() == verb.begin() => noun,
        _ => return false,
    };
    noun.surface.ends_with("風邪")
        && verb.lemma == "引く"
        && te.is_te()
        && motion.lemma == "行く"
        && motion.surface.starts_with('行')
        && verb.end() == te.begin()
        && te.end() == motion.begin()
}

/// Accepts the end of a hit at the tapped token whose own deinflection explains the
/// grammatical tokens after it, so the proposal does not cut 書けば at 書け or 支えておいた at 支えて:
/// the chain て + a subsidiary verb (ている, ておく, てしまう, てみる) is one word with several steps.
pub(super) fn extend_explained_tail<'t>(
    candidates: &[Candidate],
    context: &Context<'t>,
) -> Context<'t> {
    let mut added = Vec::new();
    if let (Some(start), Some(target)) = (context.start, context.target_index()) {
        for candidate in candidates.iter().filter(|candidate| {
            candidate.span.start == start && candidate.steps.iter().any(explains_tail)
        }) {
            if separate_motion(context, candidate) {
                continue;
            }
            // The prohibitive な of すんな is a final particle to the analyzer.
            let prohibitive = candidate
                .steps
                .iter()
                .any(|step| step.inflection == crate::Inflection::Prohibitive);
            let mut reached = context.tokens[target].end();
            for token in &context.tokens[target + 1..] {
                let tail = tail_token(token)
                    || (prohibitive && token.is_final_particle() && token.surface == "な");
                if token.begin() != reached || !tail || reached >= candidate.span.end {
                    break;
                }
                reached = token.end();
            }
            if reached == candidate.span.end {
                added.push(reached);
            }
        }
    }
    context.clone().with_ends(added)
}

fn keigo_tail_token(tokens: &[AnalyzedToken], index: usize) -> bool {
    let token = &tokens[index];
    if tail_token(token) {
        return true;
    }
    if token.surface == "に"
        && token.particle() == Some(super::pos::Particle::Case)
        && tokens
            .get(index + 1)
            .is_some_and(|next| next.begin() == token.end() && next.is_naru())
    {
        return true;
    }
    token.is_keigo_verb()
}

fn keigo_end(
    tokens: &[AnalyzedToken],
    head_idx: usize,
    candidates: &[Candidate],
    start: usize,
) -> Option<usize> {
    let head_end = tokens[head_idx].end();
    let mut best: Option<usize> = None;
    for candidate in candidates.iter().filter(|candidate| {
        candidate.span.start == start
            && candidate.span.end > head_end
            && candidate.steps.iter().any(|step| {
                matches!(
                    step.inflection,
                    crate::Inflection::Honorific | crate::Inflection::Humble
                )
            })
    }) {
        let mut reached = head_end;
        for index in (head_idx + 1)..tokens.len() {
            let token = &tokens[index];
            if token.begin() != reached
                || !keigo_tail_token(tokens, index)
                || reached >= candidate.span.end
            {
                break;
            }
            reached = token.end();
        }
        if reached == candidate.span.end {
            best = Some(best.map_or(reached, |prev| prev.max(reached)));
        }
    }
    best
}

fn has_polite_prefix(candidate: &Candidate) -> bool {
    candidate
        .normalizations
        .iter()
        .any(|step| step.rule == crate::NormalizationRule::PolitePrefix)
}

/// Extends a tap on お/ご/御 (or on the verb stem inside お〜になる/ください/する/いたす/いただく) to the full
/// polite word or keigo construction, while preserving lexicalized entries like お茶 and お名前 for expression promotion.
pub(super) fn extend_polite_prefix<'t>(
    candidates: &[Candidate],
    context: &Context<'t>,
) -> Context<'t> {
    let Some(target_idx) = context.target_index() else {
        return context.clone();
    };
    let tokens = context.tokens;
    let target = &tokens[target_idx];
    if target.is_polite_prefix() {
        let head_idx = target_idx + 1;
        let Some(head) = tokens.get(head_idx) else {
            return context.clone();
        };
        if head.begin() != target.end() || !head.is_content_word() {
            return context.clone();
        }
        let keigo = keigo_end(tokens, head_idx, candidates, target.begin());
        let exact_end = candidates
            .iter()
            .filter(|c| c.span.start == target.begin() && c.span.end > target.end() && c.exact())
            .map(|c| c.span.end)
            .max();
        if let Some(end) = keigo
            && end > exact_end.unwrap_or(0)
        {
            let mut updated = context.clone();
            updated.ends = vec![end];
            updated.lemmas.clear();
            return updated;
        }
        if exact_end.is_some() {
            return context.clone();
        }
        let mut head_ends = vec![head.end()];
        for next in &tokens[head_idx + 1..] {
            if next.word() != Word::Auxiliary && !next.is_te() {
                break;
            }
            head_ends.push(next.end());
        }
        for candidate in candidates.iter().filter(|candidate| {
            candidate.span.start == target.begin()
                && has_polite_prefix(candidate)
                && candidate.steps.iter().any(explains_tail)
        }) {
            let mut reached = head.end();
            for token in &tokens[head_idx + 1..] {
                if token.begin() != reached || !tail_token(token) || reached >= candidate.span.end {
                    break;
                }
                reached = token.end();
            }
            if reached == candidate.span.end {
                head_ends.push(reached);
            }
        }
        head_ends.sort_unstable();
        head_ends.dedup();
        let has_hit = candidates.iter().any(|candidate| {
            candidate.span.start == target.begin()
                && has_polite_prefix(candidate)
                && head_ends.contains(&candidate.span.end)
        });
        if has_hit {
            let mut updated = context.clone();
            updated.ends = head_ends;
            updated.lemmas = vec![head.lemma.as_str()];
            if head.normalized != head.lemma {
                updated.lemmas.push(head.normalized.as_str());
            }
            return updated;
        }
        return context.clone();
    }
    if target_idx > 0 && target.is_content_word() {
        let prev = &tokens[target_idx - 1];
        if prev.is_polite_prefix()
            && prev.end() == target.begin()
            && let Some(end) = keigo_end(tokens, target_idx, candidates, prev.begin())
        {
            let mut updated = context.clone();
            updated.start = Some(prev.begin());
            updated.ends = vec![end];
            updated.lemmas.clear();
            return updated;
        }
    }
    context.clone()
}

/// The hit starts at the tapped token and ends at an accepted boundary.
pub(super) fn starts_at_boundary(candidate: &Candidate, context: &Context) -> bool {
    context.start == Some(candidate.span.start) && context.ends.contains(&candidate.span.end)
}

/// True when a hit shares the analyzer token's reading and the token is uninflected.
///
/// Conjugated tokens match unrelated reading homonyms (such as `なれ` from `なる` raising `慣れ`, `かさん` raising
/// `加算`, or `よんだ` raising alternate noun readings), while strict POS filtering would drop bare inflections tagged
/// by UniDic as pronouns or interjections (`なれ`, `やれ`), so checking `!is_inflected()` filters only safe tokens.
fn matches_reading(candidate: &Candidate, context: &Context) -> bool {
    let Some(target) = context.target() else {
        return false;
    };
    if !context.reading_ranking || target.reading.is_empty() || target.is_inflected() {
        return false;
    }
    let target_hira = hiragana(&target.reading);
    candidate
        .entries
        .iter()
        .any(|&(_, reading)| !reading.is_empty() && hiragana(reading) == target_hira)
}

/// The hit's entry or a FormOf target is the analyzer's lemma, by headword or, for a kana lemma, by reading.
fn matches_lemma(candidate: &Candidate, context: &Context) -> bool {
    context.lemmas.iter().any(|word| {
        let kana = is_kana(word);
        candidate.entries.iter().any(|&(term, reading)| {
            term == *word
                || (kana
                    && hiragana(if reading.is_empty() { term } else { reading }) == hiragana(word))
        })
    })
}

/// At a tap after a polite prefix, an independent dictionary key can confirm the spelling of
/// the noun (ご馳走 for ご + ちそう). A homophone such as 地層 has no such support.
fn prefixed_headword(candidates: &[Candidate], context: &Context, target: &AnalyzedToken) -> bool {
    let Some(index) = context.target_index().and_then(|i| i.checked_sub(1)) else {
        return false;
    };
    let prefix = &context.tokens[index];
    target.word() == Word::Noun
        && !prefix.oov
        && prefix.is_polite_prefix()
        && prefix.end() == target.begin()
        && candidates.iter().any(|c| {
            c.span == (prefix.begin()..target.end())
                && c.exact()
                && c.term.strip_prefix(&prefix.surface) == Some(target.normalized.as_str())
        })
}

/// Break ties only within a run of whole-token homophones. A longer expression, an inflected hit
/// or a better reading keeps its slot even when the analyzer supplies a different spelling.
fn prefer_spelling(candidates: &[Candidate], target: &AnalyzedToken, order: &mut [usize]) {
    let whole = |i: usize| {
        let c = &candidates[i];
        c.span == target.span.range() && c.steps.is_empty()
    };
    for group in order.chunk_by_mut(|&a, &b| whole(a) && whole(b)) {
        if group.len() > 1 {
            group.sort_by_key(|&i| {
                let c = &candidates[i];
                !c.literal()
                    && !c
                        .entries
                        .iter()
                        .any(|&(term, _)| term == target.normalized || term == target.lemma)
            });
        }
    }
}

/// Boundary, lemma, reading and optional normalized spelling, then the original rank.
pub(super) fn proposal(candidates: &[Candidate], context: &Context) -> Vec<usize> {
    // In すべき the reading ス names the classical stem. A confirmed deinflection to the
    // normalized modern verb takes precedence over nouns read す.
    let classical = context.target().filter(|target| target.is_classical_verb());
    let tiers: Vec<[bool; 4]> = candidates
        .iter()
        .map(|c| {
            [
                starts_at_boundary(c, context),
                matches_lemma(c, context),
                classical.is_some_and(|t| {
                    t.normalized == c.term
                        && c.steps
                            .last()
                            .is_some_and(|last| t.matches_class(last.required_class))
                }),
                matches_reading(c, context),
            ]
        })
        .collect();
    let mut order: Vec<usize> = (0..candidates.len()).collect();
    order.sort_by_key(|&i| tiers[i].map(Reverse));
    if let Some(target) = context.target()
        && !target.is_inflected()
        && !target.normalized.is_empty()
        && target.normalized != target.surface
        && (context.normalized_spelling || prefixed_headword(candidates, context, target))
    {
        for tier in order.chunk_by_mut(|&a, &b| tiers[a] == tiers[b]) {
            prefer_spelling(candidates, target, tier);
        }
    }
    order
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Utf8Span;

    fn token(text: &str, span: std::ops::Range<usize>) -> AnalyzedToken {
        let surface = &text[span.clone()];
        AnalyzedToken::new(surface, Utf8Span::new(text, span).unwrap())
            .with_pos(vec!["名詞".into()])
    }

    #[test]
    fn empty_tokens_sharing_a_start_do_not_replace_the_tapped_token() {
        let text = "🍡角灯です";
        let tokens = [
            token(text, 0..0),
            token(text, 4..4),
            token(text, 4..4),
            token(text, 4..10),
            token(text, 10..16),
            token(text, 16..16),
        ];
        for tap in [4, 7] {
            let context = Context::new(
                Utf8Offset::new(text, tap).unwrap(),
                &tokens,
                &crate::ContextPolicies::default(),
            );
            assert_eq!(context.start, Some(4));
            assert_eq!(context.target_index(), Some(3));
            assert!(std::ptr::eq(context.target().unwrap(), &tokens[3]));
            let extended = extend_negative(&context);
            assert_eq!(extended.target_index(), Some(3));
            assert!(std::ptr::eq(extended.target().unwrap(), &tokens[3]));
        }
    }

    #[test]
    fn empty_tokens_cannot_supply_a_target_when_no_token_contains_the_tap() {
        for text in ["", "🍡角"] {
            let tokens = [token(text, 0..0), token(text, text.len()..text.len())];
            for tap in text
                .char_indices()
                .map(|(byte, _)| byte)
                .chain([text.len()])
            {
                let context = Context::new(
                    Utf8Offset::new(text, tap).unwrap(),
                    &tokens,
                    &crate::ContextPolicies::default(),
                );
                assert!(context.target().is_none());
                assert_eq!(context.target_index(), None);
                assert_eq!(context.start, None);
                assert!(context.ends.is_empty());
                assert!(context.lemmas.is_empty());
            }
        }
    }
}
