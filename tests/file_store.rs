//! An installation in a host's file store: the layout of the browser, where a SQLite VFS has neither directories nor
//! rename. The store of these tests keeps every file flat in one directory, so a staging directory or a rename would
//! show up as a subdirectory or a missing file.

use crate::common;

use std::{
    fs,
    io::{self, Cursor},
    path::{Path, PathBuf},
    sync::Arc,
};
use tachibana::contract::{
    ContractErrorCode, HostEngine, HostEngineOptions, HostInstaller, ImportJob,
};
use tachibana::{Engine, FileStore, HostStore, ImportOptions, Importer};

#[derive(Debug)]
struct FlatStore {
    directory: PathBuf,
}

impl FlatStore {
    fn file(&self, name: &str) -> PathBuf {
        self.directory.join(name.replace('/', "~"))
    }
}

impl FileStore for FlatStore {
    fn path(&self, name: &str) -> String {
        self.file(name).to_string_lossy().into_owned()
    }
    fn exists(&self, name: &str) -> io::Result<bool> {
        self.file(name).try_exists()
    }
    fn remove(&self, name: &str) -> io::Result<()> {
        match fs::remove_file(self.file(name)) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    }
    fn list(&self) -> io::Result<Vec<String>> {
        let mut names = Vec::new();
        for entry in fs::read_dir(&self.directory)? {
            let entry = entry?;
            assert!(
                entry.file_type()?.is_file(),
                "a store has no directories: {entry:?}"
            );
            names.push(entry.file_name().to_string_lossy().replace('~', "/"));
        }
        names.sort();
        Ok(names)
    }
}

/// The store and the handle the installer and the engines of the test share.
fn store(directory: &Path) -> (Arc<FlatStore>, HostStore) {
    let store = directory.join("store");
    fs::create_dir(&store).unwrap();
    let store = Arc::new(FlatStore { directory: store });
    (store.clone(), HostStore::new(store))
}

fn zip_bytes(directory: &Path, title: &str, rows: usize) -> Vec<u8> {
    let zip = directory.join(format!("{title}.zip"));
    common::synthetic_zip(&zip, title, rows);
    fs::read(zip).unwrap()
}

fn add(installer: &HostInstaller, directory: &Path, title: &str, rows: usize) -> String {
    installer
        .import(
            Cursor::new(zip_bytes(directory, title, rows)),
            &tachibana::contract::ImportRequest::default(),
            &ImportJob::new(),
            |_| {},
        )
        .unwrap()
        .dictionary_id
}

fn snapshot_files(store: &FlatStore) -> Vec<String> {
    store
        .list()
        .unwrap()
        .into_iter()
        .filter(|name| name.starts_with("snapshots/"))
        .collect()
}

#[test]
fn imported_bytes_are_found_and_read_from_the_store() {
    let dir = tempfile::tempdir().unwrap();
    let (store, host) = store(dir.path());
    let installer = HostInstaller::open_store(host.clone()).unwrap();
    add(&installer, dir.path(), "a", 5);

    let listed = installer.list().unwrap();
    assert_eq!(listed.len(), 1);
    assert!(listed[0].size_bytes > 0);
    let name = format!("snapshots/{}/dictionary.sqlite3", listed[0].snapshot_id);
    assert_eq!(
        listed[0].size_bytes,
        fs::metadata(store.file(&name)).unwrap().len()
    );
    assert_eq!(snapshot_files(&store), [name]);

    let session = Engine::open_store(host.clone()).unwrap().session().unwrap();
    let hits = session.lookup_exact("語3", 10).unwrap().hits;
    assert_eq!(hits.len(), 1);
    assert_eq!(session.load_article(&hits[0].entry).unwrap().term(), "語3");
}

#[test]
fn the_catalog_keeps_a_rollback_journal() {
    let dir = tempfile::tempdir().unwrap();
    let (store, host) = store(dir.path());
    let installer = HostInstaller::open_store(host.clone()).unwrap();
    add(&installer, dir.path(), "a", 3);
    let connection = rusqlite::Connection::open(store.path("catalog.sqlite3")).unwrap();
    let mode: String = connection
        .pragma_query_value(None, "journal_mode", |row| row.get(0))
        .unwrap();
    assert_eq!(mode, "delete");
}

