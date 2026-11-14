use crate::{
    DictionaryId, DictionaryInfo, Error, HostStore, ImportOptions, ImportPhase, ImportProgress,
    SnapshotId,
    import::yomitan::{self, ArchiveItem},
    installation::SnapshotPin,
    storage::{DirectoryLock, Location, SNAPSHOTS, catalog, snapshot_name, sqlite, sync_directory},
};
use rusqlite::TransactionBehavior;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{Read, Seek},
    path::{Path, PathBuf},
};

/// Installs independent versions and switches the active snapshot transactionally.
pub struct Importer {
    location: Location,
}

/// Where the snapshot being imported is written before the catalog publishes it.
enum Staging {
    /// A staging directory that is renamed to the snapshot's directory.
    Directory {
        dir: StagingDir,
        lock: DirectoryLock,
        /// The `snapshots` folder that holds the staging directory and receives the snapshot.
        snapshots: PathBuf,
    },
    /// The snapshot's own name in a file store.
    Store(StoreSnapshot),
}

/// A staging directory that is removed on drop unless it was renamed away before.
struct StagingDir {
    path: PathBuf,
}

impl Drop for StagingDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

/// What a published snapshot needs until the catalog commits it.
enum Published {
    /// The lock keeps garbage collection away from the renamed directory until the commit.
    Directory(DirectoryLock),
    /// The snapshot in the store, removed again unless the commit clears it.
    Store(StoreSnapshot),
}

/// A snapshot written under its final name in a file store. It stays open, so that garbage collection does not take
/// it, and is removed again unless the catalog commits it.
struct StoreSnapshot {
    location: Location,
    snapshot: Option<String>,
    pin: Option<SnapshotPin>,
}

impl Drop for StoreSnapshot {
    fn drop(&mut self) {
        self.pin = None;
        if let Some(snapshot) = &self.snapshot {
            self.location.remove_snapshot(snapshot);
        }
    }
}

impl Importer {
    pub fn new(root: impl AsRef<Path>) -> Result<Self, Error> {
        fs::create_dir_all(root.as_ref())?;
        let location = Location::directory(root.as_ref())?;
        location.prepare_snapshot_lock()?;
        catalog::create(&location)?;
        if let Location::Directory(root) = &location {
            fs::create_dir_all(root.join(SNAPSHOTS))?;
        }
        Ok(Self { location })
    }

    /// Opens or creates an installation in a host's file store.
    pub fn with_store(store: HostStore) -> Result<Self, Error> {
        let location = Location::Store(store);
        catalog::create(&location)?;
        Ok(Self { location })
    }

    pub(crate) fn location(&self) -> &Location {
        &self.location
    }

    pub fn import_yomitan(
        &self,
        source: impl AsRef<Path>,
        options: &ImportOptions,
    ) -> Result<DictionaryInfo, Error> {
        self.import_yomitan_with_progress(source, options, |_| {})
    }

    /// Callbacks run on the importing thread. Cancellation before publication rolls back.
    pub fn import_yomitan_with_progress(
        &self,
        source: impl AsRef<Path>,
        options: &ImportOptions,
        progress: impl FnMut(ImportProgress),
    ) -> Result<DictionaryInfo, Error> {
        options.cancellation.check()?;
        self.import_yomitan_reader(File::open(source)?, options, progress)
    }

