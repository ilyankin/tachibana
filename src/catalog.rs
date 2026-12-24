use crate::{
    AlreadyInstalled, DictionaryId, DictionaryInfo, DictionaryKind, DictionaryMetadata, Error,
    FrequencyMode, HostStore, ImportOptions, ImportPhase, ImportProgress, SnapshotId,
    import::{
        workers::{self, BankWorkers, NoWorkers},
        yomitan::{self, ArchiveItem, Preparation},
    },
    installation::SnapshotPin,
    storage::{
        DirectoryLock, Location, SNAPSHOTS, catalog, prepared::EntryStage, snapshot_name, sqlite,
        sync_directory,
    },
};
use rusqlite::{TransactionBehavior, params};
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    fs::{self, File},
    io::{Read, Seek},
    mem::DropGuard,
    path::{Path, PathBuf},
};

/// An installed dictionary with the version it has active.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct InstalledDictionary {
    /// Stable identifier of the installed dictionary across updates.
    pub dictionary_id: DictionaryId,
    /// Active immutable snapshot identifier currently serving lookups.
    pub snapshot_id: SnapshotId,
    /// Original title from the imported archive (`index.json`), preserved across renames.
    pub title: String,
    /// User-supplied display title when renamed; `None` when using the original archive title.
    pub custom_title: Option<String>,
    /// Revision string from the active version's `index.json`.
    pub revision: String,
    /// Content kinds present in the active snapshot.
    pub kinds: Vec<DictionaryKind>,
    /// Number of indexed term entries in the active snapshot.
    pub entry_count: u64,
    /// Number of indexed `term_meta` rows in the active snapshot.
    pub meta_count: u64,
    /// Whether the dictionary participates in new lookup sessions.
    pub enabled: bool,
    /// The direction the frequency dictionary declared at import; anything but the two Yomitan values is `None`.
    pub frequency_mode: Option<FrequencyMode>,
    /// Attribution text from the active version's `index.json`.
    pub attribution: String,
    /// Total on-disk or store size in bytes of the active snapshot.
    pub size_bytes: u64,
    /// Lowercase hex SHA-256 digest of the imported source ZIP archive.
    pub source_sha256: String,
    /// `isUpdatable` of the active version's `index.json`.
    pub is_updatable: bool,
    /// `indexUrl` of the active version's `index.json`.
    pub index_url: Option<String>,
    /// `downloadUrl` of the active version's `index.json`.
    pub download_url: Option<String>,
    /// `author` of the active version's `index.json`.
    pub author: Option<String>,
}

