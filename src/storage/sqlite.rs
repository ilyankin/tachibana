use super::{Location, SNAPSHOT_APP, json_error, open_existing, snapshot_name, validate};
#[cfg(feature = "import")]
use super::{initialize, integer};
use crate::InflectionClass;
#[cfg(feature = "import")]
use crate::import::{terms::TermStage, yomitan::ArchiveSummary};
use crate::{
    DictionaryId, DictionaryInfo, DictionaryKind, DictionaryMetadata, EntryId, EntryRef, Error,
    FormOfLink, FrequencyDictionary, FrequencyMode, LookupHit, MatchKind, SnapshotId,
    installation::SnapshotPin,
    meta::Tag,
    model::{Entry, FormOf, Glossary, SourceLocation, TermEntry},
    ranking::{RankedHit, Score},
};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
#[cfg(feature = "import")]
use std::path::Path;
use std::{
    cell::{OnceCell, RefCell},
    collections::HashMap,
    sync::Arc,
};

mod articles;
mod cache;
mod headers;

// Stay below SQLite's historical default of 999 bound variables.
#[cfg(not(test))]
const BATCH_LIMIT: usize = 512;
#[cfg(test)]
const BATCH_LIMIT: usize = 2;

pub(crate) const FILE: &str = "dictionary.sqlite3";

/// `metadata.bodies_codec`: what the zstd frames in `bodies.json` hold.
#[derive(Clone, Copy)]
enum BodyCodec {
    /// The term-bank row as JSON. Imports up to 2.0 wrote it; snapshots are immutable, so readers keep reading it.
    Json,
    /// The layout of [`super::body`], with a checksum in each frame.
    Split,
}

impl BodyCodec {
    const ALL: [Self; 2] = [Self::Json, Self::Split];

    const fn name(self) -> &'static str {
        match self {
            Self::Json => "zstd-dict-1",
            Self::Split => "zstd-split-1",
        }
    }
}
/// Starting values; the import measurements of wave 1 decide the final ones.
#[cfg(feature = "import")]
pub(crate) const DICTIONARY_BYTES: usize = 65_536;
#[cfg(feature = "import")]
pub(crate) const SAMPLE_ROWS: usize = 4_000;
/// Compression level during import. Levels 1 and 2 of `structured-zstd` 0.4.4 (browser builds) index the dictionary
/// again for every body, which took over half of a Kolobok import in Chromium; level 3 indexes it once.
#[cfg(feature = "import")]
const COMPRESSION_LEVEL: i32 = 3;
/// Largest article body a reader accepts after decompression.
const MAX_BODY_BYTES: u64 = 64 * 1024 * 1024;

/// Trains the shared dictionary on serialized bodies; too little data gives an empty dictionary.
#[cfg(feature = "import")]
pub(crate) fn train_dictionary(samples: &[Vec<u8>]) -> Vec<u8> {
    let total: usize = samples.iter().map(Vec::len).sum();
    if samples.len() < 64 || total < DICTIONARY_BYTES * 2 {
        return Vec::new();
    }
    super::codec::train(samples, DICTIONARY_BYTES, COMPRESSION_LEVEL).unwrap_or_default()
}

#[derive(Serialize, Deserialize)]
struct Manifest {
    dictionary_id: String,
    snapshot_id: String,
    entries: u64,
    form_of: u64,
    resources: u64,
    source_sha256: String,
    uninterpreted_banks: Vec<String>,
    importer_version: String,
    meta_rows: u64,
    kinds: Vec<DictionaryKind>,
    frequency_mode: Option<String>,
}

impl Manifest {
    fn info(&self, metadata: &DictionaryMetadata) -> Result<DictionaryInfo, Error> {
        Ok(DictionaryInfo {
            dictionary_id: self.dictionary_id.parse()?,
            snapshot_id: self.snapshot_id.parse()?,
            title: metadata.title().to_owned(),
            revision: metadata.revision().to_owned(),
            entry_count: self.entries,
            form_of_count: self.form_of,
            resource_count: self.resources,
            source_sha256: self.source_sha256.clone(),
            uninterpreted_banks: self.uninterpreted_banks.clone(),
            kinds: self.kinds.clone(),
            meta_count: self.meta_rows,
            frequency_mode: match self.frequency_mode.as_deref() {
                Some("rank-based") => Some(FrequencyMode::Rank),
                Some("occurrence-based") => Some(FrequencyMode::Occurrence),
                _ => None,
            },
        })
    }
}

const HAS_FORM_OF_BIT: i64 = 1 << 5;

// A parameter is written `+?N` where SQLite would otherwise estimate with its value: a bare `?N` in an indexed
// comparison or in LIMIT recompiles the cached statement whenever the value changes.
const LOOKUP_SQL: &str = "SELECT id,bank,row,term,reading,rules_mask FROM entries
    WHERE (term = +?1 OR (reading != '' AND reading = +?1 AND ?4 = 0))
      AND (rules_mask & ?3) = ?3
    ORDER BY id LIMIT +?2";
const FORM_OF_TARGETS_SQL: &str =
    "SELECT id, bank, row, term, reading, rules_mask, score_int, score_frac
    FROM entries WHERE term = +?1 OR (reading != '' AND reading = +?1)
    ORDER BY id LIMIT +?2";
const FORM_OF_LINKS_SQL: &str =
    "SELECT position,term,rules_json FROM form_of WHERE entry_id=+?1 ORDER BY position LIMIT +?2";
const TERM_META_SQL: &str =
    "SELECT mode, reading, data FROM term_meta WHERE term = +?1 ORDER BY id";
