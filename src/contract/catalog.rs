//! Installation management for hosts: import with progress, order, enable, delete. A thin layer over [`Catalog`] that
//! maps the contract's string ids and DTOs.
//!
//! Everything here is synchronous. A host runs [`HostCatalog::import`] on a worker thread and polls
//! [`ImportJob::progress`] from another; sessions opened earlier keep their pinned snapshots.

use crate as native;
use crate::{
    CancellationToken, Catalog, DictionaryId, DictionaryKind, Error, FrequencyMode, HostStore,
    ImportLimits, ImportOptions,
    contract::{ContractError, ContractErrorCode},
    import::workers::{self, BankWorkers, NoWorkers},
};
use serde::{Deserialize, Serialize};
use std::{
    io::{Read, Seek},
    path::Path,
    sync::atomic::{AtomicU8, AtomicU64, Ordering},
};

/// Summary of an installed dictionary in the catalog.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "typescript", tsify(large_number_types_as_bigints))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[non_exhaustive]
pub struct InstalledDictionary {
    /// Stable identifier of the installed dictionary.
    pub dictionary_id: String,
    /// Active snapshot identifier currently serving this dictionary.
    pub snapshot_id: String,
    /// Original title from the imported archive (`index.json`), preserved across renames for catalog matching.
    pub title: String,
    /// User-supplied display name set via [`HostCatalog::rename`]; `None` clears the override and uses `title`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "uniffi", uniffi(default = None))]
    pub custom_title: Option<String>,
    /// Revision string from the active snapshot's `index.json`.
    pub revision: String,
    /// Content kinds present in the active snapshot (terms, frequency, pitch, IPA, kanji).
    pub kinds: Vec<DictionaryKind>,
    /// Number of term entries in the active snapshot.
    pub entry_count: u64,
    /// Number of term metadata rows in the active snapshot.
    pub meta_count: u64,
    /// Whether this dictionary is enabled for new lookup sessions.
    pub enabled: bool,
    /// The direction the frequency dictionary declared at import; `None` for anything but the two Yomitan values.
    pub frequency_mode: Option<FrequencyMode>,
    /// Attribution notice from `index.json`.
    pub attribution: String,
    /// On-disk size of the active snapshot in bytes.
    pub size_bytes: u64,
    /// Lowercase hex SHA-256 digest of the imported source archive.
    pub source_sha256: String,
    /// `isUpdatable` of the active version's `index.json`: the author promises a newer `index.json` at
    /// [`Self::index_url`]. Read from the snapshot, so dictionaries installed before the field existed have it too.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[cfg_attr(feature = "uniffi", uniffi(default = false))]
    pub is_updatable: bool,
    /// `indexUrl` of the active version's `index.json`: the address of the latest version's `index.json`. A host
    /// compares its `revision` with [`Self::revision`] only for inequality, because authors write revisions in
    /// formats of their own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "uniffi", uniffi(default = None))]
    pub index_url: Option<String>,
    /// `downloadUrl` of the active version's `index.json`: the archive this version came from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "uniffi", uniffi(default = None))]
    pub download_url: Option<String>,
    /// `author` of the active version's `index.json`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "uniffi", uniffi(default = None))]
    pub author: Option<String>,
}

/// Stage of an in-flight dictionary import.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[non_exhaustive]
pub enum ImportPhase {
    /// Import has not started processing archive banks yet.
    Idle,
    /// Reading and writing `term_bank` rows.
    Terms,
    /// Reading and writing `term_meta_bank` and `tag_bank` rows.
    Meta,
    /// Copying archive assets such as CSS and images.
    Resources,
    /// Snapshot data is staged and ready to be committed to the catalog.
    ReadyToPublish,
    /// Registering the staged snapshot in the catalog.
    Publishing,
    /// Import completed and the snapshot is published.
    Done,
}

impl ImportPhase {
    fn from_u8(value: u8) -> Self {
        match value {
            1 => Self::Terms,
            2 => Self::Meta,
            3 => Self::Resources,
            4 => Self::ReadyToPublish,
            5 => Self::Publishing,
            6 => Self::Done,
            _ => Self::Idle,
        }
    }
}

/// Snapshot of progress counters for an in-flight import.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "typescript", tsify(large_number_types_as_bigints))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[non_exhaustive]
pub struct ImportProgress {
    /// Current import stage.
    pub phase: ImportPhase,
    /// Number of term entries written so far.
    pub entries: u64,
    /// Number of metadata rows written so far.
    pub meta_rows: u64,
    /// Uncompressed bytes of the archive's files read so far; `processed_bytes / total_bytes` is the progress of the
    /// import, whatever mix of terms, meta rows and resources the archive holds.
    pub processed_bytes: u64,
    /// 0 until the archive's directory is read, which comes after the checksum and the sampling of the first rows.
    pub total_bytes: u64,
}

