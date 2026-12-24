use super::rows::BankRows;
use super::terms::{self, Bank, TermStage};
use super::workers::{self, BankWorkers, NoWorkers};
use crate::storage::validate_path;

use crate::{
    DictionaryKind, DictionaryMetadata, Error, ImportOptions, meta,
    model::{SourceLocation, TermEntry},
};
use serde::de::{self, Deserializer as _, SeqAccess, Visitor};
use serde_json::value::RawValue;
use std::{
    cell::Cell,
    collections::{HashMap, HashSet},
    fmt,
    io::{self, BufReader, Read, Seek},
};
use zip::ZipArchive;

/// `mode` of a `term_meta_bank` row that this reader interprets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MetaMode {
    Freq,
    Pitch,
    Ipa,
}

impl MetaMode {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Freq => "freq",
            Self::Pitch => "pitch",
            Self::Ipa => "ipa",
        }
    }
}

pub(crate) enum ArchiveItem<'a, T> {
    /// A term row after its [`TermStage`].
    Entry(T),
    Meta {
        term: String,
        /// Empty when the row applies to every reading of the term.
        reading: String,
        mode: MetaMode,
        /// Original JSON of the third row element.
        data: &'a str,
        /// Optional numeric frequency candidate `(reading, number)` when `mode == MetaMode::Freq`.
        freq_prior: Option<(std::borrow::Cow<'a, str>, i64)>,
    },
    Tag {
        name: String,
        category: String,
        order: i64,
        notes: String,
        score: i64,
    },
    Resource {
        path: String,
        bytes: Vec<u8>,
    },
    /// How far the visit has read, in uncompressed bytes of the archive's files. `total` is fixed for the visit and
    /// known from the central directory before the first row. `checkpoint` marks the points a host should report at
    /// whatever its row cadence is: the start and the end of each file. The others come with every row.
    Bytes {
        processed: u64,
        total: u64,
        checkpoint: bool,
    },
}

pub(crate) struct ArchiveSummary {
    pub metadata: DictionaryMetadata,
    pub entries: u64,
    pub form_of: u64,
    pub resources: u64,
    pub uninterpreted_banks: Vec<String>,
    pub meta_rows: u64,
    pub kinds: Vec<DictionaryKind>,
}

pub(crate) fn read_archive(
    reader: impl Read + Seek,
    mut accept: impl FnMut(SourceLocation, TermEntry) -> Result<(), Error>,
) -> Result<DictionaryMetadata, Error> {
    let mut archive = ZipArchive::new(reader).map_err(Error::zip)?;
    Ok(workers::run(visit_archive(
        &mut archive,
        &ImportOptions::default(),
        &terms::Records,
        Preparation::<NoWorkers>::Inline,
        |item| {
            if let ArchiveItem::Entry((location, record)) = item {
                accept(location, record)?;
            }
            Ok(())
        },
    ))?
    .metadata)
}

/// Who takes the term rows through their stage.
pub(crate) enum Preparation<'a, W> {
    /// The calling thread.
    Inline,
    /// As many threads as suit the archive and the machine.
    Threads,
    /// `workers`, given the compression dictionary, unless the archive is too small for them.
    Workers {
        workers: &'a W,
        dictionary: &'a [u8],
    },
}

