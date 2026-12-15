use std::ops::Range;

use crate::Error;

/// A UTF-8 byte boundary, not a character index or a host-platform cursor.
/// Values are checked again against the text of each lookup request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Utf8Offset(usize);

impl Utf8Offset {
    /// The end of the text is a valid boundary, but not a valid lookup position.
    pub fn new(text: &str, byte: usize) -> Result<Self, Error> {
        if text.is_char_boundary(byte) {
            Ok(Self(byte))
        } else {
            Err(Error::InvalidPosition { offset: byte })
        }
    }

    /// Raw UTF-8 byte offset.
    pub fn get(self) -> usize {
        self.0
    }

    /// Converts this UTF-8 byte boundary to a UTF-16 code-unit boundary in `text`.
    pub fn to_utf16(self, text: &str) -> Result<Utf16Offset, Error> {
        utf8_byte_to_utf16_unit(text, self.0).map(Utf16Offset)
    }

    /// Converts a UTF-16 code-unit boundary in `text` to a UTF-8 byte boundary.
    pub fn from_utf16(text: &str, offset: Utf16Offset) -> Result<Self, Error> {
        offset.to_utf8(text)
    }
}

/// A non-reversed, half-open UTF-8 byte range in the original text.
/// Empty ranges are allowed. Like offsets, a span does not carry document identity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Utf8Span {
    start: Utf8Offset,
    end: Utf8Offset,
}

impl Utf8Span {
    /// Finds the byte span of a nonempty slice borrowed from `text`.
    /// Returns `None` for empty slices and strings outside the storage of `text`.
    pub fn of(text: &str, part: &str) -> Option<Self> {
        if part.is_empty() {
            return None;
        }
        let range = text.substr_range(part)?;
        Self::new(text, range.into()).ok()
    }

    /// Validates that `range` is non-reversed and both endpoints lie on UTF-8 char boundaries in `text`.
    /// Returns [`Error::InvalidSpan`] otherwise.
    pub fn new(text: &str, range: Range<usize>) -> Result<Self, Error> {
        if range.start > range.end
            || !text.is_char_boundary(range.start)
            || !text.is_char_boundary(range.end)
        {
            return Err(Error::InvalidSpan {
                start: range.start,
                end: range.end,
            });
        }
        Ok(Self {
            start: Utf8Offset(range.start),
            end: Utf8Offset(range.end),
        })
    }

    /// Inclusive start UTF-8 byte offset.
    pub fn start(self) -> Utf8Offset {
        self.start
    }

    /// Exclusive end UTF-8 byte offset.
    pub fn end(self) -> Utf8Offset {
        self.end
    }

    /// Half-open `start..end` byte range suitable for slicing `&str`.
    pub fn range(self) -> Range<usize> {
        self.start.0..self.end.0
    }

    /// Converts this UTF-8 byte span to a UTF-16 code-unit span in `text`.
    pub fn to_utf16(self, text: &str) -> Result<Utf16Span, Error> {
        if self.start.0 > self.end.0
            || !text.is_char_boundary(self.start.0)
            || !text.is_char_boundary(self.end.0)
        {
            return Err(Error::InvalidSpan {
                start: self.start.0,
                end: self.end.0,
            });
        }
        let prefix_units = text[..self.start.0].encode_utf16().count();
        let span_units = text[self.start.0..self.end.0].encode_utf16().count();
        Ok(Utf16Span {
            start: Utf16Offset(prefix_units),
            end: Utf16Offset(prefix_units + span_units),
        })
    }

    /// Converts a UTF-16 code-unit span in `text` to a UTF-8 byte span.
    pub fn from_utf16(text: &str, span: Utf16Span) -> Result<Self, Error> {
        span.to_utf8(text)
    }
}

/// A UTF-16 code-unit boundary aligned to a Unicode scalar boundary in a text.
/// Surrogate halves inside supplementary scalars (`U+10000..=U+10FFFF`) are rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Utf16Offset(usize);

