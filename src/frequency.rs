//! Independently loaded, immutable term/reading frequency priors.

use crate::{DictionaryInfo, DictionaryMetadata, Error};
#[cfg(feature = "import")]
use crate::{ImportOptions, import::yomitan::read_file, storage::validate_path};
use serde::{Deserialize, Serialize};
use serde_json::Value;
#[cfg(feature = "import")]
use serde_json::value::RawValue;
#[cfg(feature = "import")]
use sha2::{Digest, Sha256};
#[cfg(feature = "import")]
use std::{
    collections::HashSet,
    fs::File,
    io::{Read, Seek},
    path::Path,
};
#[cfg(feature = "import")]
use zip::ZipArchive;

/// Direction used to interpret numeric values in a Yomitan frequency dictionary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum FrequencyMode {
    /// Smaller positive numbers indicate more common terms (`"rank-based"`).
    #[serde(rename = "rank-based")]
    Rank,
    /// Larger nonnegative counts indicate more common terms (`"occurrence-based"`).
    #[serde(rename = "occurrence-based")]
    Occurrence,
}

/// Metadata and summary counts for a loaded [`FrequencyDictionary`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct FrequencyInfo {
    /// Dictionary title from `index.json`.
    pub title: String,
    /// Dictionary revision string from `index.json`.
    pub revision: String,
    /// Lowercase hex SHA-256 digest of the source ZIP archive.
    pub source_sha256: String,
    /// Effective ordering direction used to build ranking keys.
    pub mode: FrequencyMode,
    /// Number of deduplicated `(term, reading)` entries in the index.
    pub entries: usize,
    /// Total metadata rows scanned from the source banks or installed dictionary.
    pub rows: u64,
    /// Preserves attribution and all other source index fields.
    pub index: Value,
}

#[derive(Debug, Clone, Copy)]
struct FreqEntry {
    offset: u32,
    term_len: u16,
    reading_len: u16,
    order_key: i64,
}

impl FreqEntry {
    fn term<'a>(&self, arena: &'a str) -> &'a str {
        let start = self.offset as usize;
        &arena[start..start + self.term_len as usize]
    }

    fn reading<'a>(&self, arena: &'a str) -> &'a str {
        let start = self.offset as usize + self.term_len as usize;
        &arena[start..start + self.reading_len as usize]
    }
}

#[derive(Default)]
pub(crate) struct FrequencyBuilder {
    raw_arena: String,
    raw_entries: Vec<FreqEntry>,
}

const FREQ_INDEX_MAGIC: [u8; 4] = *b"JPFI";