/// Reads each file once, checks actual decoded bytes, and emits bounded records/files. Term rows go through `stage` as
/// `preparation` says; `accept` runs on the calling thread. Only workers make the future wait.
pub(crate) async fn visit_archive<R: Read + Seek, S: TermStage, W: BankWorkers>(
    archive: &mut ZipArchive<R>,
    options: &ImportOptions,
    stage: &S,
    preparation: Preparation<'_, W>,
    mut accept: impl FnMut(ArchiveItem<'_, S::Row<'_>>) -> Result<(), Error>,
) -> Result<ArchiveSummary, Error> {
    options.cancellation.check()?;
    if archive.len() > options.limits.max_files {
        return Err(Error::LimitExceeded {
            what: "ZIP files",
            limit: options.limits.max_files as u64,
        });
    }
    let mut seen = HashSet::new();
    let mut names = Vec::new();
    // Declared sizes of the central directory: known before any file is read, so that the total is exact up front.
    let mut sizes = HashMap::new();
    for index in 0..archive.len() {
        options.cancellation.check()?;
        let file = archive.by_index(index).map_err(Error::zip)?;
        let name = file.name().map_err(Error::zip)?.into_owned();
        validate_path(name.trim_end_matches('/'))?;
        if !seen.insert(name.trim_end_matches('/').to_owned()) {
            return Err(Error::InvalidArchive(format!("duplicate path: {name}")));
        }
        if file
            .unix_mode()
            .is_some_and(|mode| mode & 0o170000 == 0o120000)
        {
            return Err(Error::InvalidArchive(format!("symlink: {name}")));
        }
        if !file.is_dir() {
            sizes.insert(name.clone(), file.size());
            names.push(name);
        }
    }
    let mut total = 0;
    let metadata = read_index_counted(archive, options, &mut total)?;
    let size_of = |name: &str| sizes.get(name).copied().unwrap_or(0);

    let mut banks = Vec::new();
    let mut meta_banks = Vec::new();
    let mut tag_banks = Vec::new();
    let mut resources = Vec::new();
    let mut has_kanji = false;
    for name in names {
        if name == "index.json" {
            continue;
        }
        if let Some(number) = bank_number(&name, "term_bank_")? {
            banks.push((number, name));
        } else if let Some(number) = bank_number(&name, "term_meta_bank_")? {
            meta_banks.push((number, name));
        } else if let Some(number) = bank_number(&name, "tag_bank_")? {
            // Tags are also kept verbatim as a resource: the source stays recoverable and the
            // resource counts of earlier installations keep their meaning.
            tag_banks.push((number, name.clone()));
            resources.push(name);
        } else {
            has_kanji |= bank_number(&name, "kanji_bank_")?.is_some();
            resources.push(name);
        }
    }
    banks.sort();
    meta_banks.sort();
    tag_banks.sort();
    resources.sort();
    if banks.is_empty() && meta_banks.is_empty() && !has_kanji {
        return Err(Error::MissingTermBanks);
    }
    // Every file below is read once, a tag bank twice: as a bank and as a resource.
    let total_bytes = [&banks, &meta_banks, &tag_banks]
        .into_iter()
        .flatten()
        .map(|(_, name)| size_of(name))
        .chain(resources.iter().map(|name| size_of(name)))
        .fold(size_of("index.json"), u64::saturating_add);
    let mut processed_bytes = size_of("index.json");
    accept(ArchiveItem::Bytes {
        processed: processed_bytes,
        total: total_bytes,
        checkpoint: true,
    })?;
    let mut entries: u64 = 0;
    let mut form_of: u64 = 0;
    let banks: Vec<Bank> = banks
        .into_iter()
        .map(|(number, name)| Bank {
            number,
            size: size_of(&name),
            name,
        })
        .collect();
    let accept_term = |bank: &Bank, row: Option<terms::TermRow<S::Row<'_>>>| {
        let Some(row) = row else {
            processed_bytes = processed_bytes.saturating_add(bank.size);
            return accept(ArchiveItem::Bytes {
                processed: processed_bytes,
                total: total_bytes,
                checkpoint: true,
            });
        };
        if entries >= options.limits.max_entries {
            return Err(Error::LimitExceeded {
                what: "entries",
                limit: options.limits.max_entries,
            });
        }
        entries += 1;
        form_of += row.form_of;
        accept(ArchiveItem::Bytes {
            processed: processed_bytes.saturating_add(row.position),
            total: total_bytes,
            checkpoint: false,
        })?;
        accept(ArchiveItem::Entry(row.row))
    };
    let (threads, workers) = match preparation {
        Preparation::Inline => (1, None),
        Preparation::Threads => (terms::thread_count(&banks), None),
        Preparation::Workers {
            workers,
            dictionary,
        } if terms::worth_sharing(&banks) => (1, Some((workers, workers.start(dictionary)))),
        Preparation::Workers { .. } => (1, None),
    };
    match workers {
        Some((workers, capacity)) if capacity > 0 => {
            terms::visit_workers(
                archive,
                options,
                &banks,
                workers,
                capacity,
                stage,
                &mut total,
                accept_term,
            )
            .await?;
        }
        _ => terms::visit(
            archive,
            options,
            &banks,
            threads,
            stage,
            &mut total,
            accept_term,
        )?,
    }
    let mut counts = [0u64; 3];
    let mut meta_rows: u64 = 0;
    for (_, name) in meta_banks {
        let size = size_of(&name);
        let span = ByteSpan {
            start: processed_bytes,
            size,
            total: total_bytes,
        };
        stream_meta_bank(
            archive,
            &name,
            options,
            &mut total,
            &mut meta_rows,
            span,
            |item| {
                if let ArchiveItem::Meta { mode, .. } = &item {
                    counts[*mode as usize] += 1;
                }
                accept(item)
            },
        )?;
        processed_bytes = processed_bytes.saturating_add(size);
        accept(ArchiveItem::Bytes {
            processed: processed_bytes,
            total: total_bytes,
            checkpoint: true,
        })?;
    }
    for (_, name) in tag_banks {
        let bytes = read_file(archive, &name, options, &mut total)?;
        for item in parse_tags(&name, &bytes)? {
            options.cancellation.check()?;
            accept(item)?;
        }
        processed_bytes = processed_bytes.saturating_add(size_of(&name));
        accept(ArchiveItem::Bytes {
            processed: processed_bytes,
            total: total_bytes,
            checkpoint: true,
        })?;
    }
    let mut uninterpreted_banks = Vec::new();
    let resource_count = resources.len() as u64;
    for path in resources {
        if path.ends_with(".json") && path.contains("_bank_") {
            uninterpreted_banks.push(path.clone());
        }
        let size = size_of(&path);
        let bytes = read_file(archive, &path, options, &mut total)?;
        accept(ArchiveItem::Resource { path, bytes })?;
        processed_bytes = processed_bytes.saturating_add(size);
        accept(ArchiveItem::Bytes {
            processed: processed_bytes,
            total: total_bytes,
            checkpoint: true,
        })?;
    }
    options.cancellation.check()?;
    let mut kinds = Vec::new();
    for (present, kind) in [
        (entries > 0, DictionaryKind::Terms),
        (
            counts[MetaMode::Freq as usize] > 0,
            DictionaryKind::Frequency,
        ),
        (counts[MetaMode::Pitch as usize] > 0, DictionaryKind::Pitch),
        (counts[MetaMode::Ipa as usize] > 0, DictionaryKind::Ipa),
        (has_kanji, DictionaryKind::Kanji),
    ] {
        if present {
            kinds.push(kind);
        }
    }
    Ok(ArchiveSummary {
        metadata,
        entries,
        form_of,
        resources: resource_count,
        uninterpreted_banks,
        meta_rows: counts.iter().sum(),
        kinds,
    })
}

