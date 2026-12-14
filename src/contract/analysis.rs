//! What the analyzer adds to a reader tap, with or without a dictionary entry for the word: its tags on the cards
//! that cover the token, and the [`TokenInfo`] of the token. Nothing here is needed for a tap to work: without
//! an analyzer the response has no token and the cards carry the dictionaries' tags alone. The tags and the token keep
//! the analyzer's own names (UniDic), a host labels them in its language.

use super::{Article, DualSpan, ReaderCard, Tag, TokenInfo, reader::merge_tags};
use crate::{AnalyzedToken, Utf8Span, language::kana};

/// Tag category of the part of speech, the conjugation class of a verb and the subtype of a proper noun.
const PART_OF_SPEECH: &str = "partOfSpeech";
const NAME: &str = "name";
/// Tag category of the conjugation form. The engine's chain of forms (`transformations`) says the same of a found
/// word, so the form is given only in the token's own tags.
const RULE: &str = "rule";

/// Punctuation, symbols and blanks have no word to show.
pub(super) fn has_word(token: &AnalyzedToken) -> bool {
    token.has_word()
}

/// The analyzer's reading of the token in hiragana, or the surface when it gives none. It is the reading of the form
/// in the text, not of its dictionary form.
pub(super) fn form_reading(token: &AnalyzedToken) -> String {
    let source = if token.reading.is_empty() {
        &token.surface
    } else {
        &token.reading
    };
    kana::to_hiragana(source).into_owned()
}

/// On a closed-class token drops the cards that exist only as an inflected form (これ is not 凝る in the potential).
pub(super) fn drop_inflected_cards(cards: &mut Vec<ReaderCard>, token: &AnalyzedToken) {
    if token.is_closed_class() {
        cards.retain(|card| {
            card.word
                .hits
                .iter()
                .any(|hit| hit.transformations.is_empty())
        });
    }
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
    card: &ReaderCard,
    text: &str,
    token: &AnalyzedToken,
    tokens: &[AnalyzedToken],
) -> bool {
    let span = &card.word.span.utf8;
    let (start, end) = (span.start as usize, span.end as usize);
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
    let written = text.get(start..end) == Some(card.word.term.as_str());
    // A normalized verb reading of an adjective followed by a particle (いー + ん + じゃ → 忌む)
    // crosses a word boundary. A compatible predicate such as 読ん + じゃ still explains the ending.
    let inflected = card.word.hits.iter().any(|hit| {
        hit.transformations.last().is_some_and(|last| {
            hit.normalizations.is_empty()
                || !has_particle
                || head.matches_class(last.required_class)
        })
    });
    if start == token.span.start().get() {
        end > token.span.end().get()
            && grammatical
            && (written || (inflected && card.word.term.starts_with(&token.surface)))
    } else {
        written || inflected || (card.word.term.contains(&token.surface) && !head.is_predicate())
    }
}

/// A recovered polite lemma may be a noun with the same kana spelling. Use the tag bank's category,
/// never the dictionary title or gloss. An untagged article can be annotated by the analyzer. With an
/// explicit POS require an auxiliary or copula tag before promoting a spelling inferred from the stem.
pub(super) fn allows_auxiliary(article: &Article, bank: &[Tag]) -> bool {
    if article.definition_tags.is_empty() && article.term_tags.is_empty() {
        return true;
    }
    let mut explicit = false;
    for tag in bank.iter().filter(|tag| {
        tag.category == PART_OF_SPEECH
            && (article.definition_tags.contains(&tag.name)
                || article.term_tags.contains(&tag.name))
    }) {
        explicit = true;
        if matches!(tag.name.as_str(), "aux" | "aux-v" | "cop" | "助動詞") {
            return true;
        }
    }
    !explicit
}

