pub(crate) mod body;
pub(crate) mod catalog;
pub(crate) mod codec;
pub(crate) mod filter;
#[cfg(feature = "import")]
pub(crate) mod prepared;
pub(crate) mod sqlite;

use crate::{Error, HostStore, SnapshotId, installation::SnapshotPin};
use rusqlite::{Connection, OpenFlags};
use std::{
    fmt,
    fs::{File, OpenOptions},
    io::Read,
    path::{Path, PathBuf},
    sync::MutexGuard,
    time::Duration,
};

/// The lock file of a directory installation, next to the catalog. It is not inside `snapshots`, whose entries
/// garbage collection takes for snapshots.
#[cfg(feature = "import")]
const IMPORT_LOCK: &str = ".import.lock";
const SNAPSHOT_LOCK: &str = ".snapshots.lock";

/// A lock on [`IMPORT_LOCK`]: shared for an import, from before it creates its staging directory until the catalog
/// commits, exclusive for garbage collection. A collector that cannot take it skips its pass, so it never sees a
/// staging directory or an uncommitted snapshot, in this process or another one. The lock goes away with the value.
/// A store needs none and holds `None`: it pins its own snapshots (`SnapshotPin`).
#[cfg(feature = "import")]
pub(crate) struct DirectoryLock {
    _file: Option<File>,
}

/// Covers the interval between reading catalog IDs and opening their files, or removing obsolete files.
pub(crate) struct SnapshotLock<'a> {
    _file: Option<File>,
    _store: Option<MutexGuard<'a, ()>>,
}

pub(crate) const CATALOG_APP: i64 = 0x5441_4341;
pub(crate) const SNAPSHOT_APP: i64 = 0x5441_4449;

/// `user_version` of catalogs and snapshots. A change of the catalog or snapshot schema raises it: there are no
/// migrations, and a database with another number is reported as `Error::SchemaVersion` for the host to install its
/// dictionaries again.
pub(crate) const SCHEMA_VERSION: i64 = 1;

pub(crate) const SNAPSHOTS: &str = "snapshots";

/// Where an installation keeps its SQLite files.
///
/// A directory publishes through a staging directory and an atomic rename, and the files of a removed snapshot stay
/// readable for open sessions. A [`HostStore`] has neither: a snapshot is written under its final name and published by
/// the catalog commit, and the files of a removed snapshot go when no session has it open.
#[derive(Clone)]
pub(crate) enum Location {
    Directory(PathBuf),
    Store(HostStore),
}

impl fmt::Debug for Location {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Directory(root) => f.debug_tuple("Directory").field(root).finish(),
            Self::Store(store) => f.debug_tuple("Store").field(store).finish(),
        }
    }
}

