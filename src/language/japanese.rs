//! Source-text candidates only: no storage, normalization or morphological rules.

use crate::{CancellationToken, Error, Utf8Offset, Utf8Span};

pub(crate) struct Candidates {
    pub spans: Vec<Utf8Span>,
    pub word_length_limited: bool,
    pub candidate_limited: bool,
}

pub(crate) fn candidates(
    text: &str,
    position: Utf8Offset,
    max_word_chars: usize,
    max_candidates: usize,
    symbols: bool,
    cancellation: &CancellationToken,
) -> Result<Candidates, Error> {
    let is_word_char = |ch| is_word_char(ch) || (symbols && is_normalized_symbol(ch));
    let position = position.get();
    Utf8Offset::new(text, position)?;
    let tapped = text[position..]
        .chars()
        .next()
        .ok_or(Error::InvalidPosition { offset: position })?;
    let mut output = Candidates {
        spans: Vec::new(),
        word_length_limited: false,
        candidate_limited: false,
    };
    if !is_word_char(tapped) {
        return Ok(output);
    }

    // Read only bounded surroundings, even for an unbroken multi-megabyte string.
    let mut starts: Vec<_> = text[..position]
        .char_indices()
        .rev()
        .take_while(|&(_, ch)| is_word_char(ch))
        .take(max_word_chars)
        .map(|(byte, _)| byte)
        .collect();
    starts.reverse();
    let left = starts.len();
    starts.push(position);
    let ends: Vec<_> = text[position..]
        .char_indices()
        .take_while(|&(_, ch)| is_word_char(ch))
        .take(max_word_chars + 1)
        .map(|(byte, ch)| position + byte + ch.len_utf8())
        .collect();
    output.word_length_limited = left + ends.len() > max_word_chars;

    // Longer spans first, then earlier starts. Preserve different source ranges
    // even when their text is identical: later transformations need that origin.
    for length in (1..=max_word_chars.min(left + ends.len())).rev() {
        cancellation.check()?;
        let first = (left + 1).saturating_sub(length);
        let last = left.min(left + ends.len() - length);
        for (start, &byte) in starts.iter().enumerate().take(last + 1).skip(first) {
            if output.spans.len() == max_candidates {
                output.candidate_limited = true;
                return Ok(output);
            }
            let end = start + length - left - 1;
            output.spans.push(Utf8Span::new(text, byte..ends[end])?);
        }
    }
    Ok(output)
}

/// Symbols that emphatic or NFKC normalization turns into word text: 〜/～/~ as ー
/// and the squared words of the CJK Compatibility block (㍿, ㌔).
fn is_normalized_symbol(ch: char) -> bool {
    matches!(ch, '〜' | '～' | '~' | '\u{3300}'..='\u{33ff}')
}

fn is_word_char(ch: char) -> bool {
    ch.is_alphanumeric()
        || super::normalize::is_variation_selector(ch)
        || matches!(ch,
            '\u{0300}'..='\u{036f}' // Combining accents in imported spellings.
            | '\u{3099}'..='\u{309c}' // Combining and full-width Japanese voicing marks.
            | '\u{ff9e}'..='\u{ff9f}' // Half-width voicing marks.
            | '・' | '･' | '゠' // Mid-word separators in katakana compounds and idioms.
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounded_candidates_match_an_exhaustive_source_range_oracle() {
        for text in [
            "日本語",
            "🐈日本語。猫",
            "前𠮷野家後",
            "か\u{3099}く",
            "食べる 食べる",
            "カレー人々",
            "葛\u{e0100}飾",
            "ｶﾞｸ",
            "a\u{0301}b",
            "🧑‍💻猫",
        ] {
            for (position, tapped) in text.char_indices() {
                for max_word_chars in 1..=5 {
                    let found = candidates(
                        text,
                        Utf8Offset::new(text, position).unwrap(),
                        max_word_chars,
                        100,
                        false,
                        &CancellationToken::default(),
                    )
                    .unwrap();
                    let mut expected = Vec::new();
                    if is_word_char(tapped) {
                        for start in text.char_indices().map(|(byte, _)| byte) {
                            for end in text.char_indices().map(|(byte, ch)| byte + ch.len_utf8()) {
                                if start <= position && position < end {
                                    let source = &text[start..end];
                                    let length = source.chars().count();
                                    if length <= max_word_chars && source.chars().all(is_word_char)
                                    {
                                        expected.push((length, start, end));
                                    }
                                }
                            }
                        }
                    }
                    expected.sort_by_key(|&(length, start, _)| (std::cmp::Reverse(length), start));
                    assert_eq!(
                        found
                            .spans
                            .iter()
                            .map(|span| span.range())
                            .collect::<Vec<_>>(),
                        expected
                            .iter()
                            .map(|&(_, start, end)| start..end)
                            .collect::<Vec<_>>(),
                        "{text:?}, position={position}, max_word_chars={max_word_chars}"
                    );
                    assert!(!found.candidate_limited);
                }
            }
        }
    }
}
