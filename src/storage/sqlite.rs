use super::{
    SNAPSHOT_APP, SNAPSHOT_VERSION, initialize, integer, json_error, open_existing, validate,
};
use crate::InflectionClass;
use crate::import::yomitan::ArchiveSummary;
use crate::{
    DictionaryId, DictionaryInfo, DictionaryKind, EntryId, EntryRef, Error, FormOfLink, FrequencyDictionary,
    LookupHit, MatchKind, Metadata, SnapshotId, content,
    meta::TagRow,
    model::{Entry, FormOf, SourceLocation, TermEntry},
    ranking::{RankedHit, Score, compare_scores},
};
use rusqlite::functions::FunctionFlags;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::Arc;

pub(crate) const FILE: &str = "dictionary.sqlite3";

/// `metadata.bodies_codec` of snapshots whose `bodies.json` holds zstd frames.
const BODY_CODEC: &str = "zstd-dict-1";
/// Starting values; the import measurements of wave 1 decide the final ones.
pub(crate) const DICTIONARY_BYTES: usize = 65_536;
pub(crate) const SAMPLE_ROWS: usize = 4_000;
const COMPRESSION_LEVEL: i32 = 3;
/// Largest article body a reader accepts after decompression.
const MAX_BODY_BYTES: u64 = 64 * 1024 * 1024;

/// Trains the shared dictionary on serialized bodies; too little data gives an empty dictionary.
pub(crate) fn train_dictionary(samples: &[Vec<u8>]) -> Vec<u8> {
    let total: usize = samples.iter().map(Vec::len).sum();
    if samples.len() < 64 || total < DICTIONARY_BYTES * 2 {
        return Vec::new();
    }
    zstd::dict::from_samples(samples, DICTIONARY_BYTES).unwrap_or_default()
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
    #[serde(default)]
    meta_rows: u64,
    #[serde(default)]
    kinds: Vec<DictionaryKind>,
    #[serde(default)]
    frequency_mode: Option<String>,
}

impl Manifest {
    fn info(&self, metadata: &Metadata) -> Result<DictionaryInfo, Error> {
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
            // Snapshots written before wave 1 only ever held terms.
            kinds: if self.kinds.is_empty() && self.entries > 0 {
                vec![DictionaryKind::Terms]
            } else {
                self.kinds.clone()
            },
            meta_count: self.meta_rows,
            frequency_mode: self.frequency_mode.clone(),
        })
    }
}

pub(crate) struct Writer {
    connection: Connection,
    entries: i64,
    meta_rows: i64,
    compressor: zstd::bulk::Compressor<'static>,
}

