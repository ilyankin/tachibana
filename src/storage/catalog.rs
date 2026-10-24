use super::{CATALOG_APP, CATALOG_VERSION, initialize, open_existing, sync_directory, validate};
use crate::{DictionaryId, Error, SnapshotId};
use rusqlite::{Connection, OptionalExtension, params};
use std::path::Path;

pub(crate) const FILE: &str = "catalog.sqlite3";

pub(crate) fn open(root: &Path, writable: bool) -> Result<Connection, Error> {
    let connection = open_existing(&root.join(FILE), writable)?;
    validate(&connection, CATALOG_APP, "catalog", 1..=CATALOG_VERSION)?;
    // Readers can observe the last committed catalog after a publisher exits mid-transaction.
    if writable {
        connection.pragma_update(None, "journal_mode", "WAL")?;
        connection.pragma_update(None, "synchronous", "FULL")?;
        migrate(&connection)?;
    }
    let bad_links = connection.prepare("PRAGMA foreign_key_check")?.exists([])?;
    if bad_links {
        return Err(Error::InvalidStore("broken catalog references".into()));
    }
    Ok(connection)
}

/// Publish the initial catalog only after its schema is complete.
pub(crate) fn create(root: &Path) -> Result<(), Error> {
    if root.join(FILE).try_exists()? {
        open(root, true)?;
        return Ok(());
    }
    let temporary = tempfile::Builder::new()
        .prefix(".catalog-")
        .tempfile_in(root)?;
    let connection = open_existing(temporary.path(), true)?;
    initialize(&connection, CATALOG_APP, CATALOG_VERSION)?;
    connection.execute_batch("
        BEGIN IMMEDIATE;
        CREATE TABLE dictionaries(id TEXT PRIMARY KEY, ordinal INTEGER NOT NULL UNIQUE,
                                  enabled INTEGER NOT NULL DEFAULT 1) STRICT;
        CREATE TABLE snapshots(id TEXT PRIMARY KEY, dictionary_id TEXT NOT NULL REFERENCES dictionaries(id)) STRICT;
        CREATE TABLE active(dictionary_id TEXT PRIMARY KEY REFERENCES dictionaries(id),
                            snapshot_id TEXT NOT NULL UNIQUE REFERENCES snapshots(id)) STRICT;
        COMMIT;
    ")?;
    connection
        .close()
        .map_err(|(_, error)| Error::from(error))?;
    temporary.as_file().sync_all()?;
    match temporary.persist_noclobber(root.join(FILE)) {
        Ok(_) => sync_directory(root)?,
        Err(error) if error.error.kind() == std::io::ErrorKind::AlreadyExists => {
            open(root, true)?;
        }
        Err(error) => return Err(Error::Io(error.error)),
    }
    open(root, true)?;
    Ok(())
}

/// One dictionary of the catalog with its active snapshot.
#[derive(Debug, Clone)]
pub(crate) struct CatalogRow {
    pub dictionary: DictionaryId,
    pub snapshot: SnapshotId,
    pub ordinal: i64,
    pub enabled: bool,
}

/// Brings a version 1 catalog to the current layout. Idempotent; call on a writable connection.
pub(crate) fn migrate(connection: &Connection) -> Result<(), Error> {
    if schema_version(connection)? >= CATALOG_VERSION {
        return Ok(());
    }
    connection.execute_batch("BEGIN IMMEDIATE")?;
    let result = (|| -> Result<(), Error> {
        // Re-check under the write lock: another process may have migrated meanwhile.
        if schema_version(connection)? >= CATALOG_VERSION {
            return Ok(());
        }
        if !has_enabled_column(connection)? {
            connection.execute_batch(
                "ALTER TABLE dictionaries ADD COLUMN enabled INTEGER NOT NULL DEFAULT 1",
            )?;
        }
        connection.pragma_update(None, "user_version", CATALOG_VERSION)?;
        Ok(())
    })();
    match result {
        Ok(()) => connection.execute_batch("COMMIT")?,
        Err(error) => {
            let _ = connection.execute_batch("ROLLBACK");
            return Err(error);
        }
    }
    Ok(())
}

fn schema_version(connection: &Connection) -> Result<i64, Error> {
    Ok(connection.pragma_query_value(None, "user_version", |row| row.get(0))?)
}

fn has_enabled_column(connection: &Connection) -> Result<bool, Error> {
    let mut statement = connection.prepare("SELECT name FROM pragma_table_info('dictionaries')")?;
    let names = statement.query_map([], |row| row.get::<_, String>(0))?;
    for name in names {
        if name? == "enabled" {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Every dictionary in installation order. A catalog without the `enabled` column reports all enabled.
pub(crate) fn rows(connection: &Connection) -> Result<Vec<CatalogRow>, Error> {
    let enabled = if has_enabled_column(connection)? {
        "d.enabled"
    } else {
        "1"
    };
    let mut statement = connection.prepare(&format!(
        "SELECT d.id, a.snapshot_id, d.ordinal, {enabled} FROM dictionaries d
         JOIN active a ON a.dictionary_id=d.id ORDER BY d.ordinal,d.id"
    ))?;
    let found = statement.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, i64>(2)?,
            row.get::<_, i64>(3)?,
        ))
    })?;
    let mut result = Vec::new();
    for row in found {
        let (dictionary, snapshot, ordinal, enabled) = row?;
        result.push(CatalogRow {
            dictionary: dictionary.parse()?,
            snapshot: snapshot.parse()?,
            ordinal,
            enabled: enabled != 0,
        });
    }
    let count: usize =
        connection.query_row("SELECT count(*) FROM dictionaries", [], |row| row.get(0))?;
    if count != result.len() {
        return Err(Error::InvalidStore(
            "dictionary has no active snapshot".into(),
        ));
    }
    Ok(result)
}

/// Active snapshots in installation order; `enabled_only` drops dictionaries the user switched off.
pub(crate) fn active(
    connection: &Connection,
    enabled_only: bool,
) -> Result<Vec<(DictionaryId, SnapshotId)>, Error> {
    Ok(rows(connection)?
        .into_iter()
        .filter(|row| row.enabled || !enabled_only)
        .map(|row| (row.dictionary, row.snapshot))
        .collect())
}

pub(crate) fn contains(connection: &Connection, id: &DictionaryId) -> Result<bool, Error> {
    Ok(connection
        .query_row(
            "SELECT 1 FROM dictionaries WHERE id=?1",
            [id.as_str()],
            |_| Ok(()),
        )
        .optional()?
        .is_some())
}

pub(crate) fn publish(
    connection: &Connection,
    dictionary: &DictionaryId,
    snapshot: &SnapshotId,
) -> Result<(), Error> {
    connection.execute(
        "INSERT INTO dictionaries(id,ordinal) VALUES (?1,(SELECT COALESCE(MAX(ordinal),0)+1 FROM dictionaries)) ON CONFLICT(id) DO NOTHING",
        [dictionary.as_str()],
    )?;
    connection.execute(
        "INSERT INTO snapshots(id,dictionary_id) VALUES (?1,?2)",
        params![snapshot.as_str(), dictionary.as_str()],
    )?;
    connection.execute(
        "INSERT INTO active(dictionary_id,snapshot_id) VALUES (?1,?2) ON CONFLICT(dictionary_id) DO UPDATE SET snapshot_id=excluded.snapshot_id",
        params![dictionary.as_str(),snapshot.as_str()],
    )?;
    Ok(())
}