/// All rows of one key of a ranked batch, for [`Reader::ranked_key`] to order: most keys hold a single row, which
/// SQLite's sorter would only slow down.
const RANKED_SQL: &str = "SELECT id, bank, row, term, reading, rules_mask, score_int, score_frac
    FROM entries
    WHERE (term = +?1 OR (reading != '' AND reading = +?1)) AND (rules_mask & ?2) = ?2";
/// Rows of one key held before the first cut to the limit. Larger than any key of the dictionaries we measured.
const RANKED_ROWS: usize = 64;

#[cfg(feature = "import")]
fn compute_rules_mask(rules: &str, has_form_of: bool) -> i64 {
    let mut mask = if has_form_of { HAS_FORM_OF_BIT } else { 0 };
    for tag in rules.split(|c: char| matches!(c, ' ' | '\t'..='\r')) {
        mask |= InflectionClass::from_dictionary_rule(tag).map_or(0, InflectionClass::rule_bit);
    }
    mask
}

#[cfg(feature = "import")]
pub(crate) struct Writer {
    connection: Connection,
    entries: i64,
    meta_rows: i64,
    dictionary: Vec<u8>,
    filter: super::filter::TermFilterBuilder,
    meta_filter: super::filter::TermFilterBuilder,
    freq_builder: crate::frequency::FrequencyBuilder,
}

/// The part of [`Writer::entry`] that needs no database, so that import workers can do it.
#[cfg(feature = "import")]
pub(crate) struct EntryStage<'a> {
    /// The shared zstd dictionary of the bodies.
    pub dictionary: &'a [u8],
}

#[cfg(feature = "import")]
pub(crate) struct PreparedEntry {
    location: SourceLocation,
    term: String,
    reading: String,
    rules_mask: i64,
    rules: String,
    definition_tags: Option<String>,
    score_int: i64,
    score_frac: Option<String>,
    sequence: i64,
    term_tags: String,
    body: Vec<u8>,
    /// Terms and JSON lists of rules.
    form_of: Vec<(String, String)>,
}

#[cfg(feature = "import")]
impl TermStage for EntryStage<'_> {
    type Row = PreparedEntry;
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
    ) -> Result<PreparedEntry, Error> {
        plain.clear();
        super::body::encode(&record, plain);
        let body = compressor.compress(plain)?.to_vec();
        let form_of = record
            .form_of()
            .map(|form| {
                let rules = serde_json::to_string(&form.rules).map_err(json_error)?;
                Ok((form.term.clone(), rules))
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
            score_frac: score_frac.map(str::to_owned),
            term: record.term,
            reading: record.reading,
            rules: record.rules,
            definition_tags: record.definition_tags,
            sequence: record.sequence,
            term_tags: record.term_tags,
            body,
            form_of,
        })
    }
}