impl Location {
    /// Coordinate snapshot reads and unlinks across processes and sessions.
    ///
    /// Readers hold a shared lock while resolving catalog paths and opening SQLite connections. Importers take an
    /// exclusive lock before deleting snapshot files so SQLite WAL visibility on `catalog.sqlite3` never outlives an
    /// unlinked snapshot file.
    pub(crate) fn lock_snapshots(&self, exclusive: bool) -> Result<SnapshotLock<'_>, Error> {
        match self {
            Self::Directory(root) => {
                let path = root.join(SNAPSHOT_LOCK);
                let file = if exclusive {
                    OpenOptions::new().write(true).open(&path)?
                } else {
                    File::open(&path)?
                };
                if exclusive {
                    file.lock()?;
                } else {
                    file.lock_shared()?;
                }
                Ok(SnapshotLock {
                    _file: Some(file),
                    _store: None,
                })
            }
            Self::Store(store) => Ok(SnapshotLock {
                _file: None,
                _store: Some(store.lock_snapshots()),
            }),
        }
    }

    /// Create the lifecycle lock before publishing a directory's first catalog. Readers never create or write it.
    #[cfg(feature = "import")]
    pub(crate) fn prepare_snapshot_lock(&self) -> Result<(), Error> {
        if let Self::Directory(root) = self {
            OpenOptions::new()
                .create(true)
                .write(true)
                .truncate(false)
                .open(root.join(SNAPSHOT_LOCK))?;
        }
        Ok(())
    }

    /// An existing directory, canonicalized so that a later change of the working directory does not move it.
    pub(crate) fn directory(root: &Path) -> Result<Self, Error> {
        Ok(Self::Directory(root.canonicalize()?))
    }

    /// The filename SQLite opens for `name`.
    pub(crate) fn database(&self, name: &str) -> PathBuf {
        match self {
            Self::Directory(root) => root.join(name),
            Self::Store(store) => PathBuf::from(store.files().path(name)),
        }
    }

    #[cfg(feature = "import")]
    pub(crate) fn exists(&self, name: &str) -> Result<bool, Error> {
        match self {
            Self::Directory(root) => Ok(root.join(name).try_exists()?),
            Self::Store(store) => Ok(store.files().exists(name)?),
        }
    }

    /// Size of a database in bytes, 0 when it cannot be read. A store is asked through SQLite: the VFS of the browser
    /// tells a file's size only by copying it out.
    #[cfg(feature = "import")]
    pub(crate) fn size(&self, name: &str) -> u64 {
        match self {
            Self::Directory(root) => {
                std::fs::metadata(root.join(name)).map_or(0, |meta| meta.len())
            }
            Self::Store(_) => open_existing(self, name, false)
                .and_then(|connection| {
                    connection.query_row(
                        "SELECT page_count * page_size FROM pragma_page_count(), pragma_page_size()",
                        [],
                        |row| row.get::<_, i64>(0),
                    ).map_err(Error::storage)
                })
                .map_or(0, |bytes| bytes as u64),
        }
    }

    /// Removes the files of a snapshot; in a store, a snapshot a session reads loses them when it closes. Best effort:
    /// whatever stays is collected later.
    #[cfg(feature = "import")]
    pub(crate) fn remove_snapshot(&self, snapshot: &str) {
        match self {
            Self::Directory(root) => {
                let _ = std::fs::remove_dir_all(root.join(SNAPSHOTS).join(snapshot));
            }
            Self::Store(store) => store.remove_snapshot(snapshot),
        }
    }

    /// Keeps the files of a store snapshot while the pin lives; a directory needs none, because unix keeps a removed
    /// file readable for the connections that have it open.
    pub(crate) fn pin(&self, snapshot: &str) -> Option<SnapshotPin> {
        match self {
            Self::Directory(_) => None,
            Self::Store(store) => Some(store.pin(snapshot)),
        }
    }

    /// Whether a session or an import holds the snapshot open; always false in a directory, which uses
    /// [`Self::lock_for_import`] and unix unlink semantics instead.
    #[cfg(feature = "import")]
    pub(crate) fn is_open(&self, snapshot: &str) -> bool {
        match self {
            Self::Directory(_) => false,
            Self::Store(store) => store.is_open(snapshot),
        }
    }

    /// Takes the shared lock that keeps garbage collection away from an import in progress; blocks while a
    /// collector holds the exclusive one, which is short.
    #[cfg(feature = "import")]
    pub(crate) fn lock_for_import(&self) -> Result<DirectoryLock, Error> {
        match self {
            Self::Directory(root) => {
                let file = lock_file(root)?;
                file.lock_shared()?;
                Ok(DirectoryLock { _file: Some(file) })
            }
            Self::Store(_) => Ok(DirectoryLock { _file: None }),
        }
    }

    /// Takes the exclusive lock for garbage collection, or `None` when an import holds the installation: the
    /// collector then skips its pass and the next `open` collects.
    #[cfg(feature = "import")]
    pub(crate) fn lock_for_collection(&self) -> Result<Option<DirectoryLock>, Error> {
        match self {
            Self::Directory(root) => {
                let file = lock_file(root)?;
                match file.try_lock() {
                    Ok(()) => Ok(Some(DirectoryLock { _file: Some(file) })),
                    Err(std::fs::TryLockError::WouldBlock) => Ok(None),
                    Err(std::fs::TryLockError::Error(error)) => Err(error.into()),
                }
            }
            Self::Store(_) => Ok(Some(DirectoryLock { _file: None })),
        }
    }

    /// The entries of the snapshots folder: snapshot IDs and, in a directory, leftovers of interrupted imports.
    #[cfg(feature = "import")]
    pub(crate) fn snapshot_entries(&self) -> Result<Vec<String>, Error> {
        match self {
            Self::Directory(root) => {
                let mut names = Vec::new();
                let entries = match std::fs::read_dir(root.join(SNAPSHOTS)) {
                    Ok(entries) => entries,
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(names),
                    Err(error) => return Err(error.into()),
                };
                for entry in entries {
                    names.push(entry?.file_name().to_string_lossy().into_owned());
                }
                Ok(names)
            }
            Self::Store(store) => {
                let mut names: Vec<String> = store
                    .files()
                    .list()?
                    .iter()
                    .filter_map(|name| name.strip_prefix(SNAPSHOTS)?.strip_prefix('/'))
                    .filter_map(|rest| rest.split('/').next())
                    .map(str::to_owned)
                    .collect();
                names.sort();
                names.dedup();
                Ok(names)
            }
        }
    }
}

