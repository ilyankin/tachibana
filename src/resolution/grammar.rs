//! Analyzer rules for selecting dictionary candidates at a grammatical token.

use std::ops::Range;

use super::Group;
use crate::{AnalyzedToken, DeinflectionStep, installation::EntryHeader, language::kana};

pub(crate) const PART_OF_SPEECH: &str = "partOfSpeech";

pub(crate) struct ParticleHit<'a> {
    pub(crate) term: &'a str,
    pub(crate) transformations: &'a [DeinflectionStep],
    pub(crate) has_normalizations: bool,
}

pub(crate) trait ParticleCandidate {
    fn utf8_range(&self) -> Range<usize>;
    fn term(&self) -> &str;
    fn hits(&self) -> impl Iterator<Item = ParticleHit<'_>>;
}

impl ParticleCandidate for Group {
    fn utf8_range(&self) -> Range<usize> {
        self.span.range()
    }

    fn term(&self) -> &str {
        &self.term
    }

    fn hits(&self) -> impl Iterator<Item = ParticleHit<'_>> {
        self.hits.iter().map(|hit| ParticleHit {
            term: &hit.hit.term,
            transformations: &hit.transformations,
            has_normalizations: !hit.normalizations.is_empty(),
        })
    }
}

/// The analyzer's reading of the token in hiragana, or the surface when it gives none. It is the reading of the form
/// in the text, not of its dictionary form.
pub(crate) fn form_reading(token: &AnalyzedToken) -> String {
    let source = if token.reading.is_empty() {
        &token.surface
    } else {
        &token.reading
    };
    kana::to_hiragana(source).into_owned()
}

/// Kanji spellings of particles and auxiliaries that dictionaries use as headwords. Sudachi gives the kana form as
/// the lemma and the normalized form of these tokens, so the analysis alone does not tell 等 (など) from 蛾 (が).
const KANJI_SPELLINGS: &[(&str, &[&str])] = &[
    ("など", &["等"]),
    ("だけ", &["丈"]),
    ("ほど", &["程"]),
    ("まで", &["迄"]),
    ("くらい", &["位"]),
    ("ぐらい", &["位"]),
    ("ばかり", &["許り", "許"]),
    ("きり", &["切り"]),
    ("ごとし", &["如し", "如く"]),
    ("なり", &["也"]),
    ("ながら", &["乍ら"]),
    ("ずつ", &["宛"]),
    ("なし", &["無し"]),
];

/// A card starting on the particle may cover a run of grammatical tokens (には). A card that starts earlier
/// must explain the particle through its spelling (為に) or inflection (した). Reject fragments such as はい
/// in は + いつ even when the dictionary spells them exactly as written.
fn explains_particle(
    candidate: &impl ParticleCandidate,
    text: &str,
    token: &AnalyzedToken,
    tokens: &[AnalyzedToken],
) -> bool {
    let Range { start, end } = candidate.utf8_range();
    let mut covered = tokens.iter().filter(|t| {
        let range = t.span.range();
        !range.is_empty() && start < range.end && range.start < end
    });
    let Some(head) = covered.next() else {
        return false;
    };
    if head.span.start().get() != start {
        return false;
    }
    let mut previous = head;
    let mut grammatical = head.is_grammatical();
    let mut has_particle = false;
    for next in covered {
        if next.span.start() != previous.span.end() {
            return false;
        }
        grammatical &= next.is_grammatical() || next.continues_negative(previous);
        previous = next;
        has_particle |= next.is_particle();
    }
    if previous.span.end().get() != end {
        return false;
    }
    let written = text.get(start..end) == Some(candidate.term());
    // A normalized verb reading of an adjective followed by a particle (いー + ん + じゃ → 忌む)
    // crosses a word boundary. A compatible predicate such as 読ん + じゃ still explains the ending.
    let inflected = candidate.hits().any(|hit| {
        hit.transformations.last().is_some_and(|last| {
            !hit.has_normalizations || !has_particle || head.matches_class(last.required_class)
        })
    });
    if start == token.span.start().get() {
        end > token.span.end().get()
            && grammatical
            && (written || (inflected && candidate.term().starts_with(&token.surface)))
    } else {
        written || inflected || (candidate.term().contains(&token.surface) && !head.is_predicate())
    }
}

