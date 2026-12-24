//! Rows of a `term_bank` file, parsed in one pass.
//!
//! A `RawValue` costs two scans of its text, and a glossary taken out of a row that was itself taken out of the file
//! costs four. This parser walks the file once and cuts the glossary items out by position. It takes only rows it
//! understands; for anything else the rest of the file goes through `serde_json` types, which also word the errors.

use crate::model::{Glossary, GlossaryKind, TermEntry};
use serde::de::{DeserializeOwned, IgnoredAny};
use serde_json::value::RawValue;
use std::sync::Arc;

pub(super) struct BankRow<'a> {
    /// The JSON of the row.
    raw: &'a str,
    record: Option<TermEntry>,
}

impl BankRow<'_> {
    pub(super) fn byte_len(&self) -> usize {
        self.raw.len()
    }

    pub(super) fn into_record(self) -> serde_json::Result<TermEntry> {
        self.record
            .map_or_else(|| serde_json::from_str(self.raw), Ok)
    }
}

pub(super) struct BankRows<'a> {
    bytes: &'a [u8],
    cursor: Cursor<'a>,
    /// Rows returned so far.
    row: usize,
    /// The rows from the first one that the cursor did not take.
    rest: Option<std::vec::IntoIter<&'a RawValue>>,
}

impl<'a> BankRows<'a> {
    pub(super) fn new(bytes: &'a [u8]) -> Self {
        Self {
            bytes,
            // Invalid UTF-8 leaves nothing to walk, so `serde_json` reads the bytes and reports the place.
            cursor: Cursor {
                text: std::str::from_utf8(bytes).unwrap_or_default(),
                at: 0,
            },
            row: 0,
            rest: None,
        }
    }

    /// Bytes of the file up to the end of the last row; approximate after a row that the cursor did not take.
    pub(super) fn position(&self) -> usize {
        self.cursor.at.min(self.bytes.len())
    }

    /// The next row; an error means the file is not a JSON array.
    pub(super) fn next(&mut self) -> serde_json::Result<Option<BankRow<'a>>> {
        if self.rest.is_none() {
            let start = self.cursor.at;
            if let Some(row) = self.cursor.next_row(self.row == 0) {
                self.row += usize::from(row.is_some());
                return Ok(row);
            }
            self.cursor.at = start;
            let mut rows = serde_json::from_slice::<Vec<&RawValue>>(self.bytes)?;
            rows.drain(..self.row.min(rows.len()));
            self.rest = Some(rows.into_iter());
        }
        let raw = self.rest.as_mut().and_then(Iterator::next);
        Ok(raw.map(|raw| {
            self.cursor.at += raw.get().len() + 1;
            BankRow {
                raw: raw.get(),
                record: None,
            }
        }))
    }
}

/// Every method gives `None` for JSON it does not take.
struct Cursor<'a> {
    text: &'a str,
    at: usize,
}

