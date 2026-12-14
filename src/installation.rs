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
        /// Canonical hyphenated UUID identifier for an installed dictionary or snapshot.
        #[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name(String);
        impl $name {
            #[cfg(feature = "import")]
            pub(crate) fn new() -> Self {
                Self(uuid::Uuid::new_v4().to_string())
            }
            /// Returns the canonical hyphenated UUID string.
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

/// Snapshot-scoped integer identifier of a dictionary entry row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EntryId(pub(crate) i64);

impl EntryId {
    /// Returns the raw integer entry identifier.
    pub fn get(self) -> i64 {
        self.0
    }
}

/// Reference to a single dictionary entry within a specific snapshot.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct EntryRef {
    pub(crate) snapshot: SnapshotId,
    pub(crate) entry: EntryId,
}

impl EntryRef {
    /// Returns the snapshot containing this entry.
    pub fn snapshot(&self) -> &SnapshotId {
        &self.snapshot
    }
    /// Returns the entry identifier within its snapshot.
    pub fn id(&self) -> EntryId {
        self.entry
    }
}

/// Selection data from the pinned snapshot. The key in the batch identifies the entry.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct EntryHeader {
    pub(crate) term: String,
    pub(crate) reading: String,
    pub(crate) source: SourceLocation,
    pub(crate) rules: Vec<String>,
    pub(crate) definition_tags: Vec<HeaderTag>,
    pub(crate) term_tags: Vec<HeaderTag>,
}

/// A name absent from this snapshot's tag bank has no category.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct HeaderTag {
    pub(crate) name: String,
    pub(crate) category: Option<Arc<str>>,
}

/// Indexed field of a dictionary entry that matched a lookup query.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[non_exhaustive]
pub enum MatchKind {
    /// Matched the entry's headword term.
    Term,
    /// Matched the entry's reading.
    Reading,
    /// Matched both the headword term and the reading.
    Both,
}

/// Entry header returned by a dictionary lookup without loading its article body.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct LookupHit {
    /// Snapshot-qualified reference used to load the full article.
    pub entry: EntryRef,
    /// Headword term stored in the dictionary.
    pub term: String,
    /// Reading stored in the dictionary; empty when the entry has no separate reading.
    pub reading: String,
    /// Term bank number and row number within the source archive.
    pub source: SourceLocation,
    /// Whether the query matched `term`, `reading`, or both.
    pub matched_as: MatchKind,
    pub(crate) has_form_of: bool,
}

/// Result of an exact or conditioned lookup across installed dictionaries.
#[derive(Debug)]
#[non_exhaustive]
pub struct LookupResults {
    /// Matching entry headers.
    pub hits: Vec<LookupHit>,
    /// True when more matches existed beyond the requested result limit.
    pub truncated: bool,
}

/// Metadata and content counts for an active installed dictionary.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct DictionaryInfo {
    /// Stable identifier of the dictionary across snapshot replacements.
    pub dictionary_id: DictionaryId,
    /// Identifier of the currently active snapshot.
    pub snapshot_id: SnapshotId,
    /// Dictionary title from `index.json`.
    pub title: String,
    /// Dictionary revision string from `index.json`.
    pub revision: String,
    /// Number of term entries stored in the snapshot.
    pub entry_count: u64,
    /// Number of indexed `FormOf` links across all entries in the snapshot.
    pub form_of_count: u64,
    /// Number of auxiliary archive resources (media, stylesheets, or uninterpreted banks) stored.
    pub resource_count: u64,
    /// Lowercase hex SHA-256 digest of the imported source archive bytes.
    pub source_sha256: String,
    /// Preserved as raw resources, not interpreted as semantic banks.
    pub uninterpreted_banks: Vec<String>,
    /// Content categories present in the dictionary, in canonical order.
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
    /// Term dictionary (`term_bank_*.json`).
    Terms,
    /// Term frequency metadata (`term_meta_bank_*.json` with mode `freq`).
    Frequency,
    /// Pitch accent metadata (`term_meta_bank_*.json` with mode `pitch`).
    Pitch,
    /// IPA transcription metadata (`term_meta_bank_*.json` with mode `ipa`).
    Ipa,
    /// Kanji dictionary (`kanji_bank_*.json`).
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
    /// Returns whether the named file exists in the store.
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
    /// Wraps a [`FileStore`] in a shared handle that tracks open snapshots.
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

/// Cooperative cancellation flag shared across clones of an operation.
#[derive(Debug, Clone, Default)]
pub struct CancellationToken(Arc<AtomicBool>);

impl CancellationToken {
    /// Signals cancellation to all clones of this token.
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    /// Returns true if [`Self::cancel`] has been called.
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

/// Resource and size bounds enforced while reading and importing a dictionary archive.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct ImportLimits {
    /// Maximum number of files allowed in the archive. Defaults to 4096.
    pub max_files: usize,
    /// Maximum uncompressed byte size of a single file in the archive. Defaults to 32 MiB.
    pub max_file_bytes: u64,
    /// Maximum cumulative uncompressed bytes read across the archive. Defaults to 2 GiB.
    pub max_total_bytes: u64,
    /// Maximum UTF-8 byte length of a single JSON bank row. Defaults to 16 MiB.
    pub max_row_bytes: usize,
    /// Maximum number of term entries imported from an archive. Defaults to 2,000,000.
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

/// Configuration for a single dictionary import operation.
#[derive(Debug, Clone, Default)]
#[non_exhaustive]
pub struct ImportOptions {
    /// The installed dictionary to publish a new version of; `None` installs a new dictionary.
    pub replace: Option<DictionaryId>,
    /// Archive size and row count bounds enforced during import.
    pub limits: ImportLimits,
    /// Token polled periodically to abort the import with [`Error::Cancelled`].
    pub cancellation: CancellationToken,
    /// With `replace` `None`, refuse with [`crate::Error::AlreadyInstalled`] an archive of a dictionary the catalog
    /// has: the same `index.json` title, a build date in brackets at its end aside. `contract::HostInstaller`
    /// always sets it; the default lets tools and tests install copies of one dictionary.
    pub refuse_installed_title: bool,
}

/// Stage reached by an in-progress dictionary import.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ImportPhase {
    /// Reading and indexing term bank entries.
    Terms,
    /// Reading and indexing term metadata banks (frequency, pitch, IPA).
    Meta,
    /// Copying archive resources into the snapshot.
    Resources,
    /// Snapshot database is written and synced, awaiting catalog publication.
    ReadyToPublish,
    /// Snapshot has been registered in the catalog transaction before final commit.
    Publishing,
}

/// Progress snapshot reported to an import callback.
#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub struct ImportProgress {
    /// Current stage of the import.
    pub phase: ImportPhase,
    /// Term entries written so far.
    pub entries: u64,
    /// Term metadata rows written so far.
    pub meta_rows: u64,
    /// Uncompressed bytes of the archive's files read so far. Grows monotonically and equals `total_bytes` once every
    /// file has been read.
    pub processed_bytes: u64,
    /// Uncompressed bytes of every file the import reads; 0 until the central directory is known, which is after the
    /// checksum and the sampling of the first rows.
    pub total_bytes: u64,
}