impl Utf16Offset {
    /// Validates that `code_unit` lies on a Unicode scalar boundary in `text`
    /// (including the end of the text) and never splits a UTF-16 surrogate pair.
    pub fn new(text: &str, code_unit: usize) -> Result<Self, Error> {
        utf16_unit_to_utf8_byte(text, code_unit)?;
        Ok(Self(code_unit))
    }

    /// Raw UTF-16 code-unit offset.
    pub fn get(self) -> usize {
        self.0
    }

    /// Converts this UTF-16 code-unit boundary to a UTF-8 byte boundary in `text`.
    pub fn to_utf8(self, text: &str) -> Result<Utf8Offset, Error> {
        utf16_unit_to_utf8_byte(text, self.0).map(Utf8Offset)
    }

    /// Converts a UTF-8 byte boundary in `text` to a UTF-16 code-unit boundary.
    pub fn from_utf8(text: &str, offset: Utf8Offset) -> Result<Self, Error> {
        offset.to_utf16(text)
    }
}

/// A lookup position in either coordinate unit of a host. A UTF-16 position is converted against the text of the lookup,
/// so a position inside a surrogate pair is an error, and so is one at the end of the text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TextPosition {
    /// Position given as a UTF-8 byte offset.
    Utf8(Utf8Offset),
    /// Position given as a UTF-16 code-unit offset.
    Utf16(Utf16Offset),
}

impl From<Utf8Offset> for TextPosition {
    fn from(offset: Utf8Offset) -> Self {
        Self::Utf8(offset)
    }
}

impl From<Utf16Offset> for TextPosition {
    fn from(offset: Utf16Offset) -> Self {
        Self::Utf16(offset)
    }
}

impl TextPosition {
    /// Validates that this position starts a scalar in `text` and returns its UTF-8 byte offset.
    /// Reports invalid positions in their original coordinate units.
    pub(crate) fn to_utf8(self, text: &str) -> Result<Utf8Offset, Error> {
        match self {
            Self::Utf8(offset) => Self::tap_utf8(text, offset.get()),
            Self::Utf16(offset) => Self::tap_utf16(text, offset.get(), None),
        }
    }

    pub(crate) fn tap_utf8(text: &str, byte: usize) -> Result<Utf8Offset, Error> {
        if byte == text.len() {
            return Err(Error::InvalidPosition { offset: byte });
        }
        Utf8Offset::new(text, byte)
    }

    pub(crate) fn tap_utf16(
        text: &str,
        unit: usize,
        map: Option<&TextCoordinateMap>,
    ) -> Result<Utf8Offset, Error> {
        // Both conversions validate the scalar boundary. Avoid scanning the prefix twice on a direct tap.
        let byte = match map {
            Some(map) => map.utf16_to_utf8(unit)?,
            None => Utf8Offset(utf16_unit_to_utf8_byte(text, unit)?),
        };
        if byte.get() >= text.len() {
            return Err(Error::InvalidUtf16Position { offset: unit });
        }
        Ok(byte)
    }
}

/// A non-reversed, half-open UTF-16 code-unit range aligned to Unicode scalar boundaries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Utf16Span {
    start: Utf16Offset,
    end: Utf16Offset,
}

impl Utf16Span {
    /// Validates that `range` is non-reversed and both endpoints align to Unicode scalar boundaries in `text`.
    /// Returns [`Error::InvalidUtf16Span`] otherwise.
    pub fn new(text: &str, range: Range<usize>) -> Result<Self, Error> {
        if range.start > range.end
            || utf16_unit_to_utf8_byte(text, range.start).is_err()
            || utf16_unit_to_utf8_byte(text, range.end).is_err()
        {
            return Err(Error::InvalidUtf16Span {
                start: range.start,
                end: range.end,
            });
        }
        Ok(Self {
            start: Utf16Offset(range.start),
            end: Utf16Offset(range.end),
        })
    }

    /// Inclusive start UTF-16 code-unit offset.
    pub fn start(self) -> Utf16Offset {
        self.start
    }

    /// Exclusive end UTF-16 code-unit offset.
    pub fn end(self) -> Utf16Offset {
        self.end
    }

    /// Half-open `start..end` UTF-16 code-unit range.
    pub fn range(self) -> Range<usize> {
        self.start.0..self.end.0
    }

