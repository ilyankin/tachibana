use super::{CATALOG_APP, Location, open_existing, validate};
use crate::{DictionaryId, Error, SnapshotId};
use rusqlite::Connection;
#[cfg(feature = "import")]
use {
    super::{SCHEMA_VERSION, initialize, open_path, sync_directory},
    rusqlite::{OptionalExtension, TransactionBehavior, params},
};

pub(crate) const FILE: &str = "catalog.sqlite3";

#[cfg(feature = "import")]
const SCHEMA: &str = "
    CREATE TABLE dictionaries(id TEXT PRIMARY KEY, ordinal INTEGER NOT NULL UNIQUE,
                              enabled INTEGER NOT NULL DEFAULT 1, title TEXT) STRICT;
    CREATE TABLE snapshots(id TEXT PRIMARY KEY, dictionary_id TEXT NOT NULL REFERENCES dictionaries(id)) STRICT;
    CREATE TABLE active(dictionary_id TEXT PRIMARY KEY REFERENCES dictionaries(id),
                        snapshot_id TEXT NOT NULL UNIQUE REFERENCES snapshots(id)) STRICT;
";

fn has_title_column(connection: &Connection) -> Result<bool, Error> {
    let mut statement = connection
        .prepare("PRAGMA table_info(dictionaries)")
        .map_err(Error::storage)?;
    let mut rows = statement.query([]).map_err(Error::storage)?;
    while let Some(row) = rows.next().map_err(Error::storage)? {
        if row.get::<_, String>(1).map_err(Error::storage)? == "title" {
            return Ok(true);
        }
    }
    Ok(false)
}

#[cfg(feature = "import")]
fn ensure_title_column(connection: &mut Connection) -> Result<(), Error> {
    if has_title_column(connection)? {
        return Ok(());
    }
    let transaction = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(Error::storage)?;
    if !has_title_column(&transaction)? {
        transaction
            .execute("ALTER TABLE dictionaries ADD COLUMN title TEXT", [])
            .map_err(Error::storage)?;
    }
    transaction.commit().map_err(Error::storage)?;
    Ok(())
}

pub(crate) fn open(location: &Location, writable: bool) -> Result<Connection, Error> {
    #[cfg_attr(not(feature = "import"), allow(unused_mut))]
    let mut connection = open_existing(location, FILE, writable)?;
    validate(&connection, CATALOG_APP, "catalog")?;
    // Readers can observe the last committed catalog after a publisher exits mid-transaction. The VFS of a file store
    // has no shared memory for WAL; there one connection works at a time and the rollback journal keeps commits atomic.
    if writable {
        if matches!(location, Location::Directory(_)) {
            connection
                .pragma_update(None, "journal_mode", "WAL")
                .map_err(Error::storage)?;
        }
        connection
            .pragma_update(None, "synchronous", "FULL")
            .map_err(Error::storage)?;
        #[cfg(feature = "import")]
        ensure_title_column(&mut connection)?;
    }
    let bad_links = connection
        .prepare("PRAGMA foreign_key_check")
        .map_err(Error::storage)?
        .exists([])
        .map_err(Error::storage)?;
    if bad_links {
        return Err(Error::InvalidStore("broken catalog references".into()));
    }
    Ok(connection)
}

/// Publish the initial catalog only after its schema is complete.
#[cfg(feature = "import")]
pub(crate) fn create(location: &Location) -> Result<(), Error> {
    match location {
        Location::Directory(root) => create_in_directory(location, root),
        Location::Store(_) => create_in_store(location),
    }
}

#[cfg(feature = "import")]
fn require_no_snapshots(location: &Location) -> Result<(), Error> {
    if !location.snapshot_entries()?.is_empty() {
        return Err(Error::InvalidStore(
            "catalog is missing or uninitialized but snapshots exist; restore the catalog before opening the installer".into(),
        ));
    }
    Ok(())
}

