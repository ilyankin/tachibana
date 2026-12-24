//! Term rows as [`super::sqlite::Writer`] inserts them, made without the database so that import workers can do it.

use super::{
    json_error,
    sqlite::{COMPRESSION_LEVEL, compute_rules_mask},
};
use crate::{
    Error,
    import::terms::{TermRow, TermStage},
    model::{SourceLocation, TermEntry},
};
use std::borrow::Cow;

pub(crate) struct EntryStage<'a> {
    /// The shared zstd dictionary of the bodies.
    pub dictionary: &'a [u8],
}

pub(crate) struct PreparedEntry<'a> {
    pub location: SourceLocation,
    pub term: Cow<'a, str>,
    pub reading: Cow<'a, str>,
    pub rules_mask: i64,
    pub rules: Cow<'a, str>,
    pub definition_tags: Option<Cow<'a, str>>,
    pub score_int: i64,
    pub score_frac: Option<Cow<'a, str>>,
    pub sequence: i64,
    pub term_tags: Cow<'a, str>,
    pub body: Cow<'a, [u8]>,
    /// Terms and JSON lists of rules.
    pub form_of: Vec<(Cow<'a, str>, Cow<'a, str>)>,
}

impl TermStage for EntryStage<'_> {
    type Row<'a> = PreparedEntry<'a>;
    type State = (super::codec::Compressor, Vec<u8>);

    fn state(&self) -> Result<Self::State, Error> {
        let compressor = super::codec::Compressor::new(COMPRESSION_LEVEL, self.dictionary)?;
        Ok((compressor, Vec::with_capacity(1024)))
    }

    fn prepare(
        &self,
        (compressor, plain): &mut Self::State,
        location: SourceLocation,
        record: TermEntry,
    ) -> Result<PreparedEntry<'static>, Error> {
        plain.clear();
        super::body::encode(&record, plain);
        let body = compressor.compress(plain)?.to_vec();
        let form_of = record
            .form_of()
            .map(|form| {
                let rules = serde_json::to_string(&form.rules).map_err(json_error)?;
                Ok((form.term.clone().into(), rules.into()))
            })
            .collect::<Result<Vec<_>, Error>>()?;
        let (score_int, score_frac) = match record.score.get().parse::<i64>() {
            Ok(n) if n > i64::MIN && n < i64::MAX => (n, None),
            _ => crate::ranking::encode_storage_score(record.score.get())?,
        };
        Ok(PreparedEntry {
            location,
            rules_mask: compute_rules_mask(&record.rules, !form_of.is_empty()),
            score_int,
            score_frac: score_frac.map(|text| text.to_owned().into()),
            term: record.term.into(),
            reading: record.reading.into(),
            rules: record.rules.into(),
            definition_tags: record.definition_tags.map(Cow::Owned),
            sequence: record.sequence,
            term_tags: record.term_tags.into(),
            body: body.into(),
            form_of,
        })
    }

    fn unpack<'a>(&self, bank: u64, reply: &mut &'a [u8]) -> Option<TermRow<PreparedEntry<'a>>> {
        let position = number(reply)?;
        let location = SourceLocation {
            bank,
            row: number(reply)?,
        };
        let row = PreparedEntry {
            location,
            rules_mask: signed(reply)?,
            score_int: signed(reply)?,
            sequence: signed(reply)?,
            term: text(reply)?,
            reading: text(reply)?,
            rules: text(reply)?,
            term_tags: text(reply)?,
            definition_tags: optional(reply)?,
            score_frac: optional(reply)?,
            body: bytes(reply)?.into(),
            form_of: (0..number(reply)?)
                .map(|_| Some((text(reply)?, text(reply)?)))
                .collect::<Option<_>>()?,
        };
        Some(TermRow {
            form_of: row.form_of.len() as u64,
            row,
            position,
        })
    }
}

/// Appends a row for [`TermStage::unpack`]. Both sides are the same build, so the layout has no version.
pub(crate) fn pack(row: &TermRow<PreparedEntry<'_>>, out: &mut Vec<u8>) {
    let entry = &row.row;
    put(out, row.position);
    put(out, entry.location.row);
    for value in [entry.rules_mask, entry.score_int, entry.sequence] {
        put(out, ((value << 1) ^ (value >> 63)).cast_unsigned());
    }
    for text in [&entry.term, &entry.reading, &entry.rules, &entry.term_tags] {
        put_bytes(out, text.as_bytes());
    }
    for text in [&entry.definition_tags, &entry.score_frac] {
        put(out, u64::from(text.is_some()));
        if let Some(text) = text {
            put_bytes(out, text.as_bytes());
        }
    }
    put_bytes(out, &entry.body);
    put(out, entry.form_of.len() as u64);
    for (term, rules) in &entry.form_of {
        put_bytes(out, term.as_bytes());
        put_bytes(out, rules.as_bytes());
    }
}

fn put(out: &mut Vec<u8>, mut number: u64) {
    while number >= 0x80 {
        out.push(number as u8 | 0x80);
        number >>= 7;
    }
    out.push(number as u8);
}

fn put_bytes(out: &mut Vec<u8>, bytes: &[u8]) {
    put(out, bytes.len() as u64);
    out.extend_from_slice(bytes);
}

fn number(reply: &mut &[u8]) -> Option<u64> {
    let mut number = 0;
    for shift in (0..u64::BITS).step_by(7) {
        let byte = *reply.split_off_first()?;
        number |= u64::from(byte & 0x7f) << shift;
        if byte < 0x80 {
            return Some(number);
        }
    }
    None
}

fn signed(reply: &mut &[u8]) -> Option<i64> {
    let number = number(reply)?;
    Some((number >> 1).cast_signed() ^ -(number & 1).cast_signed())
}

fn bytes<'a>(reply: &mut &'a [u8]) -> Option<&'a [u8]> {
    let length = usize::try_from(number(reply)?).ok()?;
    reply.split_off(..length)
}

fn text<'a>(reply: &mut &'a [u8]) -> Option<Cow<'a, str>> {
    str::from_utf8(bytes(reply)?).ok().map(Cow::Borrowed)
}

fn optional<'a>(reply: &mut &'a [u8]) -> Option<Option<Cow<'a, str>>> {
    match number(reply)? {
        0 => Some(None),
        _ => text(reply).map(Some),
    }
}