    /// Converts this UTF-16 code-unit span to a UTF-8 byte span in `text`.
    pub fn to_utf8(self, text: &str) -> Result<Utf8Span, Error> {
        if self.start.0 > self.end.0 {
            return Err(Error::InvalidUtf16Span {
                start: self.start.0,
                end: self.end.0,
            });
        }
        let Ok(start_byte) = utf16_unit_to_utf8_byte(text, self.start.0) else {
            return Err(Error::InvalidUtf16Span {
                start: self.start.0,
                end: self.end.0,
            });
        };
        let Ok(end_byte) = utf16_unit_to_utf8_byte(text, self.end.0) else {
            return Err(Error::InvalidUtf16Span {
                start: self.start.0,
                end: self.end.0,
            });
        };
        Ok(Utf8Span {
            start: Utf8Offset(start_byte),
            end: Utf8Offset(end_byte),
        })
    }

    /// Converts a UTF-8 byte span in `text` to a UTF-16 code-unit span.
    pub fn from_utf8(text: &str, span: Utf8Span) -> Result<Self, Error> {
        span.to_utf16(text)
    }
}

/// Precomputed scalar-boundary index for $O(\log N)$ bidirectional UTF-8 ↔ UTF-16
/// offset and span conversion over a fixed text buffer.
#[derive(Debug, Clone)]
pub struct TextCoordinateMap {
    /// Monotonically increasing `(utf8_byte_offset, utf16_code_unit_offset)` pairs
    /// for every Unicode scalar boundary, including `(0, 0)` and `(utf8_len, utf16_len)`.
    boundaries: Vec<(usize, usize)>,
}

