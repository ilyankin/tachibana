pub(crate) mod catalog;
pub(crate) mod sqlite;

use crate::Error;
use rusqlite::{Connection, OpenFlags};
use std::{fs::File, path::Path, time::Duration};

pub(crate) const VERSION: i64 = 1;
pub(crate) const CATALOG_APP: i64 = 0x4a504341;
pub(crate) const SNAPSHOT_APP: i64 = 0x4a504449;

pub(crate) fn open_existing(path: &Path, writable: bool) -> Result<Connection, Error> {
    if !path.metadata()?.is_file() {
        return Err(Error::InvalidStore(format!(
            "not a file: {}",
            path.display()
        )));
    }
    let flags = if writable {
        OpenFlags::SQLITE_OPEN_READ_WRITE
    } else {
        OpenFlags::SQLITE_OPEN_READ_ONLY
    };
    let connection = Connection::open_with_flags(path, flags | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
    connection.busy_timeout(Duration::from_secs(5))?;
    connection.pragma_update(None, "foreign_keys", true)?;
    Ok(connection)
}

pub(crate) fn validate(connection: &Connection, app: i64, kind: &'static str) -> Result<(), Error> {
    let found: i64 = connection.pragma_query_value(None, "application_id", |row| row.get(0))?;
    if found != app {
        return Err(Error::InvalidStore(format!("not a {kind} database")));
    }
    let version: i64 = connection.pragma_query_value(None, "user_version", |row| row.get(0))?;
    if version != VERSION {
        return Err(Error::UnsupportedStorageVersion { kind, version });
    }
    Ok(())
}

pub(crate) fn initialize(connection: &Connection, app: i64) -> Result<(), Error> {
    connection.pragma_update(None, "journal_mode", "DELETE")?;
    connection.pragma_update(None, "synchronous", "FULL")?;
    connection.pragma_update(None, "foreign_keys", true)?;
    connection.pragma_update(None, "application_id", app)?;
    connection.pragma_update(None, "user_version", VERSION)?;
    Ok(())
}

pub(crate) fn sync_directory(path: &Path) -> Result<(), Error> {
    #[cfg(unix)]
    File::open(path)?.sync_all()?;
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

pub(crate) fn integer(value: u64) -> Result<i64, Error> {
    i64::try_from(value).map_err(|_| Error::InvalidArchive("integer exceeds storage range".into()))
}

pub(crate) fn json_error(source: serde_json::Error) -> Error {
    Error::InvalidStore(format!("invalid stored JSON: {source}"))
}
