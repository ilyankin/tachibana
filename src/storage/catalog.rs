use super::{CATALOG_APP, initialize, open_existing, sync_directory, validate};
use crate::{DictionaryId, Error, SnapshotId};
use rusqlite::{Connection, OptionalExtension, params};
use std::path::Path;

pub(crate) const FILE: &str = "catalog.sqlite3";

pub(crate) fn open(root: &Path, writable: bool) -> Result<Connection, Error> {
    let connection = open_existing(&root.join(FILE), writable)?;
    validate(&connection, CATALOG_APP, "catalog")?;
    // Readers can observe the last committed catalog after a publisher exits mid-transaction.
    if writable {
        connection.pragma_update(None, "journal_mode", "WAL")?;
        connection.pragma_update(None, "synchronous", "FULL")?;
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
    initialize(&connection, CATALOG_APP)?;
    connection.execute_batch("
        BEGIN IMMEDIATE;
        CREATE TABLE dictionaries(id TEXT PRIMARY KEY, ordinal INTEGER NOT NULL UNIQUE) STRICT;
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

pub(crate) fn active(connection: &Connection) -> Result<Vec<(DictionaryId, SnapshotId)>, Error> {
    let mut statement = connection.prepare(
        "SELECT d.id, a.snapshot_id FROM dictionaries d JOIN active a ON a.dictionary_id=d.id ORDER BY d.ordinal,d.id"
    )?;
    let rows = statement.query_map([], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
    })?;
    let mut result = Vec::new();
    for row in rows {
        let (dictionary, snapshot) = row?;
        result.push((dictionary.parse()?, snapshot.parse()?));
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
