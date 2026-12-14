//! Source-text candidates only: no storage, normalization or morphological rules.

use crate::{CancellationToken, Error, Utf8Offset, Utf8Span};

pub(crate) struct Candidates {
    pub spans: Vec<Utf8Span>,
    pub word_length_limited: bool,
    pub candidate_limited: bool,
}

/// Maximum span length (in chars) for candidates that cross internal middle dots (`・`, `･`, `゠`).
/// Covers >98% of dictionary headwords with `・` while preventing long `First・Last...` runs from
/// inflating the candidate pool or falsely triggering `WordLength`.
const MAX_MIDDLE_DOT_SPAN_CHARS: usize = 16;
const MAX_MIDDLE_DOTS_IN_SPAN: usize = 2;

pub(crate) fn candidates(
    text: &str,
    position: Utf8Offset,
    max_word_chars: usize,
    max_candidates: usize,
    symbols: bool,
    cancellation: &CancellationToken,
) -> Result<Candidates, Error> {
    let is_word = |ch| is_word_char(ch) || (symbols && is_normalized_symbol(ch));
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
    if !is_word(tapped) {
        if is_middle_dot(tapped) {
            let dot_max = max_word_chars.min(MAX_MIDDLE_DOT_SPAN_CHARS);
            let dot_spans = middle_dot_spans(
                text,
                position,
                dot_max,
                None,
                is_word,
                max_candidates,
                cancellation,
            )?;
            output.candidate_limited = dot_spans.candidate_limited;
            output.spans = dot_spans.spans;
        }
        return Ok(output);
    }

    // Read only bounded surroundings, even for an unbroken multi-megabyte string.
    let mut starts: Vec<_> = text[..position]
        .char_indices()
        .rev()
        .take_while(|&(_, ch)| is_word(ch))
        .take(max_word_chars)
        .map(|(byte, _)| byte)
        .collect();
    starts.reverse();
    let left = starts.len();
    starts.push(position);
    let ends: Vec<_> = text[position..]
        .char_indices()
        .take_while(|&(_, ch)| is_word(ch))
        .take(max_word_chars + 1)
        .map(|(byte, ch)| position + byte + ch.len_utf8())
        .collect();
    output.word_length_limited = left + ends.len() > max_word_chars;

    let left_boundary = starts[0];
    let right_boundary = *ends
        .last()
        .expect("tapped word char yields at least one end");
    let touches_middle_dot = text[..left_boundary]
        .chars()
        .next_back()
        .is_some_and(is_middle_dot)
        || text[right_boundary..]
            .chars()
            .next()
            .is_some_and(is_middle_dot);

    // Longer spans first, then earlier starts. Preserve different source ranges
    // even when their text is identical: later transformations need that origin.
    if !touches_middle_dot {
        for length in (1..=max_word_chars.min(left + ends.len())).rev() {
            cancellation.check()?;
            let first = (left + 1).saturating_sub(length);
            let last = left.min(left + ends.len() - length);
            for (start, &byte) in starts.iter().enumerate().take(last + 1).skip(first) {
                let end = start + length - left - 1;
                if !output.push(text, byte, ends[end], max_candidates)? {
                    return Ok(output);
                }
            }
        }
        return Ok(output);
    }

    let dot_max = max_word_chars.min(MAX_MIDDLE_DOT_SPAN_CHARS);
    let mut combined: Vec<(usize, usize, usize)> = Vec::new();
    for length in (1..=max_word_chars.min(left + ends.len())).rev() {
        cancellation.check()?;
        let first = (left + 1).saturating_sub(length);
        let last = left.min(left + ends.len() - length);
        for (start, &byte) in starts.iter().enumerate().take(last + 1).skip(first) {
            let end = start + length - left - 1;
            combined.push((length, byte, ends[end]));
        }
    }
    let dot_spans = middle_dot_spans(
        text,
        position,
        dot_max,
        Some((left_boundary, right_boundary)),
        is_word,
        usize::MAX,
        cancellation,
    )?;
    for span in dot_spans.spans {
        let len = text[span.range()].chars().count();
        combined.push((len, span.start().get(), span.end().get()));
    }
    combined.sort_unstable_by_key(|&(len, start, _)| (std::cmp::Reverse(len), start));
    for (_, start, end) in combined {
        if !output.push(text, start, end, max_candidates)? {
            break;
        }
    }
    Ok(output)
}