/// Manages the installed dictionary catalog: imports, listing, ordering, renames, deletion, and GC.
pub struct Catalog {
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

/// A staging directory that is removed on drop; after the rename to the snapshot's directory nothing is left to remove.
type StagingDir = DropGuard<PathBuf, fn(PathBuf)>;

fn staging_dir(path: PathBuf) -> StagingDir {
    DropGuard::new(path, |path| {
        let _ = fs::remove_dir_all(path);
    })
}

/// What a published snapshot needs until the catalog commits it.
enum Published {
    /// The lock keeps garbage collection away from the renamed directory until the commit.
    Directory(DirectoryLock),
    /// The snapshot in the store, removed again unless the commit clears it.
    Store(StoreSnapshot),
}

/// A snapshot written under its final name in a file store. It stays open, so that garbage collection does not take
/// it, and is removed again unless the catalog commits it: the commit dismisses the guard.
struct WrittenSnapshot {
    location: Location,
    snapshot: String,
    pin: Option<SnapshotPin>,
}

type StoreSnapshot = DropGuard<WrittenSnapshot, fn(WrittenSnapshot)>;

fn store_snapshot(written: WrittenSnapshot) -> StoreSnapshot {
    DropGuard::new(written, |written| {
        // The store removes the files of a pinned snapshot only when the pin goes.
        drop(written.pin);
        written.location.remove_snapshot(&written.snapshot);
    })
}

impl Catalog {
    /// Opens the installation in the directory `root`, creating it when it does not exist.
    pub fn open(root: impl AsRef<Path>) -> Result<Self, Error> {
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
    pub fn open_store(store: HostStore) -> Result<Self, Error> {
        let location = Location::Store(store);
        catalog::create(&location)?;
        Ok(Self { location })
    }

    /// The installed dictionaries in installation order, with the version each one has active.
    pub fn list(&self) -> Result<Vec<InstalledDictionary>, Error> {
        let _snapshots = self.location.lock_snapshots(false)?;
        let connection = catalog::open(&self.location, false)?;
        let mut result = Vec::new();
        for row in catalog::rows(&connection)? {
            let (info, metadata) =
                sqlite::read_info(&self.location, &row.dictionary, &row.snapshot)?;
            result.push(InstalledDictionary {
                size_bytes: self.location.size(&snapshot_name(&row.snapshot)),
                dictionary_id: row.dictionary,
                snapshot_id: row.snapshot,
                title: info.title.clone(),
                custom_title: row.title,
                revision: info.revision.clone(),
                kinds: info.kinds.clone(),
                entry_count: info.entry_count,
                meta_count: info.meta_count,
                enabled: row.enabled,
                frequency_mode: info.frequency_mode,
                attribution: metadata.attribution().to_owned(),
                source_sha256: info.source_sha256.clone(),
                is_updatable: metadata.is_updatable(),
                index_url: metadata.index_url().map(str::to_owned),
                download_url: metadata.download_url().map(str::to_owned),
                author: metadata.author().map(str::to_owned),
            });
        }
        Ok(result)
    }

    /// `ids` must list every installed dictionary exactly once; the first becomes the first in results.
    pub fn set_order(&self, ids: &[DictionaryId]) -> Result<(), Error> {
        let mut connection = catalog::open(&self.location, true)?;
        let transaction = connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(Error::storage)?;
        let installed: Vec<DictionaryId> = catalog::rows(&transaction)?
            .into_iter()
            .map(|row| row.dictionary)
            .collect();
        let mut seen = HashSet::new();
        for id in ids {
            if !installed.contains(id) {
                return Err(Error::UnknownDictionary(id.clone()));
            }
            if !seen.insert(id) {
                return Err(Error::InvalidId(format!("duplicate id in order: {id}")));
            }
        }
        if ids.len() != installed.len() {
            return Err(Error::InvalidId(
                "the order must list every installed dictionary".into(),
            ));
        }
        // `ordinal` is UNIQUE: move everything out of the way before assigning the final values.
        transaction
            .execute("UPDATE dictionaries SET ordinal = -ordinal - 1", [])
            .map_err(Error::storage)?;
        for (index, id) in ids.iter().enumerate() {
            transaction
                .execute(
                    "UPDATE dictionaries SET ordinal = ?1 WHERE id = ?2",
                    params![index as i64 + 1, id.as_str()],
                )
                .map_err(Error::storage)?;
        }
        transaction.commit().map_err(Error::storage)?;
        Ok(())
    }

    /// Enables or disables `id` for future lookup sessions without removing its data.
    /// Returns [`Error::UnknownDictionary`] if `id` is not installed.
    pub fn set_enabled(&self, id: &DictionaryId, enabled: bool) -> Result<(), Error> {
        let connection = catalog::open(&self.location, true)?;
        let changed = connection
            .execute(
                "UPDATE dictionaries SET enabled = ?1 WHERE id = ?2",
                params![enabled as i64, id.as_str()],
            )
            .map_err(Error::storage)?;
        if changed == 0 {
            return Err(Error::UnknownDictionary(id.clone()));
        }
        Ok(())
    }

    /// Sets or clears (`None`) the custom display title for `id`. Trims surrounding whitespace;
    /// returns [`Error::InvalidArgument`] if a provided title is blank, or [`Error::UnknownDictionary`]
    /// if `id` is not installed.
    pub fn rename(&self, id: &DictionaryId, title: Option<&str>) -> Result<(), Error> {
        let next = match title {
            Some(value) => {
                let trimmed = value.trim();
                if trimmed.is_empty() {
                    return Err(Error::InvalidArgument("dictionary title cannot be empty"));
                }
                Some(trimmed)
            }
            None => None,
        };
        let connection = catalog::open(&self.location, true)?;
        let changed = connection
            .execute(
                "UPDATE dictionaries SET title = ?1 WHERE id = ?2",
                params![next, id.as_str()],
            )
            .map_err(Error::storage)?;
        if changed == 0 {
            return Err(Error::UnknownDictionary(id.clone()));
        }
        Ok(())
    }

    /// Removes the dictionary from the catalog, then its snapshot files. Open sessions keep reading; in a file store
    /// the files go when the last of them closes.
    pub fn delete(&self, id: &DictionaryId) -> Result<(), Error> {
        let _snapshots = self.location.lock_snapshots(true)?;
        let mut connection = catalog::open(&self.location, true)?;
        let transaction = connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(Error::storage)?;
        let snapshots: Vec<String> = {
            let mut statement = transaction
                .prepare("SELECT id FROM snapshots WHERE dictionary_id = ?1")
                .map_err(Error::storage)?;
            let rows = statement
                .query_map([id.as_str()], |row| row.get(0))
                .map_err(Error::storage)?;
            rows.collect::<Result<_, _>>().map_err(Error::storage)?
        };
        if snapshots.is_empty() {
            return Err(Error::UnknownDictionary(id.clone()));
        }
        transaction
            .execute("DELETE FROM active WHERE dictionary_id = ?1", [id.as_str()])
            .map_err(Error::storage)?;
        transaction
            .execute(
                "DELETE FROM snapshots WHERE dictionary_id = ?1",
                [id.as_str()],
            )
            .map_err(Error::storage)?;
        transaction
            .execute("DELETE FROM dictionaries WHERE id = ?1", [id.as_str()])
            .map_err(Error::storage)?;
        transaction.commit().map_err(Error::storage)?;
        // Files go after the commit; whatever fails here is collected by the next `open`. A store cannot keep a removed
        // file readable, so there the files of a snapshot a session reads go when it closes.
        for snapshot in snapshots {
            self.location.remove_snapshot(&snapshot);
        }
        Ok(())
    }

    /// Removes replaced snapshots from the catalog, then their files and leftovers of interrupted imports. Open
    /// directory sessions keep reading unlinked files; a store removes replaced files after their last session closes.
    pub fn collect_garbage(&self) -> Result<(), Error> {
        // A directory is collected under an exclusive lock that an import in progress holds shared, so a pass during an
        // import is skipped. A store has no such lock and pins its snapshots, and an import drops its pin only after
        // the catalog commit: `known` is therefore read after every `is_open` check, because a snapshot found closed
        // is then either committed already or abandoned. Reading it first would let a commit land in between.
        let Some(_lock) = self.location.lock_for_collection()? else {
            return Ok(());
        };
        let _snapshots = self.location.lock_snapshots(true)?;
        let mut candidates = Vec::new();
        for name in self.location.snapshot_entries()? {
            if !self.location.is_open(&name) {
                candidates.push(name);
            }
        }
        let mut connection = catalog::open(&self.location, true)?;
        let transaction = connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(Error::storage)?;
        let mut garbage: HashSet<String> = {
            let mut statement = transaction
                .prepare(
                    "SELECT id FROM snapshots WHERE id NOT IN (SELECT snapshot_id FROM active)",
                )
                .map_err(Error::storage)?;
            let rows = statement
                .query_map([], |row| row.get(0))
                .map_err(Error::storage)?;
            rows.collect::<Result<_, _>>().map_err(Error::storage)?
        };
        transaction
            .execute(
                "DELETE FROM snapshots WHERE id NOT IN (SELECT snapshot_id FROM active)",
                [],
            )
            .map_err(Error::storage)?;
        let known: HashSet<String> = {
            let mut statement = transaction
                .prepare("SELECT id FROM snapshots")
                .map_err(Error::storage)?;
            let rows = statement
                .query_map([], |row| row.get(0))
                .map_err(Error::storage)?;
            rows.collect::<Result<_, _>>().map_err(Error::storage)?
        };
        transaction.commit().map_err(Error::storage)?;
        // Store snapshots may still be pinned by an existing session. Mark them deleted now so their last pin
        // removes the files; the remaining candidates are abandoned imports or previously deleted dictionaries.
        garbage.extend(
            candidates
                .into_iter()
                .filter(|name| name.starts_with(".staging-") || !known.contains(name)),
        );
        for snapshot in garbage {
            self.location.remove_snapshot(&snapshot);
        }
        Ok(())
    }

    /// Imports the Yomitan ZIP at `path`; [`Self::import_reader`] reports progress.
    pub fn import_file(
        &self,
        path: impl AsRef<Path>,
        options: &ImportOptions,
    ) -> Result<DictionaryInfo, Error> {
        options.cancellation.check()?;
        self.import_reader(File::open(path)?, options, |_| {})
    }

    /// Imports a Yomitan ZIP from any seekable reader, such as an open file or the bytes of a file the browser handed
    /// over. `progress` runs on the importing thread; cancellation before publication rolls back.
    pub fn import_reader(
        &self,
        source: impl Read + Seek,
        options: &ImportOptions,
        progress: impl FnMut(ImportProgress),
    ) -> Result<DictionaryInfo, Error> {
        workers::run(self.import_with(source, options, progress, None::<&NoWorkers>))
    }

    /// [`Self::import_reader`] with the term banks prepared by `workers`, if there are any. Dropping the future rolls
    /// back.
    pub(crate) async fn import_with(
        &self,
        mut source: impl Read + Seek,
        options: &ImportOptions,
        mut progress: impl FnMut(ImportProgress),
        workers: Option<&impl BankWorkers>,
    ) -> Result<DictionaryInfo, Error> {
        options.cancellation.check()?;
        // Both checks fail before the long write; they run again inside the publishing transaction.
        let dictionary = if let Some(id) = &options.replace {
            require_installed(&catalog::open(&self.location, false)?, id)?;
            id.clone()
        } else if options.refuse_installed_title {
            source.rewind()?;
            let mut archive = zip::ZipArchive::new(&mut source).map_err(Error::zip)?;
            let index = yomitan::read_index(&mut archive, options)?;
            drop(archive);
            let _snapshots = self.location.lock_snapshots(false)?;
            self.require_new_title(&catalog::open(&self.location, false)?, &index)?;
            DictionaryId::new()
        } else {
            DictionaryId::new()
        };
        let snapshot = SnapshotId::new();
        let (staging, path) = self.staging(&snapshot)?;
        source.rewind()?;
        let source_hash = checksum(&mut source, options)?;
        source.rewind()?;
        let mut archive = zip::ZipArchive::new(&mut source).map_err(Error::zip)?;
        let body_dictionary = sqlite::train_dictionary(&yomitan::sample_bodies(
            &mut archive,
            options,
            sqlite::SAMPLE_ROWS,
        )?);
        let mut writer = sqlite::Writer::create(&path, &body_dictionary)?;
        let mut entries = 0;
        let mut meta_rows = 0;
        let mut resources_started = false;
        let mut phase = ImportPhase::Terms;
        let mut processed_bytes = 0;
        let mut total_bytes = 0;
        progress(ImportProgress {
            phase,
            entries,
            meta_rows,
            processed_bytes,
            total_bytes,
        });
        let stage = EntryStage {
            dictionary: &body_dictionary,
        };
        let preparation = match workers {
            Some(workers) => Preparation::Workers {
                workers,
                dictionary: &body_dictionary,
            },
            None => Preparation::Threads,
        };
        let summary = yomitan::visit_archive(&mut archive, options, &stage, preparation, |item| {
            match item {
                ArchiveItem::Entry(record) => {
                    writer.entry(&record)?;
                    entries += 1;
                    if entries <= 64 || entries.is_multiple_of(256) {
                        progress(ImportProgress {
                            phase: ImportPhase::Terms,
                            entries,
                            meta_rows,
                            processed_bytes,
                            total_bytes,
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
                    phase = ImportPhase::Meta;
                    if meta_rows <= 64 || meta_rows.is_multiple_of(256) {
                        progress(ImportProgress {
                            phase,
                            entries,
                            meta_rows,
                            processed_bytes,
                            total_bytes,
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
                        phase = ImportPhase::Resources;
                        progress(ImportProgress {
                            phase,
                            entries,
                            meta_rows,
                            processed_bytes,
                            total_bytes,
                        });
                        resources_started = true;
                    }
                    writer.resource(&path, &bytes)?;
                    options.cancellation.check()?;
                }
                ArchiveItem::Bytes {
                    processed,
                    total,
                    checkpoint,
                } => {
                    processed_bytes = processed;
                    total_bytes = total;
                    // A file that ends, or a resource without rows, still moves the bar.
                    if checkpoint {
                        progress(ImportProgress {
                            phase,
                            entries,
                            meta_rows,
                            processed_bytes,
                            total_bytes,
                        });
                    }
                }
            }
            Ok(())
        })
        .await?;
        drop(archive);
        let info = writer.finish(&summary, &dictionary, &snapshot, source_hash)?;
        if let Staging::Directory { dir, .. } = &staging {
            // Windows requires a write handle to flush the file.
            File::options().write(true).open(&path)?.sync_all()?;
            sync_directory(dir)?;
        }
        progress(ImportProgress {
            phase: ImportPhase::ReadyToPublish,
            entries,
            meta_rows,
            processed_bytes,
            total_bytes,
        });
        options.cancellation.check()?;
        // Titles are read from the snapshots, so a new dictionary takes the snapshot lock before the catalog, as `list`
        // and `delete` do, and drops it once they are read: a progress callback below may call `list`.
        let snapshots = match options.replace {
            None if options.refuse_installed_title => Some(self.location.lock_snapshots(false)?),
            _ => None,
        };
        let mut catalog = catalog::open(&self.location, true)?;
        // One writer owns catalog publication while readers keep using committed data.
        let transaction = catalog
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(Error::storage)?;
        match &options.replace {
            Some(id) => require_installed(&transaction, id)?,
            // A concurrent import of the same dictionary passed the first check too; only one of them commits.
            None if options.refuse_installed_title => {
                self.require_new_title(&transaction, &summary.metadata)?
            }
            None => {}
        }
        drop(snapshots);
        let published = publish(staging, &snapshot)?;
        // A failure here never leaves a partial active version: a directory keeps an unreferenced complete snapshot for
        // garbage collection, a store removes it.
        catalog::publish(&transaction, &dictionary, &snapshot)?;
        progress(ImportProgress {
            phase: ImportPhase::Publishing,
            entries,
            meta_rows,
            processed_bytes,
            total_bytes,
        });
        options.cancellation.check()?;
        transaction.commit().map_err(Error::storage)?;
        match published {
            Published::Store(written) => drop(DropGuard::dismiss(written)),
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
                        dir: staging_dir(path),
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
                let staging = Staging::Store(store_snapshot(WrittenSnapshot {
                    location: self.location.clone(),
                    snapshot: snapshot.to_string(),
                    pin: self.location.pin(snapshot.as_str()),
                }));
                Ok((staging, self.location.database(&name)))
            }
        }
    }
}

impl Catalog {
    /// Refuses an archive of a dictionary the catalog already has, naming the first such one in the order. Existing
    /// duplicates stay as they are. The caller holds the shared snapshot lock.
    fn require_new_title(
        &self,
        connection: &rusqlite::Connection,
        archive: &DictionaryMetadata,
    ) -> Result<(), Error> {
        let key = title_key(archive.title());
        for row in catalog::rows(connection)? {
            let (info, _) = sqlite::read_info(&self.location, &row.dictionary, &row.snapshot)?;
            if title_key(&info.title) == key {
                return Err(Error::AlreadyInstalled(Box::new(AlreadyInstalled {
                    dictionary_id: row.dictionary,
                    title: info.title,
                    custom_title: row.title,
                    revision: info.revision,
                    archive_title: archive.title().to_owned(),
                    archive_revision: archive.revision().to_owned(),
                })));
            }
        }
        Ok(())
    }
}

/// What names a dictionary in its `index.json` `title`: the title without surrounding spaces and without a build date
/// in brackets at its end. НЯРС (`НЯРС [2026-10-21]`) and Jitendex put the day of the build there, so each release
/// would otherwise look like a new dictionary. Anything else in brackets, such as `(English)`, stays part of the name.
pub(crate) fn title_key(title: &str) -> &str {
    let title = title.trim();
    let open = match title.chars().last() {
        Some(']') => '[',
        Some(')') => '(',
        _ => return title,
    };
    let Some(start) = title.rfind(open) else {
        return title;
    };
    let name = title[..start].trim_end();
    if !name.is_empty() && is_build_date(title[start + 1..title.len() - 1].trim()) {
        name
    } else {
        title
    }
}

/// `2026-10-21`, `2026.10.21`, `26-10-21` or `20261021`.
fn is_build_date(text: &str) -> bool {
    let digits = |part: &str, lengths: &[usize]| {
        lengths.contains(&part.len()) && part.bytes().all(|byte| byte.is_ascii_digit())
    };
    let parts: Vec<&str> = text.split(['-', '.', '_', '/']).collect();
    match parts.as_slice() {
        [whole] => digits(whole, &[8]),
        [year, month, day] => {
            digits(year, &[2, 4]) && digits(month, &[1, 2]) && digits(day, &[1, 2])
        }
        _ => false,
    }
}

/// The dictionary an update replaces must be in the catalog.
fn require_installed(connection: &rusqlite::Connection, id: &DictionaryId) -> Result<(), Error> {
    if catalog::contains(connection, id)? {
        Ok(())
    } else {
        Err(Error::UnknownDictionary(id.clone()))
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
            fs::rename(&*dir, &published)?;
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
    Ok(hex_digest(&digest.finalize()))
}

/// Lowercase hex of a digest; the `sha2` 0.11 output type has no `LowerHex`.
pub(crate) fn hex_digest(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}
