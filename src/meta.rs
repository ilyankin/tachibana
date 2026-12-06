//! Typed views of `term_meta_bank` rows: frequency and pitch accent data.
//!
//! Dictionaries disagree on the shape of the third row element; the parsers accept every form the
//! Yomitan schema allows and report anything else as an error naming the problem.

use crate::{DictionaryId, SnapshotId, ranking::is_json_number};
use serde::{Deserialize, Serialize};
use serde_json::{Value, value::RawValue};

/// A term and reading to look up metadata for. An empty reading matches only rows without a reading.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct TermKey {
    /// Headword term to match.
    pub term: String,
    /// Reading to match (hiragana and katakana compare equal); empty matches only reading-less rows.
    pub reading: String,
}

impl TermKey {
    /// Creates a metadata lookup key for `term` and `reading`.
    pub fn new(term: impl Into<String>, reading: impl Into<String>) -> Self {
        Self {
            term: term.into(),
            reading: reading.into(),
        }
    }
}

/// One frequency value of a term, optionally restricted to a reading.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct FrequencyValue {
    /// Parsed integer frequency value for numeric sorting, or `None` for non-numeric display strings.
    pub value: Option<i64>,
    /// Human-readable frequency label from `displayValue` or the raw string/number token.
    pub display: String,
    /// Optional reading restriction for this frequency value.
    pub reading: Option<String>,
}

/// Pitch accent specification for a reading.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PitchPosition {
    /// Mora after which the pitch falls; 0 means heiban.
    Downstep(u32),
    /// Explicit `H`/`L` pattern per mora.
    Pattern(String),
}

/// Single pitch accent variant from a `pitch` metadata row.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct PitchAccent {
    /// Accent downstep mora index or explicit `H`/`L` pattern.
    pub position: PitchPosition,
    /// 1-based mora positions with nasalized consonants.
    pub nasal: Vec<u32>,
    /// 1-based mora positions with devoiced vowels.
    pub devoice: Vec<u32>,
    /// Optional tag labels attached to this accent variant.
    pub tags: Vec<String>,
}

/// Pitch accent data for one reading from a `pitch` metadata row.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Pitch {
    /// Kana reading the accent variants apply to; empty when unspecified.
    pub reading: String,
    /// Accent variants recorded for this reading.
    pub accents: Vec<PitchAccent>,
}

/// The dictionary a metadata row came from.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct MetaSource {
    /// Stable identifier of the source dictionary.
    pub dictionary_id: DictionaryId,
    /// Active snapshot identifier the metadata row was read from.
    pub snapshot_id: SnapshotId,
    /// Title of the source dictionary.
    pub title: String,
}

/// Frequency value paired with its originating dictionary.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct SourcedFrequency {
    /// Dictionary and snapshot that provided this row.
    pub source: MetaSource,
    /// Parsed frequency value.
    pub value: FrequencyValue,
}

/// Pitch accent record paired with its originating dictionary.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct SourcedPitch {
    /// Dictionary and snapshot that provided this row.
    pub source: MetaSource,
    /// Parsed pitch accent data.
    pub pitch: Pitch,
}

/// IPA transcription record paired with its originating dictionary.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct SourcedIpa {
    /// Dictionary and snapshot that provided this row.
    pub source: MetaSource,
    /// Kana reading the transcriptions apply to; empty when unspecified.
    pub reading: String,
    /// Phonetic transcription strings in source order.
    pub transcriptions: Vec<String>,
}

/// Everything the installed dictionaries know about one term and reading.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct TermMeta {
    /// Matching frequency entries across installed dictionaries.
    pub frequencies: Vec<SourcedFrequency>,
    /// Matching pitch accent entries across installed dictionaries.
    pub pitches: Vec<SourcedPitch>,
    /// Matching IPA transcription entries across installed dictionaries.
    pub ipa: Vec<SourcedIpa>,
}

/// A row of `tag_bank`.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Tag {
    /// Short tag identifier referenced by dictionary entries.
    pub name: String,
    /// Grouping category (such as `partOfSpeech`, `frequent`, or `archaism`).
    pub category: String,
    /// Sorting order within the dictionary's tag list.
    pub order: i64,
    /// Human-readable description of the tag.
    pub notes: String,
    /// Ranking score weight associated with the tag.
    pub score: i64,
}

