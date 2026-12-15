//! Analyzer rules for selecting dictionary candidates at a grammatical token.

use std::ops::Range;

use super::WordGroup;
use crate::{
    AnalyzedToken, DeinflectionStep, Inflection, NormalizationRule,
    installation::EntryHeader,
    language::{
        inflection::has_sokuon_stem,
        kana,
        particles::{Usage, spellings},
    },
};

pub(crate) const PART_OF_SPEECH: &str = "partOfSpeech";

// An isolated imperative can share the whole reading of a pronoun or interjection.
// Keep the alternative in dictionary order without overruling a sentence-level analysis.
pub(super) fn bare_imperative(group: &WordGroup, token: &AnalyzedToken, text: &str) -> bool {
    token.surface == text && (token.is_pronoun() || token.is_interjection())
        && group.span == token.span
        && group.hits.iter().any(|hit| {
            hit.span == token.span && hit.normalizations.is_empty()
                && matches!(hit.transformations.as_slice(), [step] if step.inflection == Inflection::Imperative)
        })
}

// In 海へいこー the interjection へい consumes the first kana of the volitional.
// The verb extends beyond the token, so its inflection cannot belong to the interjection.
pub(super) fn crossing_volitional(group: &WordGroup, token: &AnalyzedToken) -> bool {
    token.is_interjection()
        && crate::context::alignment::SpanAlignment::new(group.span.range(),token.span).crosses_end()
        && group.hits.iter().any(|hit| {
            hit.span == group.span
                && matches!(hit.transformations.as_slice(), [step] if step.inflection == Inflection::Volitional)
        })
}

pub(super) fn matches_unit(
    group: &WordGroup,
    token: &AnalyzedToken,
    parts: &[AnalyzedToken],
    text: &str,
) -> bool {
    if parts.iter().any(|part| part.span == group.span) {
        return true;
    }
    if group.term != text[group.span.range()] || group.reading.is_empty() || token.oov {
        return false;
    }
    // In 自動車 + 道 keep 自動 as a secondary word when it also starts the unit's reading.
    if let [noun, suffix] = parts
        && token.is_common_noun()
        && noun.is_common_noun()
        && !noun.oov
        && !suffix.oov
        && suffix.is_nominal_suffix()
        && noun.span.start() == group.span.start()
        && group.term.chars().count() >= 2
        && noun
            .surface
            .chars()
            .all(crate::language::normalize::is_kanji)
        && noun
            .surface
            .strip_prefix(&group.term)
            .is_some_and(|rest| rest.chars().count() == 1)
        && kana::to_hiragana(&noun.reading)
            .strip_prefix(kana::to_hiragana(&group.reading).as_ref())
            .is_some_and(|rest| !rest.is_empty())
    {
        return true;
    }
    // 非売 + 品 also admits 非 + 売品. Require the reading of the complete prefixed noun.
    if token.is_common_noun()
        && group.span.end() == token.span.end()
        && token.surface.strip_prefix('非') == Some(group.term.as_str())
        && group.term.chars().count() >= 2
        && group.term.chars().all(crate::language::normalize::is_kanji)
    {
        return kana::to_hiragana(&token.reading).strip_prefix('ひ')
            == Some(kana::to_hiragana(&group.reading).as_ref());
    }
    false
}

// Prefer a written separator. For a solid katakana name the caller must verify the other
// half against the dictionary before accepting this split.
pub(super) enum NameBoundary<'a> {
    Hyphen,
    Companion(&'a str),
}

pub(super) fn name_boundary<'a>(
    group: &WordGroup,
    part: &'a AnalyzedToken,
    text: &str,
) -> Option<NameBoundary<'a>> {
    if part.oov
        || !part.is_proper_noun()
        || group.term != text[group.span.range()]
        || group.term.chars().count() < 3
        || !group
            .term
            .chars()
            .all(crate::language::normalize::is_katakana)
        || kana::to_hiragana(&group.reading) != kana::to_hiragana(&group.term)
    {
        return None;
    }
    let (rest, separated) = if part.span.start() == group.span.start() {
        let rest = part.surface.strip_prefix(&group.term)?;
        (rest, rest.strip_prefix('-'))
    } else if part.span.end() == group.span.end() {
        let rest = part.surface.strip_suffix(&group.term)?;
        (rest, rest.strip_suffix('-'))
    } else {
        return None;
    };
    let other = separated.unwrap_or(rest);
    if other.chars().count() < 3 || !other.chars().all(crate::language::normalize::is_katakana) {
        return None;
    }
    if separated.is_some() {
        Some(NameBoundary::Hyphen)
    } else if part.surface == part.reading {
        Some(NameBoundary::Companion(other))
    } else {
        None
    }
}