impl Writer {
    pub fn create(path: &Path, dictionary: &[u8]) -> Result<Self, Error> {
        let connection = Connection::open(path)?;
        initialize(&connection, SNAPSHOT_APP, SNAPSHOT_VERSION)?;
        connection.execute_batch("
            BEGIN IMMEDIATE;
            CREATE TABLE metadata(key TEXT PRIMARY KEY, value TEXT NOT NULL) STRICT;
            CREATE TABLE entries(id INTEGER PRIMARY KEY, bank INTEGER NOT NULL, row INTEGER NOT NULL,
                term TEXT NOT NULL, reading TEXT NOT NULL, effective_reading TEXT NOT NULL,
                rules TEXT NOT NULL, definition_tags TEXT, score TEXT NOT NULL,
                sequence INTEGER NOT NULL, term_tags TEXT NOT NULL, UNIQUE(bank,row)) STRICT;
            CREATE TABLE bodies(entry_id INTEGER PRIMARY KEY REFERENCES entries(id), json ANY NOT NULL) STRICT;
            CREATE TABLE codec(dict BLOB NOT NULL) STRICT;
            CREATE TABLE form_of(entry_id INTEGER NOT NULL REFERENCES entries(id), position INTEGER NOT NULL,
                term TEXT NOT NULL, rules_json TEXT NOT NULL, PRIMARY KEY(entry_id,position)) STRICT;
            CREATE TABLE resources(path TEXT PRIMARY KEY, data BLOB NOT NULL) STRICT;
            CREATE TABLE term_meta(id INTEGER PRIMARY KEY, term TEXT NOT NULL, reading TEXT NOT NULL,
                mode TEXT NOT NULL, data TEXT NOT NULL) STRICT;
            CREATE TABLE tags(name TEXT PRIMARY KEY, category TEXT NOT NULL, ord INTEGER NOT NULL,
                notes TEXT NOT NULL, score INTEGER NOT NULL) STRICT;
        ")?;
        connection.execute("INSERT INTO codec VALUES (?1)", [dictionary])?;
        let compressor = if dictionary.is_empty() {
            zstd::bulk::Compressor::new(COMPRESSION_LEVEL)
        } else {
            zstd::bulk::Compressor::with_dictionary(COMPRESSION_LEVEL, dictionary)
        }
        .map_err(Error::Io)?;
        Ok(Self {
            connection,
            entries: 0,
            meta_rows: 0,
            compressor,
        })
    }

    pub fn entry(&mut self, location: SourceLocation, record: &TermEntry) -> Result<(), Error> {
        self.entries = self.entries.checked_add(1).ok_or(Error::InvalidLimit)?;
        self.connection
            .prepare_cached("INSERT INTO entries VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)")?
            .execute(params![
                self.entries,
                integer(location.bank)?,
                integer(location.row as u64)?,
                record.term,
                record.reading,
                record.effective_reading(),
                record.rules,
                record.definition_tags,
                record.score.to_string(),
                record.sequence,
                record.term_tags
            ])?;
        let json = serde_json::to_string(record).map_err(json_error)?;
        let packed = self.compressor.compress(json.as_bytes()).map_err(Error::Io)?;
        self.connection
            .prepare_cached("INSERT INTO bodies VALUES (?1,?2)")?
            .execute(params![self.entries, packed])?;
        for (position, form) in record.form_of().enumerate() {
            self.connection
                .prepare_cached("INSERT INTO form_of VALUES (?1,?2,?3,?4)")?
                .execute(params![
                    self.entries,
                    integer(position as u64)?,
                    form.term,
                    serde_json::to_string(&form.rules).map_err(json_error)?
                ])?;
        }
        Ok(())
    }

    pub fn meta(&mut self, term: &str, reading: &str, mode: &str, data: &str) -> Result<(), Error> {
        self.meta_rows = self.meta_rows.checked_add(1).ok_or(Error::InvalidLimit)?;
        self.connection
            .prepare_cached("INSERT INTO term_meta VALUES (?1,?2,?3,?4,?5)")?
            .execute(params![self.meta_rows, term, reading, mode, data])?;
        Ok(())
    }

    pub fn tag(
        &self,
        name: &str,
        category: &str,
        order: i64,
        notes: &str,
        score: i64,
    ) -> Result<(), Error> {
        self.connection
            .prepare_cached("INSERT OR REPLACE INTO tags VALUES (?1,?2,?3,?4,?5)")?
            .execute(params![name, category, order, notes, score])?;
        Ok(())
    }

    pub fn resource(&self, path: &str, bytes: &[u8]) -> Result<(), Error> {
        self.connection
            .prepare_cached("INSERT INTO resources VALUES (?1,?2)")?
            .execute(params![path, bytes])?;
        Ok(())
    }

    pub fn finish(
        self,
        summary: &ArchiveSummary,
        dictionary: &DictionaryId,
        snapshot: &SnapshotId,
        source_sha256: String,
    ) -> Result<DictionaryInfo, Error> {
        if summary.entries == 0 && summary.meta_rows == 0 && !summary.kinds.contains(&DictionaryKind::Kanji)
        {
            return Err(Error::InvalidArchive("dictionary has no usable data".into()));
        }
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
            frequency_mode: frequency_mode(&summary.metadata),
        };
        for (key, value) in [
            (
                "manifest",
                serde_json::to_string(&manifest).map_err(json_error)?,
            ),
            ("index", summary.metadata.raw_json().get().to_owned()),
            ("bodies_codec", BODY_CODEC.to_owned()),
        ] {
            self.connection
                .execute("INSERT INTO metadata VALUES (?1,?2)", params![key, value])?;
        }
        self.connection.execute_batch(
            "
            CREATE INDEX term_lookup ON entries(term);
            CREATE INDEX reading_lookup ON entries(effective_reading);
            CREATE INDEX term_meta_lookup ON term_meta(term);
        ",
        )?;
        for (table, expected) in [
            ("entries", summary.entries),
            ("bodies", summary.entries),
            ("form_of", summary.form_of),
            ("resources", summary.resources),
            ("term_meta", summary.meta_rows),
        ] {
            let actual: u64 =
                self.connection
                    .query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))?;
            if actual != expected {
                return Err(Error::InvalidStore(format!("{table} count mismatch")));
            }
        }
        let integrity: String = self
            .connection
            .query_row("PRAGMA quick_check", [], |r| r.get(0))?;
        if integrity != "ok"
            || self
                .connection
                .prepare("PRAGMA foreign_key_check")?
                .exists([])?
        {
            return Err(Error::InvalidStore(
                "snapshot integrity check failed".into(),
            ));
        }
        self.connection.execute_batch("COMMIT")?;
        self.connection
            .close()
            .map_err(|(_, error)| Error::from(error))?;
        manifest.info(&summary.metadata)
    }
}