/// A stored row applies when it names no reading, or names this one (hiragana and katakana are equal).
pub(crate) fn reading_matches(row_reading: &str, key_reading: &str) -> bool {
    row_reading.is_empty()
        || crate::language::kana::to_hiragana(row_reading)
            == crate::language::kana::to_hiragana(key_reading)
}

pub(crate) fn parse_ipa(data: &RawValue) -> Result<(String, Vec<String>), String> {
    let value: Value = serde_json::from_str(data.get()).map_err(|error| error.to_string())?;
    let object = value.as_object().ok_or("ipa data must be an object")?;
    let reading = object
        .get("reading")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let transcriptions = object
        .get("transcriptions")
        .and_then(Value::as_array)
        .ok_or("ipa data has no transcriptions array")?
        .iter()
        .filter_map(|item| match item {
            Value::String(text) => Some(text.clone()),
            Value::Object(object) => object.get("ipa").and_then(Value::as_str).map(str::to_owned),
            _ => None,
        })
        .collect();
    Ok((reading, transcriptions))
}

fn some_raw<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<&'de RawValue>, D::Error> {
    <&'de RawValue as serde::Deserialize>::deserialize(deserializer).map(Some)
}

#[derive(serde::Deserialize)]
struct RawFrequencyObject<'a> {
    #[serde(default, borrow, deserialize_with = "some_raw")]
    reading: Option<&'a RawValue>,
    #[serde(default, borrow, deserialize_with = "some_raw")]
    frequency: Option<&'a RawValue>,
    #[serde(default, borrow, deserialize_with = "some_raw")]
    value: Option<&'a RawValue>,
    #[serde(
        default,
        borrow,
        rename = "displayValue",
        deserialize_with = "some_raw"
    )]
    display_value: Option<&'a RawValue>,
}

pub(crate) fn parse_frequency(data: &RawValue) -> Result<FrequencyValue, String> {
    let raw = data.get().trim_start();
    if raw.starts_with('{') {
        let obj: RawFrequencyObject<'_> =
            serde_json::from_str(raw).map_err(|error| error.to_string())?;
        if let Some(inner) = obj.frequency {
            let reading = obj
                .reading
                .and_then(|r| serde_json::from_str::<String>(r.get()).ok());
            return frequency_leaf_raw(inner.get(), reading);
        }
        return frequency_object_leaf(&obj, None);
    }
    frequency_leaf_raw(raw, None)
}

fn frequency_leaf_raw(raw: &str, reading: Option<String>) -> Result<FrequencyValue, String> {
    let raw = raw.trim_start();
    match raw.as_bytes().first().copied() {
        Some(b'{') => {
            let obj: RawFrequencyObject<'_> =
                serde_json::from_str(raw).map_err(|error| error.to_string())?;
            frequency_object_leaf(&obj, reading)
        }
        Some(b'"') => {
            let display: String = serde_json::from_str(raw).map_err(|error| error.to_string())?;
            Ok(FrequencyValue {
                value: None,
                display,
                reading,
            })
        }
        Some(b'-' | b'0'..=b'9') => {
            let text = raw.trim_end();
            if !is_json_number(text) {
                return Err(format!("invalid frequency number {text}"));
            }
            Ok(FrequencyValue {
                value: integer(text),
                display: text.to_owned(),
                reading,
            })
        }
        _ => {
            serde_json::from_str::<serde::de::IgnoredAny>(raw)
                .map_err(|error| error.to_string())?;
            Err("frequency must be a number, a string or an object".into())
        }
    }
}

fn frequency_object_leaf(
    obj: &RawFrequencyObject<'_>,
    reading: Option<String>,
) -> Result<FrequencyValue, String> {
    let number = obj
        .value
        .map(|v| v.get().trim())
        .filter(|v| is_json_number(v));
    let display = obj
        .display_value
        .and_then(|v| serde_json::from_str::<std::borrow::Cow<'_, str>>(v.get()).ok());
    if number.is_none() && display.is_none() {
        return Err("frequency object has neither value nor displayValue".into());
    }
    Ok(FrequencyValue {
        value: number.and_then(integer),
        display: display
            .map(std::borrow::Cow::into_owned)
            .or_else(|| number.map(str::to_owned))
            .unwrap_or_default(),
        reading,
    })
}

/// The integer value of a JSON number token for ranking; `None` beyond the range of `f64`, where only the text stays.
fn integer(number: &str) -> Option<i64> {
    let number: serde_json::Number = serde_json::from_str(number).ok()?;
    number
        .as_i64()
        .or_else(|| number.as_f64().map(|float| float as i64))
}

#[cfg(any(feature = "import", test))]
pub(crate) type FrequencyPrior<'a> = (std::borrow::Cow<'a, str>, i64);

