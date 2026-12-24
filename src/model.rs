//! Source records preserved independently of their text projection.

use serde::{Deserialize, Deserializer, Serialize, Serializer, de, ser};
use serde_json::{Value, value::RawValue};
use std::{
    fmt,
    ops::Range,
    sync::{Arc, OnceLock},
};

/// Original index.json, including fields this reader does not interpret.
#[derive(Debug)]
pub struct DictionaryMetadata {
    header: MetadataHeader,
    raw: Box<RawValue>,
}

#[derive(Debug, Deserialize)]
struct MetadataHeader {
    title: String,
    revision: String,
    // Yomitan's schema names the field `format` and accepts `version` as its old synonym. `alias`
    // would reject an index.json that has both, so the two stay separate and `format` wins.
    #[serde(default)]
    format: Option<u32>,
    #[serde(default)]
    version: Option<u32>,
    #[serde(default)]
    attribution: String,
    #[serde(default)]
    description: String,
    // Yomitan's update fields. Kept as raw values: an archive that gives them another type still imports, and
    // the accessors below treat such a value as absent.
    #[serde(default, rename = "isUpdatable")]
    is_updatable: Option<Value>,
    #[serde(default, rename = "indexUrl")]
    index_url: Option<Value>,
    #[serde(default, rename = "downloadUrl")]
    download_url: Option<Value>,
    #[serde(default)]
    author: Option<Value>,
}

impl DictionaryMetadata {
    /// Dictionary title from `index.json`.
    pub fn title(&self) -> &str {
        &self.header.title
    }
    /// Dictionary revision string from `index.json`.
    pub fn revision(&self) -> &str {
        &self.header.revision
    }
    /// Schema format version (`format`, falling back to legacy `version`).
    pub fn format(&self) -> u32 {
        // `Deserialize` rejects an index.json with neither field, so one of them is set.
        self.header
            .format
            .or(self.header.version)
            .unwrap_or_default()
    }
    /// Attribution text from `index.json`, or empty when omitted.
    pub fn attribution(&self) -> &str {
        &self.header.attribution
    }
    /// Description text from `index.json`, or empty when omitted.
    pub fn description(&self) -> &str {
        &self.header.description
    }
    /// `isUpdatable` of `index.json`; anything but `true` is `false`.
    pub fn is_updatable(&self) -> bool {
        matches!(self.header.is_updatable, Some(Value::Bool(true)))
    }
    /// `indexUrl` of `index.json`: where the author publishes the `index.json` of the latest version.
    pub fn index_url(&self) -> Option<&str> {
        non_empty(self.header.index_url.as_ref())
    }
    /// `downloadUrl` of `index.json`: the archive of the version this one was built from.
    pub fn download_url(&self) -> Option<&str> {
        non_empty(self.header.download_url.as_ref())
    }
    /// Trimmed `author` from `index.json`, or `None` when absent, blank, or non-string.
    pub fn author(&self) -> Option<&str> {
        non_empty(self.header.author.as_ref())
    }
    /// Original unparsed JSON text of `index.json`.
    pub fn raw_json(&self) -> &RawValue {
        &self.raw
    }
}

/// A string field with text in it; a blank string or another JSON type counts as missing.
fn non_empty(value: Option<&Value>) -> Option<&str> {
    value
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
}

impl<'de> Deserialize<'de> for DictionaryMetadata {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = Box::<RawValue>::deserialize(deserializer)?;
        let header: MetadataHeader = serde_json::from_str(raw.get()).map_err(de::Error::custom)?;
        if header.format.or(header.version).is_none() {
            return Err(de::Error::missing_field("format"));
        }
        Ok(Self { header, raw })
    }
}

impl Serialize for DictionaryMetadata {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.raw.serialize(serializer)
    }
}

/// One-based bank and row numbers in the archive; not a durable entry ID.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SourceLocation {
    /// One-based `term_bank_<N>.json` archive number.
    pub bank: u64,
    /// One-based row number within the term bank array.
    pub row: u64,
}

