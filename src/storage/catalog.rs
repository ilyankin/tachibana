use super::{
    CATALOG_APP, CATALOG_VERSION, Location, initialize, open_existing, open_path, sync_directory,
    validate,
};
use crate::{DictionaryId, Error, SnapshotId};
use rusqlite::{Connection, OptionalExtension, params};

pub(crate) const FILE: &str = "catalog.sqlite3";

const SCHEMA: &str = "
    CREATE TABLE dictionaries(id TEXT PRIMARY KEY, ordinal INTEGER NOT NULL UNIQUE,
                              enabled INTEGER NOT NULL DEFAULT 1) STRICT;
    CREATE TABLE snapshots(id TEXT PRIMARY KEY, dictionary_id TEXT NOT NULL REFERENCES dictionaries(id)) STRICT;
    CREATE TABLE active(dictionary_id TEXT PRIMARY KEY REFERENCES dictionaries(id),
                        snapshot_id TEXT NOT NULL UNIQUE REFERENCES snapshots(id)) STRICT;
";

pub(crate) fn open(location: &Location, writable: bool) -> Result<Connection, Error> {
    let connection = open_existing(location, FILE, writable)?;
    validate(&connection, CATALOG_APP, "catalog", 1..=CATALOG_VERSION)?;
    // Readers can observe the last committed catalog after a publisher exits mid-transaction. The VFS of a file store
    // has no shared memory for WAL; there one connection works at a time and the rollback journal keeps commits atomic.
    if writable {
        if matches!(location, Location::Directory(_)) {
            connection.pragma_update(None, "journal_mode", "WAL")?;
        }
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
pub(crate) fn create(location: &Location) -> Result<(), Error> {
    match location {
        Location::Directory(root) => create_in_directory(location, root),
        Location::Store(_) => create_in_store(location),
    }
}

fn create_in_directory(location: &Location, root: &std::path::Path) -> Result<(), Error> {
    if root.join(FILE).try_exists()? {
        open(location, true)?;
        return Ok(());
    }
    let temporary = tempfile::Builder::new()
        .prefix(".catalog-")
        .tempfile_in(root)?;
    let connection = open_path(temporary.path(), true)?;
    initialize(&connection, CATALOG_APP, CATALOG_VERSION)?;
    connection.execute_batch(&format!("BEGIN IMMEDIATE; {SCHEMA} COMMIT;"))?;
    connection
        .close()
        .map_err(|(_, error)| Error::from(error))?;
    temporary.as_file().sync_all()?;
    match temporary.persist_noclobber(root.join(FILE)) {
        Ok(_) => sync_directory(root)?,
        Err(error) if error.error.kind() == std::io::ErrorKind::AlreadyExists => {
            open(location, true)?;
        }
        Err(error) => return Err(Error::Io(error.error)),
    }
    open(location, true)?;
    Ok(())
}

/// A store cannot rename, so the catalog is created in place: the schema, `application_id` and `user_version` commit
/// in one transaction. A creation interrupted before the commit leaves a file without any of them, which the next
/// call fills.
fn create_in_store(location: &Location) -> Result<(), Error> {
    if location.exists(FILE)? {
        let connection = open_path(&location.database(FILE), true)?;
        let tables: i64 =
            connection.query_row("SELECT count(*) FROM sqlite_master", [], |row| row.get(0))?;
        let application: i64 =
            connection.pragma_query_value(None, "application_id", |row| row.get(0))?;
        if tables > 0 || application != 0 {
            drop(connection);
            open(location, true)?;
            return Ok(());
        }
    }
    let connection = rusqlite::Connection::open(location.database(FILE))?;
    connection.pragma_update(None, "journal_mode", "DELETE")?;
    connection.pragma_update(None, "synchronous", "FULL")?;
    connection.execute_batch(&format!(
        "BEGIN IMMEDIATE; {SCHEMA}
         PRAGMA application_id = {CATALOG_APP}; PRAGMA user_version = {CATALOG_VERSION}; COMMIT;"
    ))?;
    drop(connection);
    open(location, true)?;
    Ok(())
}

/// One dictionary of the catalog with its active snapshot.
#[derive(Debug, Clone)]
pub(crate) struct CatalogRow {
    pub dictionary: DictionaryId,
    pub snapshot: SnapshotId,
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
///
/// One statement both lists the dictionaries and finds those without an active snapshot: two statements would read
/// two states of the catalog, and a commit of a concurrent import between them would look like a broken catalog.
pub(crate) fn rows(connection: &Connection) -> Result<Vec<CatalogRow>, Error> {
    let enabled = if has_enabled_column(connection)? {
        "d.enabled"
    } else {
        "1"
    };
    let mut statement = connection.prepare(&format!(
        "SELECT d.id, a.snapshot_id, {enabled} FROM dictionaries d
         LEFT JOIN active a ON a.dictionary_id=d.id ORDER BY d.ordinal,d.id"
    ))?;
    let found = statement.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, Option<String>>(1)?,
            row.get::<_, i64>(2)?,
        ))
    })?;
    let mut result = Vec::new();
    for row in found {
        let (dictionary, snapshot, enabled) = row?;
        let snapshot = snapshot
            .ok_or_else(|| Error::InvalidStore("dictionary has no active snapshot".into()))?;
        result.push(CatalogRow {
            dictionary: dictionary.parse()?,
            snapshot: snapshot.parse()?,
            enabled: enabled != 0,
        });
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
