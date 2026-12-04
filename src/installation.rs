//! Public types for installed dictionaries, independent of SQLite's representation.

use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    fmt,
    str::FromStr,
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
    },
};

use crate::{Error, FrequencyMode, model::SourceLocation};

macro_rules! uuid_id {
    ($name:ident) => {
        #[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name(String);
        impl $name {
            #[cfg(feature = "import")]
            pub(crate) fn new() -> Self {
                Self(uuid::Uuid::new_v4().to_string())
            }
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }
        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                self.0.fmt(f)
            }
        }
        impl FromStr for $name {
            type Err = Error;
            fn from_str(value: &str) -> Result<Self, Error> {
                uuid::Uuid::parse_str(value)
                    .map(|id| Self(id.to_string()))
                    .map_err(|_| Error::InvalidId(value.to_owned()))
            }
        }
    };
}

uuid_id!(DictionaryId);
uuid_id!(SnapshotId);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EntryId(pub(crate) i64);

impl EntryId {
    pub fn get(self) -> i64 {
        self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntryRef {
    pub(crate) snapshot: SnapshotId,
    pub(crate) entry: EntryId,
}

impl EntryRef {
    pub fn snapshot(&self) -> &SnapshotId {
        &self.snapshot
    }
    pub fn id(&self) -> EntryId {
        self.entry
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[non_exhaustive]
pub enum MatchKind {
    Term,
    Reading,
    Both,
}

#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct LookupHit {
    pub entry: EntryRef,
    pub term: String,
    pub reading: String,
    pub source: SourceLocation,
    pub matched_as: MatchKind,
    pub(crate) has_form_of: bool,
}

#[derive(Debug)]
#[non_exhaustive]
pub struct LookupResults {
    pub hits: Vec<LookupHit>,
    pub truncated: bool,
}

#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct DictionaryInfo {
    pub dictionary_id: DictionaryId,
    pub snapshot_id: SnapshotId,
    pub title: String,
    pub revision: String,
    pub entry_count: u64,
    pub form_of_count: u64,
    pub resource_count: u64,
    pub source_sha256: String,
    /// Preserved as raw resources, not interpreted as semantic banks.
    pub uninterpreted_banks: Vec<String>,
    pub kinds: Vec<DictionaryKind>,
    /// Rows of the interpreted `term_meta` banks (frequency, pitch, IPA).
    pub meta_count: u64,
    /// `frequencyMode` of `index.json`: `rank-based` or `occurrence-based`.
    pub frequency_mode: Option<FrequencyMode>,
}

/// What an installed dictionary contains, in canonical order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[non_exhaustive]
pub enum DictionaryKind {
    Terms,
    Frequency,
    Pitch,
    Ipa,
    Kanji,
}

/// The files of an installation where the platform has no directories or atomic rename, such as a SQLite VFS of the
/// browser (OPFS, IndexedDB). The host registers the VFS before opening the installation; SQLite opens each file by
/// [`Self::path`], and the store answers for the files as a whole. The installation opens it through [`HostStore`].
///
/// `name` is relative and uses `/`: `catalog.sqlite3`, `snapshots/<id>/dictionary.sqlite3`. A snapshot is written
/// under its final name and becomes visible when the catalog commits it.
pub trait FileStore: fmt::Debug + file_store_threading::Bounds {
    /// The filename SQLite opens for `name`.
    fn path(&self, name: &str) -> String;
    fn exists(&self, name: &str) -> std::io::Result<bool>;
    /// Removes the file; a missing file is not an error.
    fn remove(&self, name: &str) -> std::io::Result<()>;
    /// The names of every file of the installation, journals included.
    fn list(&self) -> std::io::Result<Vec<String>>;
}

// A single-threaded browser store can own JavaScript handles. Native and threaded WebAssembly stores still need
// Send + Sync because their engine handles may cross host threads.
mod file_store_threading {
    cfg_select! {
        all(target_family = "wasm", target_os = "unknown", not(target_feature = "atomics")) => {
            pub trait Bounds {}
            impl<T: ?Sized> Bounds for T {}
        }
        _ => {
            pub trait Bounds: Send + Sync {}
            impl<T: Send + Sync + ?Sized> Bounds for T {}
        }
    }
}

/// An installation in a [`FileStore`], the handle its installer and engines share.
///
/// A store cannot keep a removed file readable for the sessions that still read it, so the clones of one handle count
/// which snapshots are open. Deleting a dictionary removes its files at once or, while a session reads them, when the
/// last such session closes; garbage collection applies the same rule to replaced snapshots. Open the installer and
/// every engine of one installation from clones of one handle: two handles over the same files do not see each
/// other's sessions.
#[derive(Clone)]
pub struct HostStore {
    files: Arc<dyn FileStore>,
    open: Arc<Mutex<OpenSnapshots>>,
    snapshots: Arc<Mutex<()>>,
}

/// Open snapshots by ID with the number of readers, and the deleted ones among them.
#[derive(Default)]
struct OpenSnapshots {
    readers: HashMap<String, usize>,
    deleted: HashSet<String>,
}

impl fmt::Debug for HostStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("HostStore").field(&self.files).finish()
    }
}