/// Validates a `freq` row during import and extracts both the `term_meta.reading` and optional
/// nonnegative `(reading, number)` candidate for `FrequencyDictionary` without allocating `Value`.
#[cfg(any(feature = "import", test))]
pub(crate) fn parse_frequency_for_import<'a>(
    data: &'a RawValue,
) -> Result<(String, Option<FrequencyPrior<'a>>), String> {
    let raw = data.get().trim_start();
    match raw.as_bytes().first().copied() {
        Some(b'{') => {
            let obj: RawFrequencyObject<'a> =
                serde_json::from_str(raw).map_err(|error| error.to_string())?;
            let meta_reading = if let Some(inner) = obj.frequency {
                validate_frequency_leaf_raw(inner.get())?;
                obj.reading
                    .and_then(|r| serde_json::from_str::<std::borrow::Cow<'a, str>>(r.get()).ok())
                    .unwrap_or_default()
                    .into_owned()
            } else {
                validate_frequency_object_leaf(&obj)?;
                String::new()
            };
            let prior = parse_prior_from_object(&obj).ok().filter(|&(_, n)| n >= 0);
            Ok((meta_reading, prior))
        }
        Some(b'"') => {
            let text: std::borrow::Cow<'a, str> =
                serde_json::from_str(raw).map_err(|error| error.to_string())?;
            let prior = text
                .parse::<i64>()
                .ok()
                .filter(|&n| n >= 0)
                .map(|n| (std::borrow::Cow::Borrowed(""), n));
            Ok((String::new(), prior))
        }
        Some(b'-' | b'0'..=b'9') => {
            let text = raw.trim_end();
            if !is_json_number(text) {
                return Err(format!("invalid frequency number {text}"));
            }
            let prior = serde_json::from_str::<serde_json::Number>(text)
                .ok()
                .and_then(|number| number.as_i64())
                .filter(|&n| n >= 0)
                .map(|n| (std::borrow::Cow::Borrowed(""), n));
            Ok((String::new(), prior))
        }
        _ => {
            serde_json::from_str::<serde::de::IgnoredAny>(raw)
                .map_err(|error| error.to_string())?;
            Err("frequency must be a number, a string or an object".into())
        }
    }
}

#[cfg(any(feature = "import", test))]
fn validate_frequency_leaf_raw(raw: &str) -> Result<(), String> {
    let raw = raw.trim_start();
    match raw.as_bytes().first().copied() {
        Some(b'{') => {
            let obj: RawFrequencyObject<'_> =
                serde_json::from_str(raw).map_err(|error| error.to_string())?;
            validate_frequency_object_leaf(&obj)
        }
        Some(b'"') => serde_json::from_str::<std::borrow::Cow<'_, str>>(raw)
            .map(|_| ())
            .map_err(|error| error.to_string()),
        Some(b'-' | b'0'..=b'9') => {
            let text = raw.trim_end();
            if is_json_number(text) {
                Ok(())
            } else {
                Err(format!("invalid frequency number {text}"))
            }
        }
        _ => {
            serde_json::from_str::<serde::de::IgnoredAny>(raw)
                .map_err(|error| error.to_string())?;
            Err("frequency must be a number, a string or an object".into())
        }
    }
}

#[cfg(any(feature = "import", test))]
fn validate_frequency_object_leaf(obj: &RawFrequencyObject<'_>) -> Result<(), String> {
    let has_number = obj.value.is_some_and(|v| is_json_number(v.get().trim()));
    let has_display = obj
        .display_value
        .is_some_and(|v| serde_json::from_str::<std::borrow::Cow<'_, str>>(v.get()).is_ok());
    if !has_number && !has_display {
        return Err("frequency object has neither value nor displayValue".into());
    }
    Ok(())
}

/// Extracts `(reading, number)` for `FrequencyDictionary` using the exact rules of `open_yomitan`
/// and `from_installed` without allocating a `serde_json::Value` tree.
pub(crate) fn parse_frequency_prior(
    raw: &str,
) -> Result<(std::borrow::Cow<'_, str>, i64), &'static str> {
    let raw = raw.trim_start();
    if raw.starts_with('{') {
        let obj: RawFrequencyObject<'_> =
            serde_json::from_str(raw).map_err(|_| "invalid frequency JSON")?;
        parse_prior_from_object(&obj)
    } else {
        let number = parse_i64_or_numeric_str(raw)?;
        Ok((std::borrow::Cow::Borrowed(""), number))
    }
}

fn parse_prior_from_object<'a>(
    obj: &RawFrequencyObject<'a>,
) -> Result<(std::borrow::Cow<'a, str>, i64), &'static str> {
    let (reading, leaf) = if let Some(raw_reading) = obj.reading {
        let reading = serde_json::from_str::<std::borrow::Cow<'a, str>>(raw_reading.get())
            .ok()
            .filter(|r| !r.is_empty())
            .ok_or("invalid frequency reading")?;
        let freq_raw = obj.frequency.ok_or("missing reading frequency")?;
        let freq_str = freq_raw.get().trim_start();
        let leaf = if freq_str.starts_with('{') {
            let inner: RawFrequencyObject<'a> =
                serde_json::from_str(freq_str).map_err(|_| "invalid frequency JSON")?;
            inner
                .value
                .ok_or("frequency must be a nonnegative integer (positive for ranks) within i64")?
                .get()
        } else {
            freq_str
        };
        (reading, leaf)
    } else {
        let leaf = obj
            .value
            .ok_or("frequency must be a nonnegative integer (positive for ranks) within i64")?
            .get();
        (std::borrow::Cow::Borrowed(""), leaf)
    };
    let number = parse_i64_or_numeric_str(leaf)?;
    Ok((reading, number))
}

fn parse_i64_or_numeric_str(raw: &str) -> Result<i64, &'static str> {
    let raw = raw.trim();
    match raw.as_bytes().first().copied() {
        Some(b'-' | b'0'..=b'9') => raw
            .parse::<i64>()
            .map_err(|_| "frequency must be a nonnegative integer (positive for ranks) within i64"),
        Some(b'"') => serde_json::from_str::<std::borrow::Cow<'_, str>>(raw)
            .ok()
            .and_then(|s| s.parse::<i64>().ok())
            .ok_or("frequency must be a nonnegative integer (positive for ranks) within i64"),
        _ => Err("frequency must be a nonnegative integer (positive for ranks) within i64"),
    }
}

pub(crate) fn parse_pitch(data: &RawValue) -> Result<Pitch, String> {
    let value: Value = serde_json::from_str(data.get()).map_err(|error| error.to_string())?;
    let object = value.as_object().ok_or("pitch data must be an object")?;
    let reading = object
        .get("reading")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let pitches = object
        .get("pitches")
        .and_then(Value::as_array)
        .ok_or("pitch data has no pitches array")?;
    let mut accents = Vec::with_capacity(pitches.len());
    for pitch in pitches {
        let pitch = pitch.as_object().ok_or("pitch accent must be an object")?;
        accents.push(PitchAccent {
            position: position(pitch.get("position"))?,
            nasal: moras(pitch.get("nasal")),
            devoice: moras(pitch.get("devoice")),
            tags: pitch
                .get("tags")
                .and_then(Value::as_array)
                .map(|tags| {
                    tags.iter()
                        .filter_map(|tag| tag.as_str().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default(),
        });
    }
    Ok(Pitch { reading, accents })
}

fn position(value: Option<&Value>) -> Result<PitchPosition, String> {
    match value {
        Some(Value::Number(number)) => number
            .as_u64()
            .and_then(|downstep| u32::try_from(downstep).ok())
            .map(PitchPosition::Downstep)
            .ok_or_else(|| "pitch position must be a non-negative integer".into()),
        Some(Value::String(text))
            if !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit()) =>
        {
            text.parse()
                .map(PitchPosition::Downstep)
                .map_err(|_| "pitch position is too large".into())
        }
        Some(Value::String(text))
            if !text.is_empty() && text.chars().all(|c| matches!(c, 'H' | 'L')) =>
        {
            Ok(PitchPosition::Pattern(text.clone()))
        }
        Some(_) => Err("pitch position must be a number or an H/L pattern".into()),
        None => Err("pitch accent has no position".into()),
    }
}

fn moras(value: Option<&Value>) -> Vec<u32> {
    let as_mora = |value: &Value| value.as_u64().and_then(|mora| u32::try_from(mora).ok());
    match value {
        Some(Value::Array(items)) => items.iter().filter_map(as_mora).collect(),
        Some(single) => as_mora(single).into_iter().collect(),
        None => Vec::new(),
    }
}

#[cfg(any(feature = "import", test))]
#[derive(serde::Deserialize)]
struct RawPitchData<'a> {
    #[serde(default, borrow, deserialize_with = "some_raw")]
    reading: Option<&'a RawValue>,
    #[serde(borrow)]
    pitches: Vec<RawPitchAccent<'a>>,
}

#[cfg(any(feature = "import", test))]
#[derive(serde::Deserialize)]
struct RawPitchAccent<'a> {
    #[serde(default, borrow, deserialize_with = "some_raw")]
    position: Option<&'a RawValue>,
}

/// Validates a `pitch` row during import and extracts `reading` without allocating `Value` or vectors.
#[cfg(any(feature = "import", test))]
pub(crate) fn validate_pitch_reading(data: &RawValue) -> Result<String, String> {
    let parsed: RawPitchData<'_> =
        serde_json::from_str(data.get()).map_err(|error| error.to_string())?;
    for pitch in &parsed.pitches {
        let Some(pos_raw) = pitch.position else {
            return Err("pitch accent has no position".into());
        };
        let raw = pos_raw.get().trim();
        match raw.as_bytes().first().copied() {
            Some(b'-' | b'0'..=b'9') => {
                serde_json::from_str::<serde_json::Number>(raw)
                    .map_err(|error| error.to_string())?
                    .as_u64()
                    .and_then(|downstep| u32::try_from(downstep).ok())
                    .ok_or_else(|| "pitch position must be a non-negative integer".to_owned())?;
            }
            Some(b'"') => {
                let text: std::borrow::Cow<'_, str> =
                    serde_json::from_str(raw).map_err(|error| error.to_string())?;
                if !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit()) {
                    text.parse::<u32>()
                        .map_err(|_| "pitch position is too large".to_owned())?;
                } else if text.is_empty() || !text.chars().all(|c| matches!(c, 'H' | 'L')) {
                    return Err("pitch position must be a number or an H/L pattern".into());
                }
            }
            _ => return Err("pitch position must be a number or an H/L pattern".into()),
        }
    }
    Ok(parsed
        .reading
        .and_then(|r| serde_json::from_str::<std::borrow::Cow<'_, str>>(r.get()).ok())
        .unwrap_or_default()
        .into_owned())
}

#[cfg(any(feature = "import", test))]
#[derive(serde::Deserialize)]
struct RawIpaReading<'a> {
    #[serde(default, borrow, deserialize_with = "some_raw")]
    reading: Option<&'a RawValue>,
}

#[cfg(any(feature = "import", test))]
pub(crate) fn parse_ipa_reading(data: &RawValue) -> String {
    if !data.get().trim_start().starts_with('{') {
        return String::new();
    }
    serde_json::from_str::<RawIpaReading<'_>>(data.get())
        .ok()
        .and_then(|ipa| ipa.reading)
        .and_then(|r| serde_json::from_str::<std::borrow::Cow<'_, str>>(r.get()).ok())
        .unwrap_or_default()
        .into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn raw(text: &str) -> Box<RawValue> {
        serde_json::from_str(text).unwrap()
    }

    fn freq(text: &str) -> (Option<i64>, String, Option<String>) {
        let r = raw(text);
        let value = parse_frequency(&r).unwrap();
        let (import_reading, _) = parse_frequency_for_import(&r).unwrap();
        assert_eq!(import_reading, value.reading.clone().unwrap_or_default());
        (value.value, value.display, value.reading)
    }

    #[test]
    fn frequency_accepts_all_documented_forms() {
        assert_eq!(freq("3"), (Some(3), "3".into(), None));
        assert_eq!(freq("\"1㋕\""), (None, "1㋕".into(), None));
        assert_eq!(
            freq(r#"{"value":1,"displayValue":"1㋕"}"#),
            (Some(1), "1㋕".into(), None)
        );
        assert_eq!(freq(r#"{"value":2}"#), (Some(2), "2".into(), None));
        assert_eq!(
            freq(r#"{"reading":"の","frequency":5}"#),
            (Some(5), "5".into(), Some("の".into()))
        );
        assert_eq!(
            freq(r#"{"reading":"の","frequency":{"value":1,"displayValue":"1㋕"}}"#),
            (Some(1), "1㋕".into(), Some("の".into()))
        );
    }

    #[test]
    fn frequency_rejects_unusable_shapes() {
        for bad in [
            "null",
            "[]",
            "true",
            r#"{"reading":"の"}"#,
            r#"{"frequency":{}}"#,
        ] {
            let r = raw(bad);
            assert!(parse_frequency(&r).is_err(), "{bad}");
            assert!(parse_frequency_for_import(&r).is_err(), "{bad}");
        }
    }

    #[test]
    fn pitch_accepts_number_pattern_and_scalar_positions() {
        let r1 = raw(r#"{"reading":"アルファか","pitches":[{"position":3}]}"#);
        let row = parse_pitch(&r1).unwrap();
        assert_eq!(validate_pitch_reading(&r1).unwrap(), "アルファか");
        assert_eq!(row.reading, "アルファか");
        assert_eq!(row.accents.len(), 1);
        assert_eq!(row.accents[0].position, PitchPosition::Downstep(3));
        assert!(row.accents[0].nasal.is_empty() && row.accents[0].tags.is_empty());

        let r2 = raw(
            r#"{"reading":"か","pitches":[{"position":"LHH","nasal":2,"devoice":[1,3],"tags":["x"]}]}"#,
        );
        let row = parse_pitch(&r2).unwrap();
        assert_eq!(validate_pitch_reading(&r2).unwrap(), "か");
        let accent = &row.accents[0];
        assert_eq!(accent.position, PitchPosition::Pattern("LHH".into()));
        assert_eq!(
            (accent.nasal.clone(), accent.devoice.clone()),
            (vec![2], vec![1, 3])
        );
        assert_eq!(accent.tags, ["x"]);
    }

    #[test]
    fn ipa_accepts_objects_and_plain_strings() {
        let r =
            raw(r#"{"reading":"にほん","transcriptions":[{"ipa":"[nihon]","tags":[]},"[nihoN]"]}"#);
        let (reading, transcriptions) = parse_ipa(&r).unwrap();
        assert_eq!(parse_ipa_reading(&r), "にほん");
        assert_eq!(
            (reading.as_str(), transcriptions.as_slice()),
            (
                "にほん",
                ["[nihon]".to_owned(), "[nihoN]".to_owned()].as_slice()
            )
        );
        assert!(parse_ipa(&raw(r#"{"reading":"か"}"#)).is_err());
    }

    #[test]
    fn readings_compare_across_kana_and_empty_matches_all() {
        assert!(reading_matches("", "みる"));
        assert!(reading_matches("ミル", "みる"));
        assert!(reading_matches("みる", "ミル"));
        assert!(!reading_matches("みる", "ひる"));
        assert!(!reading_matches("みる", ""));
    }

    #[test]
    fn pitch_rejects_unusable_shapes() {
        for bad in [
            r#"{"pitches":"x"}"#,
            r#"[1]"#,
            r#"{"reading":"か","pitches":[{"nasal":1}]}"#,
            r#"{"reading":"か","pitches":[{"position":-1}]}"#,
        ] {
            let r = raw(bad);
            assert!(parse_pitch(&r).is_err(), "{bad}");
            assert!(validate_pitch_reading(&r).is_err(), "{bad}");
        }
        let neg = raw(r#"{"reading":"か","pitches":[{"position":-1}]}"#);
        assert_eq!(
            parse_pitch(&neg).unwrap_err(),
            validate_pitch_reading(&neg).unwrap_err()
        );
    }
}
