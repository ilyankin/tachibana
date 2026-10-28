//! Independently loaded, immutable term/reading frequency priors.

use crate::{
    DictionaryInfo, Error, ImportOptions, Metadata,
    import::yomitan::{read_file, validate_path},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, value::RawValue};
use sha2::{Digest, Sha256};
use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
    fs::File,
    io::{Read, Seek},
    path::Path,
};
use zip::ZipArchive;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FrequencyMode {
    #[serde(rename = "rank-based")]
    Rank,
    #[serde(rename = "occurrence-based")]
    Occurrence,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FrequencyInfo {
    pub title: String,
    pub revision: String,
    pub source_sha256: String,
    pub mode: FrequencyMode,
    pub entries: usize,
    pub rows: u64,
    /// Preserves attribution and all other source index fields.
    pub index: Value,
}

#[derive(Debug)]
pub struct FrequencyDictionary {
    info: FrequencyInfo,
    values: HashMap<String, HashMap<String, i64>>,
}

impl FrequencyDictionary {
    /// Load a Yomitan v3 frequency ZIP without installing it as a term dictionary.
    pub fn open_yomitan(path: impl AsRef<Path>) -> Result<Self, Error> {
        let mut options = ImportOptions::default();
        options.limits.max_file_bytes = 128 * 1024 * 1024;
        options.limits.max_total_bytes = 256 * 1024 * 1024;
        Self::open_yomitan_with_options(path, None, &options)
    }

    /// An explicit mode is required when index.json has no frequencyMode.
    pub fn open_yomitan_with_options(
        path: impl AsRef<Path>,
        mode: Option<FrequencyMode>,
        options: &ImportOptions,
    ) -> Result<Self, Error> {
        options.cancellation.check()?;
        let mut file = File::open(path)?;
        if file.metadata()?.len() > options.limits.max_total_bytes {
            return Err(Error::LimitExceeded {
                what: "frequency ZIP bytes",
                limit: options.limits.max_total_bytes,
            });
        }
        let mut hash = Sha256::new();
        let mut buffer = [0; 64 * 1024];
        loop {
            options.cancellation.check()?;
            let n = file.read(&mut buffer)?;
            if n == 0 {
                break;
            }
            hash.update(&buffer[..n]);
        }
        file.rewind()?;
        let mut archive = ZipArchive::new(file).map_err(Error::Zip)?;
        if archive.len() > options.limits.max_files {
            return Err(Error::LimitExceeded {
                what: "frequency ZIP files",
                limit: options.limits.max_files as u64,
            });
        }
        let mut names = HashSet::new();
        let mut banks = Vec::new();
        for i in 0..archive.len() {
            options.cancellation.check()?;
            let entry = archive.by_index(i).map_err(Error::Zip)?;
            let name = entry.name().map_err(Error::Zip)?.into_owned();
            validate_path(name.trim_end_matches('/'))?;
            if !names.insert(name.trim_end_matches('/').to_owned()) {
                return Err(Error::InvalidArchive(format!(
                    "duplicate frequency path: {name}"
                )));
            }
            if entry.unix_mode().is_some_and(|m| m & 0o170000 == 0o120000) {
                return Err(Error::InvalidArchive(format!("frequency symlink: {name}")));
            }
            if let Some(number) = name
                .strip_prefix("term_meta_bank_")
                .and_then(|s| s.strip_suffix(".json"))
            {
                let n: u64 = number.parse().map_err(|_| {
                    Error::InvalidArchive(format!("invalid frequency bank: {name}"))
                })?;
                if n == 0 || n.to_string() != number {
                    return Err(Error::InvalidArchive(format!(
                        "noncanonical frequency bank: {name}"
                    )));
                }
                banks.push((n, name));
            }
        }
        banks.sort_by_key(|(n, _)| *n);
        let mut total = 0;
        let index: Value =
            serde_json::from_slice(&read_file(&mut archive, "index.json", options, &mut total)?)
                .map_err(|source| Error::Json {
                    file: "index.json".into(),
                    source,
                })?;
        if index.get("format").and_then(Value::as_u64) != Some(3) {
            return Err(Error::InvalidArchive(
                "frequency dictionary requires format 3".into(),
            ));
        }
        let source_mode = index
            .get("frequencyMode")
            .map(|v| serde_json::from_value(v.clone()))
            .transpose()
            .map_err(|_| Error::InvalidArchive("invalid frequencyMode".into()))?;
        let mode = mode.or(source_mode).ok_or_else(|| {
            Error::InvalidArchive(
                "frequencyMode is absent; specify Rank or Occurrence explicitly".into(),
            )
        })?;
        let string = |name| {
            index
                .get(name)
                .and_then(Value::as_str)
                .map(str::to_owned)
                .ok_or_else(|| Error::InvalidArchive(format!("missing frequency {name}")))
        };
        let mut result = Self {
            info: FrequencyInfo {
                title: string("title")?,
                revision: string("revision")?,
                source_sha256: format!("{:x}", hash.finalize()),
                mode,
                entries: 0,
                rows: 0,
                index,
            },
            values: HashMap::new(),
        };
        for (_, name) in banks {
            let bytes = read_file(&mut archive, &name, options, &mut total)?;
            // Borrow row JSON from the bounded bank buffer instead of copying the bank again.
            let rows: Vec<&RawValue> =
                serde_json::from_slice(&bytes).map_err(|source| Error::Json {
                    file: name.clone(),
                    source,
                })?;
            for raw in rows {
                options.cancellation.check()?;
                if result.info.rows >= options.limits.max_entries {
                    return Err(Error::LimitExceeded {
                        what: "frequency rows",
                        limit: options.limits.max_entries,
                    });
                }
                if raw.get().len() > options.limits.max_row_bytes {
                    return Err(Error::LimitExceeded {
                        what: "frequency row bytes",
                        limit: options.limits.max_row_bytes as u64,
                    });
                }
                result.info.rows += 1;
                let (term, kind, data): (String, String, Value) =
                    serde_json::from_str(raw.get()).map_err(|source| Error::Json {
                        file: name.clone(),
                        source,
                    })?;
                if kind != "freq" {
                    continue;
                }
                if term.is_empty() {
                    return Err(Error::InvalidArchive("empty frequency term".into()));
                }
                let (reading, value) = if let Some(object) =
                    data.as_object().filter(|o| o.contains_key("reading"))
                {
                    let reading = object
                        .get("reading")
                        .and_then(Value::as_str)
                        .filter(|r| !r.is_empty())
                        .ok_or_else(|| Error::InvalidArchive("invalid frequency reading".into()))?;
                    (
                        reading,
                        object.get("frequency").ok_or_else(|| {
                            Error::InvalidArchive("missing reading frequency".into())
                        })?,
                    )
                } else {
                    ("", &data)
                };
                let number = value.get("value").unwrap_or(value);
                let number = number.as_i64().or_else(|| number.as_str().and_then(|s| s.parse().ok()))
                    .filter(|&n| n >= 0 && (mode != FrequencyMode::Rank || n > 0))
                    .ok_or_else(|| Error::InvalidArchive("frequency must be a nonnegative integer (positive for ranks) within i64".into()))?;
                result.insert(term, reading, number);
            }
        }
        if result.info.entries == 0 {
            return Err(Error::InvalidArchive(
                "frequency dictionary has no numeric frequency entries".into(),
            ));
        }
        options.cancellation.check()?;
        Ok(result)
    }

    /// Build the same immutable prior from installed metadata, without retaining the source ZIP.
    /// Display-only frequencies and unusable numeric values do not become ranking keys.
    pub(crate) fn from_installed(
        root: &Path,
        info: &DictionaryInfo,
        metadata: &Metadata,
    ) -> Result<Option<Self>, Error> {
        let mode = match info.frequency_mode.as_deref() {
            Some("rank-based") => FrequencyMode::Rank,
            Some("occurrence-based") => FrequencyMode::Occurrence,
            _ => return Ok(None),
        };
        let mut result = Self {
            info: FrequencyInfo {
                title: info.title.clone(),
                revision: info.revision.clone(),
                source_sha256: info.source_sha256.clone(),
                mode,
                entries: 0,
                rows: info.meta_count,
                index: serde_json::from_str(metadata.raw_json().get())
                    .map_err(|e| Error::InvalidStore(e.to_string()))?,
            },
            values: HashMap::new(),
        };
        crate::storage::sqlite::visit_frequency_rows(root, &info.snapshot_id, |term, data| {
            let data: Value =
                serde_json::from_str(data).map_err(|e| Error::InvalidStore(e.to_string()))?;
            let (reading, value) =
                if let Some(object) = data.as_object().filter(|o| o.contains_key("reading")) {
                    let Some(reading) = object
                        .get("reading")
                        .and_then(Value::as_str)
                        .filter(|r| !r.is_empty())
                    else {
                        return Ok(());
                    };
                    let Some(value) = object.get("frequency") else {
                        return Ok(());
                    };
                    (reading, value)
                } else {
                    ("", &data)
                };
            let number = value.get("value").unwrap_or(value);
            if let Some(number) = number
                .as_i64()
                .or_else(|| number.as_str().and_then(|s| s.parse().ok()))
                .filter(|&n| n >= 0 && (mode != FrequencyMode::Rank || n > 0))
            {
                result.insert(term.to_owned(), reading, number);
            }
            Ok(())
        })?;
        Ok((result.info.entries > 0).then_some(result))
    }

    fn insert(&mut self, term: String, reading: &str, number: i64) {
        let order_key = if self.info.mode == FrequencyMode::Rank {
            number
        } else {
            -number
        };
        let readings = self.values.entry(term).or_default();
        let key = normalize_reading(reading).into_owned();
        readings
            .entry(key)
            .and_modify(|old| *old = (*old).min(order_key))
            .or_insert_with(|| {
                self.info.entries += 1;
                order_key
            });
    }

    pub fn info(&self) -> &FrequencyInfo {
        &self.info
    }

    /// Smaller keys are more common; absence is never interpreted as a zero count.
    pub fn order_key(&self, term: &str, reading: &str) -> Option<i64> {
        let values = self.values.get(term)?;
        values
            .get(normalize_reading(reading).as_ref())
            .or_else(|| values.get(""))
            .copied()
    }
}

fn normalize_reading(reading: &str) -> Cow<'_, str> {
    if !reading
        .chars()
        .any(|c| ('\u{30a1}'..='\u{30f6}').contains(&c))
    {
        return Cow::Borrowed(reading);
    }
    Cow::Owned(
        reading
            .chars()
            .map(|c| {
                if ('\u{30a1}'..='\u{30f6}').contains(&c) {
                    char::from_u32(c as u32 - 0x60).unwrap_or(c)
                } else {
                    c
                }
            })
            .collect(),
    )
}