#[cfg(feature = "import")]
impl Writer {
    pub(crate) fn create(path: &Path, dictionary: &[u8]) -> Result<Self, Error> {
        let connection = Connection::open(path).map_err(Error::storage)?;
        initialize(&connection, SNAPSHOT_APP)?;
        connection.execute_batch("
            BEGIN IMMEDIATE;
            CREATE TABLE metadata(key TEXT PRIMARY KEY, value TEXT NOT NULL) STRICT;
            CREATE TABLE entries(id INTEGER PRIMARY KEY, bank INTEGER NOT NULL, row INTEGER NOT NULL,
                term TEXT NOT NULL, reading TEXT NOT NULL, rules_mask INTEGER NOT NULL,
                rules TEXT NOT NULL, definition_tags TEXT, score_int INTEGER NOT NULL,
                score_frac TEXT,
                sequence INTEGER NOT NULL, term_tags TEXT NOT NULL, UNIQUE(bank,row)) STRICT;
            CREATE TABLE bodies(entry_id INTEGER PRIMARY KEY REFERENCES entries(id), json ANY NOT NULL) STRICT;
            CREATE TABLE codec(dict BLOB NOT NULL, filter BLOB NOT NULL, meta_filter BLOB NOT NULL,
                freq_index BLOB NOT NULL) STRICT;
            CREATE TABLE form_of(entry_id INTEGER NOT NULL REFERENCES entries(id), position INTEGER NOT NULL,
                term TEXT NOT NULL, rules_json TEXT NOT NULL, PRIMARY KEY(entry_id,position)) STRICT;
            CREATE TABLE resources(path TEXT PRIMARY KEY, data BLOB NOT NULL) STRICT;
            CREATE TABLE term_meta(id INTEGER PRIMARY KEY, term TEXT NOT NULL, reading TEXT NOT NULL,
                mode TEXT NOT NULL, data TEXT NOT NULL) STRICT;
            CREATE TABLE tags(name TEXT PRIMARY KEY, category TEXT NOT NULL, ord INTEGER NOT NULL,
                notes TEXT NOT NULL, score INTEGER NOT NULL) STRICT;
        ").map_err(Error::storage)?;
        Ok(Self {
            connection,
            entries: 0,
            meta_rows: 0,
            dictionary: dictionary.to_vec(),
            filter: super::filter::TermFilterBuilder::default(),
            meta_filter: super::filter::TermFilterBuilder::default(),
            freq_builder: crate::frequency::FrequencyBuilder::default(),
        })
    }

    pub(crate) fn entry(&mut self, record: &PreparedEntry) -> Result<(), Error> {
        self.entries = self.entries.checked_add(1).ok_or(Error::InvalidLimit)?;
        self.filter.insert(&record.term);
        if !record.reading.is_empty() && record.reading != record.term {
            self.filter.insert(&record.reading);
        }
        self.connection
            .prepare_cached("INSERT INTO entries VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12)")
            .map_err(Error::storage)?
            .execute(params![
                self.entries,
                integer(record.location.bank)?,
                integer(record.location.row)?,
                record.term,
                record.reading,
                record.rules_mask,
                record.rules,
                record.definition_tags,
                record.score_int,
                record.score_frac,
                record.sequence,
                record.term_tags
            ])
            .map_err(Error::storage)?;
        self.connection
            .prepare_cached("INSERT INTO bodies VALUES (?1,?2)")
            .map_err(Error::storage)?
            .execute(params![self.entries, record.body])
            .map_err(Error::storage)?;
        for (position, (term, rules)) in record.form_of.iter().enumerate() {
            self.connection
                .prepare_cached("INSERT INTO form_of VALUES (?1,?2,?3,?4)")
                .map_err(Error::storage)?
                .execute(params![
                    self.entries,
                    integer(position as u64)?,
                    term,
                    rules
                ])
                .map_err(Error::storage)?;
        }
        Ok(())
    }

    pub(crate) fn meta(
        &mut self,
        term: &str,
        reading: &str,
        mode: &str,
        data: &str,
        freq_prior: Option<(std::borrow::Cow<'_, str>, i64)>,
    ) -> Result<(), Error> {
        self.meta_rows = self.meta_rows.checked_add(1).ok_or(Error::InvalidLimit)?;
        self.meta_filter.insert(term);
        if let Some((prior_reading, number)) = freq_prior
            && !term.is_empty()
        {
            self.freq_builder
                .insert_raw(term, &prior_reading, number)
                .map_err(|msg| Error::InvalidArchive(msg.into()))?;
        }
        self.connection
            .prepare_cached("INSERT INTO term_meta VALUES (?1,?2,?3,?4,?5)")
            .map_err(Error::storage)?
            .execute(params![self.meta_rows, term, reading, mode, data])
            .map_err(Error::storage)?;
        Ok(())
    }

    pub(crate) fn tag(
        &self,
        name: &str,
        category: &str,
        order: i64,
        notes: &str,
        score: i64,
    ) -> Result<(), Error> {
        self.connection
            .prepare_cached("INSERT OR REPLACE INTO tags VALUES (?1,?2,?3,?4,?5)")
            .map_err(Error::storage)?
            .execute(params![name, category, order, notes, score])
            .map_err(Error::storage)?;
        Ok(())
    }

    pub(crate) fn resource(&self, path: &str, bytes: &[u8]) -> Result<(), Error> {
        self.connection
            .prepare_cached("INSERT INTO resources VALUES (?1,?2)")
            .map_err(Error::storage)?
            .execute(params![path, bytes])
            .map_err(Error::storage)?;
        Ok(())
    }

    pub(crate) fn finish(
        self,
        summary: &ArchiveSummary,
        dictionary: &DictionaryId,
        snapshot: &SnapshotId,
        source_sha256: String,
    ) -> Result<DictionaryInfo, Error> {
        if summary.entries == 0
            && summary.meta_rows == 0
            && !summary.kinds.contains(&DictionaryKind::Kanji)
        {
            return Err(Error::InvalidArchive(
                "dictionary has no usable data".into(),
            ));
        }
        let filter_bytes = self.filter.finish();
        let meta_filter_bytes = self.meta_filter.finish();
        let freq_mode = frequency_mode(&summary.metadata);
        let freq_index_bytes = match freq_mode.as_deref() {
            Some("rank-based") => {
                let raw = self.freq_builder.encode(crate::FrequencyMode::Rank);
                if raw.is_empty() {
                    Vec::new()
                } else {
                    super::codec::Compressor::new(1, &[])?
                        .compress(&raw)?
                        .to_vec()
                }
            }
            Some("occurrence-based") => {
                let raw = self.freq_builder.encode(crate::FrequencyMode::Occurrence);
                if raw.is_empty() {
                    Vec::new()
                } else {
                    super::codec::Compressor::new(1, &[])?
                        .compress(&raw)?
                        .to_vec()
                }
            }
            _ => Vec::new(),
        };
        self.connection
            .execute(
                "INSERT INTO codec VALUES (?1, ?2, ?3, ?4)",
                params![
                    &self.dictionary,
                    &filter_bytes,
                    &meta_filter_bytes,
                    &freq_index_bytes
                ],
            )
            .map_err(Error::storage)?;
        let manifest = Manifest {
            dictionary_id: dictionary.to_string(),
            snapshot_id: snapshot.to_string(),
            entries: summary.entries,
            form_of: summary.form_of,
            resources: summary.resources,
            source_sha256,
            uninterpreted_banks: summary.uninterpreted_banks.clone(),
            importer_version: env!("CARGO_PKG_VERSION").to_owned(),
            meta_rows: summary.meta_rows,
            kinds: summary.kinds.clone(),
            frequency_mode: freq_mode,
        };
        for (key, value) in [
            (
                "manifest",
                serde_json::to_string(&manifest).map_err(json_error)?,
            ),
            ("index", summary.metadata.raw_json().get().to_owned()),
            ("bodies_codec", BodyCodec::Split.name().to_owned()),
        ] {
            self.connection
                .execute("INSERT INTO metadata VALUES (?1,?2)", params![key, value])
                .map_err(Error::storage)?;
        }
        self.connection
            .execute_batch(
                "
            CREATE INDEX term_lookup ON entries(term);
            CREATE INDEX reading_lookup ON entries(reading) WHERE reading != '';
            CREATE INDEX term_meta_lookup ON term_meta(term);
        ",
            )
            .map_err(Error::storage)?;
        for (table, expected) in [
            ("entries", summary.entries),
            ("bodies", summary.entries),
            ("form_of", summary.form_of),
            ("resources", summary.resources),
            ("term_meta", summary.meta_rows),
        ] {
            let actual: u64 = self
                .connection
                .query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))
                .map_err(Error::storage)?;
            if actual != expected {
                return Err(Error::InvalidStore(format!("{table} count mismatch")));
            }
        }
        let integrity: String = self
            .connection
            .query_row("PRAGMA quick_check", [], |r| r.get(0))
            .map_err(Error::storage)?;
        if integrity != "ok"
            || self
                .connection
                .prepare("PRAGMA foreign_key_check")
                .map_err(Error::storage)?
                .exists([])
                .map_err(Error::storage)?
        {
            return Err(Error::InvalidStore(
                "snapshot integrity check failed".into(),
            ));
        }
        self.connection
            .execute_batch("COMMIT")
            .map_err(Error::storage)?;
        self.connection
            .close()
            .map_err(|(_, error)| Error::storage(error))?;
        manifest.info(&summary.metadata)
    }
}