pub(crate) struct Reader {
    connection: Connection,
    has_term_meta: bool,
    has_tags: bool,
    /// Present when `bodies.json` holds zstd frames (snapshot version 2).
    bodies: Option<std::sync::Mutex<zstd::bulk::Decompressor<'static>>>,
    pub info: DictionaryInfo,
    pub metadata: Metadata,
}


fn frequency_mode(metadata: &Metadata) -> Option<String> {
    let index: serde_json::Value = serde_json::from_str(metadata.raw_json().get()).ok()?;
    index.get("frequencyMode")?.as_str().map(str::to_owned)
}

/// Manifest and `index.json` of a snapshot, checked against the identity the catalog expects.
fn load_summary(
    connection: &Connection,
    dictionary: &DictionaryId,
    snapshot: &SnapshotId,
) -> Result<(DictionaryInfo, Metadata), Error> {
    let manifest: String =
        connection.query_row("SELECT value FROM metadata WHERE key='manifest'", [], |r| {
            r.get(0)
        })?;
    let index: String =
        connection.query_row("SELECT value FROM metadata WHERE key='index'", [], |r| {
            r.get(0)
        })?;
    let manifest: Manifest = serde_json::from_str(&manifest).map_err(json_error)?;
    let metadata: Metadata = serde_json::from_str(&index).map_err(json_error)?;
    let info = manifest.info(&metadata)?;
    if &info.dictionary_id != dictionary
        || &info.snapshot_id != snapshot
        || metadata.format() != 3
    {
        return Err(Error::InvalidStore(
            "snapshot identity or format mismatch".into(),
        ));
    }
    Ok((info, metadata))
}

fn has_table(connection: &Connection, name: &str) -> Result<bool, Error> {
    Ok(connection
        .query_row(
            "SELECT 1 FROM sqlite_master WHERE type='table' AND name=?1",
            [name],
            |_| Ok(()),
        )
        .optional()?
        .is_some())
}

fn open_body_codec(
    connection: &Connection,
) -> Result<Option<std::sync::Mutex<zstd::bulk::Decompressor<'static>>>, Error> {
    let codec: Option<String> = connection
        .query_row("SELECT value FROM metadata WHERE key='bodies_codec'", [], |r| r.get(0))
        .optional()?;
    match codec.as_deref() {
        None => Ok(None),
        Some(BODY_CODEC) => {
            let dictionary: Vec<u8> = connection.query_row("SELECT dict FROM codec", [], |r| r.get(0))?;
            let decompressor = if dictionary.is_empty() {
                zstd::bulk::Decompressor::new()
            } else {
                zstd::bulk::Decompressor::with_dictionary(&dictionary)
            }
            .map_err(Error::Io)?;
            Ok(Some(std::sync::Mutex::new(decompressor)))
        }
        Some(other) => Err(Error::InvalidStore(format!("unknown body codec: {other}"))),
    }
}

/// Cheap read of a snapshot's summary without the lookup functions a full `Reader` installs.
pub(crate) fn read_info(
    root: &Path,
    dictionary: &DictionaryId,
    snapshot: &SnapshotId,
) -> Result<(DictionaryInfo, Metadata), Error> {
    let connection = open_existing(&snapshot_file(root, snapshot), false)?;
    validate(&connection, SNAPSHOT_APP, "snapshot", 1..=SNAPSHOT_VERSION)?;
    load_summary(&connection, dictionary, snapshot)
}

