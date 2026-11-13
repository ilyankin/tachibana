//! Installation management for hosts: import with progress, order, enable, delete.
//!
//! Everything here is synchronous. A host runs [`HostInstaller::import`] on a worker thread and polls
//! [`ImportJob::progress`] from another; sessions opened earlier keep their pinned snapshots.

use crate::{
    CancellationToken, DictionaryId, DictionaryInfo, DictionaryKind, Error, HostStore,
    ImportLimits, ImportOptions, ImportPhase, ImportProgress, Importer,
    contract::{ContractError, ContractErrorCode},
    storage::{
        Location,
        catalog::{self, CatalogRow},
        snapshot_name, sqlite,
    },
};
use rusqlite::{TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    io::{Read, Seek},
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicU8, AtomicU64, Ordering},
    },
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
pub enum ContractDictionaryKind {
    Terms,
    Frequency,
    Pitch,
    Ipa,
    Kanji,
}

impl From<&DictionaryKind> for ContractDictionaryKind {
    fn from(kind: &DictionaryKind) -> Self {
        match kind {
            DictionaryKind::Terms => Self::Terms,
            DictionaryKind::Frequency => Self::Frequency,
            DictionaryKind::Pitch => Self::Pitch,
            DictionaryKind::Ipa => Self::Ipa,
            DictionaryKind::Kanji => Self::Kanji,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
pub struct ContractInstalledDictionary {
    pub dictionary_id: String,
    pub snapshot_id: String,
    pub title: String,
    pub revision: String,
    pub kinds: Vec<ContractDictionaryKind>,
    pub entry_count: u64,
    pub meta_count: u64,
    pub enabled: bool,
    pub frequency_mode: Option<String>,
    pub attribution: String,
    pub size_bytes: u64,
    pub source_sha256: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
pub enum ContractImportPhase {
    Idle,
    Terms,
    Meta,
    Resources,
    ReadyToPublish,
    Publishing,
    Done,
}

impl ContractImportPhase {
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
pub struct ContractImportProgress {
    pub phase: ContractImportPhase,
    pub entries: u64,
    pub meta_rows: u64,
}

/// Single-use handle of one import: the worker updates it, any thread may poll or cancel.
#[derive(Debug, Default)]
pub struct ImportJob {
    token: CancellationToken,
    phase: AtomicU8,
    entries: AtomicU64,
    meta_rows: AtomicU64,
}

impl ImportJob {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    pub fn progress(&self) -> ContractImportProgress {
        ContractImportProgress {
            phase: ContractImportPhase::from_u8(self.phase.load(Ordering::Relaxed)),
            entries: self.entries.load(Ordering::Relaxed),
            meta_rows: self.meta_rows.load(Ordering::Relaxed),
        }
    }

    /// Stops the import at the next row; nothing is published.
    pub fn cancel(&self) {
        self.token.cancel();
    }

    fn update(&self, progress: ImportProgress) {
        let phase = match progress.phase {
            ImportPhase::Terms => 1,
            ImportPhase::Meta => 2,
            ImportPhase::Resources => 3,
            ImportPhase::ReadyToPublish => 4,
            ImportPhase::Publishing => 5,
        };
        self.phase.store(phase, Ordering::Relaxed);
        self.entries.store(progress.entries, Ordering::Relaxed);
        self.meta_rows.store(progress.meta_rows, Ordering::Relaxed);
    }

    fn finish(&self) {
        self.phase.store(6, Ordering::Relaxed);
    }
}

/// Manages one installation. Call [`HostInstaller::open`] or [`HostInstaller::open_store`] once per process, before
/// any import.
pub struct HostInstaller {
    importer: Importer,
}

impl HostInstaller {
    /// Creates the installation if needed, migrates the catalog and removes leftovers of interrupted imports.
    pub fn open(root: impl AsRef<Path>) -> Result<Self, ContractError> {
        Self::with_importer(Importer::new(root.as_ref()).map_err(wrap)?)
    }

    /// The same for an installation in a host's file store, such as a SQLite VFS of the browser. Open the engines of
    /// the installation from clones of the same `store`, so that removing files spares the snapshots they read.
    pub fn open_store(store: HostStore) -> Result<Self, ContractError> {
        Self::with_importer(Importer::with_store(store).map_err(wrap)?)
    }

    fn with_importer(importer: Importer) -> Result<Self, ContractError> {
        let installer = Self { importer };
        installer.collect_garbage()?;
        Ok(installer)
    }

    fn location(&self) -> &Location {
        self.importer.location()
    }

    pub fn list(&self) -> Result<Vec<ContractInstalledDictionary>, ContractError> {
        self.try_list().map_err(wrap)
    }

    /// Installs a Yomitan ZIP. Blocks until done, cancelled or failed.
    pub fn import(
        &self,
        zip: &Path,
        job: &ImportJob,
    ) -> Result<ContractInstalledDictionary, ContractError> {
        let options = ImportOptions {
            dictionary_id: None,
            limits: ImportLimits::default(),
            cancellation: job.token.clone(),
        };
        let info = self
            .importer
            .import_yomitan_with_progress(zip, &options, |progress| job.update(progress))
            .map_err(ContractError::from_import)?;
        self.imported(info, job)
    }

    /// Installs a Yomitan ZIP from a seekable reader, such as the bytes of a file the browser handed over.
    pub fn import_reader(
        &self,
        zip: impl Read + Seek,
        job: &ImportJob,
    ) -> Result<ContractInstalledDictionary, ContractError> {
        self.import_reader_observed(zip, job, |_| {})
    }

    /// The same, and `observe` sees every update of the job on the importing thread: a host whose only thread is busy
    /// with the import, such as a browser worker, reports progress from there. It runs once per row.
    pub fn import_reader_observed(
        &self,
        zip: impl Read + Seek,
        job: &ImportJob,
        mut observe: impl FnMut(ContractImportProgress),
    ) -> Result<ContractInstalledDictionary, ContractError> {
        let options = ImportOptions {
            dictionary_id: None,
            limits: ImportLimits::default(),
            cancellation: job.token.clone(),
        };
        let info = self
            .importer
            .import_yomitan_reader(zip, &options, |progress| {
                job.update(progress);
                observe(job.progress());
            })
            .map_err(ContractError::from_import)?;
        self.imported(info, job)
    }

    fn imported(
        &self,
        info: DictionaryInfo,
        job: &ImportJob,
    ) -> Result<ContractInstalledDictionary, ContractError> {
        job.finish();
        self.try_list()
            .map_err(wrap)?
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
        self.try_set_order(ids).map_err(wrap)
    }

    pub fn set_enabled(&self, id: &str, enabled: bool) -> Result<(), ContractError> {
        self.try_set_enabled(id, enabled).map_err(wrap)
    }

    /// Removes the dictionary from the catalog, then its snapshot files. Open sessions keep reading; in a file store
    /// the files go when the last of them closes.
    pub fn delete(&self, id: &str) -> Result<(), ContractError> {
        self.try_delete(id).map_err(wrap)
    }

    /// Removes replaced snapshots from the catalog, then their files and leftovers of interrupted imports. Open
    /// directory sessions keep reading unlinked files; a store removes replaced files after their last session closes.
    pub fn collect_garbage(&self) -> Result<(), ContractError> {
        self.try_collect_garbage().map_err(wrap)
    }

    fn try_list(&self) -> Result<Vec<ContractInstalledDictionary>, Error> {
        let _snapshots = self.location().lock_snapshots(false)?;
        let connection = catalog::open(self.location(), false)?;
        let mut result = Vec::new();
        for row in catalog::rows(&connection)? {
            let (info, metadata) =
                sqlite::read_info(self.location(), &row.dictionary, &row.snapshot)?;
            result.push(describe(
                self.location(),
                &row,
                &info,
                metadata.attribution(),
            ));
        }
        Ok(result)
    }

    fn try_set_order(&self, ids: &[String]) -> Result<(), Error> {
        let mut connection = catalog::open(self.location(), true)?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let installed: Vec<String> = catalog::rows(&transaction)?
            .into_iter()
            .map(|row| row.dictionary.to_string())
            .collect();
        let mut seen = HashSet::new();
        for id in ids {
            let parsed: DictionaryId = id.parse()?;
            if !installed.iter().any(|known| known == parsed.as_str()) {
                return Err(Error::UnknownDictionary(id.clone()));
            }
            if !seen.insert(parsed) {
                return Err(Error::InvalidId(format!("duplicate id in order: {id}")));
            }
        }
        if ids.len() != installed.len() {
            return Err(Error::InvalidId(
                "the order must list every installed dictionary".into(),
            ));
        }
        // `ordinal` is UNIQUE: move everything out of the way before assigning the final values.
        transaction.execute("UPDATE dictionaries SET ordinal = -ordinal - 1", [])?;
        for (index, id) in ids.iter().enumerate() {
            transaction.execute(
                "UPDATE dictionaries SET ordinal = ?1 WHERE id = ?2",
                params![index as i64 + 1, id],
            )?;
        }
        transaction.commit()?;
        Ok(())
    }

    fn try_set_enabled(&self, id: &str, enabled: bool) -> Result<(), Error> {
        let id: DictionaryId = id.parse()?;
        let connection = catalog::open(self.location(), true)?;
        let changed = connection.execute(
            "UPDATE dictionaries SET enabled = ?1 WHERE id = ?2",
            params![enabled as i64, id.as_str()],
        )?;
        if changed == 0 {
            return Err(Error::UnknownDictionary(id.to_string()));
        }
        Ok(())
    }

    fn try_delete(&self, id: &str) -> Result<(), Error> {
        let id: DictionaryId = id.parse()?;
        let _snapshots = self.location().lock_snapshots(true)?;
        let mut connection = catalog::open(self.location(), true)?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let snapshots: Vec<String> = {
            let mut statement =
                transaction.prepare("SELECT id FROM snapshots WHERE dictionary_id = ?1")?;
            let rows = statement.query_map([id.as_str()], |row| row.get(0))?;
            rows.collect::<Result<_, _>>()?
        };
        if snapshots.is_empty() {
            return Err(Error::UnknownDictionary(id.to_string()));
        }
        transaction.execute("DELETE FROM active WHERE dictionary_id = ?1", [id.as_str()])?;
        transaction.execute(
            "DELETE FROM snapshots WHERE dictionary_id = ?1",
            [id.as_str()],
        )?;
        transaction.execute("DELETE FROM dictionaries WHERE id = ?1", [id.as_str()])?;
        transaction.commit()?;
        // Files go after the commit; whatever fails here is collected by the next `open`. A store cannot keep a removed
        // file readable, so there the files of a snapshot a session reads go when it closes.
        for snapshot in snapshots {
            self.location().remove_snapshot(&snapshot);
        }
        Ok(())
    }

    fn try_collect_garbage(&self) -> Result<(), Error> {
        // A directory is collected under an exclusive lock that an import in progress holds shared, so a pass during an
        // import is skipped. A store has no such lock and pins its snapshots, and an import drops its pin only after
        // the catalog commit: `known` is therefore read after every `is_open` check, because a snapshot found closed
        // is then either committed already or abandoned. Reading it first would let a commit land in between.
        let Some(_lock) = self.location().lock_for_collection()? else {
            return Ok(());
        };
        let _snapshots = self.location().lock_snapshots(true)?;
        let mut candidates = Vec::new();
        for name in self.location().snapshot_entries()? {
            if !self.location().is_open(&name) {
                candidates.push(name);
            }
        }
        let mut connection = catalog::open(self.location(), true)?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut garbage: HashSet<String> = {
            let mut statement = transaction.prepare(
                "SELECT id FROM snapshots WHERE id NOT IN (SELECT snapshot_id FROM active)",
            )?;
            let rows = statement.query_map([], |row| row.get(0))?;
            rows.collect::<Result<_, _>>()?
        };
        transaction.execute(
            "DELETE FROM snapshots WHERE id NOT IN (SELECT snapshot_id FROM active)",
            [],
        )?;
        let known: HashSet<String> = {
            let mut statement = transaction.prepare("SELECT id FROM snapshots")?;
            let rows = statement.query_map([], |row| row.get(0))?;
            rows.collect::<Result<_, _>>()?
        };
        transaction.commit()?;
        // Store snapshots may still be pinned by an existing session. Mark them deleted now so their last pin
        // removes the files; the remaining candidates are abandoned imports or previously deleted dictionaries.
        garbage.extend(
            candidates
                .into_iter()
                .filter(|name| name.starts_with(".staging-") || !known.contains(name)),
        );
        for snapshot in garbage {
            self.location().remove_snapshot(&snapshot);
        }
        Ok(())
    }
}

fn wrap(error: Error) -> ContractError {
    ContractError::from_engine(None, error)
}

fn describe(
    location: &Location,
    row: &CatalogRow,
    info: &DictionaryInfo,
    attribution: &str,
) -> ContractInstalledDictionary {
    let size_bytes = location.size(&snapshot_name(&row.snapshot));
    let kinds = info
        .kinds
        .iter()
        .map(ContractDictionaryKind::from)
        .collect();
    ContractInstalledDictionary {
        dictionary_id: row.dictionary.to_string(),
        snapshot_id: row.snapshot.to_string(),
        title: info.title.clone(),
        revision: info.revision.clone(),
        kinds,
        entry_count: info.entry_count,
        meta_count: info.meta_count,
        enabled: row.enabled,
        frequency_mode: info.frequency_mode.clone(),
        attribution: attribution.to_owned(),
        size_bytes,
        source_sha256: info.source_sha256.clone(),
    }
}