/// The snapshot's tag rows in display order, indexed by name.
pub(crate) struct TagBank {
    rows: Vec<Tag>,
    names: HashMap<String, usize>,
}

impl TagBank {
    pub(crate) fn get(&self, name: &str) -> Option<&Tag> {
        self.names.get(name).map(|&index| &self.rows[index])
    }
}

pub(crate) struct Reader {
    connection: Connection,
    /// Snapshots are immutable, so the first read stays valid.
    tag_bank: OnceCell<TagBank>,
    articles: RefCell<cache::ArticleCache>,
    /// Keeps the file in a store while the connection reads it.
    _pin: Option<SnapshotPin>,
    bodies: std::sync::Mutex<super::codec::Decompressor>,
    body_codec: BodyCodec,
    #[cfg(all(test, feature = "import", not(target_family = "wasm")))]
    article_reads: std::cell::Cell<usize>,
    filter: super::filter::TermFilter,
    meta_filter: super::filter::TermFilter,
    frequency: Option<Arc<FrequencyDictionary>>,
    pub info: DictionaryInfo,
    pub metadata: DictionaryMetadata,
}

#[cfg(feature = "import")]
fn frequency_mode(metadata: &DictionaryMetadata) -> Option<String> {
    let index: serde_json::Value = serde_json::from_str(metadata.raw_json().get()).ok()?;
    index.get("frequencyMode")?.as_str().map(str::to_owned)
}

/// Manifest and `index.json` of a snapshot, checked against the identity the catalog expects.
fn load_summary(
    connection: &Connection,
    dictionary: &DictionaryId,
    snapshot: &SnapshotId,
) -> Result<(DictionaryInfo, DictionaryMetadata), Error> {
    let manifest: String = connection
        .query_row("SELECT value FROM metadata WHERE key='manifest'", [], |r| {
            r.get(0)
        })
        .map_err(Error::storage)?;
    let index: String = connection
        .query_row("SELECT value FROM metadata WHERE key='index'", [], |r| {
            r.get(0)
        })
        .map_err(Error::storage)?;
    let manifest: Manifest = serde_json::from_str(&manifest).map_err(json_error)?;
    let metadata: DictionaryMetadata = serde_json::from_str(&index).map_err(json_error)?;
    let info = manifest.info(&metadata)?;
    if &info.dictionary_id != dictionary || &info.snapshot_id != snapshot || metadata.format() != 3
    {
        return Err(Error::InvalidStore(
            "snapshot identity or format mismatch".into(),
        ));
    }
    Ok((info, metadata))
}

type OpenedCodec = (
    BodyCodec,
    std::sync::Mutex<super::codec::Decompressor>,
    super::filter::TermFilter,
    super::filter::TermFilter,
);

fn open_codec(connection: &Connection, info: &DictionaryInfo) -> Result<OpenedCodec, Error> {
    let codec: String = connection
        .query_row(
            "SELECT value FROM metadata WHERE key='bodies_codec'",
            [],
            |r| r.get(0),
        )
        .map_err(Error::storage)?;
    let body_codec = BodyCodec::ALL
        .into_iter()
        .find(|known| known.name() == codec)
        .ok_or_else(|| Error::InvalidStore(format!("unknown body codec: {codec}")))?;
    let (dictionary, filter_bytes, meta_filter_bytes): (Vec<u8>, Vec<u8>, Vec<u8>) = connection
        .query_row("SELECT dict, filter, meta_filter FROM codec", [], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })
        .map_err(Error::storage)?;
    let decompressor = super::codec::Decompressor::new(&dictionary)?;
    if (info.entry_count > 0 && filter_bytes.is_empty())
        || (info.meta_count > 0 && meta_filter_bytes.is_empty())
    {
        return Err(Error::InvalidStore(
            "missing filter for a nonempty dictionary".into(),
        ));
    }
    let filter = super::filter::TermFilter::from_bytes(&filter_bytes)?;
    let meta_filter = super::filter::TermFilter::from_bytes(&meta_filter_bytes)?;
    Ok((
        body_codec,
        std::sync::Mutex::new(decompressor),
        filter,
        meta_filter,
    ))
}

/// Cheap read of a snapshot's summary without the lookup functions a full `Reader` installs.
pub(crate) fn read_info(
    location: &Location,
    dictionary: &DictionaryId,
    snapshot: &SnapshotId,
) -> Result<(DictionaryInfo, DictionaryMetadata), Error> {
    let _pin = location.pin(snapshot.as_str());
    let connection = open_existing(location, &snapshot_name(snapshot), false)?;
    validate(&connection, SNAPSHOT_APP, "snapshot")?;
    load_summary(&connection, dictionary, snapshot)
}