/// Encoded bodies of the first `limit` term rows, used to train the compression dictionary.
pub(crate) fn sample_bodies<R: Read + Seek>(
    archive: &mut ZipArchive<R>,
    options: &ImportOptions,
    limit: usize,
) -> Result<Vec<Vec<u8>>, Error> {
    let mut banks = Vec::new();
    for index in 0..archive.len() {
        let name = archive
            .by_index(index)
            .map_err(Error::zip)?
            .name()
            .map_err(Error::zip)?
            .into_owned();
        if let Some(number) = bank_number(&name, "term_bank_")? {
            banks.push((number, name));
        }
    }
    banks.sort();
    let mut samples = Vec::new();
    let mut total = 0;
    for (_, name) in banks {
        if samples.len() >= limit {
            break;
        }
        let bytes = read_file(archive, &name, options, &mut total)?;
        let mut rows = BankRows::new(&bytes);
        for _ in 0..limit - samples.len() {
            let Some(row) = rows.next().map_err(|source| Error::Json {
                file: name.clone(),
                source,
            })?
            else {
                break;
            };
            if row.byte_len() > options.limits.max_row_bytes {
                continue;
            }
            // The import itself reports a row that does not parse.
            if let Ok(record) = row.into_record() {
                let mut body = Vec::new();
                crate::storage::body::encode(&record, &mut body);
                samples.push(body);
            }
        }
    }
    Ok(samples)
}

/// Counts decoded bytes against the archive limit; the flag tells a limit stop from a broken file.
struct CountingReader<'a, R> {
    inner: R,
    total: &'a Cell<u64>,
    limit: u64,
    exceeded: &'a Cell<bool>,
}

impl<R: Read> Read for CountingReader<'_, R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let count = self.inner.read(buffer)?;
        self.total.set(self.total.get() + count as u64);
        if self.total.get() > self.limit {
            self.exceeded.set(true);
            return Err(io::Error::other("decoded byte limit exceeded"));
        }
        Ok(count)
    }
}