impl Candidates {
    /// Only a valid span that would exceed the budget signals truncation, including taps directly on a separator.
    fn push(&mut self, text: &str, start: usize, end: usize, limit: usize) -> Result<bool, Error> {
        if splits_number(text, start) || splits_number(text, end) {
            return Ok(true);
        }
        if self.spans.len() == limit {
            self.candidate_limited = true;
            return Ok(false);
        }
        self.spans.push(Utf8Span::new(text, start..end)?);
        Ok(true)
    }
}

/// A counter can follow the whole number, but 5歳 inside 25歳 and 数1 inside 数120 are fragments.
pub(crate) fn splits_number(text: &str, byte: usize) -> bool {
    let mut left = text[..byte].chars().rev();
    let mut right = text[byte..].chars();
    let (Some(before), Some(after)) = (left.next(), right.next()) else {
        return false;
    };
    if is_digit(before) {
        is_digit(after) || numeric_separator(after, right)
    } else {
        is_digit(after)
            && matches!(before, '.' | '．' | ',' | '，')
            && left.next().is_some_and(is_digit)
            && numeric_separator(before, text[byte..].chars())
    }
}

/// A decimal point joins digits. A comma must start a three-digit group so lists like 1,4歳 still work.
fn numeric_separator(ch: char, mut following: std::str::Chars<'_>) -> bool {
    match ch {
        '.' | '．' => following.next().is_some_and(is_digit),
        ',' | '，' => following.take(4).take_while(|&c| is_digit(c)).count() == 3,
        _ => false,
    }
}

fn is_digit(ch: char) -> bool {
    ch.is_ascii_digit() || matches!(ch, '０'..='９')
}

/// Collects bounded spans crossing 1..=2 internal middle dots (`・`, `･`, `゠`) up to `dot_max` chars,
/// excluding spans that start/end on a dot, contain consecutive dots, or fall inside `plain_bounds`.
fn middle_dot_spans(
    text: &str,
    position: usize,
    dot_max: usize,
    plain_bounds: Option<(usize, usize)>,
    is_word: impl Fn(char) -> bool,
    max_candidates: usize,
    cancellation: &CancellationToken,
) -> Result<Candidates, Error> {
    let mut output = Candidates {
        spans: Vec::new(),
        word_length_limited: false,
        candidate_limited: false,
    };
    if dot_max < 3 {
        return Ok(output);
    }
    let allowed = |ch: char| is_word(ch) || is_middle_dot(ch);
    let mut left_chars: Vec<(usize, bool)> = text[..position]
        .char_indices()
        .rev()
        .take_while(|&(_, ch)| allowed(ch))
        .take(dot_max - 1)
        .map(|(byte, ch)| (byte, is_middle_dot(ch)))
        .collect();
    left_chars.reverse();
    let left_len = left_chars.len();

    let right_chars: Vec<(usize, usize, bool)> = text[position..]
        .char_indices()
        .take_while(|&(_, ch)| allowed(ch))
        .take(dot_max)
        .map(|(byte, ch)| {
            let start = position + byte;
            (start, start + ch.len_utf8(), is_middle_dot(ch))
        })
        .collect();
    if right_chars.is_empty() {
        return Ok(output);
    }

    // Unified sequence of (start_byte, end_byte, is_dot) across [left_chars..., right_chars...].
    let mut chars: Vec<(usize, usize, bool)> = Vec::with_capacity(left_len + right_chars.len());
    for i in 0..left_len {
        let start = left_chars[i].0;
        let end = if i + 1 < left_len {
            left_chars[i + 1].0
        } else {
            position
        };
        chars.push((start, end, left_chars[i].1));
    }
    chars.extend(right_chars);

    let total = chars.len();
    for length in (3..=dot_max.min(total)).rev() {
        cancellation.check()?;
        let first = (left_len + 1).saturating_sub(length);
        let last = left_len.min(total - length);
        for start in first..=last {
            let end_idx = start + length - 1;
            if chars[start].2 || chars[end_idx].2 {
                continue;
            }
            let start_byte = chars[start].0;
            let end_byte = chars[end_idx].1;
            if let Some((pl, pr)) = plain_bounds
                && start_byte >= pl
                && end_byte <= pr
            {
                continue;
            }
            let mut dots = 0usize;
            let mut prev_dot = false;
            let mut adjacent_dots = false;
            for &(_, _, is_dot) in &chars[start..=end_idx] {
                if is_dot {
                    dots += 1;
                    if prev_dot {
                        adjacent_dots = true;
                        break;
                    }
                }
                prev_dot = is_dot;
            }
            if dots == 0 || dots > MAX_MIDDLE_DOTS_IN_SPAN || adjacent_dots {
                continue;
            }
            if !output.push(text, start_byte, end_byte, max_candidates)? {
                return Ok(output);
            }
        }
    }
    Ok(output)
}