#[cfg(feature = "import")]
fn lock_file(root: &Path) -> Result<File, Error> {
    Ok(OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(root.join(IMPORT_LOCK))?)
}

/// The file of a snapshot, relative to the installation.
pub(crate) fn snapshot_name(snapshot: &SnapshotId) -> String {
    format!("{SNAPSHOTS}/{snapshot}/{}", sqlite::FILE)
}

pub(crate) fn open_existing(
    location: &Location,
    name: &str,
    writable: bool,
) -> Result<Connection, Error> {
    match location {
        Location::Directory(root) => {
            let path = root.join(name);
            let mut file = File::open(&path)?;
            let metadata = file.metadata()?;
            if !metadata.is_file() {
                return Err(Error::InvalidStore(format!(
                    "not a file: {}",
                    path.display()
                )));
            }
            let mut header = [0; 100];
            if metadata.len() < header.len() as u64 {
                return Err(Error::InvalidStore(format!("truncated database: {name}")));
            }
            file.read_exact(&mut header)?;
            if &header[..16] != b"SQLite format 3\0" {
                return Err(Error::InvalidStore(format!(
                    "invalid SQLite header: {name}"
                )));
            }
            let page_size = match u16::from_be_bytes([header[16], header[17]]) {
                1 => 65_536,
                value => u64::from(value),
            };
            if !(512..=65_536).contains(&page_size)
                || !page_size.is_power_of_two()
                || !metadata.len().is_multiple_of(page_size)
            {
                return Err(Error::InvalidStore(format!(
                    "invalid database page size or length: {name}"
                )));
            }
            // Snapshots are immutable and have no WAL: their committed page count must match the whole file.
            let pages = u32::from_be_bytes([header[28], header[29], header[30], header[31]]);
            if name.starts_with("snapshots/") && u64::from(pages) * page_size != metadata.len() {
                return Err(Error::InvalidStore(format!(
                    "snapshot page count does not match its length: {name}"
                )));
            }
        }
        Location::Store(store) => {
            if !store.files().exists(name)? {
                return Err(Error::Io(std::io::Error::new(
                    std::io::ErrorKind::NotFound,
                    format!("no file {name} in the store"),
                )));
            }
        }
    }
    open_path(&location.database(name), writable)
}

pub(crate) fn open_path(path: &Path, writable: bool) -> Result<Connection, Error> {
    let flags = if writable {
        OpenFlags::SQLITE_OPEN_READ_WRITE
    } else {
        OpenFlags::SQLITE_OPEN_READ_ONLY
    };
    let connection = Connection::open_with_flags(path, flags | OpenFlags::SQLITE_OPEN_NO_MUTEX)
        .map_err(Error::storage)?;
    connection
        .busy_timeout(Duration::from_secs(5))
        .map_err(Error::storage)?;
    connection
        .pragma_update(None, "foreign_keys", true)
        .map_err(Error::storage)?;
    Ok(connection)
}

