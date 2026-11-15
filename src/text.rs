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

    pub fn start(self) -> Utf8Offset {
        self.start
    }

    pub fn end(self) -> Utf8Offset {
        self.end
    }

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
    Utf8(Utf8Offset),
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
    /// The UTF-8 byte offset of this position in `text`. A UTF-16 position at the end of the text is
    /// [`Error::InvalidUtf16Position`]; a UTF-8 one is checked by the lookup itself.
    pub(crate) fn to_utf8(self, text: &str) -> Result<Utf8Offset, Error> {
        match self {
            Self::Utf8(offset) => Ok(offset),
            Self::Utf16(offset) => {
                let utf8 = offset.to_utf8(text)?;
                if utf8.get() >= text.len() {
                    return Err(Error::InvalidUtf16Position {
                        offset: offset.get(),
                    });
                }
                Ok(utf8)
            }
        }
    }
}

/// A non-reversed, half-open UTF-16 code-unit range aligned to Unicode scalar boundaries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Utf16Span {
    start: Utf16Offset,
    end: Utf16Offset,
}

impl Utf16Span {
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

    pub fn start(self) -> Utf16Offset {
        self.start
    }

    pub fn end(self) -> Utf16Offset {
        self.end
    }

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

impl TextCoordinateMap {
    pub fn new(text: &str) -> Self {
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

    pub fn utf8_len(&self) -> usize {
        self.boundaries.last().map_or(0, |&(utf8, _)| utf8)
    }

    pub fn utf16_len(&self) -> usize {
        self.boundaries.last().map_or(0, |&(_, utf16)| utf16)
    }

    pub fn scalar_count(&self) -> usize {
        self.boundaries.len().saturating_sub(1)
    }

    pub fn validate_utf8(&self, byte: usize) -> Result<Utf8Offset, Error> {
        self.boundaries
            .binary_search_by_key(&byte, |&(utf8, _)| utf8)
            .map(|_| Utf8Offset(byte))
            .map_err(|_| Error::InvalidPosition { offset: byte })
    }

    pub fn validate_utf16(&self, code_unit: usize) -> Result<Utf16Offset, Error> {
        self.boundaries
            .binary_search_by_key(&code_unit, |&(_, utf16)| utf16)
            .map(|_| Utf16Offset(code_unit))
            .map_err(|_| Error::InvalidUtf16Position { offset: code_unit })
    }

    pub fn utf8_to_utf16(&self, byte: usize) -> Result<Utf16Offset, Error> {
        self.boundaries
            .binary_search_by_key(&byte, |&(utf8, _)| utf8)
            .map(|idx| Utf16Offset(self.boundaries[idx].1))
            .map_err(|_| Error::InvalidPosition { offset: byte })
    }

    pub fn utf16_to_utf8(&self, code_unit: usize) -> Result<Utf8Offset, Error> {
        self.boundaries
            .binary_search_by_key(&code_unit, |&(_, utf16)| utf16)
            .map(|idx| Utf8Offset(self.boundaries[idx].0))
            .map_err(|_| Error::InvalidUtf16Position { offset: code_unit })
    }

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

/// Decodes a UTF-16 buffer into a Rust `String`, rejecting unpaired high or low
/// surrogates with the exact UTF-16 code-unit index where the invalid unit appears.
pub fn decode_utf16_strict(units: &[u16]) -> Result<String, Error> {
    let mut out = String::with_capacity(units.len());
    let mut index = 0usize;
    for decoded in char::decode_utf16(units.iter().copied()) {
        let ch = decoded.map_err(|_| Error::InvalidUtf16Position { offset: index })?;
        out.push(ch);
        index += ch.len_utf16();
    }
    Ok(out)
}

/// Encodes a UTF-8 string into a `Vec<u16>` of UTF-16 code units.
pub fn encode_utf16_units(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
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