fn is_middle_dot(ch: char) -> bool {
    matches!(ch, '・' | '･' | '゠')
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
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_span_starts_or_ends_between_two_digits() {
        let text = "数120歳";
        let all = |tap: usize| {
            candidates(
                text,
                Utf8Offset::new(text, tap).unwrap(),
                8,
                100,
                false,
                &CancellationToken::default(),
            )
            .unwrap()
            .spans
            .into_iter()
            .map(|span| &text[span.range()])
            .collect::<Vec<_>>()
        };
        let digit = "数".len() + 1;
        assert_eq!(all(digit), ["数120歳", "数120", "120歳", "120"]);
        assert!(all("数120".len()).iter().all(|span| !span.starts_with('0')));
        assert!(
            all(0)
                .iter()
                .all(|span| !span.ends_with('1') && !span.ends_with('2'))
        );
    }

    #[test]
    fn only_valid_number_spans_count_towards_the_budget() {
        for (text, byte, max, expected) in [
            ("12", 0, 1, vec!["12"]),
            ("１2", 3, 1, vec!["１2"]),
            ("2.4歳", 3, 1, vec!["歳"]),
            ("２．４歳", 9, 1, vec!["歳"]),
            ("１，００４歳", 15, 1, vec!["歳"]),
            ("1,004歳", 0, 1, vec![]),
            ("1,4歳", 3, 2, vec!["4歳", "歳"]),
            ("12・34", 2, 8, vec!["12・34"]),
            ("１２･３４", 6, 1, vec!["１２･３４"]),
            ("12゠34", 1, 2, vec!["12゠34", "12"]),
        ] {
            let found = candidates(
                text,
                Utf8Offset::new(text, byte).unwrap(),
                8,
                max,
                false,
                &CancellationToken::default(),
            )
            .unwrap();
            assert_eq!(
                found
                    .spans
                    .iter()
                    .map(|s| &text[s.range()])
                    .collect::<Vec<_>>(),
                expected
            );
            assert!(!found.candidate_limited, "{text}");
        }
    }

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

    #[test]
    fn middle_dot_spans_stay_bounded_and_do_not_trigger_word_length() {
        let text = "インターナショナル・マネジメント・グループをはじめとする投資家";
        let pos = text.find("マネジメント").unwrap();
        let found = candidates(
            text,
            Utf8Offset::new(text, pos).unwrap(),
            32,
            4096,
            true,
            &CancellationToken::default(),
        )
        .unwrap();
        assert!(
            !found.word_length_limited,
            "middle-dot neighbors must not trigger WordLength on a 6-char run"
        );
        for span in &found.spans {
            let s = &text[span.range()];
            if s.chars().any(is_middle_dot) {
                assert!(s.chars().count() <= MAX_MIDDLE_DOT_SPAN_CHARS, "{s}");
                assert!(!s.starts_with(is_middle_dot), "{s}");
                assert!(!s.ends_with(is_middle_dot), "{s}");
            }
        }
        let iron = "アイアン・ドームが迎撃";
        let on_dot = iron.find('・').unwrap();
        let dot_found = candidates(
            iron,
            Utf8Offset::new(iron, on_dot).unwrap(),
            32,
            100,
            false,
            &CancellationToken::default(),
        )
        .unwrap();
        assert!(
            dot_found
                .spans
                .iter()
                .any(|s| &iron[s.range()] == "アイアン・ドーム")
        );
    }
}