// In 大教 + 会 the literal 教会 crosses the split and ends on the next noun boundary.
pub(super) fn crossing_noun(
    group: &WordGroup,
    token: &AnalyzedToken,
    tokens: &[AnalyzedToken],
    text: &str,
) -> bool {
    token.is_common_noun()
        && crate::context::alignment::SpanAlignment::new(group.span.range(), token.span)
            .crosses_end()
        && group.term == text[group.span.range()]
        && group.term.chars().all(crate::language::normalize::is_kanji)
        && tokens.iter().any(|next| {
            next.span.start() == token.span.end()
                && next.span.end() == group.span.end()
                && !next.oov
                && next.is_common_noun()
        })
}

// A one-kana auxiliary or particle can be the first syllable of a longer spelling.
// Keep adjacent normalized readings with the leading word, never with a shorter prefix.
fn protected_prefix(
    groups: &[WordGroup],
    text: &str,
    token: &AnalyzedToken,
    tokens: &[AnalyzedToken],
    expression_first: bool,
) -> usize {
    let Some(first) = groups.first() else {
        return 0;
    };
    let protected = usize::from(expression_first);
    if first.span.start() != token.span.start()
        || token.surface.chars().count() != 1
        || text[first.span.range()].chars().take(3).count() < 3
    {
        return protected;
    }
    let literal =
        first.term == text[first.span.range()] && explains_particle(first, text, token, tokens);
    let offset = usize::from(expression_first || literal);
    let normalized = groups[offset..]
        .iter()
        .take_while(|group| {
            group.span == first.span
                && group.hits.iter().any(|hit| {
                    hit.span == group.span
                        && hit.transformations.is_empty()
                        && matches!(hit.normalizations.as_slice(), [step] if matches!(step.rule,
                    NormalizationRule::IterationMarks | NormalizationRule::ProlongedSound))
                })
        })
        .count();
    offset + normalized
}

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

impl ParticleCandidate for WordGroup {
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

// For 促音便, the stem reading ends in っ instead of the final う, つ or る.
pub(super) fn godan_sokuon_reading(token: &AnalyzedToken) -> Option<String> {
    if token.conjugation_class() != Some("五段") || !token.surface.ends_with('っ') {
        return None;
    }
    let ending = token.lemma.chars().last()?;
    if !has_sokuon_stem(&token.lemma) {
        return None;
    }
    let reading = kana::to_hiragana(&token.reading);
    let stem = reading.strip_suffix('っ')?;
    (!stem.is_empty()).then(|| format!("{stem}{ending}"))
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

/// A word starting on the particle may cover a run of grammatical tokens (には). A word that starts earlier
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

pub(super) fn explicit_auxiliary_verb(header: &EntryHeader) -> bool {
    header
        .definition_tags
        .iter()
        .chain(&header.term_tags)
        .any(|tag| {
            tag.category.as_deref() == Some(PART_OF_SPEECH)
                && matches!(tag.name.as_str(), "aux-v" | "всп.гл." | "補助動詞")
        })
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
pub(super) fn filter_particle_homophones(
    candidates: &mut Vec<WordGroup>,
    text: &str,
    token: &AnalyzedToken,
    tokens: &[AnalyzedToken],
    expression_first: bool,
    mut reject: impl FnMut(usize, &WordGroup),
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
            || kana_forms
                .iter()
                .any(|form| spellings(form, Usage::Grammar).contains(&term))
    };
    let names_token = |candidate: &WordGroup| {
        let span = candidate.utf8_range();
        span.start == token.span.start().get()
            // A lemma may cover an inflected ending (なかっ + た → ない) or a stretch (ね + ～).
            && span.end >= token.span.end().get()
            && (spells_token(candidate.term())
                || candidate.hits().any(|hit| spells_token(hit.term)))
    };
    let protected = protected_prefix(candidates, text, token, tokens, expression_first);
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