#[cfg(test)]
thread_local! {
    pub(crate) static COORDINATE_MAP_BUILDS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

impl TextCoordinateMap {
    /// Builds a scalar-boundary coordinate table for `text` in O(N) time.
    pub fn new(text: &str) -> Self {
        #[cfg(test)]
        COORDINATE_MAP_BUILDS.update(|builds| builds + 1);
        let mut boundaries = Vec::with_capacity(text.chars().count() + 1);
        let mut utf8_pos = 0usize;
        let mut utf16_pos = 0usize;
        boundaries.push((0, 0));
        for ch in text.chars() {
            utf8_pos += ch.len_utf8();
            utf16_pos += ch.len_utf16();
            boundaries.push((utf8_pos, utf16_pos));
        }
        Self { boundaries }
    }

    /// Total length of the indexed text in UTF-8 bytes.
    pub fn utf8_len(&self) -> usize {
        self.boundaries.last().map_or(0, |&(utf8, _)| utf8)
    }

    /// Total length of the indexed text in UTF-16 code units.
    pub fn utf16_len(&self) -> usize {
        self.boundaries.last().map_or(0, |&(_, utf16)| utf16)
    }

    /// Number of Unicode scalar values in the indexed text.
    pub fn scalar_count(&self) -> usize {
        self.boundaries.len().saturating_sub(1)
    }

    /// Checks that `byte` lies on a UTF-8 scalar boundary in the indexed text.
    /// Returns [`Error::InvalidPosition`] otherwise.
    pub fn validate_utf8(&self, byte: usize) -> Result<Utf8Offset, Error> {
        self.boundaries
            .binary_search_by_key(&byte, |&(utf8, _)| utf8)
            .map(|_| Utf8Offset(byte))
            .map_err(|_| Error::InvalidPosition { offset: byte })
    }

    /// Checks that `code_unit` lies on a UTF-16 scalar boundary in the indexed text.
    /// Returns [`Error::InvalidUtf16Position`] otherwise.
    pub fn validate_utf16(&self, code_unit: usize) -> Result<Utf16Offset, Error> {
        self.boundaries
            .binary_search_by_key(&code_unit, |&(_, utf16)| utf16)
            .map(|_| Utf16Offset(code_unit))
            .map_err(|_| Error::InvalidUtf16Position { offset: code_unit })
    }

    /// Converts a UTF-8 byte boundary to its UTF-16 code-unit offset.
    /// Returns [`Error::InvalidPosition`] if `byte` is out of bounds or not a scalar boundary.
    pub fn utf8_to_utf16(&self, byte: usize) -> Result<Utf16Offset, Error> {
        self.boundaries
            .binary_search_by_key(&byte, |&(utf8, _)| utf8)
            .map(|idx| Utf16Offset(self.boundaries[idx].1))
            .map_err(|_| Error::InvalidPosition { offset: byte })
    }

    /// Converts a UTF-16 code-unit boundary to its UTF-8 byte offset.
    /// Returns [`Error::InvalidUtf16Position`] if `code_unit` is out of bounds or splits a surrogate pair.
    pub fn utf16_to_utf8(&self, code_unit: usize) -> Result<Utf8Offset, Error> {
        self.boundaries
            .binary_search_by_key(&code_unit, |&(_, utf16)| utf16)
            .map(|idx| Utf8Offset(self.boundaries[idx].0))
            .map_err(|_| Error::InvalidUtf16Position { offset: code_unit })
    }

    /// Converts a UTF-8 byte span to a UTF-16 code-unit span.
    /// Returns [`Error::InvalidSpan`] if `span` is reversed, out of bounds, or unaligned.
    pub fn span_utf8_to_utf16(&self, span: Utf8Span) -> Result<Utf16Span, Error> {
        let start = span.start().get();
        let end = span.end().get();
        if start > end {
            return Err(Error::InvalidSpan { start, end });
        }
        let Ok(start_u16) = self.utf8_to_utf16(start) else {
            return Err(Error::InvalidSpan { start, end });
        };
        let Ok(end_u16) = self.utf8_to_utf16(end) else {
            return Err(Error::InvalidSpan { start, end });
        };
        Ok(Utf16Span {
            start: start_u16,
            end: end_u16,
        })
    }

    /// Converts a UTF-16 code-unit span to a UTF-8 byte span.
    /// Returns [`Error::InvalidUtf16Span`] if `span` is reversed, out of bounds, or splits a surrogate pair.
    pub fn span_utf16_to_utf8(&self, span: Utf16Span) -> Result<Utf8Span, Error> {
        let start = span.start().get();
        let end = span.end().get();
        if start > end {
            return Err(Error::InvalidUtf16Span { start, end });
        }
        let Ok(start_u8) = self.utf16_to_utf8(start) else {
            return Err(Error::InvalidUtf16Span { start, end });
        };
        let Ok(end_u8) = self.utf16_to_utf8(end) else {
            return Err(Error::InvalidUtf16Span { start, end });
        };
        Ok(Utf8Span {
            start: start_u8,
            end: end_u8,
        })
    }
}

fn utf8_byte_to_utf16_unit(text: &str, target_byte: usize) -> Result<usize, Error> {
    if !text.is_char_boundary(target_byte) {
        return Err(Error::InvalidPosition {
            offset: target_byte,
        });
    }
    Ok(text[..target_byte].encode_utf16().count())
}

fn utf16_unit_to_utf8_byte(text: &str, target_unit: usize) -> Result<usize, Error> {
    if target_unit == 0 {
        return Ok(0);
    }
    let mut utf8_pos = 0usize;
    let mut utf16_pos = 0usize;
    for ch in text.chars() {
        let len16 = ch.len_utf16();
        if utf16_pos < target_unit && target_unit < utf16_pos + len16 {
            return Err(Error::InvalidUtf16Position {
                offset: target_unit,
            });
        }
        utf8_pos += ch.len_utf8();
        utf16_pos += len16;
        if utf16_pos == target_unit {
            return Ok(utf8_pos);
        }
    }
    Err(Error::InvalidUtf16Position {
        offset: target_unit,
    })
}

#[cfg(test)]
mod tests {
    use std::assert_matches;

    use super::*;

    #[test]
    fn text_position_rechecks_utf8_boundaries_on_conversion() {
        let text = "🍡猫と猫";
        for byte in [1, text.len(), text.len() + 1] {
            let position = TextPosition::from(Utf8Offset::new("abcdefghijklmn", byte).unwrap());
            assert_matches!(position.to_utf8(text), Err(Error::InvalidPosition { offset }) if offset == byte);
        }
    }
}