/// Calls `each(row, raw)` for every element of a top-level JSON array without holding the array.
struct RowVisitor<'a, F> {
    each: F,
    failure: &'a mut Option<Error>,
}

impl<'de, F: FnMut(usize, Box<RawValue>) -> Result<(), Error>> Visitor<'de> for RowVisitor<'_, F> {
    type Value = ();

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("an array of rows")
    }

    fn visit_seq<A: SeqAccess<'de>>(mut self, mut seq: A) -> Result<(), A::Error> {
        let mut row = 0;
        while let Some(raw) = seq.next_element::<Box<RawValue>>()? {
            row += 1;
            if let Err(error) = (self.each)(row, raw) {
                *self.failure = Some(error);
                return Err(de::Error::custom("row rejected"));
            }
        }
        Ok(())
    }
}

/// Where a file lies among the bytes of the archive's visit.
#[derive(Clone, Copy)]
struct ByteSpan {
    /// Bytes read before the file.
    start: u64,
    /// Declared uncompressed size of the file.
    size: u64,
    /// Bytes of the whole visit.
    total: u64,
}

fn stream_meta_bank<R: Read + Seek, T>(
    archive: &mut ZipArchive<R>,
    name: &str,
    options: &ImportOptions,
    total: &mut u64,
    meta_rows: &mut u64,
    span: ByteSpan,
    mut accept: impl FnMut(ArchiveItem<'_, T>) -> Result<(), Error>,
) -> Result<(), Error> {
    options.cancellation.check()?;
    let exceeded = Cell::new(false);
    let counted = Cell::new(*total);
    let decoded_before = *total;
    let file = archive.by_name(name).map_err(Error::zip)?;
    let counting = CountingReader {
        inner: file,
        total: &counted,
        limit: options.limits.max_total_bytes,
        exceeded: &exceeded,
    };
    let mut failure = None;
    let mut deserializer = serde_json::Deserializer::from_reader(BufReader::new(counting));
    let visitor = RowVisitor {
        each: |row: usize, raw: Box<RawValue>| {
            if row <= 64 || row.is_multiple_of(256) {
                options.cancellation.check()?;
            }
            // Counted before parsing, as for term rows; rows of unknown modes count too.
            if *meta_rows >= options.limits.max_meta_rows {
                return Err(Error::LimitExceeded {
                    what: "metadata rows",
                    limit: options.limits.max_meta_rows,
                });
            }
            *meta_rows += 1;
            if raw.get().len() > options.limits.max_row_bytes {
                return Err(Error::LimitExceeded {
                    what: "row bytes",
                    limit: options.limits.max_row_bytes as u64,
                });
            }
            // What the decoder has taken so far; the buffer reads a little ahead, which a declared size caps.
            let read = (counted.get() - decoded_before).min(span.size);
            accept(ArchiveItem::Bytes {
                processed: span.start.saturating_add(read),
                total: span.total,
                checkpoint: false,
            })?;
            if let Some(item) = meta_item(name, row, &raw)? {
                accept(item)?;
            }
            Ok(())
        },
        failure: &mut failure,
    };
    let outcome = deserializer
        .deserialize_seq(visitor)
        .and_then(|()| deserializer.end());
    if let Some(error) = failure {
        return Err(error);
    }
    if exceeded.get() {
        return Err(Error::LimitExceeded {
            what: "decoded bytes",
            limit: options.limits.max_total_bytes,
        });
    }
    outcome.map_err(|source| Error::Json {
        file: name.to_owned(),
        source,
    })?;
    *total = counted.get();
    Ok(())
}

/// Turns one `[term, mode, data]` row into an item; unknown modes are skipped.
fn meta_item<'a, T>(
    file: &str,
    row: usize,
    raw: &'a RawValue,
) -> Result<Option<ArchiveItem<'a, T>>, Error> {
    let invalid = |message: String| Error::InvalidMeta {
        file: file.to_owned(),
        row,
        message,
    };
    let (term, mode, data): (String, std::borrow::Cow<'a, str>, &'a RawValue) =
        serde_json::from_str(raw.get()).map_err(|error| invalid(error.to_string()))?;
    let (mode, reading, freq_prior) = match mode.as_ref() {
        "freq" => {
            let (reading, prior) = meta::parse_frequency_for_import(data).map_err(invalid)?;
            (MetaMode::Freq, reading, prior)
        }
        "pitch" => {
            let reading = meta::validate_pitch_reading(data).map_err(invalid)?;
            (MetaMode::Pitch, reading, None)
        }
        "ipa" => (MetaMode::Ipa, meta::parse_ipa_reading(data), None),
        _ => return Ok(None),
    };
    if term.is_empty() {
        return Err(invalid("metadata term is empty".into()));
    }
    Ok(Some(ArchiveItem::Meta {
        term,
        reading,
        mode,
        data: data.get(),
        freq_prior,
    }))
}