impl From<native::InstalledDictionary> for InstalledDictionary {
    fn from(item: native::InstalledDictionary) -> Self {
        Self {
            dictionary_id: item.dictionary_id.to_string(),
            snapshot_id: item.snapshot_id.to_string(),
            title: item.title,
            custom_title: item.custom_title,
            revision: item.revision,
            kinds: item.kinds.clone(),
            entry_count: item.entry_count,
            meta_count: item.meta_count,
            enabled: item.enabled,
            frequency_mode: item.frequency_mode,
            attribution: item.attribution,
            size_bytes: item.size_bytes,
            source_sha256: item.source_sha256,
            is_updatable: item.is_updatable,
            index_url: item.index_url,
            download_url: item.download_url,
            author: item.author,
        }
    }
}

/// What an import installs.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[non_exhaustive]
pub struct ImportRequest {
    /// Id of an installed dictionary to publish a new version of; `None` installs a new dictionary.
    #[serde(default)]
    #[cfg_attr(feature = "uniffi", uniffi(default = None))]
    pub replace: Option<String>,
}

impl ImportRequest {
    /// An import of a new dictionary.
    pub fn new() -> Self {
        Self::default()
    }

    /// An import that publishes a new version of the installed dictionary `id`.
    pub fn replacing(id: impl Into<String>) -> Self {
        Self {
            replace: Some(id.into()),
        }
    }
}

/// Single-use handle of one import: the worker updates it, any thread may poll or cancel. Share it between threads
/// in an `Arc`.
#[derive(Debug, Default)]
pub struct ImportJob {
    token: CancellationToken,
    phase: AtomicU8,
    entries: AtomicU64,
    meta_rows: AtomicU64,
    processed_bytes: AtomicU64,
    total_bytes: AtomicU64,
}

impl ImportJob {
    /// Creates an idle import job handle.
    pub fn new() -> Self {
        Self::default()
    }

    /// Reads the latest progress counters using relaxed atomics.
    pub fn progress(&self) -> ImportProgress {
        ImportProgress {
            phase: ImportPhase::from_u8(self.phase.load(Ordering::Relaxed)),
            entries: self.entries.load(Ordering::Relaxed),
            meta_rows: self.meta_rows.load(Ordering::Relaxed),
            processed_bytes: self.processed_bytes.load(Ordering::Relaxed),
            total_bytes: self.total_bytes.load(Ordering::Relaxed),
        }
    }

    /// Stops the import at the next row; nothing is published.
    pub fn cancel(&self) {
        self.token.cancel();
    }

    fn update(&self, progress: native::ImportProgress) {
        let phase = match progress.phase {
            native::ImportPhase::Terms => 1,
            native::ImportPhase::Meta => 2,
            native::ImportPhase::Resources => 3,
            native::ImportPhase::ReadyToPublish => 4,
            native::ImportPhase::Publishing => 5,
        };
        self.phase.store(phase, Ordering::Relaxed);
        self.entries.store(progress.entries, Ordering::Relaxed);
        self.meta_rows.store(progress.meta_rows, Ordering::Relaxed);
        self.processed_bytes
            .store(progress.processed_bytes, Ordering::Relaxed);
        self.total_bytes
            .store(progress.total_bytes, Ordering::Relaxed);
    }

    fn finish(&self) {
        self.phase.store(6, Ordering::Relaxed);
    }
}

/// Manages one installation. Call [`HostCatalog::open`] or [`HostCatalog::open_store`] once per process, before
/// any import.
pub struct HostCatalog {
    catalog: Catalog,
}

impl HostCatalog {
    /// Creates the installation if needed and removes leftovers of interrupted imports.
    /// Refuses to recreate a missing catalog while snapshot files exist, preserving them for recovery.
    pub fn open(root: impl AsRef<Path>) -> Result<Self, ContractError> {
        Self::with_catalog(Catalog::open(root.as_ref()).map_err(wrap)?)
    }

    /// The same for an installation in a host's file store, such as a SQLite VFS of the browser. Open the engines of
    /// the installation from clones of the same `store`, so that removing files spares the snapshots they read.
    pub fn open_store(store: HostStore) -> Result<Self, ContractError> {
        Self::with_catalog(Catalog::open_store(store).map_err(wrap)?)
    }