impl<'a> Cursor<'a> {
    /// `Some(None)` is the end of the file.
    fn next_row(&mut self, first: bool) -> Option<Option<BankRow<'a>>> {
        let ended = if first {
            self.take(b'[')?;
            self.take(b']').is_some()
        } else {
            self.ends()?
        };
        self.skip_whitespace();
        if ended {
            return (self.at == self.text.len()).then_some(None);
        }
        let start = self.at;
        let record = self.term()?;
        Some(Some(BankRow {
            raw: &self.text[start..self.at],
            record: Some(record),
        }))
    }

    fn term(&mut self) -> Option<TermEntry> {
        self.take(b'[')?;
        let term = self.field()?;
        let reading = self.field()?;
        let definition_tags = self.field()?;
        let rules = self.field()?;
        let score = self.raw()?;
        if !crate::ranking::is_json_number(score) {
            return None;
        }
        let score = RawValue::from_string(score.to_owned()).ok()?;
        self.take(b',')?;
        let glossary = self.glossary()?;
        self.take(b',')?;
        let sequence = self.field()?;
        let term_tags = self.value()?;
        self.take(b']')?;
        Some(TermEntry {
            term,
            reading,
            definition_tags,
            rules,
            score,
            glossary,
            sequence,
            term_tags,
        })
    }

    fn glossary(&mut self) -> Option<Vec<Glossary>> {
        self.take(b'[')?;
        let mut items = Vec::new();
        if self.take(b']').is_some() {
            return Some(items);
        }
        loop {
            let raw = self.raw()?;
            let kind = GlossaryKind::of_json(raw).ok()?;
            items.push(Glossary::stored(
                &Arc::new(raw.to_owned()),
                0..raw.len(),
                kind,
            ));
            if self.ends()? {
                return Some(items);
            }
        }
    }

    /// A value and the comma after it.
    fn field<T: DeserializeOwned>(&mut self) -> Option<T> {
        let value = self.value()?;
        self.take(b',')?;
        Some(value)
    }

    fn value<T: DeserializeOwned>(&mut self) -> Option<T> {
        let mut values = serde_json::Deserializer::from_str(&self.text[self.at..]).into_iter();
        let value = values.next()?.ok()?;
        self.at += values.byte_offset();
        Some(value)
    }

    /// The text of a value of any type, checked but not parsed.
    fn raw(&mut self) -> Option<&'a str> {
        self.skip_whitespace();
        let start = self.at;
        self.value::<IgnoredAny>()?;
        Some(&self.text[start..self.at])
    }

    /// Whether an array ends after an element or goes on.
    fn ends(&mut self) -> Option<bool> {
        if self.take(b',').is_some() {
            return Some(false);
        }
        self.take(b']').map(|()| true)
    }

    fn take(&mut self, byte: u8) -> Option<()> {
        self.skip_whitespace();
        (self.text.as_bytes().get(self.at) == Some(&byte)).then(|| self.at += 1)
    }

    fn skip_whitespace(&mut self) {
        let rest = &self.text.as_bytes()[self.at..];
        self.at += rest
            .iter()
            .take_while(|byte| matches!(byte, b' ' | b'\n' | b'\t' | b'\r'))
            .count();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Records and the error that ends them, if any.
    type Outcome = (Vec<String>, Option<String>);

    fn collect(rows: impl Iterator<Item = serde_json::Result<TermEntry>>) -> Outcome {
        let mut records = Vec::new();
        for row in rows {
            match row {
                Ok(record) => records.push(format!("{record:?}")),
                Err(error) => return (records, Some(error.to_string())),
            }
        }
        (records, None)
    }

    fn one_pass(bytes: &[u8]) -> (Outcome, bool) {
        let mut rows = BankRows::new(bytes);
        let outcome = collect(std::iter::from_fn(|| match rows.next() {
            Ok(row) => row.map(BankRow::into_record),
            Err(error) => Some(Err(error)),
        }));
        (outcome, rows.rest.is_none())
    }

    /// The reference: `serde_json` splits the file, then parses each row.
    fn by_serde(bytes: &[u8]) -> Outcome {
        match serde_json::from_slice::<Vec<&RawValue>>(bytes) {
            Ok(rows) => collect(rows.into_iter().map(|raw| serde_json::from_str(raw.get()))),
            Err(error) => (Vec::new(), Some(error.to_string())),
        }
    }

    const ROW: &str = r#"["猫","ねこ","n",  "",-1.50e2,["cat",{"content":["]",{"a":"\"}"}],"type":"structured-content"},["猫",["x"]],{"type":"image","path":"a.png"},{"q":1}],7,"p"]"#;

    #[test]
    fn well_formed_banks_take_one_pass() {
        for bank in [
            "[]".to_owned(),
            " [ ] \n".to_owned(),
            format!("[{ROW}]"),
            format!("\r\n[\t{ROW} , {ROW}\n,{ROW}]  "),
            r#"[["a","",null,"v1",0,[],0,""],["\u732b\n","","","",10e400,[ "\ud83d\ude00" ],-3,""]]"#.to_owned(),
        ] {
            let (outcome, in_one_pass) = one_pass(bank.as_bytes());
            assert!(in_one_pass, "{bank}");
            assert_eq!(outcome.1, None, "{bank}");
            assert_eq!(outcome, by_serde(bank.as_bytes()), "{bank}");
        }
    }

    #[test]
    fn a_bad_row_gives_the_error_of_serde() {
        for row in [
            r#"5"#,
            r#"[]"#,
            r#"{"term":"a"}"#,
            r#"["a","","","",0,["x"],0]"#,
            r#"["a","","","",0,["x"],0,"",1]"#,
            r#"["a","","","","0",["x"],0,""]"#,
            r#"["a","","","",0,"x",0,""]"#,
            r#"["a","","","",0,[1],0,""]"#,
            r#"["a","","","",0,["x"],0.5,""]"#,
            r#"["a",null,"","",0,["x"],0,""]"#,
            r#"["a","","","",0,[{"type":"structured-content"}],0,""]"#,
            r#"["a","","","",0,[{"type":"image"}],0,""]"#,
            r#"["\ud800","","","",0,["x"],0,""]"#,
            r#"["a","","","",0,["\ud800"],0,""]"#,
        ] {
            let bank = format!("[{ROW}, {row},{ROW}]");
            let (outcome, _) = one_pass(bank.as_bytes());
            assert!(outcome.1.is_some(), "{bank}");
            assert_eq!(outcome.0.len(), 1, "{bank}");
            assert_eq!(outcome, by_serde(bank.as_bytes()), "{bank}");
        }
    }

    #[test]
    fn a_broken_file_gives_the_error_of_serde() {
        let bank = format!("[{ROW},{ROW}]");
        let mut broken: Vec<Vec<u8>> = (0..bank.len())
            .map(|length| bank.as_bytes()[..length].to_vec())
            .collect();
        for text in [
            format!("{bank}x"),
            format!("[{ROW},]"),
            format!("[{ROW}{ROW}]"),
            format!("[,{ROW}]"),
            format!("[{ROW},[\"a\",]]"),
            bank.replace("cat", "c\nat"),
            "{}".to_owned(),
        ] {
            broken.push(text.into_bytes());
        }
        let mut not_utf8 = bank.into_bytes();
        let at = not_utf8.len() - 20;
        not_utf8[at] = 0xff;
        broken.push(not_utf8);
        for bytes in broken {
            let text = String::from_utf8_lossy(&bytes);
            let ((_, error), _) = one_pass(&bytes);
            assert!(error.is_some(), "{text}");
            assert_eq!(error, by_serde(&bytes).1, "{text}");
        }
    }
}
