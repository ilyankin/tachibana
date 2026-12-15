//! Conversion of native analyzer tokens into contract [`TokenInfo`] records.

use super::{DualSpan, Tag, TokenInfo};
use crate::{AnalyzedToken, language::kana, loaded::token_tags};

/// The analyzer's word under a tap or inside a text analysis response.
pub(super) fn info(token: &AnalyzedToken, span: DualSpan) -> TokenInfo {
    TokenInfo {
        span,
        lemma: token.lemma.clone(),
        reading: kana::to_hiragana(&token.reading).into_owned(),
        tags: tags(token),
        oov: token.oov,
    }
}

fn tags(token: &AnalyzedToken) -> Vec<Tag> {
    token_tags(token).into_iter().map(Tag::from).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Utf8Span, loaded::RULE, resolution::grammar::PART_OF_SPEECH};

    const NAME: &str = "name";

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