#[test]
fn a_deleted_dictionary_stays_readable_until_its_last_session_closes() {
    let dir = tempfile::tempdir().unwrap();
    let (store, host) = store(dir.path());
    let installer = HostInstaller::open_store(host.clone()).unwrap();
    let a = add(&installer, dir.path(), "a", 3);
    add(&installer, dir.path(), "b", 3);
    let engine = Engine::open_store(host.clone()).unwrap();
    let pinned = engine.session().unwrap();
    let second = engine.session().unwrap();

    installer.delete(&a).unwrap();
    assert_eq!(snapshot_files(&store).len(), 2);
    assert_eq!(pinned.lookup_exact("語1", 10).unwrap().hits.len(), 2);
    let fresh = engine.session().unwrap();
    assert_eq!(fresh.dictionaries().count(), 1);

    drop(pinned);
    assert_eq!(
        snapshot_files(&store).len(),
        2,
        "another session still reads it"
    );
    drop(second);
    assert_eq!(snapshot_files(&store).len(), 1);
}

#[test]
fn a_dictionary_no_session_reads_is_removed_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let (store, host) = store(dir.path());
    let installer = HostInstaller::open_store(host.clone()).unwrap();
    let a = add(&installer, dir.path(), "a", 3);
    add(&installer, dir.path(), "b", 3);
    installer.delete(&a).unwrap();
    assert_eq!(snapshot_files(&store).len(), 1);
}

#[test]
fn garbage_collection_spares_a_deleted_snapshot_an_open_session_reads() {
    let dir = tempfile::tempdir().unwrap();
    let (store, host) = store(dir.path());
    let installer = HostInstaller::open_store(host.clone()).unwrap();
    let a = add(&installer, dir.path(), "a", 3);
    let session = Engine::open_store(host.clone()).unwrap().session().unwrap();
    installer.delete(&a).unwrap();

    // A second installer, as after a reload of the worker that kept the handle, collects garbage on opening.
    let reopened = HostInstaller::open_store(host.clone()).unwrap();
    reopened.collect_garbage().unwrap();
    assert_eq!(snapshot_files(&store).len(), 1);
    assert_eq!(session.lookup_exact("語1", 10).unwrap().hits.len(), 1);
    drop(session);
    assert!(snapshot_files(&store).is_empty());
}

