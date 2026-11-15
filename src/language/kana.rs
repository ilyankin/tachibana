//! Hiragana and katakana as the engine compares readings. `normalize` has its own conversion with iteration marks and
//! the script boundary; this module only folds katakana onto hiragana.

use std::borrow::Cow;

/// Kana and the long vowel mark: ぁ-ゖ, ァ-ヶ, ー.
pub(crate) fn is_kana(character: char) -> bool {
    matches!(character, 'ぁ'..='ゖ' | 'ァ'..='ヶ' | 'ー')
}

/// ァ-ヶ to ぁ-ゖ; any other character stays.
pub(crate) fn hiragana_char(character: char) -> char {
    match character {
        'ァ'..='ヶ' => char::from_u32(character as u32 - 0x60).unwrap_or(character),
        _ => character,
    }
}

/// The text with its katakana as hiragana, borrowed when it has none.
pub(crate) fn to_hiragana(text: &str) -> Cow<'_, str> {
    if text
        .chars()
        .any(|character| matches!(character, 'ァ'..='ヶ'))
    {
        Cow::Owned(text.chars().map(hiragana_char).collect())
    } else {
        Cow::Borrowed(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::assert_matches;

    #[test]
    fn katakana_folds_onto_hiragana_and_the_rest_stays() {
        assert_eq!(to_hiragana("シロクマ"), "しろくま");
        assert_eq!(to_hiragana("ヴァイオリン"), "ゔぁいおりん");
        assert_eq!(to_hiragana("ヵヶ"), "ゕゖ");
        assert_eq!(to_hiragana("ラーメン"), "らーめん");
        assert_matches!(to_hiragana("白熊"), Cow::Borrowed("白熊"));
        assert_eq!(hiragana_char('ヷ'), 'ヷ');
        assert!(is_kana('ー') && is_kana('ゖ') && !is_kana('熊'));
    }
}