pub(crate) fn validate(connection: &Connection, app: i64, kind: &'static str) -> Result<(), Error> {
    let found: i64 = connection
        .pragma_query_value(None, "application_id", |row| row.get(0))
        .map_err(Error::storage)?;
    if found != app {
        return Err(Error::InvalidStore(format!("not a {kind} database")));
    }
    let version: i64 = connection
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .map_err(Error::storage)?;
    if version != SCHEMA_VERSION {
        return Err(Error::SchemaVersion {
            store: kind,
            found: version,
            expected: SCHEMA_VERSION,
        });
    }
    Ok(())
}

/// Explicit scan; opening a large immutable snapshot must not scan all of its pages.
pub(crate) fn verify_integrity(connection: &Connection) -> Result<(), Error> {
    let result: String = connection
        .query_row("PRAGMA integrity_check", [], |row| row.get(0))
        .map_err(Error::storage)?;
    if result != "ok"
        || connection
            .prepare("PRAGMA foreign_key_check")
            .map_err(Error::storage)?
            .exists([])
            .map_err(Error::storage)?
    {
        return Err(Error::InvalidStore(format!(
            "database integrity check failed: {result}"
        )));
    }
    Ok(())
}

#[cfg(feature = "import")]
pub(crate) fn initialize(connection: &Connection, app: i64) -> Result<(), Error> {
    connection
        .pragma_update(None, "journal_mode", "DELETE")
        .map_err(Error::storage)?;
    connection
        .pragma_update(None, "synchronous", "FULL")
        .map_err(Error::storage)?;
    connection
        .pragma_update(None, "foreign_keys", true)
        .map_err(Error::storage)?;
    connection
        .pragma_update(None, "application_id", app)
        .map_err(Error::storage)?;
    connection
        .pragma_update(None, "user_version", SCHEMA_VERSION)
        .map_err(Error::storage)?;
    Ok(())
}

#[cfg(feature = "import")]
pub(crate) fn sync_directory(path: &Path) -> Result<(), Error> {
    cfg_select! {
        unix => std::fs::File::open(path)?.sync_all()?,
        _ => {
            let _ = path;
        }
    }
    Ok(())
}

#[cfg(feature = "import")]
pub(crate) fn integer(value: u64) -> Result<i64, Error> {
    i64::try_from(value).map_err(|_| Error::InvalidArchive("integer exceeds storage range".into()))
}

pub(crate) fn validate_path(name: &str) -> Result<(), Error> {
    if name.is_empty()
        || name.contains('\\')
        || name.contains(':')
        || name
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == "..")
    {
        return Err(Error::InvalidArchive(format!(
            "unsafe resource path: {name}"
        )));
    }
    Ok(())
}

pub(crate) fn json_error(source: serde_json::Error) -> Error {
    Error::InvalidStore(format!("invalid stored JSON: {source}"))
}

// The browser has no file locks, so the lock guards there are empty values and this test has nothing to check.
#[cfg(all(test, feature = "import", not(target_family = "wasm")))]
mod tests {
    use super::*;

    #[test]
    fn imports_share_the_lock_and_exclude_garbage_collection() {
        let dir = tempfile::tempdir().unwrap();
        let location = Location::Directory(dir.path().to_owned());

        let first = location.lock_for_import().unwrap();
        let second = location.lock_for_import().unwrap();
        assert!(location.lock_for_collection().unwrap().is_none());

        drop(first);
        assert!(
            location.lock_for_collection().unwrap().is_none(),
            "the second import still holds it"
        );

        drop(second);
        let collection = location.lock_for_collection().unwrap();
        assert!(collection.is_some());
        assert!(
            location.lock_for_collection().unwrap().is_none(),
            "one collector at a time"
        );
        drop(collection);
    }
}
