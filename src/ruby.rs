//! Ruby readings of a reader tap. The book's ruby says how a base is read, so a card whose reading starts with the
//! reading of its span confirms the ruby and a card whose reading does not contradicts it. A confirmed card that is not
//! inflected reaches over the kana that follow the last ruby base while they continue its reading: 皆 with ruby みん and
//! な after it reads みんな. Decision 0025.

use std::ops::Range;

/// One ruby base of the tapped text, a UTF-8 range, with its reading.
#[derive(Debug, Clone)]
pub(crate) struct Ruby<'a> {
    pub base: Range<usize>,
    pub reading: &'a str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Agreement {
    /// The ruby and the kana between the bases begin the card's reading; the card covers the text up to `end`.
    Agrees { end: usize },
    /// The card's reading does not begin with what the ruby says.
    Contradicts,
    /// No ruby base lies whole inside the span, one lies across its edge, or a character without ruby that is not
    /// kana stands between the bases.
    Unknown,
}

/// How the ruby over `span` of `text` agrees with a card of `reading`. `inflected` is a card found through
/// normalization or deinflection: its reading is the reading of the dictionary form, so its span is never extended.
pub(crate) fn agreement(
    text: &str,
    span: Range<usize>,
    reading: &str,
    inflected: bool,
    ruby: &[Ruby],
) -> Agreement {
    let crosses = |base: &Range<usize>| {
        base.start < span.end
            && base.end > span.start
            && (base.start < span.start || base.end > span.end)
    };
    if ruby.iter().any(|ruby| crosses(&ruby.base)) {
        return Agreement::Unknown;
    }
    let base_at = |at: usize| ruby.iter().find(|ruby| ruby.base.start == at);
    let Some(last_end) = ruby
        .iter()
        .filter(|ruby| ruby.base.start >= span.start && ruby.base.end <= span.end)
        .map(|ruby| ruby.base.end)
        .max()
    else {
        return Agreement::Unknown;
    };
    let mut spoken = String::new();
    let mut at = span.start;
    while at < last_end {
        if let Some(ruby) = base_at(at) {
            spoken.extend(ruby.reading.chars().map(hiragana));
            at = ruby.base.end;
            continue;
        }
        let Some(character) = text[at..].chars().next().filter(|c| is_kana(*c)) else {
            return Agreement::Unknown;
        };
        spoken.push(hiragana(character));
        at += character.len_utf8();
    }
    let expected: String = reading.chars().map(hiragana).collect();
    if !expected.starts_with(&spoken) {
        return Agreement::Contradicts;
    }
    let mut end = span.end;
    if inflected || last_end != span.end {
        return Agreement::Agrees { end };
    }
    // The okurigana: kana outside ruby that continue the reading up to its end.
    let mut extended = spoken;
    while extended.len() < expected.len() {
        let Some(character) = text[end..].chars().next() else {
            return Agreement::Agrees { end: span.end };
        };
        extended.push(hiragana(character));
        if !is_kana(character) || base_at(end).is_some() || !expected.starts_with(&extended) {
            return Agreement::Agrees { end: span.end };
        }
        end += character.len_utf8();
    }
    Agreement::Agrees { end }
}

fn is_kana(character: char) -> bool {
    matches!(character, 'ぁ'..='ゖ' | 'ァ'..='ヶ' | 'ー')
}