#[test]
fn replaced_snapshots_leave_the_catalog_and_the_last_session_releases_their_files() {
    let dir = tempfile::tempdir().unwrap();
    let (store, host) = store(dir.path());
    let installer = HostInstaller::open_store(host.clone()).unwrap();
    let id = add(&installer, dir.path(), "a", 3);
    let engine = Engine::open_store(host.clone()).unwrap();
    let old = engine.session().unwrap();
    let hit = old.lookup_exact("語1", 10).unwrap().hits.remove(0);
    let first = old.dictionaries().next().unwrap().snapshot_id.clone();
    let second = Importer::open_store(host.clone())
        .unwrap()
        .import_reader(
            Cursor::new(zip_bytes(dir.path(), "a", 5)),
            &{
                let mut options = ImportOptions::default();
                options.replace = Some(id.parse().unwrap());
                options
            },
            |_| {},
        )
        .unwrap();
    installer.collect_garbage().unwrap();
    let catalog = rusqlite::Connection::open(store.path("catalog.sqlite3")).unwrap();
    assert_eq!(
        catalog
            .query_row("SELECT count(*) FROM snapshots", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        1
    );
    assert_eq!(
        snapshot_files(&store).len(),
        2,
        "old session still pins its snapshot"
    );
    assert_eq!(old.load_article(&hit.entry).unwrap().term(), "語1");
    assert_eq!(
        engine
            .session()
            .unwrap()
            .dictionaries()
            .next()
            .unwrap()
            .snapshot_id,
        second.snapshot_id
    );
    drop(old);
    assert!(
        !store
            .exists(&format!("snapshots/{first}/dictionary.sqlite3"))
            .unwrap()
    );
    assert_eq!(snapshot_files(&store).len(), 1);
}

#[test]
fn garbage_collection_during_an_import_spares_the_snapshot_being_written() {
    let dir = tempfile::tempdir().unwrap();
    let (store, host) = store(dir.path());
    let installer = HostInstaller::open_store(host.clone()).unwrap();
    let mut collected = false;
    let info = Importer::open_store(host.clone())
        .unwrap()
        .import_reader(
            Cursor::new(zip_bytes(dir.path(), "a", 3)),
            &ImportOptions::default(),
            |progress| {
                if progress.entries == 2 && !collected {
                    installer.collect_garbage().unwrap();
                    collected = true;
                }
            },
        )
        .unwrap();
    assert!(collected);
    assert_eq!(installer.list().unwrap().len(), 1);
    assert_eq!(
        snapshot_files(&store),
        [format!("snapshots/{}/dictionary.sqlite3", info.snapshot_id)]
    );
}

#[test]
fn a_failed_import_leaves_no_snapshot() {
    let dir = tempfile::tempdir().unwrap();
    let (store, host) = store(dir.path());
    let installer = HostInstaller::open_store(host.clone()).unwrap();
    // The bad row fails the import after the snapshot file was created.
    let zip = dir.path().join("bad.zip");
    let mut rows = common::term_rows(3);
    rows.as_array_mut()
        .unwrap()
        .push(serde_json::json!(["語", 1]));
    common::write_zip(
        &zip,
        common::index("bad"),
        &[("term_bank_1.json", serde_json::to_vec(&rows).unwrap())],
    );
    let job = ImportJob::new();
    installer
        .import(
            Cursor::new(fs::read(zip).unwrap()),
            &tachibana::contract::ImportRequest::default(),
            &job,
            |_| {},
        )
        .unwrap_err();
    assert!(
        job.progress().entries > 0,
        "the import failed before it wrote a row"
    );
    assert!(snapshot_files(&store).is_empty());
    assert!(installer.list().unwrap().is_empty());
}

#[test]
fn opening_removes_snapshots_the_catalog_does_not_know() {
    let dir = tempfile::tempdir().unwrap();
    let (store, host) = store(dir.path());
    let installer = HostInstaller::open_store(host.clone()).unwrap();
    add(&installer, dir.path(), "a", 3);
    let orphan = "snapshots/00000000-0000-4000-8000-000000000000/dictionary.sqlite3";
    fs::write(store.file(orphan), b"left by an import the tab closed").unwrap();
    drop(installer);

    let installer = HostInstaller::open_store(host.clone()).unwrap();
    assert_eq!(snapshot_files(&store).len(), 1);
    assert!(!store.exists(orphan).unwrap());
    assert_eq!(installer.list().unwrap().len(), 1);
}

#[test]
fn a_catalog_whose_creation_was_interrupted_is_created_again() {
    let dir = tempfile::tempdir().unwrap();
    let (store, host) = store(dir.path());
    fs::write(store.file("catalog.sqlite3"), b"").unwrap();
    let installer = HostInstaller::open_store(host.clone()).unwrap();
    add(&installer, dir.path(), "a", 3);
    assert_eq!(installer.list().unwrap().len(), 1);
}

#[test]
fn a_foreign_file_in_place_of_the_catalog_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let (store, host) = store(dir.path());
    let connection = rusqlite::Connection::open(store.path("catalog.sqlite3")).unwrap();
    connection
        .execute_batch("CREATE TABLE notes(text TEXT)")
        .unwrap();
    drop(connection);
    let Err(error) = HostInstaller::open_store(host.clone()) else {
        panic!("a foreign database became a catalog");
    };
    assert_eq!(error.code, ContractErrorCode::CorruptData);
}

#[test]
fn the_host_engine_taps_an_installation_in_the_store() {
    let dir = tempfile::tempdir().unwrap();
    let (_, host) = store(dir.path());
    let installer = HostInstaller::open_store(host.clone()).unwrap();
    add(&installer, dir.path(), "a", 5);
    let engine = HostEngine::open_store(host.clone(), &HostEngineOptions::default()).unwrap();
    let session = engine.session().unwrap();
    let response = session
        .resolve(
            &tachibana::contract::ResolveRequest::new(
                1,
                "語2です",
                0,
                tachibana::contract::CoordinateUnit::Utf8Bytes,
            ),
            &tachibana::CancellationToken::default(),
        )
        .unwrap();
    session.release_resolution(&response.resolution_id).unwrap();
    assert_eq!(response.words[0].word.term, "語2");
}