impl FrequencyBuilder {
    pub(crate) fn insert_raw(
        &mut self,
        term: &str,
        reading: &str,
        number: i64,
    ) -> Result<(), &'static str> {
        let reading = crate::language::kana::to_hiragana(reading);
        let (Ok(term_len), Ok(reading_len)) =
            (u16::try_from(term.len()), u16::try_from(reading.len()))
        else {
            return Err("frequency term or reading exceeds 65535 bytes");
        };
        let offset = u32::try_from(self.raw_arena.len())
            .ok()
            .filter(|_| {
                self.raw_arena
                    .len()
                    .saturating_add(term.len())
                    .saturating_add(reading.len())
                    <= u32::MAX as usize
            })
            .ok_or("frequency string arena exceeds 4 GiB")?;
        self.raw_arena.push_str(term);
        self.raw_arena.push_str(&reading);
        self.raw_entries.push(FreqEntry {
            offset,
            term_len,
            reading_len,
            order_key: number,
        });
        Ok(())
    }

    fn sort_and_compact(mut self, mode: FrequencyMode) -> (String, Vec<FreqEntry>) {
        if mode == FrequencyMode::Rank {
            self.raw_entries.retain(|e| e.order_key > 0);
        } else {
            for entry in &mut self.raw_entries {
                entry.order_key = -entry.order_key;
            }
        }
        let raw_arena = self.raw_arena;
        self.raw_entries.sort_unstable_by(|a, b| {
            a.term(&raw_arena)
                .cmp(b.term(&raw_arena))
                .then_with(|| a.reading(&raw_arena).cmp(b.reading(&raw_arena)))
                .then_with(|| a.order_key.cmp(&b.order_key))
        });
        self.raw_entries.dedup_by(|dup, keep| {
            dup.term(&raw_arena) == keep.term(&raw_arena)
                && dup.reading(&raw_arena) == keep.reading(&raw_arena)
        });
        let total_bytes: usize = self
            .raw_entries
            .iter()
            .map(|e| e.term_len as usize + e.reading_len as usize)
            .sum();
        let mut arena = String::with_capacity(total_bytes);
        let mut entries = Vec::with_capacity(self.raw_entries.len());
        for entry in self.raw_entries {
            let term = entry.term(&raw_arena);
            let reading = entry.reading(&raw_arena);
            let offset = arena.len() as u32;
            arena.push_str(term);
            arena.push_str(reading);
            entries.push(FreqEntry {
                offset,
                term_len: entry.term_len,
                reading_len: entry.reading_len,
                order_key: entry.order_key,
            });
        }
        (arena, entries)
    }

    #[cfg(feature = "import")]
    pub(crate) fn encode(self, mode: FrequencyMode) -> Vec<u8> {
        if self.raw_entries.is_empty() {
            return Vec::new();
        }
        let (arena, entries) = self.sort_and_compact(mode);
        if entries.is_empty() {
            return Vec::new();
        }
        let mut out = Vec::with_capacity(12 + arena.len() + entries.len() * 12);
        out.extend_from_slice(&FREQ_INDEX_MAGIC);
        out.extend_from_slice(&(entries.len() as u32).to_le_bytes());
        out.extend_from_slice(&(arena.len() as u32).to_le_bytes());
        out.extend_from_slice(arena.as_bytes());
        for entry in entries {
            out.extend_from_slice(&entry.term_len.to_le_bytes());
            out.extend_from_slice(&entry.reading_len.to_le_bytes());
            out.extend_from_slice(&entry.order_key.to_le_bytes());
        }
        out
    }

    fn finish(self, mut info: FrequencyInfo) -> FrequencyDictionary {
        let (arena, entries) = self.sort_and_compact(info.mode);
        info.entries = entries.len();
        FrequencyDictionary {
            info,
            arena: arena.into_boxed_str(),
            entries: entries.into_boxed_slice(),
        }
    }
}

/// Immutable in-memory term and reading frequency index used to rank lookup hits.
#[derive(Debug)]
pub struct FrequencyDictionary {
    info: FrequencyInfo,
    arena: Box<str>,
    entries: Box<[FreqEntry]>,
}

impl FrequencyDictionary {
    /// Load a Yomitan v3 frequency ZIP without installing it as a term dictionary. An explicit `mode` overrides the
    /// declared `frequencyMode`.
    ///
    /// Returns `Ok(None)` when neither gives a direction: the archive is valid, but its numbers cannot rank.
    #[cfg(feature = "import")]
    pub fn open(
        path: impl AsRef<Path>,
        mode: Option<FrequencyMode>,
    ) -> Result<Option<Self>, Error> {
        Self::read_yomitan(path.as_ref(), mode, &Self::archive_options())
    }

    /// Limits of a standalone frequency ZIP, tighter than those of a term-dictionary import.
    #[cfg(feature = "import")]
    fn archive_options() -> ImportOptions {
        let mut options = ImportOptions::default();
        options.limits.max_file_bytes = 128 * 1024 * 1024;
        options.limits.max_total_bytes = 256 * 1024 * 1024;
        options
    }

    /// SHA-256 of the file bytes, the same digest the importer stores as `source_sha256`.
    /// `None` when the file exceeds the standalone ZIP limit, so the caller takes the path that reports it.
    #[cfg(feature = "import")]
    pub(crate) fn archive_sha256(path: &Path) -> Result<Option<String>, Error> {
        let mut file = File::open(path)?;
        if file.metadata()?.len() > Self::archive_options().limits.max_total_bytes {
            return Ok(None);
        }
        let mut hash = Sha256::new();
        let mut buffer = [0; 64 * 1024];
        loop {
            let n = file.read(&mut buffer)?;
            if n == 0 {
                break;
            }
            hash.update(&buffer[..n]);
        }
        Ok(Some(crate::catalog::hex_digest(&hash.finalize())))
    }

