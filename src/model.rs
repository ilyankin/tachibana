//! Source records preserved independently of their text projection.

use serde::{Deserialize, Deserializer, Serialize, Serializer, de};
use serde_json::{Number, Value, value::RawValue};

/// Original index.json, including fields this reader does not interpret.
#[derive(Debug)]
pub struct Metadata {
    header: MetadataHeader,
    raw: Box<RawValue>,
}

#[derive(Debug, Deserialize)]
struct MetadataHeader {
    title: String,
    revision: String,
    format: u32,
    #[serde(default)]
    attribution: String,
    #[serde(default)]
    description: String,
}

impl Metadata {
    pub fn title(&self) -> &str {
        &self.header.title
    }
    pub fn revision(&self) -> &str {
        &self.header.revision
    }
    pub fn format(&self) -> u32 {
        self.header.format
    }
    pub fn attribution(&self) -> &str {
        &self.header.attribution
    }
    pub fn description(&self) -> &str {
        &self.header.description
    }
    pub fn raw_json(&self) -> &RawValue {
        &self.raw
    }
}

impl<'de> Deserialize<'de> for Metadata {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = Box::<RawValue>::deserialize(deserializer)?;
        let header = serde_json::from_str(raw.get()).map_err(de::Error::custom)?;
        Ok(Self { header, raw })
    }
}

impl Serialize for Metadata {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.raw.serialize(serializer)
    }
}

/// One-based bank and row numbers in the archive; not a durable entry ID.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SourceLocation {
    pub bank: u64,
    pub row: usize,
}

impl SourceLocation {
    pub fn bank_name(self) -> String {
        format!("term_bank_{}.json", self.bank)
    }
}

/// A dictionary-provided path from a surface form to a dictionary form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormOf {
    pub term: String,
    pub rules: Vec<String>,
}

/// Classification only; full object attributes remain in raw_json.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum GlossaryKind {
    Text(String),
    StructuredContent,
    Image {
        path: String,
    },
    FormOf(FormOf),
    /// An unrecognized object, retained without interpreting its contents.
    Unknown,
}

/// An original glossary value, without a permanently allocated JSON tree.
#[derive(Debug, Clone)]
pub struct Glossary {
    raw: Box<RawValue>,
    kind: GlossaryKind,
}

impl Glossary {
    pub fn kind(&self) -> &GlossaryKind {
        &self.kind
    }
    pub fn raw_json(&self) -> &RawValue {
        &self.raw
    }

    /// Parses all structured nodes and attributes on demand.
    pub fn json(&self) -> serde_json::Result<Value> {
        serde_json::from_str(self.raw.get())
    }
}

impl<'de> Deserialize<'de> for Glossary {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = Box::<RawValue>::deserialize(deserializer)?;
        let value: Value = serde_json::from_str(raw.get()).map_err(de::Error::custom)?;
        let kind = match &value {
            Value::String(text) => GlossaryKind::Text(text.clone()),
            Value::Object(object) => match object.get("type").and_then(Value::as_str) {
                Some("structured-content") => {
                    if !object.get("content").is_some_and(|content| {
                        matches!(
                            content,
                            Value::String(_) | Value::Array(_) | Value::Object(_)
                        )
                    }) {
                        return Err(de::Error::custom("structured-content requires content"));
                    }
                    GlossaryKind::StructuredContent
                }
                Some("image") => {
                    let path = object
                        .get("path")
                        .and_then(Value::as_str)
                        .ok_or_else(|| de::Error::custom("image requires a string path"))?;
                    GlossaryKind::Image {
                        path: path.to_owned(),
                    }
                }
                _ => GlossaryKind::Unknown,
            },
            Value::Array(_) => {
                let (term, rules): (String, Vec<String>) =
                    serde_json::from_str(raw.get()).map_err(de::Error::custom)?;
                GlossaryKind::FormOf(FormOf { term, rules })
            }
            _ => {
                return Err(de::Error::custom(
                    "expected text, a glossary object or FormOf",
                ));
            }
        };
        Ok(Self { raw, kind })
    }
}

impl Serialize for Glossary {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.raw.serialize(serializer)
    }
}

/// All eight fields of a Yomitan v3 term-bank row.
/// Serialization produces a term-bank array rather than a JSON object.
#[derive(Debug, Clone)]
pub struct TermEntry {
    pub term: String,
    pub reading: String,
    pub definition_tags: Option<String>,
    pub rules: String,
    pub score: Number,
    pub glossary: Vec<Glossary>,
    pub sequence: i64,
    pub term_tags: String,
}

impl TermEntry {
    pub fn effective_reading(&self) -> &str {
        if self.reading.is_empty() {
            &self.term
        } else {
            &self.reading
        }
    }

    pub fn form_of(&self) -> impl Iterator<Item = &FormOf> {
        self.glossary.iter().filter_map(|gloss| match gloss.kind() {
            GlossaryKind::FormOf(form) => Some(form),
            _ => None,
        })
    }
}

impl<'de> Deserialize<'de> for TermEntry {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let (term, reading, definition_tags, rules, score, glossary, sequence, term_tags) =
            <(
                String,
                String,
                Option<String>,
                String,
                Number,
                Vec<Glossary>,
                i64,
                String,
            )>::deserialize(deserializer)?;
        Ok(Self {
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
}

impl Serialize for TermEntry {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        (
            &self.term,
            &self.reading,
            &self.definition_tags,
            &self.rules,
            &self.score,
            &self.glossary,
            self.sequence,
            &self.term_tags,
        )
            .serialize(serializer)
    }
}

/// A source record and its provenance.
#[derive(Debug)]
pub struct Entry {
    source: SourceLocation,
    record: TermEntry,
}

impl Entry {
    pub(crate) fn new(source: SourceLocation, record: TermEntry) -> Self {
        Self { source, record }
    }
    pub fn source(&self) -> SourceLocation {
        self.source
    }
    pub fn record(&self) -> &TermEntry {
        &self.record
    }
    pub fn term(&self) -> &str {
        &self.record.term
    }
    /// Source reading; an empty string is retained as-is.
    pub fn reading(&self) -> &str {
        &self.record.reading
    }
    pub fn sequence(&self) -> i64 {
        self.record.sequence
    }
    /// Translations of the Kolobok and Jitendex markup ([`crate::content::kolobok_meanings`]), read from the record on
    /// each call. Loading an article does not read them: the readers render the glossary itself.
    pub fn meanings(&self) -> serde_json::Result<Vec<String>> {
        crate::content::kolobok_meanings(&self.record)
    }

    /// Plain text of the glossary, including structured content without dictionary-specific markers.
    /// Unlike [`Self::meanings`], this also includes examples and other text in the article.
    pub fn glossary_text(&self) -> serde_json::Result<Vec<String>> {
        crate::content::glossary_text(&self.record)
    }
    pub fn form_of(&self) -> impl Iterator<Item = &FormOf> {
        self.record.form_of()
    }
}