/// Reads the precomputed binary frequency index; empty when the import produced no ranking keys.
pub(crate) fn read_frequency_index(
    location: &Location,
    snapshot: &SnapshotId,
) -> Result<Vec<u8>, Error> {
    let _pin = location.pin(snapshot.as_str());
    let connection = open_existing(location, &snapshot_name(snapshot), false)?;
    validate(&connection, SNAPSHOT_APP, "snapshot")?;
    // Decompressed straight from the column: the index is megabytes, and a copy of it would cost the first query.
    connection
        .query_row("SELECT freq_index FROM codec", [], |row| {
            let compressed = row.get_ref(0)?.as_blob()?;
            if compressed.is_empty() {
                return Ok(Ok(Vec::new()));
            }
            Ok(
                super::codec::Decompressor::new(&[]).and_then(|mut decompressor| {
                    decompressor
                        .decompress(compressed, MAX_BODY_BYTES)
                        .map_err(Error::InvalidStore)
                }),
            )
        })
        .map_err(Error::storage)?
}

/// Streams only frequency metadata; article bodies and the original ZIP are not read.
pub(crate) fn visit_frequency_rows(
    location: &Location,
    snapshot: &SnapshotId,
    mut visit: impl FnMut(&str, &str) -> Result<(), Error>,
) -> Result<(), Error> {
    let _pin = location.pin(snapshot.as_str());
    let connection = open_existing(location, &snapshot_name(snapshot), false)?;
    validate(&connection, SNAPSHOT_APP, "snapshot")?;
    let mut statement = connection
        .prepare("SELECT term, data FROM term_meta WHERE mode = 'freq' ORDER BY id")
        .map_err(Error::storage)?;
    let mut rows = statement.query([]).map_err(Error::storage)?;
    while let Some(row) = rows.next().map_err(Error::storage)? {
        let term = row
            .get_ref(0)
            .map_err(Error::storage)?
            .as_str()
            .map_err(|e| Error::InvalidStore(e.to_string()))?;
        let data = row
            .get_ref(1)
            .map_err(Error::storage)?
            .as_str()
            .map_err(|e| Error::InvalidStore(e.to_string()))?;
        visit(term, data)?;
    }
    Ok(())
}

/// Upper bound of the memory map of one snapshot; SQLite reads the rest of a larger file as before.
#[cfg(all(not(target_family = "wasm"), target_pointer_width = "64"))]
const MMAP_BYTES: i64 = 256 * 1024 * 1024;

impl Reader {
    pub(crate) fn open(
        location: &Location,
        dictionary: &DictionaryId,
        snapshot: &SnapshotId,
        frequency: Option<Arc<FrequencyDictionary>>,
    ) -> Result<Self, Error> {
        let pin = location.pin(snapshot.as_str());
        let connection = open_existing(location, &snapshot_name(snapshot), false)?;
        // Snapshot files are immutable after creation, so keeping `locking_mode = EXCLUSIVE` on read-only connections
        // retains the shared file lock across statements instead of reacquiring it per query. This cuts warm lookup p50
        // latency by 6-9% while still returning `SQLITE_BUSY` if another writer opens the file, avoiding `immutable=1`
        // silent corruption risk.
        connection
            .pragma_update(None, "locking_mode", "EXCLUSIVE")
            .map_err(Error::storage)?;
        // Lookups read pages scattered over the whole file, far more than the page cache holds; a map spares a read
        // call and a copy for each. A 32-bit address space has no room for one map per dictionary.
        #[cfg(all(not(target_family = "wasm"), target_pointer_width = "64"))]
        connection
            .pragma_update(None, "mmap_size", MMAP_BYTES)
            .map_err(Error::storage)?;
        validate(&connection, SNAPSHOT_APP, "snapshot")?;
        let (info, metadata) = load_summary(&connection, dictionary, snapshot)?;
        let (body_codec, bodies, filter, meta_filter) = open_codec(&connection, &info)?;
        Ok(Self {
            connection,
            tag_bank: OnceCell::new(),
            articles: RefCell::default(),
            _pin: pin,
            bodies,
            body_codec,
            #[cfg(all(test, feature = "import", not(target_family = "wasm")))]
            article_reads: std::cell::Cell::new(0),
            filter,
            meta_filter,
            frequency,
            info,
            metadata,
        })
    }

    pub(crate) fn lookup(&self, query: &str, limit: usize) -> Result<Vec<LookupHit>, Error> {
        self.lookup_conditioned(query, limit, None)
    }

    pub(crate) fn lookup_conditioned(
        &self,
        query: &str,
        limit: usize,
        class: Option<InflectionClass>,
    ) -> Result<Vec<LookupHit>, Error> {
        self.lookup_matching(query, limit, class, false)
    }

    /// Entries whose headword is `query`; a reading equal to `query` does not match, so homophones cannot use up
    /// the limit.
    pub(crate) fn lookup_headword(
        &self,
        query: &str,
        limit: usize,
    ) -> Result<Vec<LookupHit>, Error> {
        self.lookup_matching(query, limit, None, true)
    }