impl SourceLocation {
    /// Archive filename in `term_bank_<bank>.json` format.
    pub fn bank_name(self) -> String {
        format!("term_bank_{}.json", self.bank)
    }
}

/// A dictionary-provided path from a surface form to a dictionary form.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct FormOf {
    /// Target dictionary-form headword.
    pub term: String,
    /// Inflection rule labels describing the link from surface form to `term`.
    pub rules: Vec<String>,
}

/// Classification only; full object attributes remain in the JSON of the item.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum GlossaryKind {
    /// Plain text definition string.
    Text(String),
    /// Yomitan `structured-content` object; inspect via [`Glossary::raw_json_str`] or [`Glossary::json`].
    StructuredContent,
    /// Yomitan `image` object referencing an embedded archive resource.
    Image {
        /// Archive-relative path to the image resource.
        path: String,
    },
    /// Yomitan `[term, rules]` link pointing to a base form entry.
    FormOf(FormOf),
    /// An unrecognized object, retained without interpreting its contents.
    Unknown,
}

/// An original glossary value, without a permanently allocated JSON tree.
#[derive(Clone)]
pub struct Glossary {
    /// The items of a stored article share its text.
    text: Arc<String>,
    range: Range<usize>,
    kind: GlossaryKind,
    /// Filled by the first [`Self::try_raw_json`].
    value: OnceLock<Box<RawValue>>,
}

impl Glossary {
    /// An item of a stored article. The JSON at `range` was checked when the article was imported.
    pub(crate) fn stored(text: &Arc<String>, range: Range<usize>, kind: GlossaryKind) -> Self {
        Self {
            text: Arc::clone(text),
            range,
            kind,
            value: OnceLock::new(),
        }
    }

    /// Shallow classification of this glossary item.
    pub fn kind(&self) -> &GlossaryKind {
        &self.kind
    }

    /// Original JSON text of this glossary item.
    ///
    /// An article of an installation is not parsed when it is loaded. Its JSON was valid at import, and a checksum
    /// guards the stored bytes.
    pub fn raw_json_str(&self) -> &str {
        &self.text[self.range.clone()]
    }

    /// Original JSON of this glossary item as a `RawValue`. The first call checks the syntax and copies the text; use
    /// [`Self::raw_json_str`] when the text is enough.
    pub fn try_raw_json(&self) -> serde_json::Result<&RawValue> {
        if let Some(value) = self.value.get() {
            return Ok(value);
        }
        let value = RawValue::from_string(self.raw_json_str().to_owned())?;
        Ok(self.value.get_or_init(|| value))
    }

    /// Original unparsed JSON slice for this glossary item.
    ///
    /// # Panics
    ///
    /// Panics if a damaged installation holds invalid JSON that its checksum did not reveal.
    #[deprecated(
        since = "2.1.0",
        note = "use `raw_json_str` for the text or `try_raw_json` for a `RawValue`"
    )]
    pub fn raw_json(&self) -> &RawValue {
        self.try_raw_json()
            .expect("the glossary JSON was valid at import")
    }

    /// Parses all structured nodes and attributes on demand.
    pub fn json(&self) -> serde_json::Result<Value> {
        serde_json::from_str(self.raw_json_str())
    }
}

impl fmt::Debug for Glossary {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Glossary")
            .field("raw", &self.raw_json_str())
            .field("kind", &self.kind)
            .finish()
    }
}

fn some_raw<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<&'de RawValue>, D::Error> {
    <&'de RawValue as Deserialize>::deserialize(deserializer).map(Some)
}

#[derive(Deserialize)]
struct GlossaryObjectHeader<'a> {
    #[serde(default, borrow, rename = "type", deserialize_with = "some_raw")]
    kind: Option<&'a RawValue>,
    #[serde(default, borrow, deserialize_with = "some_raw")]
    content: Option<&'a RawValue>,
    #[serde(default, borrow, deserialize_with = "some_raw")]
    path: Option<&'a RawValue>,
}