    #[cfg(feature = "import")]
    fn read_yomitan(
        path: &Path,
        mode: Option<FrequencyMode>,
        options: &ImportOptions,
    ) -> Result<Option<Self>, Error> {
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
        let mut archive = ZipArchive::new(file).map_err(Error::zip)?;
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
            let entry = archive.by_index(i).map_err(Error::zip)?;
            let name = entry.name().map_err(Error::zip)?.into_owned();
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
        // `version` is the old synonym of `format`; `format` wins when both are present.
        // A null field counts as absent, as in `DictionaryMetadata`, so `{"format": null, "version": 3}` is format 3.
        let field = |name| index.get(name).filter(|value| !value.is_null());
        let format = field("format").or_else(|| field("version"));
        if format.and_then(Value::as_u64) != Some(3) {
            return Err(Error::InvalidArchive(
                "frequency dictionary requires format 3".into(),
            ));
        }
        // An explicit direction replaces the declared one, so a malformed declaration only matters without it.
        let source_mode: Option<FrequencyMode> = match index.get("frequencyMode") {
            None => None,
            Some(value) => match serde_json::from_value(value.clone()) {
                Ok(declared) => Some(declared),
                Err(_) if mode.is_some() => None,
                Err(_) => return Err(Error::InvalidArchive("invalid frequencyMode".into())),
            },
        };
        let Some(mode) = mode.or(source_mode) else {
            return Ok(None);
        };
        let string = |name| {
            index
                .get(name)
                .and_then(Value::as_str)
                .map(str::to_owned)
                .ok_or_else(|| Error::InvalidArchive(format!("missing frequency {name}")))
        };
        let mut info = FrequencyInfo {
            title: string("title")?,
            revision: string("revision")?,
            source_sha256: crate::catalog::hex_digest(&hash.finalize()),
            mode,
            entries: 0,
            rows: 0,
            index,
        };
        let mut builder = FrequencyBuilder::default();
        for (_, name) in banks {
            let bytes = read_file(&mut archive, &name, options, &mut total)?;
            // Borrow row JSON from the bounded bank buffer instead of copying the bank again.
            let rows: Vec<&RawValue> =
                serde_json::from_slice(&bytes).map_err(|source| Error::Json {
                    file: name.clone(),
                    source,
                })?;
            for raw in rows {
                if info.rows <= 64 || info.rows.is_multiple_of(256) {
                    options.cancellation.check()?;
                }
                if info.rows >= options.limits.max_meta_rows {
                    return Err(Error::LimitExceeded {
                        what: "metadata rows",
                        limit: options.limits.max_meta_rows,
                    });
                }
                if info.rows >= options.limits.max_entries {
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
                info.rows += 1;
                let (term, kind, data): (
                    std::borrow::Cow<'_, str>,
                    std::borrow::Cow<'_, str>,
                    &RawValue,
                ) = serde_json::from_str(raw.get()).map_err(|source| Error::Json {
                    file: name.clone(),
                    source,
                })?;
                if kind != "freq" {
                    continue;
                }
                if term.is_empty() {
                    return Err(Error::InvalidArchive("empty frequency term".into()));
                }
                let (reading, number) = crate::meta::parse_frequency_prior(data.get())
                    .map_err(|msg| Error::InvalidArchive(msg.into()))?;
                // Zero is a malformed rank only where the source declares ranks. Under an overriding Rank it is a
                // count that cannot rank and is dropped, as in the installed path.
                if number < 0 || (source_mode == Some(FrequencyMode::Rank) && number == 0) {
                    return Err(Error::InvalidArchive(
                        "frequency must be a nonnegative integer (positive for ranks) within i64"
                            .into(),
                    ));
                }
                builder
                    .insert_raw(&term, &reading, number)
                    .map_err(|msg| Error::InvalidArchive(msg.into()))?;
            }
        }
        let result = builder.finish(info);
        if result.info.entries == 0 {
            return Err(Error::InvalidArchive(
                "frequency dictionary has no numeric frequency entries".into(),
            ));
        }
        options.cancellation.check()?;
        Ok(Some(result))
    }

    /// Build the same immutable prior from installed metadata, without retaining the source ZIP.
    /// Display-only frequencies and unusable numeric values do not become ranking keys.
    pub(crate) fn from_installed(
        location: &crate::storage::Location,
        info: &DictionaryInfo,
        metadata: &DictionaryMetadata,
        mode: FrequencyMode,
    ) -> Result<Option<Self>, Error> {
        let freq_info = FrequencyInfo {
            title: info.title.clone(),
            revision: info.revision.clone(),
            source_sha256: info.source_sha256.clone(),
            mode,
            entries: 0,
            rows: info.meta_count,
            index: serde_json::from_str(metadata.raw_json().get())
                .map_err(|e| Error::InvalidStore(e.to_string()))?,
        };
        // Cached keys use the declared direction. An explicit direction needs the original values when the source
        // declares a different mode or none at all.
        if info.frequency_mode == Some(mode) {
            let bytes = crate::storage::sqlite::read_frequency_index(location, &info.snapshot_id)?;
            return Self::from_bytes(freq_info, &bytes);
        }
        let mut builder = FrequencyBuilder::default();
        crate::storage::sqlite::visit_frequency_rows(location, &info.snapshot_id, |term, data| {
            if let Ok((reading, number)) = crate::meta::parse_frequency_prior(data)
                && number >= 0
                && (mode != FrequencyMode::Rank || number > 0)
            {
                builder
                    .insert_raw(term, &reading, number)
                    .map_err(|msg| Error::InvalidStore(msg.into()))?;
            }
            Ok(())
        })?;
        let result = builder.finish(freq_info);
        Ok((result.info.entries > 0).then_some(result))
    }

    fn from_bytes(mut info: FrequencyInfo, bytes: &[u8]) -> Result<Option<Self>, Error> {
        if bytes.is_empty() {
            return Ok(None);
        }
        if bytes.len() < 12 || bytes[..4] != FREQ_INDEX_MAGIC {
            return Err(Error::InvalidStore("corrupt frequency index header".into()));
        }
        let count = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) as usize;
        let arena_len = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]) as usize;
        let expected_len = 12usize
            .checked_add(arena_len)
            .and_then(|n| n.checked_add(count.checked_mul(12)?))
            .ok_or_else(|| Error::InvalidStore("corrupt frequency index length".into()))?;
        if bytes.len() != expected_len {
            return Err(Error::InvalidStore("corrupt frequency index size".into()));
        }
        let arena = String::from_utf8(bytes[12..12 + arena_len].to_vec())
            .map_err(|e| Error::InvalidStore(e.to_string()))?
            .into_boxed_str();
        let mut entries = Vec::with_capacity(count);
        let mut offset = 0u32;
        let table = &bytes[12 + arena_len..];
        for chunk in table.as_chunks::<12>().0 {
            let term_len = u16::from_le_bytes([chunk[0], chunk[1]]);
            let reading_len = u16::from_le_bytes([chunk[2], chunk[3]]);
            let order_key = i64::from_le_bytes([
                chunk[4], chunk[5], chunk[6], chunk[7], chunk[8], chunk[9], chunk[10], chunk[11],
            ]);
            let start = offset as usize;
            let mid = start + term_len as usize;
            let end = mid + reading_len as usize;
            if end > arena.len() || !arena.is_char_boundary(mid) || !arena.is_char_boundary(end) {
                return Err(Error::InvalidStore(
                    "corrupt frequency entry boundaries".into(),
                ));
            }
            entries.push(FreqEntry {
                offset,
                term_len,
                reading_len,
                order_key,
            });
            offset = end as u32;
        }
        info.entries = entries.len();
        Ok((info.entries > 0).then_some(Self {
            info,
            arena,
            entries: entries.into_boxed_slice(),
        }))
    }

    /// Metadata and counts for this frequency dictionary.
    pub fn info(&self) -> &FrequencyInfo {
        &self.info
    }

    /// Smaller keys are more common; absence is never interpreted as a zero count.
    pub fn order_key(&self, term: &str, reading: &str) -> Option<i64> {
        let arena = &self.arena;
        let start = self
            .entries
            .partition_point(|entry| entry.term(arena) < term);
        let first = self.entries.get(start)?;
        if first.term(arena) != term {
            return None;
        }
        let fallback = (first.reading_len == 0).then_some(first.order_key);
        if reading.is_empty() {
            return fallback;
        }
        let reading = crate::language::kana::to_hiragana(reading);
        for entry in &self.entries[start..] {
            if entry.term(arena) != term {
                break;
            }
            if entry.reading(arena) == reading.as_ref() {
                return Some(entry.order_key);
            }
        }
        fallback
    }
}
#[cfg(all(test, feature = "import"))]
mod tests {
    use super::*;
    use serde_json::json;
    use std::assert_matches;
    use std::io::Write;
    use zip::{ZipWriter, write::SimpleFileOptions};

