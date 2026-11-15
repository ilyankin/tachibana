//! What the analyzer adds to a reader tap, with or without a dictionary entry for the word: its tags on the cards
//! that cover the token, and the [`ContractTokenInfo`] of the token. Nothing here is needed for a tap to work: without
//! an analyzer the response has no token and the cards carry the dictionaries' tags alone. The tags and the token keep
//! the analyzer's own names (UniDic), a host labels them in its language.

use super::{ContractReaderCard, ContractTag, ContractTokenInfo, DualSpan, reader::merge_tags};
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
pub(super) fn drop_inflected_cards(cards: &mut Vec<ContractReaderCard>, token: &AnalyzedToken) {
    if token.is_closed_class() {
        cards.retain(|card| {
            card.word
                .hits
                .iter()
                .any(|hit| hit.transformations.is_empty())
        });
    }
}

/// Some card spans the whole token. When none does, every card is a fragment of the token ([`keep_unit_fragments`]
/// decides which fragments stay).
pub(super) fn covers_token(cards: &[ContractReaderCard], token: &AnalyzedToken) -> bool {
    cards.iter().any(|card| covers(card, token))
}

fn covers(card: &ContractReaderCard, token: &AnalyzedToken) -> bool {
    card.word.span.utf8.start as usize <= token.span.start().get()
        && card.word.span.utf8.end as usize >= token.span.end().get()
}

/// Keeps the fragment cards that are a unit of the token in the analyzer's finer split (国際 of 国際連合) and drops
/// the others, which only share their first characters with the token (こ of これ, 恋 of こいつ). `units` are the
/// spans of the nested A and B units inside the token.
pub(super) fn keep_unit_fragments(cards: &mut Vec<ContractReaderCard>, units: &[Utf8Span]) {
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
pub(super) fn add_tags(cards: &mut [ContractReaderCard], token: &AnalyzedToken) {
    let tags = tags(token);
    for card in cards.iter_mut().filter(|card| covers(card, token)) {
        let fresh: Vec<ContractTag> = tags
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
pub(super) fn info(token: &AnalyzedToken, span: DualSpan) -> ContractTokenInfo {
    ContractTokenInfo {
        span,
        lemma: token.lemma.clone(),
        reading: kana::to_hiragana(&token.reading).into_owned(),
        tags: tags(token),
        oov: token.oov,
    }
}

fn tag(name: &str, category: &str, order: i64) -> ContractTag {
    ContractTag {
        name: name.to_owned(),
        category: category.to_owned(),
        order,
        notes: String::new(),
        score: 0,
    }
}

/// The part of speech of the token, the conjugation class of a verb and the conjugation form, as tags of the
/// categories `partOfSpeech`, `name` and `rule`.
fn tags(token: &AnalyzedToken) -> Vec<ContractTag> {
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
            let token = AnalyzedToken::new(
                "語",
                "語",
                "語",
                pos.map(str::to_owned).to_vec(),
                Utf8Span::new("語", 0..3).unwrap(),
                false,
            );
            let tags = tags(&token);
            let actual: Vec<_> = tags
                .iter()
                .map(|tag| (tag.name.as_str(), tag.category.as_str()))
                .collect();
            assert_eq!(actual, expected, "{pos:?}");
        }
    }
}