impl<'de> Deserialize<'de> for Glossary {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = Box::<RawValue>::deserialize(deserializer)?;
        let kind = GlossaryKind::of_json(raw.get()).map_err(de::Error::custom)?;
        let text = String::from(Box::<str>::from(raw));
        Ok(Self {
            range: 0..text.len(),
            text: Arc::new(text),
            kind,
            value: OnceLock::new(),
        })
    }
}

impl GlossaryKind {
    /// The kind of an item from its JSON, which must be valid.
    pub(crate) fn of_json(raw: &str) -> serde_json::Result<Self> {
        let trimmed = raw.trim_start();
        Ok(match trimmed.as_bytes().first().copied() {
            Some(b'"') => {
                let text: String = serde_json::from_str(trimmed)?;
                GlossaryKind::Text(text)
            }
            Some(b'{') if is_plain_structured_content(trimmed) => GlossaryKind::StructuredContent,
            Some(b'{') => {
                let header: GlossaryObjectHeader<'_> = serde_json::from_str(trimmed)?;
                let kind_str = header
                    .kind
                    .and_then(|k| serde_json::from_str::<std::borrow::Cow<'_, str>>(k.get()).ok());
                match kind_str.as_deref() {
                    Some("structured-content") => {
                        if !header.content.is_some_and(|c| {
                            matches!(
                                c.get().trim_start().as_bytes().first().copied(),
                                Some(b'"' | b'[' | b'{')
                            )
                        }) {
                            return Err(de::Error::custom("structured-content requires content"));
                        }
                        GlossaryKind::StructuredContent
                    }
                    Some("image") => {
                        let path = header
                            .path
                            .and_then(|p| serde_json::from_str::<String>(p.get()).ok())
                            .ok_or_else(|| de::Error::custom("image requires a string path"))?;
                        GlossaryKind::Image { path }
                    }
                    _ => GlossaryKind::Unknown,
                }
            }
            Some(b'[') => {
                let (term, rules): (String, Vec<String>) = serde_json::from_str(trimmed)?;
                GlossaryKind::FormOf(FormOf { term, rules })
            }
            _ => {
                return Err(de::Error::custom(
                    "expected text, a glossary object or FormOf",
                ));
            }
        })
    }
}

/// A structured-content object with only `content` and `type`, in either order, read from its text. The raw value
/// is already valid JSON, so the outer keys settle the kind without a second pass over the content, which is most of
/// an article. Kolobok and NYARS write `content` first.
fn is_plain_structured_content(object: &str) -> bool {
    let content = object
        .strip_prefix(r#"{"content":"#)
        .filter(|_| object.ends_with(r#","type":"structured-content"}"#))
        .or_else(|| object.strip_prefix(r#"{"type":"structured-content","content":"#));
    content.is_some_and(|content| {
        matches!(
            content.as_bytes().first().copied(),
            Some(b'"' | b'[' | b'{')
        )
    })
}

impl Serialize for Glossary {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.try_raw_json()
            .map_err(ser::Error::custom)?
            .serialize(serializer)
    }
}

/// All eight fields of a Yomitan v3 term-bank row.
/// Serialization produces a term-bank array rather than a JSON object.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct TermEntry {
    /// Headword expression as stored in the term bank.
    pub term: String,
    /// Reading string from the term bank; empty when `term` itself is the reading.
    pub reading: String,
    /// Optional space-separated definition tag names.
    pub definition_tags: Option<String>,
    /// Space-separated inflection rule tags (such as `v1`, `v5`, `adj-i`).
    pub rules: String,
    /// The score as the term bank writes it: a JSON number, kept as text because dictionaries write scores beyond the
    /// range of `f64`. `score.get()` gives the text.
    pub score: Box<RawValue>,
    /// Glossary items defining or linking this entry.
    pub glossary: Vec<Glossary>,
    /// Dictionary sequence number grouping related entries.
    pub sequence: i64,
    /// Space-separated term tag names.
    pub term_tags: String,
}

impl TermEntry {
    /// Returns `reading` when non-empty, otherwise `term`.
    pub fn effective_reading(&self) -> &str {
        if self.reading.is_empty() {
            &self.term
        } else {
            &self.reading
        }
    }

    /// Translations of the glossary items marked as senses: plain text items and the structured content marked
    /// `glossary` or `info-gloss-content` (the Jitendex convention that Kolobok follows). A dictionary without these
    /// markers gives only its plain text items; [`Self::glossary_summary`] reads any dictionary.
    pub fn meanings(&self) -> serde_json::Result<Vec<String>> {
        crate::content::marked_meanings(self)
    }

    /// Plain text of the glossary, including structured content without dictionary-specific markers. Unlike
    /// [`Self::meanings`], this also includes examples and other text in the article; ruby is omitted.
    pub fn glossary_text(&self) -> serde_json::Result<Vec<String>> {
        crate::content::glossary_text(self)
    }

    /// Text for a compact article: the marked meanings where an item has them, plain text for the other items.
    pub fn glossary_summary(&self) -> serde_json::Result<Vec<String>> {
        crate::content::glossary_summary(self)
    }

    /// Iterates over all [`FormOf`] links in `glossary` in order.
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
                Box<RawValue>,
                Vec<Glossary>,
                i64,
                String,
            )>::deserialize(deserializer)?;
        if !crate::ranking::is_json_number(score.get()) {
            return Err(serde::de::Error::custom(
                "the score of a term must be a number",
            ));
        }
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
    /// Archive bank and row provenance of this entry.
    pub fn source(&self) -> SourceLocation {
        self.source
    }
    /// Underlying deserialized Yomitan term-bank record.
    pub fn record(&self) -> &TermEntry {
        &self.record
    }
    /// Headword expression of this entry.
    pub fn term(&self) -> &str {
        &self.record.term
    }
    /// Source reading; an empty string is retained as-is.
    pub fn reading(&self) -> &str {
        &self.record.reading
    }
    /// Dictionary sequence number grouping related entries.
    pub fn sequence(&self) -> i64 {
        self.record.sequence
    }
    /// [`TermEntry::meanings`], read from the record on each call. Loading an article does not read them: the readers
    /// render the glossary itself.
    pub fn meanings(&self) -> serde_json::Result<Vec<String>> {
        self.record.meanings()
    }

    /// [`TermEntry::glossary_text`].
    pub fn glossary_text(&self) -> serde_json::Result<Vec<String>> {
        self.record.glossary_text()
    }

    /// [`TermEntry::glossary_summary`].
    pub fn glossary_summary(&self) -> serde_json::Result<Vec<String>> {
        self.record.glossary_summary()
    }
    /// Iterates over all [`FormOf`] links in this entry's glossary.
    pub fn form_of(&self) -> impl Iterator<Item = &FormOf> {
        self.record.form_of()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kind(raw: &str) -> Result<GlossaryKind, serde_json::Error> {
        serde_json::from_str::<Glossary>(raw).map(|glossary| glossary.kind().clone())
    }

    #[test]
    fn the_shortcut_and_the_full_parse_agree_on_structured_content() {
        for raw in [
            r#"{"content":[{"tag":"div","content":"猫"}],"type":"structured-content"}"#,
            r#"{"type":"structured-content","content":"猫"}"#,
            r#"{ "type": "structured-content", "content": {"tag":"div"} }"#,
        ] {
            assert_eq!(kind(raw).unwrap(), GlossaryKind::StructuredContent, "{raw}");
        }
    }

    #[test]
    fn objects_the_shortcut_does_not_match_take_the_full_parse() {
        assert!(kind(r#"{"content":5,"type":"structured-content"}"#).is_err());
        assert_eq!(
            kind(r#"{"content":{"type":"structured-content"}}"#).unwrap(),
            GlossaryKind::Unknown
        );
        assert_eq!(
            kind(r#"{"content":"x","type":"structured-content","x":1}"#).unwrap(),
            GlossaryKind::StructuredContent
        );
    }
}