#[test]
fn concurrent_imports_in_store_succeed() {
    let dir = tempfile::tempdir().unwrap();
    let (_store, host) = store(dir.path());
    let installer = HostInstaller::open_store(host.clone()).unwrap();

    let bytes1 = zip_bytes(dir.path(), "dict1", 5);
    let bytes2 = zip_bytes(dir.path(), "dict2", 5);
    let bytes3 = zip_bytes(dir.path(), "dict3", 5);

    let payloads = [bytes1, bytes2, bytes3];
    let installed = std::thread::scope(|scope| {
        let mut handles = Vec::new();
        for bytes in &payloads {
            handles.push(scope.spawn(|| {
                installer.import(
                    Cursor::new(bytes.clone()),
                    &tachibana::contract::ImportRequest::default(),
                    &ImportJob::new(),
                    |_| {},
                )
            }));
        }
        handles
            .into_iter()
            .map(|h| h.join().unwrap())
            .collect::<Result<Vec<_>, _>>()
            .unwrap()
    });

    assert_eq!(installed.len(), 3);
    assert_eq!(installer.list().unwrap().len(), 3);

    let engine = Engine::open_store(host).unwrap();
    let session = engine.session().unwrap();
    assert_eq!(session.dictionaries().count(), 3);
    let hits = session.lookup_exact("語1", 10).unwrap().hits;
    assert_eq!(hits.len(), 3);
}

#[test]
fn a_missing_or_uninitialized_store_catalog_preserves_snapshot_files() {
    for uninitialized in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let (store, host) = store(dir.path());
        let installer = HostInstaller::open_store(host.clone()).unwrap();
        add(&installer, dir.path(), "preserved", 3);
        drop(installer);
        let names = snapshot_files(&store);
        let bytes = fs::read(store.file(&names[0])).unwrap();
        store.remove("catalog.sqlite3").unwrap();
        if uninitialized {
            fs::write(store.file("catalog.sqlite3"), []).unwrap();
        }
        for _ in 0..2 {
            let error = HostInstaller::open_store(host.clone()).err().unwrap();
            assert_eq!(error.code, ContractErrorCode::CorruptData);
            assert_eq!(snapshot_files(&store), names);
            assert_eq!(fs::read(store.file(&names[0])).unwrap(), bytes);
        }
    }
}

/// SQLite itself notices a header that promises more pages than the file has, so the store needs no size from the
/// host for whole missing pages. A cut inside the last page is not noticed by it or by `verify_integrity`, and the
/// store has no file size to compare (decisions 0029 and 0031, README).
#[test]
fn whole_missing_pages_of_a_store_snapshot_fail_when_a_session_opens() {
    for pages in [1u64, 2] {
        let dir = tempfile::tempdir().unwrap();
        let (store, host) = store(dir.path());
        let installer = HostInstaller::open_store(host.clone()).unwrap();
        add(&installer, dir.path(), "a", 400);
        let path = store.file(&snapshot_files(&store)[0]);
        let len = fs::metadata(&path).unwrap().len();
        fs::OpenOptions::new()
            .write(true)
            .open(&path)
            .unwrap()
            .set_len(len - pages * 4096)
            .unwrap();
        let engine = HostEngine::open_store(host.clone(), &HostEngineOptions::default()).unwrap();
        let error = engine.session().unwrap_err();
        assert_eq!(
            error.code,
            ContractErrorCode::CorruptData,
            "{pages} pages: {error}"
        );
    }
}

/// The browser's path of two imports of one dictionary: the one that publishes second leaves no snapshot in the store.
#[test]
fn a_refused_import_leaves_no_snapshot_in_the_store() {
    let dir = tempfile::tempdir().unwrap();
    let (store, host) = store(dir.path());
    let installer = HostInstaller::open_store(host).unwrap();
    let mut published = None;
    let error = installer
        .import(
            Cursor::new(zip_bytes(dir.path(), "same", 3)),
            &tachibana::contract::ImportRequest::default(),
            &ImportJob::new(),
            |progress| {
                if progress.phase == tachibana::contract::ImportPhase::ReadyToPublish
                    && published.is_none()
                {
                    published = Some(add(&installer, dir.path(), "same", 2));
                }
            },
        )
        .unwrap_err();

    assert_eq!(error.code, ContractErrorCode::AlreadyInstalled);
    let listed = installer.list().unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(Some(&listed[0].dictionary_id), published.as_ref());
    assert_eq!(
        snapshot_files(&store),
        [format!(
            "snapshots/{}/dictionary.sqlite3",
            listed[0].snapshot_id
        )]
    );
    // A third copy is refused before anything is written.
    let again = installer
        .import(
            Cursor::new(zip_bytes(dir.path(), "same", 1)),
            &tachibana::contract::ImportRequest::default(),
            &ImportJob::new(),
            |_| {},
        )
        .unwrap_err();
    assert_eq!(again.code, ContractErrorCode::AlreadyInstalled);
    assert_eq!(snapshot_files(&store).len(), 1);
}
