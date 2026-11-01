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
}

impl<'t> Context<'t> {
    pub fn new(position: Utf8Offset, tokens: &'t [AnalyzedToken]) -> Self {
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
        }
    }

    /// First token starting at the tapped token's start; may be an empty token.
    pub fn target(&self) -> Option<&'t AnalyzedToken> {
        let start = self.start?;
        self.tokens.iter().find(|token| token.begin() == start)
    }

    pub fn target_index(&self) -> Option<usize> {
        let start = self.start?;
        self.tokens.iter().position(|token| token.begin() == start)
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
            let negative_adjective = token.is_negative_adjective()
                && matches!(before.word(), Word::Auxiliary | Word::Adjective)
                && before.is_renyokei();
            let polite_negative = token.word() == Word::Verb
                && matches!(token.lemma.as_str(), "ある" | "有る")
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

/// Inflections of ADR 0011-0013 whose surface tail Sudachi splits into separate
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
    )
}

/// A grammatical token that can close an inflected word: auxiliary, conjunctive particle,
/// たり, non-independent verb or adjective, nominal suffix or the stem of そう.
pub(super) fn tail_token(token: &AnalyzedToken) -> bool {
    match token.word() {
        Word::Auxiliary => true,
        Word::Particle => {
            token.is_conjunctive_particle()
                || (token.particle() == Some(super::pos::Particle::Adverbial)
                    && matches!(token.surface.as_str(), "たり" | "だり"))
        }
        Word::Verb | Word::Adjective => token.is_non_independent(),
        Word::Suffix => token.is_nominal_suffix(),
        Word::AdjectivalNoun => token.is_auxiliary_stem(),
        _ => false,
    }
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
            let mut reached = context.tokens[target].end();
            for token in &context.tokens[target + 1..] {
                if token.begin() != reached || !tail_token(token) || reached >= candidate.span.end {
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

/// The hit starts at the tapped token and ends at an accepted boundary.
pub(super) fn starts_at_boundary(candidate: &Candidate, context: &Context) -> bool {
    context.start == Some(candidate.span.start) && context.ends.contains(&candidate.span.end)
}

/// The token is in a conjugated form: its reading is then the reading of that form, not of the dictionary entry.
fn inflected(token: &AnalyzedToken) -> bool {
    token.pos.get(5).is_some_and(|form| {
        !matches!(form.as_str(), "" | "*")
            && !form.starts_with("終止形")
            && !form.starts_with("連体形")
    })
}

/// The hit's entry has the analyzer token's reading. A conjugated token says nothing about the readings of entries
/// (なれ of なる is not the noun 慣れ, かさん of かさむ is not 加算; decision 0013), so only the other tokens count.
fn matches_reading(candidate: &Candidate, context: &Context) -> bool {
    let Some(target) = context.target() else {
        return false;
    };
    if target.reading.is_empty() || inflected(target) {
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

/// Boundary tier, lemma tier, reading tier, then the original rank.
pub(super) fn proposal(candidates: &[Candidate], context: &Context) -> Vec<usize> {
    let tiers: Vec<[bool; 3]> = candidates
        .iter()
        .map(|c| {
            [
                starts_at_boundary(c, context),
                matches_lemma(c, context),
                matches_reading(c, context),
            ]
        })
        .collect();
    let mut order: Vec<usize> = (0..candidates.len()).collect();
    order.sort_by_key(|&i| tiers[i].map(Reverse));
    order
}
