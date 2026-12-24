//! The stored form of an article body, before compression (`bodies_codec` `zstd-split-1`).
//!
//! A body is one UTF-8 text: a header with the length of every field, then the fields without separators. A reader cuts
//! the fields out by length, so it does not scan the glossary, which is most of an article. Glossary items keep their
//! original JSON.
//!
//! The header numbers are little-endian groups of six bits, one per byte, with `0x40` set on all but the last. Every
//! byte is ASCII, which leaves the whole body valid UTF-8. In order: the lengths of the headword, the reading, the
//! definition tags (plus one, zero for `null`), the rules, the score and the term tags; the zigzag sequence number; the
//! number of glossary items; the kind and the length of each item.
//!
//! Lengths and kinds are checked on read, the JSON inside an item is not: the checksum of the zstd frame covers it.

use crate::{
    Error,
    model::{Glossary, GlossaryKind, TermEntry},
};
use std::sync::Arc;

const MORE: u8 = 0x40;

/// A string without escapes: the text is what stands between the quotes.
const PLAIN_TEXT: u8 = b'T';
const STRUCTURED: u8 = b'S';
const UNKNOWN: u8 = b'U';
/// Escaped text, an image or a FormOf link: its kind holds values that are parsed from the JSON.
const PARSED: u8 = b'J';

#[cfg(feature = "import")]
fn put(out: &mut Vec<u8>, mut number: u64) {
    while number >= u64::from(MORE) {
        out.push(number as u8 & (MORE - 1) | MORE);
        number >>= 6;
    }
    out.push(number as u8);
}

/// Appends the body of `record` to `out`.
#[cfg(feature = "import")]
pub(crate) fn encode(record: &TermEntry, out: &mut Vec<u8>) {
    let tags = record.definition_tags.as_deref();
    put(out, record.term.len() as u64);
    put(out, record.reading.len() as u64);
    put(out, tags.map_or(0, |tags| tags.len() as u64 + 1));
    put(out, record.rules.len() as u64);
    put(out, record.score.get().len() as u64);
    put(out, record.term_tags.len() as u64);
    put(
        out,
        ((record.sequence << 1) ^ (record.sequence >> 63)).cast_unsigned(),
    );
    put(out, record.glossary.len() as u64);
    for item in &record.glossary {
        let raw = item.raw_json_str();
        out.push(match item.kind() {
            GlossaryKind::Text(text) if plain_text(raw) == Some(text) => PLAIN_TEXT,
            GlossaryKind::StructuredContent => STRUCTURED,
            GlossaryKind::Unknown => UNKNOWN,
            _ => PARSED,
        });
        put(out, raw.len() as u64);
    }
    for field in [
        &record.term,
        &record.reading,
        tags.unwrap_or_default(),
        &record.rules,
        record.score.get(),
        &record.term_tags,
    ] {
        out.extend_from_slice(field.as_bytes());
    }
    for item in &record.glossary {
        out.extend_from_slice(item.raw_json_str().as_bytes());
    }
}

fn plain_text(raw: &str) -> Option<&str> {
    raw.strip_prefix('"')?.strip_suffix('"')
}

/// The record of a decompressed body. Its glossary items share the buffer.
pub(crate) fn decode(body: Vec<u8>) -> Result<TermEntry, Error> {
    let text = String::from_utf8(body)
        .map_err(|_| Error::InvalidStore("article body is not UTF-8".into()))?;
    decode_text(&Arc::new(text))
        .ok_or_else(|| Error::InvalidStore("article body has a broken layout".into()))
}