/// `tag_bank` rows are `[name, category, order, notes, score]`; trailing parts may be missing.
fn parse_tags<T>(file: &str, bytes: &[u8]) -> Result<Vec<ArchiveItem<'static, T>>, Error> {
    let rows: Vec<Vec<serde_json::Value>> =
        serde_json::from_slice(bytes).map_err(|source| Error::Json {
            file: file.to_owned(),
            source,
        })?;
    rows.into_iter()
        .enumerate()
        .map(|(index, row)| {
            let name = row
                .first()
                .and_then(serde_json::Value::as_str)
                .ok_or_else(|| Error::InvalidMeta {
                    file: file.to_owned(),
                    row: index + 1,
                    message: "tag row has no name".into(),
                })?;
            let text = |position: usize| {
                row.get(position)
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or_default()
                    .to_owned()
            };
            let number = |position: usize| {
                row.get(position)
                    .and_then(serde_json::Value::as_i64)
                    .unwrap_or(0)
            };
            Ok(ArchiveItem::Tag {
                name: name.to_owned(),
                category: text(1),
                order: number(2),
                notes: text(3),
                score: number(4),
            })
        })
        .collect()
}

fn bank_number(name: &str, prefix: &str) -> Result<Option<u64>, Error> {
    let Some(suffix) = name
        .strip_prefix(prefix)
        .and_then(|s| s.strip_suffix(".json"))
    else {
        return Ok(None);
    };
    if suffix.is_empty() || !suffix.bytes().all(|byte| byte.is_ascii_digit()) {
        return Ok(None);
    }
    let number = suffix
        .parse::<u64>()
        .map_err(|_| Error::InvalidArchive(format!("bank number overflow: {name}")))?;
    if number == 0 || number.to_string() != suffix {
        return Err(Error::InvalidArchive(format!(
            "noncanonical bank name: {name}"
        )));
    }
    Ok(Some(number))
}

/// Only `index.json` of the archive, for checks that must not wait for the banks.
pub(crate) fn read_index<R: Read + Seek>(
    archive: &mut ZipArchive<R>,
    options: &ImportOptions,
) -> Result<DictionaryMetadata, Error> {
    read_index_counted(archive, options, &mut 0)
}

fn read_index_counted<R: Read + Seek>(
    archive: &mut ZipArchive<R>,
    options: &ImportOptions,
    total: &mut u64,
) -> Result<DictionaryMetadata, Error> {
    let bytes = read_file(archive, "index.json", options, total)?;
    let metadata: DictionaryMetadata =
        serde_json::from_slice(&bytes).map_err(|source| Error::Json {
            file: "index.json".into(),
            source,
        })?;
    if metadata.format() != 3 {
        return Err(Error::UnsupportedFormat(metadata.format()));
    }
    Ok(metadata)
}

pub(crate) fn read_file<R: Read + Seek>(
    archive: &mut ZipArchive<R>,
    name: &str,
    options: &ImportOptions,
    total: &mut u64,
) -> Result<Vec<u8>, Error> {
    options.cancellation.check()?;
    let mut file = archive.by_name(name).map_err(Error::zip)?;
    if file.size() > options.limits.max_file_bytes {
        return Err(Error::LimitExceeded {
            what: "file bytes",
            limit: options.limits.max_file_bytes,
        });
    }
    let mut bytes = Vec::new();
    let mut buffer = [0; 64 * 1024];
    loop {
        options.cancellation.check()?;
        let count = file.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        if bytes.len() as u64 + count as u64 > options.limits.max_file_bytes {
            return Err(Error::LimitExceeded {
                what: "file bytes",
                limit: options.limits.max_file_bytes,
            });
        }
        if count as u64 > options.limits.max_total_bytes.saturating_sub(*total) {
            return Err(Error::LimitExceeded {
                what: "decoded bytes",
                limit: options.limits.max_total_bytes,
            });
        }
        *total += count as u64;
        bytes.extend_from_slice(&buffer[..count]);
    }
    Ok(bytes)
}