    /// A rank-based archive with `rows` frequency rows in one bank.
    fn archive(dir: &Path, rows: usize) -> std::path::PathBuf {
        let path = dir.join("frequency.zip");
        let mut zip = ZipWriter::new(File::create(&path).unwrap());
        let options = SimpleFileOptions::default();
        let index = json!({"title": "Fixture", "revision": "1", "format": 3, "frequencyMode": "rank-based"});
        zip.start_file("index.json", options).unwrap();
        zip.write_all(index.to_string().as_bytes()).unwrap();
        let bank: Vec<_> = (0..rows)
            .map(|i| json!([format!("語{i}"), "freq", i + 1]))
            .collect();
        zip.start_file("term_meta_bank_1.json", options).unwrap();
        zip.write_all(json!(bank).to_string().as_bytes()).unwrap();
        zip.finish().unwrap();
        path
    }

    /// The standalone loader obeys the cancellation token and every import budget; `open_yomitan` fixes its own limits,
    /// so this goes through the shared reader.
    #[test]
    fn loading_obeys_cancellation_and_resource_budgets() {
        let dir = tempfile::tempdir().unwrap();
        let path = archive(dir.path(), 3);
        let options = ImportOptions::default();
        options.cancellation.cancel();
        assert_matches!(
            FrequencyDictionary::read_yomitan(&path, None, &options),
            Err(Error::Cancelled)
        );
        for budget in 0..5 {
            let mut options = ImportOptions::default();
            match budget {
                0 => options.limits.max_entries = 1,
                1 => options.limits.max_row_bytes = 1,
                2 => options.limits.max_files = 1,
                3 => options.limits.max_file_bytes = 1,
                _ => options.limits.max_total_bytes = 1,
            }
            assert_matches!(
                FrequencyDictionary::read_yomitan(&path, None, &options),
                Err(Error::LimitExceeded { .. }),
                "budget {budget}"
            );
        }
    }

    /// The metadata row budget of the importer applies to a standalone frequency ZIP as well, and the archive at the
    /// limit is accepted.
    #[test]
    fn metadata_rows_are_bounded_like_in_the_importer() {
        let dir = tempfile::tempdir().unwrap();
        let path = archive(dir.path(), 3);
        let mut options = ImportOptions::default();
        options.limits.max_meta_rows = 2;
        assert_matches!(
            FrequencyDictionary::read_yomitan(&path, None, &options),
            Err(Error::LimitExceeded {
                what: "metadata rows",
                limit: 2
            })
        );
        options.limits.max_meta_rows = 3;
        assert!(
            FrequencyDictionary::read_yomitan(&path, None, &options)
                .unwrap()
                .is_some()
        );
    }
}