    fn with_catalog(catalog: Catalog) -> Result<Self, ContractError> {
        catalog.collect_garbage().map_err(wrap)?;
        Ok(Self { catalog })
    }

    /// Lists all installed dictionaries in display/priority order.
    pub fn list(&self) -> Result<Vec<InstalledDictionary>, ContractError> {
        Ok(self
            .catalog
            .list()
            .map_err(wrap)?
            .into_iter()
            .map(InstalledDictionary::from)
            .collect())
    }

    /// Installs a Yomitan ZIP from a seekable reader, such as an opened file or the bytes the browser handed over.
    /// Blocks until done, cancelled or failed. Without `replace`, an archive of a dictionary that is installed already
    /// fails with [`ContractErrorCode::AlreadyInstalled`] before the long write, and [`ContractError::conflict`] names
    /// that dictionary: `title` of `index.json` decides, without a build date in brackets at its end, and the user's
    /// name does not count. With `replace` no title is compared. `observe` sees every update of the job on the importing thread, once
    /// per row: a host whose only thread is busy with the import, such as a browser worker, reports progress from
    /// there; others poll [`ImportJob::progress`].
    pub fn import(
        &self,
        source: impl Read + Seek,
        request: &ImportRequest,
        job: &ImportJob,
        observe: impl FnMut(ImportProgress),
    ) -> Result<InstalledDictionary, ContractError> {
        workers::run(self.import_with(source, request, job, observe, None::<&NoWorkers>))
    }

    /// [`Self::import`] with the term banks prepared by `workers`, if there are any. Not covered by semver.
    #[doc(hidden)]
    pub async fn import_with(
        &self,
        source: impl Read + Seek,
        request: &ImportRequest,
        job: &ImportJob,
        mut observe: impl FnMut(ImportProgress),
        workers: Option<&impl BankWorkers>,
    ) -> Result<InstalledDictionary, ContractError> {
        let replace = request
            .replace
            .as_deref()
            .map(str::parse)
            .transpose()
            .map_err(wrap)?;
        let options = ImportOptions {
            replace,
            limits: ImportLimits::default(),
            cancellation: job.token.clone(),
            refuse_installed_title: true,
        };
        let info = self
            .catalog
            .import_with(
                source,
                &options,
                |progress| {
                    job.update(progress);
                    observe(job.progress());
                },
                workers,
            )
            .await
            .map_err(ContractError::from)?;
        job.finish();
        observe(job.progress());
        self.list()?
            .into_iter()
            .find(|item| item.dictionary_id == info.dictionary_id.as_str())
            .ok_or_else(|| {
                ContractError::new(
                    ContractErrorCode::Storage,
                    "imported dictionary is missing from the catalog",
                    None,
                )
            })
    }

    /// `ids` must list every installed dictionary exactly once; the first becomes the first in results.
    pub fn set_order(&self, ids: &[String]) -> Result<(), ContractError> {
        let ids = ids
            .iter()
            .map(|id| id.parse())
            .collect::<Result<Vec<DictionaryId>, _>>()
            .map_err(wrap)?;
        self.catalog.set_order(&ids).map_err(wrap)
    }

    /// Enables or disables the dictionary `id` for subsequent sessions.
    pub fn set_enabled(&self, id: &str, enabled: bool) -> Result<(), ContractError> {
        let id = id.parse().map_err(wrap)?;
        self.catalog.set_enabled(&id, enabled).map_err(wrap)
    }

    /// Sets or clears the user-defined display title for dictionary `id`.
    pub fn rename(&self, id: &str, title: Option<&str>) -> Result<(), ContractError> {
        let id = id.parse().map_err(wrap)?;
        self.catalog.rename(&id, title).map_err(wrap)
    }

    /// Removes the dictionary from the catalog, then its snapshot files. Open sessions keep reading; in a file store
    /// the files go when the last of them closes.
    pub fn delete(&self, id: &str) -> Result<(), ContractError> {
        let id = id.parse().map_err(wrap)?;
        self.catalog.delete(&id).map_err(wrap)
    }

    /// Removes replaced snapshots from the catalog, then their files and leftovers of interrupted imports. Open
    /// directory sessions keep reading unlinked files; a store removes replaced files after their last session closes.
    pub fn collect_garbage(&self) -> Result<(), ContractError> {
        self.catalog.collect_garbage().map_err(wrap)
    }
}

fn wrap(error: Error) -> ContractError {
    ContractError::from_engine(None, error)
}