#[cfg(feature = "import")]
fn create_in_directory(location: &Location, root: &std::path::Path) -> Result<(), Error> {
    if root.join(FILE).try_exists()? {
        open(location, true)?;
        return Ok(());
    }
    require_no_snapshots(location)?;
    let temporary = tempfile::Builder::new()
        .prefix(".catalog-")
        .tempfile_in(root)?;
    let connection = open_path(temporary.path(), true)?;
    initialize(&connection, CATALOG_APP)?;
    connection
        .execute_batch(&format!("BEGIN IMMEDIATE; {SCHEMA} COMMIT;"))
        .map_err(Error::storage)?;
    connection
        .close()
        .map_err(|(_, error)| Error::storage(error))?;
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

/// A store cannot rename, so the schema and `application_id` commit in one transaction. A creation interrupted
/// before the commit leaves a file without either, which the next call fills.
#[cfg(feature = "import")]
fn create_in_store(location: &Location) -> Result<(), Error> {
    if location.exists(FILE)? {
        let connection = open_path(&location.database(FILE), true)?;
        let tables: i64 = connection
            .query_row("SELECT count(*) FROM sqlite_master", [], |row| row.get(0))
            .map_err(Error::storage)?;
        let application: i64 = connection
            .pragma_query_value(None, "application_id", |row| row.get(0))
            .map_err(Error::storage)?;
        if tables > 0 || application != 0 {
            drop(connection);
            open(location, true)?;
            return Ok(());
        }
    }
    require_no_snapshots(location)?;
    let connection = rusqlite::Connection::open(location.database(FILE)).map_err(Error::storage)?;
    connection
        .pragma_update(None, "journal_mode", "DELETE")
        .map_err(Error::storage)?;
    connection
        .pragma_update(None, "synchronous", "FULL")
        .map_err(Error::storage)?;
    connection
        .execute_batch(&format!(
            "BEGIN IMMEDIATE; {SCHEMA}
         PRAGMA application_id = {CATALOG_APP}; PRAGMA user_version = {SCHEMA_VERSION}; COMMIT;"
        ))
        .map_err(Error::storage)?;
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
    pub title: Option<String>,
}

/// Every dictionary in installation order.
///
/// One statement both lists the dictionaries and finds those without an active snapshot: two statements would read
/// two states of the catalog, and a commit of a concurrent import between them would look like a broken catalog.
pub(crate) fn rows(connection: &Connection) -> Result<Vec<CatalogRow>, Error> {
    let mut statement = match connection.prepare(
        "SELECT d.id, a.snapshot_id, d.enabled, d.title FROM dictionaries d
         LEFT JOIN active a ON a.dictionary_id=d.id ORDER BY d.ordinal,d.id",
    ) {
        Ok(statement) => statement,
        Err(_error) if !has_title_column(connection)? => connection
            .prepare(
                "SELECT d.id, a.snapshot_id, d.enabled, NULL FROM dictionaries d
             LEFT JOIN active a ON a.dictionary_id=d.id ORDER BY d.ordinal,d.id",
            )
            .map_err(Error::storage)?,
        Err(error) => return Err(Error::storage(error)),
    };
    let found = statement
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, Option<String>>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, Option<String>>(3)?,
            ))
        })
        .map_err(Error::storage)?;
    let mut result = Vec::new();
    for row in found {
        let (dictionary, snapshot, enabled, title) = row.map_err(Error::storage)?;
        let snapshot = snapshot
            .ok_or_else(|| Error::InvalidStore("dictionary has no active snapshot".into()))?;
        result.push(CatalogRow {
            dictionary: dictionary.parse()?,
            snapshot: snapshot.parse()?,
            enabled: enabled != 0,
            title,
        });
    }
    Ok(result)
}

/// Active snapshots in installation order, including disabled dictionaries.
pub(crate) fn active(connection: &Connection) -> Result<Vec<(DictionaryId, SnapshotId)>, Error> {
    Ok(rows(connection)?
        .into_iter()
        .map(|row| (row.dictionary, row.snapshot))
        .collect())
}

#[cfg(feature = "import")]
pub(crate) fn contains(connection: &Connection, id: &DictionaryId) -> Result<bool, Error> {
    Ok(connection
        .query_row(
            "SELECT 1 FROM dictionaries WHERE id=?1",
            [id.as_str()],
            |_| Ok(()),
        )
        .optional()
        .map_err(Error::storage)?
        .is_some())
}

#[cfg(feature = "import")]
pub(crate) fn publish(
    connection: &Connection,
    dictionary: &DictionaryId,
    snapshot: &SnapshotId,
) -> Result<(), Error> {
    connection.execute(
        "INSERT INTO dictionaries(id,ordinal) VALUES (?1,(SELECT COALESCE(MAX(ordinal),0)+1 FROM dictionaries)) ON CONFLICT(id) DO NOTHING",
        [dictionary.as_str()],
    ).map_err(Error::storage)?;
    connection
        .execute(
            "INSERT INTO snapshots(id,dictionary_id) VALUES (?1,?2)",
            params![snapshot.as_str(), dictionary.as_str()],
        )
        .map_err(Error::storage)?;
    connection.execute(
        "INSERT INTO active(dictionary_id,snapshot_id) VALUES (?1,?2) ON CONFLICT(dictionary_id) DO UPDATE SET snapshot_id=excluded.snapshot_id",
        params![dictionary.as_str(),snapshot.as_str()],
    ).map_err(Error::storage)?;
    Ok(())
}