fn decode_text(text: &Arc<String>) -> Option<TermEntry> {
    let mut header = Header {
        bytes: text.as_bytes(),
        at: 0,
    };
    let term = header.length()?;
    let reading = header.length()?;
    let tags = header.length()?;
    let rules = header.length()?;
    let score = header.length()?;
    let term_tags = header.length()?;
    let sequence = header.number()?;
    let count = header.length()?;
    // Every item takes at least two bytes of the header, so a broken count cannot reserve more than the body holds.
    let mut items = Vec::with_capacity(count.min(text.len() / 2));
    for _ in 0..count {
        items.push((header.byte()?, header.length()?));
    }

    let mut fields = Fields {
        text,
        at: header.at,
    };
    let term = fields.next(term)?.to_owned();
    let reading = fields.next(reading)?.to_owned();
    let definition_tags = match tags.checked_sub(1) {
        Some(length) => Some(fields.next(length)?.to_owned()),
        None => None,
    };
    let rules = fields.next(rules)?.to_owned();
    let score = fields.next(score)?;
    if !crate::ranking::is_json_number(score) {
        return None;
    }
    let score = serde_json::value::RawValue::from_string(score.to_owned()).ok()?;
    let term_tags = fields.next(term_tags)?.to_owned();
    let mut glossary = Vec::with_capacity(items.len());
    for (kind, length) in items {
        let start = fields.at;
        let raw = fields.next(length)?;
        let kind = match kind {
            PLAIN_TEXT => GlossaryKind::Text(plain_text(raw)?.to_owned()),
            STRUCTURED => GlossaryKind::StructuredContent,
            UNKNOWN => GlossaryKind::Unknown,
            PARSED => GlossaryKind::of_json(raw).ok()?,
            _ => return None,
        };
        glossary.push(Glossary::stored(text, start..fields.at, kind));
    }
    (fields.at == text.len()).then_some(TermEntry {
        term,
        reading,
        definition_tags,
        rules,
        score,
        glossary,
        sequence: (sequence >> 1).cast_signed() ^ -(sequence & 1).cast_signed(),
        term_tags,
    })
}

struct Header<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Header<'_> {
    fn byte(&mut self) -> Option<u8> {
        let byte = *self.bytes.get(self.at)?;
        self.at += 1;
        Some(byte)
    }

    fn number(&mut self) -> Option<u64> {
        let mut number = 0;
        for shift in (0..u64::BITS).step_by(6) {
            let byte = self.byte()?;
            if !byte.is_ascii() {
                return None;
            }
            number |= u64::from(byte & (MORE - 1)) << shift;
            if byte & MORE == 0 {
                return Some(number);
            }
        }
        None
    }

    fn length(&mut self) -> Option<usize> {
        usize::try_from(self.number()?).ok()
    }
}

struct Fields<'a> {
    text: &'a str,
    at: usize,
}

impl<'a> Fields<'a> {
    fn next(&mut self, length: usize) -> Option<&'a str> {
        let end = self.at.checked_add(length)?;
        let field = self.text.get(self.at..end)?;
        self.at = end;
        Some(field)
    }
}

#[cfg(all(test, feature = "import"))]
mod tests {
    use super::*;

    const ROWS: [&str; 6] = [
        r#"["猫","ねこ",null,"",0,["cat"],1,""]"#,
        r#"["食べる","","v1 vt","v1",-1.50e3,["a \"quoted\" \u732b","","\\"],-9223372036854775808,"P ichi"]"#,
        r#"["図","ず","","",9007199254740993,[{"type":"image", "path":"a/\u56f3.png"},["図る",["v5"]]],9223372036854775807,""]"#,
        r#"["語","ご",null,"",1,[{"type":"structured-content","content":[ "x" , {"tag":"br"}]},{"new":true}],-1,""]"#,
        r#"["空","",null,"",0,[],0,""]"#,
        r#"["長","ちょう","","",0,["0123456789012345678901234567890123456789012345678901234567890123456789"],64,""]"#,
    ];

    fn record(row: &str) -> TermEntry {
        serde_json::from_str(row).unwrap()
    }

    fn encoded(record: &TermEntry) -> Vec<u8> {
        let mut body = Vec::new();
        encode(record, &mut body);
        body
    }

    #[test]
    fn a_body_keeps_every_field_and_the_json_of_every_item() {
        for row in ROWS {
            let source = record(row);
            let stored = decode(encoded(&source)).unwrap();
            assert_eq!(
                serde_json::to_string(&stored).unwrap(),
                serde_json::to_string(&source).unwrap()
            );
            for (stored, source) in stored.glossary.iter().zip(&source.glossary) {
                assert_eq!(stored.kind(), source.kind(), "{row}");
                assert_eq!(stored.raw_json_str(), source.raw_json_str());
            }
        }
    }

    #[test]
    fn damaged_bodies_are_errors() {
        for row in ROWS {
            let body = encoded(&record(row));
            for end in 0..body.len() {
                assert!(decode(body[..end].to_vec()).is_err(), "{row} cut to {end}");
            }
            let mut longer = body.clone();
            longer.push(b' ');
            assert!(decode(longer).is_err(), "{row}");
            // Any single byte may give another record or an error, never a panic.
            for at in 0..body.len() {
                for value in [0, 1, 0x3f, 0x40, 0x7f, 0x80, 0xff] {
                    let mut broken = body.clone();
                    broken[at] = value;
                    let _ = decode(broken);
                }
            }
        }
    }
}