fn hiragana(character: char) -> char {
    match character {
        'ァ'..='ヶ' => char::from_u32(character as u32 - 0x60).unwrap_or(character),
        _ => character,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `text` with the ruby bases in ［］ and their readings after them in （）: `［皆］（みん）な`.
    fn parse(marked: &str) -> (String, Vec<(Range<usize>, String)>) {
        let (mut text, mut ruby) = (String::new(), Vec::new());
        let mut rest = marked;
        while let Some(open) = rest.find('［') {
            text.push_str(&rest[..open]);
            let close = rest.find('］').unwrap();
            let start = text.len();
            text.push_str(&rest[open + '［'.len_utf8()..close]);
            let reading_end = rest.find('）').unwrap();
            let reading = &rest[close + '］'.len_utf8() + '（'.len_utf8()..reading_end];
            ruby.push((start..text.len(), reading.to_owned()));
            rest = &rest[reading_end + '）'.len_utf8()..];
        }
        text.push_str(rest);
        (text, ruby)
    }

    #[test]
    fn ruby_confirms_or_contradicts_a_card_and_extends_it_over_okurigana() {
        // Text with ruby, the card's span, its reading, inflected, the answer with the text the card then covers.
        let rows: [(&str, &str, &str, bool, Option<&str>); 13] = [
            ("［皆］（みん）なの前", "皆", "みんな", false, Some("皆な")),
            ("［皆］（みん）なの前", "皆", "みな", false, None),
            (
                "［今日］（きょう）は",
                "今日",
                "きょう",
                false,
                Some("今日"),
            ),
            ("［今日］（きょう）は", "今日", "こんにち", false, None),
            (
                "［漢］（かん）［字］（じ）を",
                "漢字",
                "かんじ",
                false,
                Some("漢字"),
            ),
            ("お［茶］（ちゃ）を", "お茶", "おちゃ", false, Some("お茶")),
            ("［食］（た）べた", "食べた", "たべる", true, Some("食べた")),
            ("［食］（た）べた", "食べた", "くう", true, None),
            // The kana after the base do not continue the reading: the card agrees and keeps its span.
            ("［皆］（みん）の前", "皆", "みんな", false, Some("皆")),
            // An inflected card is not extended even when the kana would fit.
            ("［皆］（みん）なの前", "皆", "みんな", true, Some("皆")),
            // Katakana in the reading or the text reads as hiragana.
            ("［皆］（ミン）ナの前", "皆", "みんな", false, Some("皆ナ")),
            // The next base starts a new ruby: the extension stops before it.
            (
                "［皆］（みん）［菜］（な）",
                "皆",
                "みんな",
                false,
                Some("皆"),
            ),
            ("［一］（ひと）つ", "一つ", "ひとつ", false, Some("一つ")),
        ];
        for (marked, covered, reading, inflected, expected) in rows {
            let (text, ruby) = parse(marked);
            let ruby: Vec<Ruby> = ruby
                .iter()
                .map(|(base, reading)| Ruby {
                    base: base.clone(),
                    reading,
                })
                .collect();
            let start = text.find(covered).unwrap();
            let answer = agreement(
                &text,
                start..start + covered.len(),
                reading,
                inflected,
                &ruby,
            );
            let expected = match expected {
                Some(covers) => Agreement::Agrees {
                    end: start + covers.len(),
                },
                None => Agreement::Contradicts,
            };
            assert_eq!(answer, expected, "{marked}: {covered}【{reading}】");
        }
    }

    #[test]
    fn ruby_outside_or_across_the_span_or_a_kanji_without_ruby_says_nothing() {
        let rows: [(&str, &str); 4] = [
            // No ruby inside the span.
            ("［皆］（みん）な今日", "今日"),
            // The base crosses the span: 日 alone inside 今日 with the ruby きょう.
            ("［今日］（きょう）は", "日"),
            // A kanji without ruby between the start of the span and the base.
            ("大［皆］（みん）な", "大皆"),
            ("今日は", "今日"),
        ];
        for (marked, covered) in rows {
            let (text, ruby) = parse(marked);
            let ruby: Vec<Ruby> = ruby
                .iter()
                .map(|(base, reading)| Ruby {
                    base: base.clone(),
                    reading,
                })
                .collect();
            let start = text.find(covered).unwrap();
            assert_eq!(
                agreement(&text, start..start + covered.len(), "きょう", false, &ruby),
                Agreement::Unknown,
                "{marked}: {covered}"
            );
        }
    }
}