    /// Imports a Yomitan ZIP from any seekable reader, such as the bytes of a file the browser handed over.
    pub fn import_yomitan_reader(
        &self,
        mut source: impl Read + Seek,
        options: &ImportOptions,
        mut progress: impl FnMut(ImportProgress),
    ) -> Result<DictionaryInfo, Error> {
        options.cancellation.check()?;
        let dictionary = if let Some(id) = &options.dictionary_id {
            // Fails before the long write; the same check runs again inside the publishing transaction.
            require_installed(&catalog::open(&self.location, false)?, id)?;
            id.clone()
        } else {
            DictionaryId::new()
        };
        let snapshot = SnapshotId::new();
        let (staging, path) = self.staging(&snapshot)?;
        source.rewind()?;
        let source_hash = checksum(&mut source, options)?;
        source.rewind()?;
        let mut archive = zip::ZipArchive::new(&mut source).map_err(Error::Zip)?;
        let body_dictionary = sqlite::train_dictionary(&yomitan::sample_bodies(
            &mut archive,
            options,
            sqlite::SAMPLE_ROWS,
        )?);
        let mut writer = sqlite::Writer::create(&path, &body_dictionary)?;
        let mut entries = 0;
        let mut meta_rows = 0;
        let mut resources_started = false;
        progress(ImportProgress {
            phase: ImportPhase::Terms,
            entries,
            meta_rows,
        });
        let summary = yomitan::visit_archive(&mut archive, options, |item| {
            match item {
                ArchiveItem::Entry { location, record } => {
                    writer.entry(location, &record)?;
                    entries += 1;
                    if entries <= 64 || entries.is_multiple_of(256) {
                        progress(ImportProgress {
                            phase: ImportPhase::Terms,
                            entries,
                            meta_rows,
                        });
                        options.cancellation.check()?;
                    }
                }
                ArchiveItem::Meta {
                    term,
                    reading,
                    mode,
                    data,
                    freq_prior,
                } => {
                    writer.meta(&term, &reading, mode.as_str(), data, freq_prior)?;
                    meta_rows += 1;
                    if meta_rows <= 64 || meta_rows.is_multiple_of(256) {
                        progress(ImportProgress {
                            phase: ImportPhase::Meta,
                            entries,
                            meta_rows,
                        });
                        options.cancellation.check()?;
                    }
                }
                ArchiveItem::Tag {
                    name,
                    category,
                    order,
                    notes,
                    score,
                } => {
                    writer.tag(&name, &category, order, &notes, score)?;
                    options.cancellation.check()?;
                }
                ArchiveItem::Resource { path, bytes } => {
                    if !resources_started {
                        progress(ImportProgress {
                            phase: ImportPhase::Resources,
                            entries,
                            meta_rows,
                        });
                        resources_started = true;
                    }
                    writer.resource(&path, &bytes)?;
                    options.cancellation.check()?;
                }
            }
            Ok(())
        })?;
        drop(archive);
        let info = writer.finish(&summary, &dictionary, &snapshot, source_hash)?;
        if let Staging::Directory { dir, .. } = &staging {
            File::open(&path)?.sync_all()?;
            sync_directory(&dir.path)?;
        }
        progress(ImportProgress {
            phase: ImportPhase::ReadyToPublish,
            entries,
            meta_rows,
        });
        options.cancellation.check()?;
        let mut catalog = catalog::open(&self.location, true)?;
        // One writer owns catalog publication while readers keep using committed data.
        let transaction = catalog.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if let Some(id) = &options.dictionary_id {
            require_installed(&transaction, id)?;
        }
        let published = publish(staging, &snapshot)?;
        // A failure here never leaves a partial active version: a directory keeps an unreferenced complete snapshot for
        // garbage collection, a store removes it.
        catalog::publish(&transaction, &dictionary, &snapshot)?;
        progress(ImportProgress {
            phase: ImportPhase::Publishing,
            entries,
            meta_rows,
        });
        options.cancellation.check()?;
        transaction.commit()?;
        match published {
            Published::Store(mut written) => written.snapshot = None,
            Published::Directory(_lock) => {}
        }
        Ok(info)
    }

    /// The staging place of a new snapshot and the file SQLite writes there.
    fn staging(&self, snapshot: &SnapshotId) -> Result<(Staging, PathBuf), Error> {
        match &self.location {
            Location::Directory(root) => {
                let snapshots = root.join(SNAPSHOTS);
                // Taken before the staging directory exists and held until the commit.
                let lock = self.location.lock_for_import()?;
                let path = snapshots.join(format!(".staging-{snapshot}"));
                fs::create_dir(&path)?;
                let file = path.join(sqlite::FILE);
                Ok((
                    Staging::Directory {
                        dir: StagingDir { path },
                        lock,
                        snapshots,
                    },
                    file,
                ))
            }
            Location::Store(_) => {
                let name = snapshot_name(snapshot);
                if self.location.exists(&name)? {
                    return Err(Error::InvalidStore(
                        "snapshot destination already exists".into(),
                    ));
                }
                let staging = Staging::Store(StoreSnapshot {
                    location: self.location.clone(),
                    snapshot: Some(snapshot.to_string()),
                    pin: self.location.pin(snapshot.as_str()),
                });
                Ok((staging, self.location.database(&name)))
            }
        }
    }
}

/// The dictionary an update replaces must be in the catalog.
fn require_installed(connection: &rusqlite::Connection, id: &DictionaryId) -> Result<(), Error> {
    if catalog::contains(connection, id)? {
        Ok(())
    } else {
        Err(Error::UnknownDictionary(id.to_string()))
    }
}

/// Moves a directory snapshot to its final place. A store snapshot already has it and is returned: the catalog commit
/// publishes it, and until then a failure removes it.
fn publish(staging: Staging, snapshot: &SnapshotId) -> Result<Published, Error> {
    match staging {
        Staging::Directory {
            dir,
            lock,
            snapshots,
        } => {
            let published = snapshots.join(snapshot.as_str());
            if published.try_exists()? {
                return Err(Error::InvalidStore(
                    "snapshot destination already exists".into(),
                ));
            }
            fs::rename(&dir.path, &published)?;
            sync_directory(&snapshots)?;
            Ok(Published::Directory(lock))
        }
        Staging::Store(written) => Ok(Published::Store(written)),
    }
}

fn checksum(file: &mut impl Read, options: &ImportOptions) -> Result<String, Error> {
    let mut digest = Sha256::new();
    let mut count = 0;
    let mut buffer = [0; 64 * 1024];
    loop {
        options.cancellation.check()?;
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        count += read as u64;
        if count > options.limits.max_total_bytes {
            return Err(Error::LimitExceeded {
                what: "source ZIP bytes",
                limit: options.limits.max_total_bytes,
            });
        }
        digest.update(&buffer[..read]);
    }
    Ok(format!("{:x}", digest.finalize()))
}