pub(crate) fn snapshot_file(root: &Path, snapshot: &SnapshotId) -> std::path::PathBuf {
    root.join("snapshots").join(snapshot.as_str()).join(FILE)
}

/// Streams only frequency metadata; article bodies and the original ZIP are not read.
pub(crate) fn visit_frequency_rows(
    root: &Path,
    snapshot: &SnapshotId,
    mut visit: impl FnMut(&str, &str) -> Result<(), Error>,
) -> Result<(), Error> {
    let connection = open_existing(&snapshot_file(root, snapshot), false)?;
    validate(&connection, SNAPSHOT_APP, "snapshot", 1..=SNAPSHOT_VERSION)?;
    if !has_table(&connection, "term_meta")? {
        return Ok(());
    }
    let mut statement =
        connection.prepare("SELECT term, data FROM term_meta WHERE mode = 'freq' ORDER BY id")?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        visit(&row.get::<_, String>(0)?, &row.get::<_, String>(1)?)?;
    }
    Ok(())
}

impl Reader {
    pub fn open(
        root: &Path,
        dictionary: &DictionaryId,
        snapshot: &SnapshotId,
        frequency: Option<Arc<FrequencyDictionary>>,
    ) -> Result<Self, Error> {
        let connection = open_existing(
            &root.join("snapshots").join(snapshot.as_str()).join(FILE),
            false,
        )?;
        validate(&connection, SNAPSHOT_APP, "snapshot", 1..=SNAPSHOT_VERSION)?;
        connection.create_collation("jp_score", compare_scores)?;
        connection.create_scalar_function(
            "jp_frequency",
            2,
            FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
            move |context| {
                let term = context.get::<String>(0)?;
                let reading = context.get::<String>(1)?;
                Ok(frequency
                    .as_ref()
                    .and_then(|profile| profile.order_key(&term, &reading)))
            },
        )?;
        let (info, metadata) = load_summary(&connection, dictionary, snapshot)?;
        let bodies = open_body_codec(&connection)?;
        let has_term_meta = has_table(&connection, "term_meta")?;
        let has_tags = has_table(&connection, "tags")?;
        Ok(Self {
            connection,
            has_term_meta,
            has_tags,
            bodies,
            info,
            metadata,
        })
    }

    pub fn lookup(&self, query: &str, limit: usize) -> Result<Vec<LookupHit>, Error> {
        self.lookup_conditioned(query, limit, None)
    }

