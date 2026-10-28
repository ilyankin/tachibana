//! Typed views of `term_meta_bank` rows: frequency and pitch accent data.
//!
//! Dictionaries disagree on the shape of the third row element; the parsers accept every form the
//! Yomitan schema allows and report anything else as an error naming the problem.

use crate::{DictionaryId, SnapshotId};
use serde_json::{Value, value::RawValue};

/// One frequency value of a term, optionally restricted to a reading.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrequencyValue {
    pub value: Option<i64>,
    pub display: String,
    pub reading: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PitchPosition {
    /// Mora after which the pitch falls; 0 means heiban.
    Downstep(u32),
    /// Explicit `H`/`L` pattern per mora.
    Pattern(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PitchAccent {
    pub position: PitchPosition,
    pub nasal: Vec<u32>,
    pub devoice: Vec<u32>,
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PitchRow {
    pub reading: String,
    pub accents: Vec<PitchAccent>,
}

/// The dictionary a metadata row came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MetaSource {
    pub dictionary_id: DictionaryId,
    pub snapshot_id: SnapshotId,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourcedFrequency {
    pub source: MetaSource,
    pub value: FrequencyValue,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourcedPitch {
    pub source: MetaSource,
    pub row: PitchRow,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourcedIpa {
    pub source: MetaSource,
    pub reading: String,
    pub transcriptions: Vec<String>,
}

/// Everything the installed dictionaries know about one term and reading.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TermMeta {
    pub frequencies: Vec<SourcedFrequency>,
    pub pitches: Vec<SourcedPitch>,
    pub ipa: Vec<SourcedIpa>,
}

/// A row of `tag_bank`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TagRow {
    pub name: String,
    pub category: String,
    pub order: i64,
    pub notes: String,
    pub score: i64,
}

/// A stored row applies when it names no reading, or names this one (hiragana and katakana are equal).
pub fn reading_matches(row_reading: &str, key_reading: &str) -> bool {
    row_reading.is_empty() || to_hiragana(row_reading) == to_hiragana(key_reading)
}

fn to_hiragana(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            '\u{30A1}'..='\u{30F6}' => char::from_u32(c as u32 - 0x60).unwrap_or(c),
            _ => c,
        })
        .collect()
}

pub fn parse_ipa(data: &RawValue) -> Result<(String, Vec<String>), String> {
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

pub fn parse_frequency(data: &RawValue) -> Result<FrequencyValue, String> {
    let value: Value = serde_json::from_str(data.get()).map_err(|error| error.to_string())?;
    if let Some(object) = value.as_object()
        && let Some(inner) = object.get("frequency")
    {
        let reading = object
            .get("reading")
            .and_then(Value::as_str)
            .map(str::to_owned);
        return frequency_leaf(inner, reading);
    }
    frequency_leaf(&value, None)
}

fn frequency_leaf(value: &Value, reading: Option<String>) -> Result<FrequencyValue, String> {
    match value {
        Value::Number(number) => Ok(FrequencyValue {
            value: integer(number),
            display: number.to_string(),
            reading,
        }),
        Value::String(text) => Ok(FrequencyValue {
            value: None,
            display: text.clone(),
            reading,
        }),
        Value::Object(object) => {
            let number = object.get("value").and_then(Value::as_number);
            let display = object.get("displayValue").and_then(Value::as_str);
            if number.is_none() && display.is_none() {
                return Err("frequency object has neither value nor displayValue".into());
            }
            Ok(FrequencyValue {
                value: number.and_then(integer),
                display: display
                    .map(str::to_owned)
                    .or_else(|| number.map(ToString::to_string))
                    .unwrap_or_default(),
                reading,
            })
        }
        _ => Err("frequency must be a number, a string or an object".into()),
    }
}

fn integer(number: &serde_json::Number) -> Option<i64> {
    number
        .as_i64()
        .or_else(|| number.as_f64().map(|float| float as i64))
}

pub fn parse_pitch(data: &RawValue) -> Result<PitchRow, String> {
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
    Ok(PitchRow { reading, accents })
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

#[cfg(test)]
mod tests {
    use super::*;

    fn raw(text: &str) -> Box<RawValue> {
        serde_json::from_str(text).unwrap()
    }

    fn freq(text: &str) -> (Option<i64>, String, Option<String>) {
        let value = parse_frequency(&raw(text)).unwrap();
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
            assert!(parse_frequency(&raw(bad)).is_err(), "{bad}");
        }
    }

    #[test]
    fn pitch_accepts_number_pattern_and_scalar_positions() {
        let row = parse_pitch(&raw(
            r#"{"reading":"アルファか","pitches":[{"position":3}]}"#,
        ))
        .unwrap();
        assert_eq!(row.reading, "アルファか");
        assert_eq!(row.accents.len(), 1);
        assert_eq!(row.accents[0].position, PitchPosition::Downstep(3));
        assert!(row.accents[0].nasal.is_empty() && row.accents[0].tags.is_empty());

        let row = parse_pitch(&raw(
            r#"{"reading":"か","pitches":[{"position":"LHH","nasal":2,"devoice":[1,3],"tags":["x"]}]}"#,
        ))
        .unwrap();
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
        let (reading, transcriptions) = parse_ipa(&raw(
            r#"{"reading":"にほん","transcriptions":[{"ipa":"[nihon]","tags":[]},"[nihoN]"]}"#,
        ))
        .unwrap();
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
            assert!(parse_pitch(&raw(bad)).is_err(), "{bad}");
        }
    }
}
