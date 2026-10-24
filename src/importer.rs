use crate::{
    DictionaryId, DictionaryInfo, Error, ImportOptions, ImportPhase, ImportProgress, SnapshotId,
    import::yomitan::{self, ArchiveItem},
    storage::{catalog, sqlite, sync_directory},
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
    root: PathBuf,
}

impl Importer {
    pub fn new(root: impl AsRef<Path>) -> Result<Self, Error> {
        fs::create_dir_all(root.as_ref())?;
        let root = root.as_ref().canonicalize()?;
        catalog::create(&root)?;
        fs::create_dir_all(root.join("snapshots"))?;
        Ok(Self { root })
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
        mut progress: impl FnMut(ImportProgress),
    ) -> Result<DictionaryInfo, Error> {
        options.cancellation.check()?;
        let mut catalog = catalog::open(&self.root, true)?;
        // One writer owns catalog publication while readers keep using committed data.
        let transaction = catalog.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let dictionary = if let Some(id) = &options.dictionary_id {
            if !catalog::contains(&transaction, id)? {
                return Err(Error::UnknownDictionary(id.to_string()));
            }
            id.clone()
        } else {
            DictionaryId::new()
        };
        let snapshot = SnapshotId::new();
        let parent = self.root.join("snapshots");
        let staging = tempfile::Builder::new()
            .prefix(".staging-")
            .tempdir_in(&parent)?;
        let mut source = File::open(source)?;
        let source_hash = checksum(&mut source, options)?;
        source.rewind()?;
        let path = staging.path().join(sqlite::FILE);
        let body_dictionary = sqlite::train_dictionary(&yomitan::sample_bodies(
            &mut source,
            options,
            sqlite::SAMPLE_ROWS,
        )?);
        source.rewind()?;
        let mut writer = sqlite::Writer::create(&path, &body_dictionary)?;
        let mut entries = 0;
        let mut meta_rows = 0;
        let mut resources_started = false;
        progress(ImportProgress {
            phase: ImportPhase::Terms,
            entries,
            meta_rows,
        });
        let summary = yomitan::visit_archive(&mut source, options, |item| {
            match item {
                ArchiveItem::Entry { location, record } => {
                    writer.entry(location, &record)?;
                    entries += 1;
                    progress(ImportProgress {
                        phase: ImportPhase::Terms,
                        entries,
                        meta_rows,
                    });
                }
                ArchiveItem::Meta {
                    term,
                    reading,
                    mode,
                    data,
                } => {
                    writer.meta(&term, &reading, mode.as_str(), &data)?;
                    meta_rows += 1;
                    progress(ImportProgress {
                        phase: ImportPhase::Meta,
                        entries,
                        meta_rows,
                    });
                }
                ArchiveItem::Tag {
                    name,
                    category,
                    order,
                    notes,
                    score,
                } => writer.tag(&name, &category, order, &notes, score)?,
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
                }
            }
            options.cancellation.check()
        })?;
        source.rewind()?;
        if checksum(&mut source, options)? != source_hash {
            return Err(Error::InvalidArchive("source changed during import".into()));
        }
        let info = writer.finish(&summary, &dictionary, &snapshot, source_hash)?;
        File::open(&path)?.sync_all()?;
        sync_directory(staging.path())?;
        progress(ImportProgress {
            phase: ImportPhase::ReadyToPublish,
            entries,
            meta_rows,
        });
        options.cancellation.check()?;
        let published = parent.join(snapshot.as_str());
        if published.try_exists()? {
            return Err(Error::InvalidStore(
                "snapshot destination already exists".into(),
            ));
        }
        fs::rename(staging.path(), &published)?;
        let _ = staging.keep();
        sync_directory(&parent)?;
        // A failure here leaves an unreferenced complete directory, never a partial active version.
        catalog::publish(&transaction, &dictionary, &snapshot)?;
        progress(ImportProgress {
            phase: ImportPhase::Publishing,
            entries,
            meta_rows,
        });
        options.cancellation.check()?;
        transaction.commit()?;
        Ok(info)
    }
}

fn checksum(file: &mut File, options: &ImportOptions) -> Result<String, Error> {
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