    pub fn lookup_conditioned(
        &self,
        query: &str,
        limit: usize,
        class: Option<InflectionClass>,
    ) -> Result<Vec<LookupHit>, Error> {
        let limit = i64::try_from(limit).map_err(|_| Error::InvalidLimit)?;
        let mut statement = self.connection.prepare_cached(
            "SELECT id,bank,row,term,reading,effective_reading FROM entries
             WHERE (term=?1 OR effective_reading=?1) AND (?3='' OR
                instr(' ' || replace(replace(replace(replace(replace(rules,
                    char(9),' '),char(10),' '),char(11),' '),char(12),' '),char(13),' ') || ' ',
                    ' ' || ?3 || ' ') > 0)
             ORDER BY id LIMIT ?2",
        )?;
        let rows = statement.query_map(
            params![
                query,
                limit,
                class.map_or("", InflectionClass::dictionary_rule)
            ],
            |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, u64>(1)?,
                    row.get::<_, usize>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, String>(5)?,
                ))
            },
        )?;
        let mut hits = Vec::new();
        for row in rows {
            hits.push(self.build_hit(query, row?)?);
        }
        Ok(hits)
    }

    pub fn lookup_conditioned_batch(
        &self,
        queries: &[(&str, Option<InflectionClass>)],
        limit: usize,
    ) -> Result<Vec<Vec<LookupHit>>, Error> {
        let limit = i64::try_from(limit).map_err(|_| Error::InvalidLimit)?;
        let mut results = vec![Vec::new(); queries.len()];
        if queries.is_empty() || limit <= 0 {
            return Ok(results);
        }
        let payload = serde_json::to_string(
            &queries
                .iter()
                .map(|&(query, class)| [query, class.map_or("", InflectionClass::dictionary_rule)])
                .collect::<Vec<_>>(),
        )
        .map_err(json_error)?;
        let mut statement = self.connection.prepare_cached(
            "WITH queries(ord, q, rule) AS (
                 SELECT key, value->>0, value->>1 FROM json_each(?1)
             )
             SELECT q.ord, e.id, e.bank, e.row, e.term, e.reading, e.effective_reading
             FROM queries q
             JOIN entries e ON e.id IN (
                 SELECT id FROM entries
                 WHERE (term = q.q OR effective_reading = q.q)
                   AND (q.rule = '' OR instr(' ' || replace(replace(replace(replace(replace(rules,
                       char(9),' '),char(10),' '),char(11),' '),char(12),' '),char(13),' ') || ' ',
                       ' ' || q.rule || ' ') > 0)
                 ORDER BY id
                 LIMIT ?2
             )
             ORDER BY q.ord, e.id",
        )?;
        let rows = statement.query_map(params![payload, limit], |row| {
            Ok((
                row.get::<_, usize>(0)?,
                (
                    row.get::<_, i64>(1)?,
                    row.get::<_, u64>(2)?,
                    row.get::<_, usize>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, String>(5)?,
                    row.get::<_, String>(6)?,
                ),
            ))
        })?;
        for row in rows {
            let (ord, header) = row?;
            let Some(&(query, _)) = queries.get(ord) else {
                return Err(Error::InvalidStore(
                    "batch lookup index out of bounds".into(),
                ));
            };
            results[ord].push(self.build_hit(query, header)?);
        }
        Ok(results)
    }

    pub fn lookup_ranked_batch(
        &self,
        queries: &[(&str, Option<InflectionClass>)],
        limit: usize,
        frequency: bool,
    ) -> Result<Vec<Vec<RankedHit>>, Error> {
        let mut results = vec![Vec::new(); queries.len()];
        if queries.is_empty() {
            return Ok(results);
        }
        let limit = i64::try_from(limit).map_err(|_| Error::InvalidLimit)?;
        let payload = serde_json::to_string(
            &queries
                .iter()
                .map(|&(query, class)| [query, class.map_or("", InflectionClass::dictionary_rule)])
                .collect::<Vec<_>>(),
        )
        .map_err(json_error)?;
        // Rank before LIMIT: a later row may be the preferred spelling or score.
        // The outer limit bounds all returned headers, not each query separately.
        let mut statement = self.connection.prepare_cached(
            "WITH queries(ord, q, rule) AS (
                 SELECT key, value->>0, value->>1 FROM json_each(?1)
             )
             SELECT q.ord, e.id, e.bank, e.row, e.term, e.reading, e.effective_reading, e.score,
                    CASE WHEN ?3 THEN jp_frequency(e.term, e.effective_reading) ELSE NULL END AS frequency_key
             FROM queries q
             JOIN entries e ON e.id IN (
                 SELECT id FROM entries
                 WHERE (term = q.q OR effective_reading = q.q)
                   AND (q.rule = '' OR instr(' ' || replace(replace(replace(replace(replace(rules,
                       char(9),' '),char(10),' '),char(11),' '),char(12),' '),char(13),' ') || ' ',
                       ' ' || q.rule || ' ') > 0)
                 ORDER BY (term = q.q) DESC, score COLLATE jp_score DESC,
                     (CASE WHEN ?3 THEN jp_frequency(term, effective_reading) ELSE NULL END) IS NULL,
                     CASE WHEN ?3 THEN jp_frequency(term, effective_reading) ELSE NULL END, id
                 LIMIT ?2
             )
             ORDER BY q.ord, (e.term = q.q) DESC, e.score COLLATE jp_score DESC,
                      frequency_key IS NULL, frequency_key, e.id
             LIMIT ?2",
        )?;
        let rows = statement.query_map(params![payload, limit, frequency], |row| {
            Ok((
                row.get::<_, usize>(0)?,
                (
                    row.get::<_, i64>(1)?,
                    row.get::<_, u64>(2)?,
                    row.get::<_, usize>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, String>(5)?,
                    row.get::<_, String>(6)?,
                ),
                row.get::<_, String>(7)?,
                row.get::<_, Option<i64>>(8)?,
            ))
        })?;
        for row in rows {
            let (ord, header, score, frequency) = row?;
            let query = queries
                .get(ord)
                .ok_or_else(|| Error::InvalidStore("batch lookup index out of bounds".into()))?
                .0;
            results[ord].push(RankedHit {
                hit: self.build_hit(query, header)?,
                score: Score::parse(&score)?,
                dictionary_order: 0,
                frequency,
            });
        }
        Ok(results)
    }

    fn build_hit(
        &self,
        query: &str,
        (id, bank, row, term, reading, effective): (i64, u64, usize, String, String, String),
    ) -> Result<LookupHit, Error> {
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
        })
    }

    pub fn form_of_links(&self, source: &EntryRef, limit: usize) -> Result<Vec<FormOfLink>, Error> {
        let exists: bool = self.connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM entries WHERE id=?1)",
            [source.entry.0],
            |row| row.get(0),
        )?;
        if !exists {
            return Err(Error::EntryNotFound(source.entry.0));
        }
        let limit = i64::try_from(limit).map_err(|_| Error::InvalidLimit)?;
        let mut statement = self.connection.prepare_cached(
            "SELECT position,term,rules_json FROM form_of WHERE entry_id=?1 ORDER BY position LIMIT ?2"
        )?;
        let rows = statement.query_map(params![source.entry.0, limit], |row| {
            Ok((
                row.get::<_, usize>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        })?;
        let mut links = Vec::new();
        for row in rows {
            let (position, term, rules) = row?;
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

    pub fn article(&self, reference: &EntryRef) -> Result<Entry, Error> {
        let row = self.connection.query_row(
            "SELECT e.bank,e.row,b.json FROM entries e JOIN bodies b ON b.entry_id=e.id WHERE e.id=?1",
            [reference.entry.0],|row| Ok((row.get::<_,u64>(0)?,row.get::<_,usize>(1)?,row.get::<_,rusqlite::types::Value>(2)?))
        ).optional()?.ok_or(Error::EntryNotFound(reference.entry.0))?;
        let source = SourceLocation {
            bank: row.0,
            row: row.1,
        };
        let json = self.body_json(row.2)?;
        let record: TermEntry = serde_json::from_slice(&json).map_err(json_error)?;
        let meanings = content::kolobok_meanings(&record).map_err(json_error)?;
        Ok(Entry::new(source, record, meanings))
    }

    /// Raw `(mode, reading, data)` rows of a term in insertion order; empty for snapshots without metadata.
    pub fn term_meta_rows(&self, term: &str) -> Result<Vec<(String, String, String)>, Error> {
        if !self.has_term_meta {
            return Ok(Vec::new());
        }
        let mut statement = self
            .connection
            .prepare_cached("SELECT mode, reading, data FROM term_meta WHERE term = ?1 ORDER BY id")?;
        let rows = statement.query_map([term], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn tags(&self) -> Result<Vec<TagRow>, Error> {
        if !self.has_tags {
            return Ok(Vec::new());
        }
        let mut statement = self
            .connection
            .prepare_cached("SELECT name, category, ord, notes, score FROM tags ORDER BY ord, name")?;
        let rows = statement.query_map([], |row| {
            Ok(TagRow {
                name: row.get(0)?,
                category: row.get(1)?,
                order: row.get(2)?,
                notes: row.get(3)?,
                score: row.get(4)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// JSON bytes of a stored body; a value of the wrong type or a broken frame is a corrupt store.
    fn body_json(&self, stored: rusqlite::types::Value) -> Result<Vec<u8>, Error> {
        use rusqlite::types::Value;
        match (&self.bodies, stored) {
            (None, Value::Text(text)) => Ok(text.into_bytes()),
            (Some(decompressor), Value::Blob(frame)) => {
                let size = zstd::zstd_safe::get_frame_content_size(&frame)
                    .ok()
                    .flatten()
                    .filter(|size| *size <= MAX_BODY_BYTES)
                    .ok_or_else(|| Error::InvalidStore("article body frame has no valid size".into()))?;
                let mut decompressor = decompressor.lock().unwrap_or_else(|e| e.into_inner());
                decompressor
                    .decompress(&frame, size as usize)
                    .map_err(|error| Error::InvalidStore(format!("article body does not decompress: {error}")))
            }
            _ => Err(Error::InvalidStore("article body has an unexpected storage type".into())),
        }
    }

    pub fn resource(&self, path: &str) -> Result<Option<Vec<u8>>, Error> {
        Ok(self
            .connection
            .query_row("SELECT data FROM resources WHERE path=?1", [path], |row| {
                row.get(0)
            })
            .optional()?)
    }
}
