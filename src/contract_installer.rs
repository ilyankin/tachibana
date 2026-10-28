//! Installation management for hosts: import with progress, order, enable, delete.
//!
//! Everything here is synchronous. A host runs [`HostInstaller::import`] on a worker thread and polls
//! [`ImportJob::progress`] from another; sessions opened earlier keep their pinned snapshots.

use crate::{
    CancellationToken, DictionaryId, DictionaryInfo, DictionaryKind, Error, ImportLimits,
    ImportOptions, ImportPhase, ImportProgress, Importer,
    contract::{ContractError, ContractErrorCode},
    storage::{
        catalog::{self, CatalogRow},
        sqlite,
    },
};
use rusqlite::{TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU8, AtomicU64, Ordering},
    },
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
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

/// Manages one installation directory. Call [`HostInstaller::open`] once per process, before any import.
pub struct HostInstaller {
    root: PathBuf,
    importer: Importer,
}

impl HostInstaller {
    /// Creates the installation if needed, migrates the catalog and removes leftovers of interrupted imports.
    pub fn open(root: impl AsRef<Path>) -> Result<Self, ContractError> {
        let wrap = |error| ContractError::from_engine(None, error);
        let importer = Importer::new(root.as_ref()).map_err(wrap)?;
        let root = root.as_ref().canonicalize().map_err(|e| wrap(e.into()))?;
        let installer = Self { root, importer };
        installer.collect_garbage().map_err(wrap)?;
        Ok(installer)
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
            .map_err(wrap)?;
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

    /// Removes the dictionary from the catalog, then its snapshot files. Open sessions keep reading.
    pub fn delete(&self, id: &str) -> Result<(), ContractError> {
        self.try_delete(id).map_err(wrap)
    }

    fn try_list(&self) -> Result<Vec<ContractInstalledDictionary>, Error> {
        let connection = catalog::open(&self.root, false)?;
        let mut result = Vec::new();
        for row in catalog::rows(&connection)? {
            let (info, metadata) = sqlite::read_info(&self.root, &row.dictionary, &row.snapshot)?;
            result.push(describe(&self.root, &row, &info, metadata.attribution()));
        }
        Ok(result)
    }

    fn try_set_order(&self, ids: &[String]) -> Result<(), Error> {
        let mut connection = catalog::open(&self.root, true)?;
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
        let connection = catalog::open(&self.root, true)?;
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
        let mut connection = catalog::open(&self.root, true)?;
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
        // Files go after the commit; whatever fails here is collected by the next `open`.
        for snapshot in snapshots {
            let _ = fs::remove_dir_all(self.root.join("snapshots").join(snapshot));
        }
        Ok(())
    }

    fn collect_garbage(&self) -> Result<(), Error> {
        let connection = catalog::open(&self.root, false)?;
        let known: HashSet<String> = {
            let mut statement = connection.prepare("SELECT id FROM snapshots")?;
            let rows = statement.query_map([], |row| row.get(0))?;
            rows.collect::<Result<_, _>>()?
        };
        for entry in fs::read_dir(self.root.join("snapshots"))? {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with(".staging-") || !known.contains(&name) {
                let _ = fs::remove_dir_all(entry.path());
            }
        }
        Ok(())
    }
}

fn wrap(error: Error) -> ContractError {
    ContractError::from_engine(None, error)
}

fn describe(
    root: &Path,
    row: &CatalogRow,
    info: &DictionaryInfo,
    attribution: &str,
) -> ContractInstalledDictionary {
    let size_bytes = fs::metadata(sqlite::snapshot_file(root, &row.snapshot))
        .map(|meta| meta.len())
        .unwrap_or(0);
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