/// Keep a promoted expression first. With a dictionary spelling, demote only conflicting cards above it.
/// Without one, discard homophones and let the host show the analyzer token when nothing remains.
pub(super) fn drop_particle_homophones(
    cards: &mut Vec<ReaderCard>,
    text: &str,
    token: &AnalyzedToken,
    tokens: &[AnalyzedToken],
    expression_first: bool,
) {
    if token.oov || !token.is_grammatical() || token.span.start() >= token.span.end() {
        return;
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
    let names_token = |card: &ReaderCard| {
        let span = &card.word.span.utf8;
        span.start as usize == token.span.start().get()
            // A lemma may cover an inflected ending (なかっ + た → ない) or a stretch (ね + ～).
            && span.end as usize >= token.span.end().get()
            && (spells_token(&card.word.term)
                || card.word.hits.iter().any(|hit| spells_token(&hit.hit.term)))
    };
    let protected = usize::from(expression_first && !cards.is_empty());
    if let Some(spelling) = cards.iter().position(names_token) {
        if spelling > protected {
            cards[protected..=spelling].sort_by_key(|card| {
                !names_token(card) && !explains_particle(card, text, token, tokens)
            });
        }
    } else {
        let mut index = 0;
        cards.retain(|card| {
            index += 1;
            index <= protected || explains_particle(card, text, token, tokens)
        });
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

/// Some card spans the whole token. When none does, every card is a fragment of the token ([`keep_unit_fragments`]
/// decides which fragments stay).
pub(super) fn covers_token(cards: &[ReaderCard], token: &AnalyzedToken) -> bool {
    cards.iter().any(|card| covers(card, token))
}

fn covers(card: &ReaderCard, token: &AnalyzedToken) -> bool {
    card.word.span.utf8.start as usize <= token.span.start().get()
        && card.word.span.utf8.end as usize >= token.span.end().get()
}

/// Keeps the fragment cards that are a unit of the token in the analyzer's finer split (国際 of 国際連合) and drops
/// the others, which only share their first characters with the token (こ of これ, 恋 of こいつ). `units` are the
/// spans of the nested A and B units inside the token.
pub(super) fn keep_unit_fragments(cards: &mut Vec<ReaderCard>, units: &[Utf8Span]) {
    cards.retain(|card| {
        units.iter().any(|unit| {
            card.word.span.utf8.start as usize == unit.start().get()
                && card.word.span.utf8.end as usize == unit.end().get()
        })
    });
}

/// The analyzer's tags on the cards that span the whole token, merged by name and category. A fragment of the token
/// is another word and gets none. A category the dictionary already fills on the card is the dictionary's alone (its
/// part of speech is `v5`, not 動詞), and the conjugation form is left to the chain of forms of the hits.
pub(super) fn add_tags(cards: &mut [ReaderCard], token: &AnalyzedToken) {
    let tags = tags(token);
    for card in cards.iter_mut().filter(|card| covers(card, token)) {
        let fresh: Vec<Tag> = tags
            .iter()
            .filter(|tag| {
                tag.category != RULE
                    && !card
                        .term_tags
                        .iter()
                        .any(|known| known.category == tag.category)
            })
            .cloned()
            .collect();
        merge_tags(&mut card.term_tags, fresh);
    }
}

/// The analyzer's word under the tap.
pub(super) fn info(token: &AnalyzedToken, span: DualSpan) -> TokenInfo {
    TokenInfo {
        span,
        lemma: token.lemma.clone(),
        reading: kana::to_hiragana(&token.reading).into_owned(),
        tags: tags(token),
        oov: token.oov,
    }
}

fn tag(name: &str, category: &str, order: i64) -> Tag {
    Tag {
        name: name.to_owned(),
        category: category.to_owned(),
        order,
        notes: String::new(),
        score: 0,
    }
}

/// The part of speech of the token, the conjugation class of a verb and the conjugation form, as tags of the
/// categories `partOfSpeech`, `name` and `rule`.
fn tags(token: &AnalyzedToken) -> Vec<Tag> {
    if !has_word(token) {
        return Vec::new();
    }
    let (name, is_name) = token.display_part_of_speech();
    let mut tags = vec![tag(name, if is_name { NAME } else { PART_OF_SPEECH }, 0)];
    if let Some(class) = token.conjugation_class() {
        tags.push(tag(class, PART_OF_SPEECH, 1));
    }
    if let Some(form) = token.conjugation_form() {
        tags.push(tag(form, RULE, 2));
    }
    tags
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unidic_annotations_keep_name_classes_verb_classes_and_forms() {
        for (pos, expected) in [
            (
                ["名詞", "固有名詞", "人名", "*", "*", "*"],
                vec![("人名", NAME)],
            ),
            (
                ["名詞", "固有名詞", "地名", "*", "*", "*"],
                vec![("地名", NAME)],
            ),
            (
                ["名詞", "固有名詞", "一般", "*", "*", "*"],
                vec![("固有名詞", NAME)],
            ),
            (
                ["名詞", "数詞", "*", "*", "*", "*"],
                vec![("数詞", PART_OF_SPEECH)],
            ),
            (
                ["動詞", "一般", "*", "*", "上一段-カ行", "連用形-一般"],
                vec![
                    ("動詞", PART_OF_SPEECH),
                    ("一段", PART_OF_SPEECH),
                    ("連用形", RULE),
                ],
            ),
            (
                ["動詞", "一般", "*", "*", "五段-カ行", "終止形-一般"],
                vec![("動詞", PART_OF_SPEECH), ("五段", PART_OF_SPEECH)],
            ),
            (
                ["動詞", "一般", "*", "*", "サ行変格", "連体形-一般"],
                vec![("動詞", PART_OF_SPEECH), ("サ変", PART_OF_SPEECH)],
            ),
            (
                ["助動詞", "*", "*", "*", "カ変", "未然形-一般"],
                vec![
                    ("助動詞", PART_OF_SPEECH),
                    ("カ変", PART_OF_SPEECH),
                    ("未然形", RULE),
                ],
            ),
            (["記号", "一般", "*", "*", "*", "*"], vec![]),
            (["補助記号", "一般", "*", "*", "*", "*"], vec![]),
            (["空白", "*", "*", "*", "*", "*"], vec![]),
            (
                ["未知語", "*", "*", "*", "*", "*"],
                vec![("未知語", PART_OF_SPEECH)],
            ),
        ] {
            let token = AnalyzedToken::new("語", Utf8Span::new("語", 0..3).unwrap())
                .with_pos(pos.map(str::to_owned).to_vec());
            let tags = tags(&token);
            let actual: Vec<_> = tags
                .iter()
                .map(|tag| (tag.name.as_str(), tag.category.as_str()))
                .collect();
            assert_eq!(actual, expected, "{pos:?}");
        }
    }
}