impl HostStore {
    pub fn new(files: Arc<dyn FileStore>) -> Self {
        Self {
            files,
            open: Arc::default(),
            snapshots: Arc::default(),
        }
    }

    pub(crate) fn files(&self) -> &dyn FileStore {
        &*self.files
    }

    pub(crate) fn lock_snapshots(&self) -> MutexGuard<'_, ()> {
        self.snapshots.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn open(&self) -> MutexGuard<'_, OpenSnapshots> {
        self.open
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Marks a snapshot open until the returned pin is dropped.
    pub(crate) fn pin(&self, snapshot: &str) -> SnapshotPin {
        *self.open().readers.entry(snapshot.to_owned()).or_default() += 1;
        SnapshotPin {
            store: self.clone(),
            snapshot: snapshot.to_owned(),
        }
    }

    #[cfg(feature = "import")]
    pub(crate) fn is_open(&self, snapshot: &str) -> bool {
        self.open().readers.contains_key(snapshot)
    }

    /// Removes the files of a snapshot now or, while it is open, when its last pin is dropped. Best effort: whatever
    /// stays is collected later.
    #[cfg(feature = "import")]
    pub(crate) fn remove_snapshot(&self, snapshot: &str) {
        {
            let mut open = self.open();
            if open.readers.contains_key(snapshot) {
                open.deleted.insert(snapshot.to_owned());
                return;
            }
        }
        self.remove_files(snapshot);
    }

    fn remove_files(&self, snapshot: &str) {
        let prefix = format!("{}/{snapshot}/", crate::storage::SNAPSHOTS);
        if let Ok(names) = self.files.list() {
            for name in names.iter().filter(|name| name.starts_with(&prefix)) {
                let _ = self.files.remove(name);
            }
        }
    }
}

/// Keeps a snapshot of a [`HostStore`] open; the last pin of a deleted snapshot removes its files.
pub(crate) struct SnapshotPin {
    store: HostStore,
    snapshot: String,
}

impl Drop for SnapshotPin {
    fn drop(&mut self) {
        let closed_deleted = {
            let mut open = self.store.open();
            let readers = open
                .readers
                .get_mut(&self.snapshot)
                .expect("a pinned snapshot is counted");
            *readers -= 1;
            if *readers == 0 {
                open.readers.remove(&self.snapshot);
                open.deleted.remove(&self.snapshot)
            } else {
                false
            }
        };
        if closed_deleted {
            self.store.remove_files(&self.snapshot);
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct CancellationToken(Arc<AtomicBool>);

impl CancellationToken {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
    pub(crate) fn check(&self) -> Result<(), Error> {
        if self.0.load(Ordering::Relaxed) {
            Err(Error::Cancelled)
        } else {
            Ok(())
        }
    }
}

#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct ImportLimits {
    pub max_files: usize,
    pub max_file_bytes: u64,
    pub max_total_bytes: u64,
    pub max_row_bytes: usize,
    pub max_entries: u64,
    /// Rows of all `term_meta_bank_*` files together, whatever their mode.
    pub max_meta_rows: u64,
}

impl Default for ImportLimits {
    fn default() -> Self {
        Self {
            max_files: 4096,
            max_file_bytes: 32 * 1024 * 1024,
            max_total_bytes: 2 * 1024 * 1024 * 1024,
            max_row_bytes: 16 * 1024 * 1024,
            max_entries: 2_000_000,
            // The densest known frequency dictionary (Jiten, 585 389 rows) uses about a tenth of this.
            max_meta_rows: 5_000_000,
        }
    }
}

#[derive(Debug, Clone, Default)]
#[non_exhaustive]
pub struct ImportOptions {
    /// The installed dictionary to publish a new version of; `None` installs a new dictionary.
    pub replace: Option<DictionaryId>,
    pub limits: ImportLimits,
    pub cancellation: CancellationToken,
    /// With `replace` `None`, refuse with [`crate::Error::AlreadyInstalled`] an archive of a dictionary the catalog
    /// has: the same `index.json` title, a build date in brackets at its end aside. [`crate::contract::HostInstaller`]
    /// always sets it; the default lets tools and tests install copies of one dictionary.
    pub refuse_installed_title: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ImportPhase {
    Terms,
    Meta,
    Resources,
    ReadyToPublish,
    Publishing,
}

#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub struct ImportProgress {
    pub phase: ImportPhase,
    pub entries: u64,
    pub meta_rows: u64,
    /// Uncompressed bytes of the archive's files read so far. Grows monotonically and equals `total_bytes` once every
    /// file has been read.
    pub processed_bytes: u64,
    /// Uncompressed bytes of every file the import reads; 0 until the central directory is known, which is after the
    /// checksum and the sampling of the first rows.
    pub total_bytes: u64,
}