pub(super) fn allows_auxiliary(header: &EntryHeader) -> bool {
    allows_auxiliary_pos(
        header
            .definition_tags
            .iter()
            .chain(&header.term_tags)
            .filter(|tag| tag.category.as_deref() == Some(PART_OF_SPEECH))
            .map(|tag| tag.name.as_str()),
    )
}

/// A recovered polite lemma may be a noun with the same kana spelling. Require an auxiliary or copula
/// tag if the entry has an explicit part of speech.
pub(crate) fn allows_auxiliary_pos<'a>(tags: impl Iterator<Item = &'a str>) -> bool {
    let mut tags = tags.peekable();
    tags.peek().is_none() || tags.any(|tag| matches!(tag, "aux" | "aux-v" | "cop" | "助動詞"))
}

/// Keep a promoted expression first. With a dictionary spelling, demote only conflicting candidates above it.
/// Without one, discard homophones and keep the analyzer token available to the host when nothing remains.
pub(crate) fn drop_particle_homophones<C: ParticleCandidate>(
    candidates: &mut Vec<C>,
    text: &str,
    token: &AnalyzedToken,
    tokens: &[AnalyzedToken],
    expression_first: bool,
) {
    filter_particle_homophones(candidates, text, token, tokens, expression_first, |_, _| {});
}

pub(super) fn filter_particle_homophones<C: ParticleCandidate>(
    candidates: &mut Vec<C>,
    text: &str,
    token: &AnalyzedToken,
    tokens: &[AnalyzedToken],
    expression_first: bool,
    mut reject: impl FnMut(usize, &C),
) -> bool {
    if token.oov || !token.is_grammatical() || token.span.start() >= token.span.end() {
        return false;
    }
    let forms = [
        token.surface.as_str(),
        token.lemma.as_str(),
        token.normalized.as_str(),
    ];
    let kana_forms = forms.map(|form| plain_vowels(&kana::to_hiragana(form)));
    let spells_token = |term: &str| {
        forms.contains(&term)
            || (term.chars().all(|c| matches!(c, 'ぁ'..='ゖ' | 'ー'))
                && kana_forms.contains(&plain_vowels(term)))
            || KANJI_SPELLINGS.iter().any(|(lemma, spellings)| {
                spellings.contains(&term) && kana_forms.iter().any(|form| form == lemma)
            })
    };
    let names_token = |candidate: &C| {
        let span = candidate.utf8_range();
        span.start == token.span.start().get()
            // A lemma may cover an inflected ending (なかっ + た → ない) or a stretch (ね + ～).
            && span.end >= token.span.end().get()
            && (spells_token(candidate.term())
                || candidate.hits().any(|hit| spells_token(hit.term)))
    };
    let protected = usize::from(expression_first && !candidates.is_empty());
    if let Some(spelling) = candidates.iter().position(names_token) {
        if spelling > protected {
            candidates[protected..=spelling].sort_by_key(|candidate| {
                !names_token(candidate) && !explains_particle(candidate, text, token, tokens)
            });
        }
        spelling > protected
    } else {
        let mut index = 0;
        candidates.retain(|candidate| {
            let keep = index < protected || explains_particle(candidate, text, token, tokens);
            if !keep {
                reject(index, candidate);
            }
            index += 1;
            keep
        });
        false
    }
}

/// Colloquial spellings stretch a vowel with a small kana (じゃぁ for じゃあ).
fn plain_vowels(kana: &str) -> String {
    kana.chars()
        .map(|c| match c {
            'ぁ' => 'あ',
            'ぃ' => 'い',
            'ぅ' => 'う',
            'ぇ' => 'え',
            'ぉ' => 'お',
            c => c,
        })
        .collect()
}