    fn lookup_matching(
        &self,
        query: &str,
        limit: usize,
        class: Option<InflectionClass>,
        headword_only: bool,
    ) -> Result<Vec<LookupHit>, Error> {
        let limit = i64::try_from(limit).map_err(|_| Error::InvalidLimit)?;
        if !self.filter.contains(query) {
            return Ok(Vec::new());
        }
        let mut hits = Vec::new();
        let mut statement = self
            .connection
            .prepare_cached(LOOKUP_SQL)
            .map_err(Error::storage)?;
        let rows = statement
            .query_map(
                params![
                    query,
                    limit,
                    class.map_or(0, InflectionClass::rule_bit),
                    headword_only,
                ],
                |row| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        row.get::<_, u64>(1)?,
                        row.get::<_, u64>(2)?,
                        row.get::<_, String>(3)?,
                        row.get::<_, String>(4)?,
                        (row.get::<_, i64>(5)? & HAS_FORM_OF_BIT) != 0,
                    ))
                },
            )
            .map_err(Error::storage)?;
        for row in rows {
            hits.push(self.build_hit(query, row.map_err(Error::storage)?)?);
        }
        Ok(hits)
    }

    pub(crate) fn lookup_conditioned_batch(
        &self,
        queries: &[(&str, Option<InflectionClass>)],
        limit: usize,
    ) -> Result<Vec<Vec<LookupHit>>, Error> {
        let limit = i64::try_from(limit).map_err(|_| Error::InvalidLimit)?;
        let mut results = vec![Vec::new(); queries.len()];
        if queries.is_empty() || limit <= 0 {
            return Ok(results);
        }
        let mut filtered_ords = Vec::with_capacity(queries.len());
        let mut filtered_queries = Vec::with_capacity(queries.len());
        for (ord, &(query, class)) in queries.iter().enumerate() {
            if self.filter.contains(query) {
                filtered_ords.push(ord);
                filtered_queries.push((query, class.map_or(0, InflectionClass::rule_bit)));
            }
        }
        if filtered_queries.is_empty() {
            return Ok(results);
        }
        let payload = serde_json::to_string(&filtered_queries).map_err(json_error)?;
        let mut statement = self
            .connection
            .prepare_cached(
                "WITH queries(ord, q, mask) AS (
                 SELECT key, value->>0, value->>1 FROM json_each(?1)
             )
             SELECT q.ord, e.id, e.bank, e.row, e.term, e.reading, e.rules_mask
             FROM queries q
             JOIN entries e ON e.id IN (
                 SELECT id FROM entries
                 WHERE (term = q.q OR (reading != '' AND reading = q.q))
                   AND (rules_mask & q.mask) = q.mask
                 ORDER BY id
                 LIMIT +?2
             )
             ORDER BY q.ord, e.id",
            )
            .map_err(Error::storage)?;
        let rows = statement
            .query_map(params![payload, limit], |row| {
                Ok((
                    row.get::<_, usize>(0)?,
                    (
                        row.get::<_, i64>(1)?,
                        row.get::<_, u64>(2)?,
                        row.get::<_, u64>(3)?,
                        row.get::<_, String>(4)?,
                        row.get::<_, String>(5)?,
                        (row.get::<_, i64>(6)? & HAS_FORM_OF_BIT) != 0,
                    ),
                ))
            })
            .map_err(Error::storage)?;
        for row in rows {
            let (idx, header) = row.map_err(Error::storage)?;
            let Some(&ord) = filtered_ords.get(idx) else {
                return Err(Error::InvalidStore(
                    "batch lookup index out of bounds".into(),
                ));
            };
            results[ord].push(self.build_hit(queries[ord].0, header)?);
        }
        Ok(results)
    }

    /// Answers from the Bloom filter in memory.
    pub(crate) fn may_contain(&self, word: &str) -> bool {
        self.filter.contains(word)
    }

    pub(crate) fn lookup_ranked_batch(
        &self,
        queries: &[(&str, Option<InflectionClass>)],
        limit: usize,
        frequency: bool,
    ) -> Result<Vec<Vec<RankedHit>>, Error> {
        let mut results = vec![Vec::new(); queries.len()];
        if queries.is_empty() {
            return Ok(results);
        }
        // The limit bounds all returned headers together, not each query separately.
        let mut remaining = limit;
        let mut statement = self
            .connection
            .prepare_cached(RANKED_SQL)
            .map_err(Error::storage)?;
        for (result, &(query, class)) in results.iter_mut().zip(queries) {
            if remaining == 0 {
                break;
            }
            if !self.filter.contains(query) {
                continue;
            }
            let mask = class.map_or(0, InflectionClass::rule_bit);
            let rows = statement
                .query(params![query, mask])
                .map_err(Error::storage)?;
            *result = self.ranked_key(query, rows, remaining, frequency)?;
            remaining -= result.len();
        }
        Ok(results)
    }

    /// The best `limit` rows of one key. Every row is ranked before the cut: a later row may be the preferred spelling
    /// or score. A key with many homographs is cut as it is read, so its size does not set the memory use.
    fn ranked_key(
        &self,
        query: &str,
        mut rows: rusqlite::Rows<'_>,
        limit: usize,
        frequency: bool,
    ) -> Result<Vec<RankedHit>, Error> {
        let held = limit.saturating_mul(2).max(RANKED_ROWS);
        let mut ranked = Vec::new();
        while let Some(row) = rows.next().map_err(Error::storage)? {
            if ranked.len() == held {
                ranked.sort_unstable_by(RankedHit::cmp_in_key);
                ranked.truncate(limit);
            }
            ranked.push(self.ranked_hit(query, row, frequency)?);
        }
        ranked.sort_unstable_by(RankedHit::cmp_in_key);
        ranked.truncate(limit);
        Ok(ranked)
    }

    /// A row of [`RANKED_SQL`] or [`FORM_OF_TARGETS_SQL`].
    fn ranked_hit(
        &self,
        query: &str,
        row: &rusqlite::Row<'_>,
        frequency: bool,
    ) -> Result<RankedHit, Error> {
        let header = (
            row.get(0).map_err(Error::storage)?,
            row.get(1).map_err(Error::storage)?,
            row.get(2).map_err(Error::storage)?,
            row.get(3).map_err(Error::storage)?,
            row.get(4).map_err(Error::storage)?,
            (row.get::<_, i64>(5).map_err(Error::storage)? & HAS_FORM_OF_BIT) != 0,
        );
        let hit = self.build_hit(query, header)?;
        let score = match row.get_ref(7).map_err(Error::storage)?.as_str_or_null() {
            Ok(None) => Score::Int(row.get(6).map_err(Error::storage)?),
            Ok(Some(raw)) => Score::parse(raw)?,
            Err(error) => return Err(Error::storage(error.into())),
        };
        let effective = if hit.reading.is_empty() {
            &hit.term
        } else {
            &hit.reading
        };
        let frequency = self
            .frequency
            .as_ref()
            .filter(|_| frequency)
            .and_then(|profile| profile.order_key(&hit.term, effective));
        Ok(RankedHit {
            hit,
            score,
            dictionary_order: 0,
            frequency,
        })
    }

    /// Keep the same source order as unranked FormOf resolution when a budget cuts off the targets.
    pub(crate) fn form_of_target_ranks(
        &self,
        query: &str,
        limit: usize,
        frequency: bool,
    ) -> Result<Vec<RankedHit>, Error> {
        if !self.filter.contains(query) {
            return Ok(Vec::new());
        }
        let limit = i64::try_from(limit).map_err(|_| Error::InvalidLimit)?;
        let mut statement = self
            .connection
            .prepare_cached(FORM_OF_TARGETS_SQL)
            .map_err(Error::storage)?;
        let mut rows = statement
            .query(params![query, limit])
            .map_err(Error::storage)?;
        let mut targets = Vec::new();
        while let Some(row) = rows.next().map_err(Error::storage)? {
            targets.push(self.ranked_hit(query, row, frequency)?);
        }
        Ok(targets)
    }

    fn build_hit(
        &self,
        query: &str,
        (id, bank, row, term, reading, has_form_of): (i64, u64, u64, String, String, bool),
    ) -> Result<LookupHit, Error> {
        let effective = if reading.is_empty() { &term } else { &reading };
        let matched_as = match (term == query, effective == query) {
            (true, true) => MatchKind::Both,
            (true, false) => MatchKind::Term,
            (false, true) => MatchKind::Reading,
            _ => return Err(Error::InvalidStore("inconsistent lookup header".into())),
        };
        Ok(LookupHit {
            entry: EntryRef {
                snapshot: self.info.snapshot_id.clone(),
                entry: EntryId(id),
            },
            term,
            reading,
            source: SourceLocation { bank, row },
            matched_as,
            has_form_of,
        })
    }

    pub(crate) fn form_of_links(
        &self,
        source: &EntryRef,
        limit: usize,
    ) -> Result<Vec<FormOfLink>, Error> {
        let rules_mask: Option<i64> = self
            .connection
            .prepare_cached("SELECT rules_mask FROM entries WHERE id=?1")
            .map_err(Error::storage)?
            .query_row([source.entry.0], |row| row.get(0))
            .optional()
            .map_err(Error::storage)?;
        let Some(rules_mask) = rules_mask else {
            return Err(Error::EntryNotFound(source.clone()));
        };
        if rules_mask & HAS_FORM_OF_BIT == 0 {
            return Ok(Vec::new());
        }
        let limit = i64::try_from(limit).map_err(|_| Error::InvalidLimit)?;
        let mut statement = self
            .connection
            .prepare_cached(FORM_OF_LINKS_SQL)
            .map_err(Error::storage)?;
        let rows = statement
            .query_map(params![source.entry.0, limit], |row| {
                Ok((
                    row.get::<_, u32>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })
            .map_err(Error::storage)?;
        let mut links = Vec::new();
        for row in rows {
            let (position, term, rules) = row.map_err(Error::storage)?;
            links.push(FormOfLink {
                source: source.clone(),
                position,
                form: FormOf {
                    term,
                    rules: serde_json::from_str(&rules).map_err(json_error)?,
                },
            });
        }
        Ok(links)
    }

    pub(crate) fn article(&self, reference: &EntryRef) -> Result<Entry, Error> {
        #[cfg(all(test, feature = "import", not(target_family = "wasm")))]
        self.article_reads.set(self.article_reads.get() + 1);
        let (bank, row) = self
            .connection
            .prepare_cached("SELECT bank,row FROM entries WHERE id=?1")
            .map_err(Error::storage)?
            .query_row([reference.entry.0], |row| {
                Ok((row.get::<_, u64>(0)?, row.get::<_, u64>(1)?))
            })
            .optional()
            .map_err(Error::storage)?
            .ok_or(Error::EntryNotFound(reference.clone()))?;
        // An entry row without a body is a damaged snapshot, not a missing entry.
        let (record, _) = self
            .connection
            .prepare_cached("SELECT json FROM bodies WHERE entry_id=?1")
            .map_err(Error::storage)?
            .query_row([reference.entry.0], |row| Ok(self.body(row.get_ref(0)?)))
            .optional()
            .map_err(Error::storage)?
            .unwrap_or_else(|| Err(Error::InvalidStore("entry without a body".into())))?;
        let source = SourceLocation { bank, row };
        Ok(Entry::new(source, record))
    }

    #[cfg(all(test, feature = "import", not(target_family = "wasm")))]
    pub(crate) fn article_reads(&self) -> usize {
        self.article_reads.get()
    }

    pub(crate) fn verify_integrity(&self) -> Result<(), Error> {
        super::verify_integrity(&self.connection)?;
        let mut statement = self.connection.prepare(
            "SELECT e.term, e.reading, b.json FROM entries e LEFT JOIN bodies b ON b.entry_id=e.id",
        ).map_err(Error::storage)?;
        let mut rows = statement.query([]).map_err(Error::storage)?;
        let mut entries = 0;
        while let Some(row) = rows.next().map_err(Error::storage)? {
            let term: String = row.get(0).map_err(Error::storage)?;
            let reading: String = row.get(1).map_err(Error::storage)?;
            let (record, _) = self.body(row.get_ref(2).map_err(Error::storage)?)?;
            // Loading an article trusts the stored kinds and JSON; the scan does not.
            for item in &record.glossary {
                let parsed: Glossary =
                    serde_json::from_str(item.raw_json_str()).map_err(json_error)?;
                if parsed.kind() != item.kind() {
                    return Err(Error::InvalidStore("inconsistent glossary kind".into()));
                }
            }
            if (term.is_empty() && reading.is_empty())
                || (!term.is_empty() && !self.filter.contains(&term))
                || (!reading.is_empty() && !self.filter.contains(&reading))
                || record.term != term
                || record.reading != reading
            {
                return Err(Error::InvalidStore(
                    "inconsistent entry body or term filter".into(),
                ));
            }
            entries += 1;
        }
        let mut statement = self
            .connection
            .prepare("SELECT term, data FROM term_meta")
            .map_err(Error::storage)?;
        let mut rows = statement.query([]).map_err(Error::storage)?;
        let mut meta_rows = 0;
        while let Some(row) = rows.next().map_err(Error::storage)? {
            let term: String = row.get(0).map_err(Error::storage)?;
            let data: String = row.get(1).map_err(Error::storage)?;
            let _: serde_json::Value = serde_json::from_str(&data).map_err(json_error)?;
            if term.is_empty() || !self.meta_filter.contains(&term) {
                return Err(Error::InvalidStore("inconsistent metadata filter".into()));
            }
            meta_rows += 1;
        }
        if entries != self.info.entry_count || meta_rows != self.info.meta_count {
            return Err(Error::InvalidStore(
                "manifest row counts do not match the snapshot".into(),
            ));
        }
        Ok(())
    }

    /// Raw `(mode, reading, data)` rows of a term in insertion order; empty for snapshots without metadata.
    pub(crate) fn term_meta_rows(
        &self,
        term: &str,
    ) -> Result<Vec<(String, String, String)>, Error> {
        if !self.meta_filter.contains(term) {
            return Ok(Vec::new());
        }
        let mut statement = self
            .connection
            .prepare_cached(TERM_META_SQL)
            .map_err(Error::storage)?;
        let rows = statement
            .query_map([term], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
            .map_err(Error::storage)?;
        rows.collect::<Result<_, _>>().map_err(Error::storage)
    }

    pub(crate) fn tags(&self) -> Result<Vec<Tag>, Error> {
        Ok(self.tag_bank()?.rows.clone())
    }

    pub(crate) fn tag_bank(&self) -> Result<&TagBank, Error> {
        if let Some(bank) = self.tag_bank.get() {
            return Ok(bank);
        }
        let rows = self.read_tags()?;
        let names = rows
            .iter()
            .enumerate()
            .map(|(index, tag)| (tag.name.clone(), index))
            .collect();
        Ok(self.tag_bank.get_or_init(|| TagBank { rows, names }))
    }

    fn read_tags(&self) -> Result<Vec<Tag>, Error> {
        let mut statement = self
            .connection
            .prepare_cached("SELECT name, category, ord, notes, score FROM tags ORDER BY ord, name")
            .map_err(Error::storage)?;
        let rows = statement
            .query_map([], |row| {
                Ok(Tag {
                    name: row.get(0)?,
                    category: row.get(1)?,
                    order: row.get(2)?,
                    notes: row.get(3)?,
                    score: row.get(4)?,
                })
            })
            .map_err(Error::storage)?;
        rows.collect::<Result<_, _>>().map_err(Error::storage)
    }

    /// The record of a stored zstd frame and the size of its body; any other storage type is a corrupt snapshot.
    fn body(&self, stored: rusqlite::types::ValueRef<'_>) -> Result<(TermEntry, usize), Error> {
        let rusqlite::types::ValueRef::Blob(frame) = stored else {
            return Err(Error::InvalidStore(
                "article body has an unexpected storage type".into(),
            ));
        };
        let body = self
            .bodies
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .decompress(frame, MAX_BODY_BYTES)
            .map_err(Error::InvalidStore)?;
        let bytes = body.len();
        let record = match self.body_codec {
            BodyCodec::Split => super::body::decode(body)?,
            BodyCodec::Json => {
                // Checking the encoding once lets `serde_json` borrow every raw value without validating it again.
                let json = std::str::from_utf8(&body)
                    .map_err(|_| Error::InvalidStore("article body is not UTF-8".into()))?;
                serde_json::from_str(json).map_err(json_error)?
            }
        };
        Ok((record, bytes))
    }

    pub(crate) fn resource(&self, path: &str) -> Result<Option<Vec<u8>>, Error> {
        self.connection
            .query_row("SELECT data FROM resources WHERE path=?1", [path], |row| {
                row.get(0)
            })
            .optional()
            .map_err(Error::storage)
    }
}

#[cfg(all(test, feature = "import", not(target_family = "wasm")))]
mod tests;

/// Synchronous test probes at the first row of a batch, isolated from parallel test threads.
#[cfg(all(test, feature = "import", not(target_family = "wasm")))]
pub(crate) mod row_probe {
    use std::cell::RefCell;
    type Hook = Box<dyn FnOnce()>;
    thread_local! {
        static HEADER: RefCell<Option<Hook>>=const {RefCell::new(None)};
        static BODY: RefCell<Option<Hook>>=const {RefCell::new(None)};
    }
    pub(crate) fn on_row(header: bool, hook: impl FnOnce() + 'static) {
        let slot = if header { &HEADER } else { &BODY };
        slot.set(Some(Box::new(hook)));
    }
    pub(super) fn reached(header: bool) {
        let slot = if header { &HEADER } else { &BODY };
        if let Some(hook) = slot.take() {
            hook();
        }
    }
}
