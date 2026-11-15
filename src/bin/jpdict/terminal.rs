//! Escape controls at the terminal boundary; dictionary bytes and JSON remain unchanged.

use std::io::{self, Write};

/// Cc controls plus the characters that reorder or break the terminal line: bidi embeddings and
/// isolates (U+202A-202E, U+2066-2069) and the line and paragraph separators. Other Cf characters
/// stay, because ZWJ is part of emoji sequences.
fn needs_escape(ch: char) -> bool {
    (ch.is_control() && !matches!(ch, '\n' | '\t'))
        || matches!(ch, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{2028}' | '\u{2029}')
}

pub(crate) fn text(output: &mut (impl Write + ?Sized), text: &str) -> io::Result<()> {
    let mut start = 0;
    for (offset, ch) in text.char_indices() {
        if needs_escape(ch) {
            output.write_all(&text.as_bytes()[start..offset])?;
            write!(output, "{}", ch.escape_default())?;
            start = offset + ch.len_utf8();
        }
    }
    output.write_all(&text.as_bytes()[start..])
}

pub(crate) struct Writer<'a, W: Write + ?Sized> {
    output: &'a mut W,
    pending: Vec<u8>,
}

impl<'a, W: Write + ?Sized> Writer<'a, W> {
    pub(crate) fn new(output: &'a mut W) -> Self {
        Self {
            output,
            pending: Vec::new(),
        }
    }
}

impl<W: Write + ?Sized> Write for Writer<'_, W> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let mut joined;
        let input = if self.pending.is_empty() {
            bytes
        } else {
            joined = std::mem::take(&mut self.pending);
            joined.extend_from_slice(bytes);
            &joined
        };
        match std::str::from_utf8(input) {
            Ok(valid) => text(self.output, valid)?,
            Err(error) if error.error_len().is_none() => {
                let valid = std::str::from_utf8(&input[..error.valid_up_to()])
                    .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
                text(self.output, valid)?;
                self.pending
                    .extend_from_slice(&input[error.valid_up_to()..]);
            }
            Err(error) => return Err(io::Error::new(io::ErrorKind::InvalidData, error)),
        }
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        if !self.pending.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "incomplete UTF-8 terminal output",
            ));
        }
        self.output.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_controls_across_utf8_chunk_boundaries() {
        let mut output = Vec::new();
        let mut writer = Writer::new(&mut output);
        for byte in "猫\x1b[31m\r\u{9b}\x7f\n\t🍡".as_bytes() {
            writer.write_all(&[*byte]).unwrap();
        }
        writer.flush().unwrap();
        assert_eq!(
            String::from_utf8(output).unwrap(),
            "猫\\u{1b}[31m\\r\\u{9b}\\u{7f}\n\t🍡"
        );
    }

    #[test]
    fn escapes_bidi_and_line_separators_but_keeps_zwj() {
        let mut output = Vec::new();
        text(
            &mut output,
            "a\u{202E}b\u{2066}c\u{2069}d\u{2028}e\u{2029}👨\u{200D}👩",
        )
        .unwrap();
        assert_eq!(
            String::from_utf8(output).unwrap(),
            "a\\u{202e}b\\u{2066}c\\u{2069}d\\u{2028}e\\u{2029}👨\u{200D}👩"
        );
    }
}
