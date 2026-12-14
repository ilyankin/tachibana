use rusqlite::Connection;
use serde_json::{Value, json};
use std::assert_matches;
use std::{
    fs::{self, File},
    io::Write,
    path::Path,
    process::Command,
};
use tachibana::{
    CancellationToken, Engine, Error, ImportLimits, ImportOptions, ImportPhase, Importer,
    YomitanArchive,
    contract::{ContractError, ContractErrorCode},
    search::MatchKind,
};
use zip::{ZipWriter, write::SimpleFileOptions};

/// The child process runs this file's `subprocess_worker` test; its name in the `it` binary carries the module.
const WORKER: &str = "installation::subprocess_worker";

fn rows() -> Value {
    serde_json::from_str(include_str!("fixtures/yomitan-v3-terms.json")).unwrap()
}

fn index() -> Value {
    serde_json::from_str(include_str!("fixtures/yomitan-v3-index.json")).unwrap()
}

fn zip(path: &Path, index: Value, rows: Value, extra: &[(&str, &[u8])]) {
    let mut archive = ZipWriter::new(File::create(path).unwrap());
    let options = SimpleFileOptions::default();
    for (name, data) in [
        ("index.json", serde_json::to_vec(&index).unwrap()),
        ("term_bank_2.json", serde_json::to_vec(&rows).unwrap()),
    ] {
        archive.start_file(name, options).unwrap();
        archive.write_all(&data).unwrap();
    }
    for (name, bytes) in extra {
        archive.start_file(*name, options).unwrap();
        archive.write_all(bytes).unwrap();
    }
    archive.finish().unwrap();
}

fn snapshot_file(root: &Path, id: &tachibana::SnapshotId) -> std::path::PathBuf {
    root.join("snapshots")
        .join(id.as_str())
        .join("dictionary.sqlite3")
}

#[test]
fn sessions_read_with_a_read_only_snapshot_lock() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    let source = temporary.path().join("dictionary.zip");
    zip(&source, index(), rows(), &[]);
    Importer::open(&root)
        .unwrap()
        .import_file(&source, &ImportOptions::default())
        .unwrap();
    let path = root.join(".snapshots.lock");
    let original = path.metadata().unwrap().permissions();
    let mut read_only = original.clone();
    read_only.set_readonly(true);
    fs::set_permissions(&path, read_only).unwrap();
    let result = Engine::open(&root).unwrap().session();
    fs::set_permissions(&path, original).unwrap();
    let session = result.unwrap();
    assert_eq!(session.lookup_headword("食べる", 1).unwrap().hits.len(), 1);
}

#[cfg(unix)]
#[test]
fn sessions_read_an_installation_without_write_permissions() {
    use std::os::unix::fs::PermissionsExt;

    struct RestorePermissions(Vec<(std::path::PathBuf, fs::Permissions)>);
    impl Drop for RestorePermissions {
        fn drop(&mut self) {
            for (path, permissions) in &self.0 {
                fs::set_permissions(path, permissions.clone()).unwrap();
            }
        }
    }
    fn collect(path: &Path, saved: &mut RestorePermissions) {
        let metadata = path.metadata().unwrap();
        saved.0.push((path.to_owned(), metadata.permissions()));
        if metadata.is_dir() {
            for entry in fs::read_dir(path).unwrap() {
                collect(&entry.unwrap().path(), saved);
            }
        }
    }

    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    let source = temporary.path().join("dictionary.zip");
    zip(&source, index(), rows(), &[]);
    let info = Importer::open(&root)
        .unwrap()
        .import_file(&source, &ImportOptions::default())
        .unwrap();
    // SQLite recommends DELETE before placing a database on read-only media: WAL needs its sidecar files.
    Connection::open(root.join("catalog.sqlite3"))
        .unwrap()
        .pragma_update(None, "journal_mode", "DELETE")
        .unwrap();
    let mut saved = RestorePermissions(Vec::new());
    collect(&root, &mut saved);
    for (path, permissions) in saved.0.iter().rev() {
        fs::set_permissions(
            path,
            fs::Permissions::from_mode(permissions.mode() & !0o222),
        )
        .unwrap();
    }

    let session = Engine::open(&root).unwrap().session().unwrap();
    assert_eq!(
        session.dictionaries().next().unwrap().snapshot_id,
        info.snapshot_id
    );
    let hit = session.lookup_headword("食べる", 1).unwrap().hits.remove(0);
    let entry = session.load_article(&hit.entry).unwrap();
    assert_eq!(entry.term(), "食べる");
    drop(session);
}

#[test]
fn persists_source_records_resources_and_search_without_the_original_zip() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    let source = temporary.path().join("dictionary.zip");
    zip(
        &source,
        index(),
        rows(),
        &[
            ("media/test.svg", b"<svg/>"),
            ("styles.css", b".entry{}"),
            ("tag_bank_1.json", b"[]"),
        ],
    );
    let expected_hash = crate::common::sha256_hex(fs::read(&source).unwrap());
    let baseline = YomitanArchive::open(&source).unwrap();
    let info = Importer::open(&root)
        .unwrap()
        .import_file(&source, &ImportOptions::default())
        .unwrap();
    assert_eq!(info.entry_count, 3);
    assert_eq!(info.form_of_count, 1);
    assert_eq!(info.resource_count, 3);
    assert_eq!(info.uninterpreted_banks, ["tag_bank_1.json"]);
    assert_eq!(info.source_sha256, expected_hash);
    fs::rename(&source, temporary.path().join("unavailable.zip")).unwrap();
    let session = Engine::open(&root).unwrap().session().unwrap();
    assert_eq!(
        serde_json::to_value(session.metadata(&info.snapshot_id).unwrap()).unwrap(),
        index()
    );
    for query in [
        "食べました",
        "たべました",
        "食べる",
        "猫",
        "ねこ",
        "unknown",
        "",
    ] {
        let found = session.lookup_exact(query, 20).unwrap();
        assert!(!found.truncated);
        let actual: Vec<_> = found
            .hits
            .iter()
            .map(|hit| {
                let entry = session.load_article(&hit.entry).unwrap();
                serde_json::to_value(entry.record()).unwrap()
            })
            .collect();
        let expected: Vec<_> = baseline
            .lookup(query)
            .map(|entry| serde_json::to_value(entry.record()).unwrap())
            .collect();
        assert_eq!(actual, expected);
    }
    assert_eq!(
        session.lookup_exact("たべました", 10).unwrap().hits[0].matched_as,
        MatchKind::Reading
    );
    assert_eq!(
        session.lookup_exact("食べる", 10).unwrap().hits[0].matched_as,
        MatchKind::Both
    );
    assert_eq!(
        session
            .load_resource(&info.snapshot_id, "media/test.svg")
            .unwrap()
            .unwrap(),
        b"<svg/>"
    );
    assert_eq!(
        session
            .load_resource(&info.snapshot_id, "styles.css")
            .unwrap()
            .unwrap(),
        b".entry{}"
    );
    assert!(
        session
            .load_resource(&info.snapshot_id, "missing")
            .unwrap()
            .is_none()
    );

    let child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", WORKER, "--nocapture"])
        .env("TACHIBANA_TEST_MODE", "read")
        .env("TACHIBANA_TEST_ROOT", &root)
        .output()
        .unwrap();
    assert!(
        child.status.success(),
        "{}",
        String::from_utf8_lossy(&child.stderr)
    );
    assert!(String::from_utf8_lossy(&child.stdout).contains("read-after-restart: есть"));
}

#[test]
fn replacement_preserves_existing_sessions_and_never_reuses_their_entry_refs() {
    let temporary = tempfile::tempdir().unwrap();
    let source = temporary.path().join("source.zip");
    let root = temporary.path().join("store");
    zip(&source, index(), rows(), &[]);
    let importer = Importer::open(&root).unwrap();
    let first = importer
        .import_file(&source, &ImportOptions::default())
        .unwrap();
    let engine = Engine::open(&root).unwrap();
    let old = engine.session().unwrap();
    let old_hit = old.lookup_exact("食べる", 10).unwrap().hits.remove(0);
    let mut changed = rows();
    changed[1][5] = json!(["новый перевод"]);
    zip(&source, index(), changed, &[]);
    let second = importer
        .import_file(&source, &{
            let mut options = ImportOptions::default();
            options.replace = Some(first.dictionary_id.clone());
            options
        })
        .unwrap();
    assert_eq!(first.dictionary_id, second.dictionary_id);
    assert_ne!(first.snapshot_id, second.snapshot_id);
    let new = engine.session().unwrap();
    let new_hit = new.lookup_exact("食べる", 10).unwrap().hits.remove(0);
    assert_ne!(old_hit.entry, new_hit.entry);
    assert_eq!(
        old.load_article(&old_hit.entry)
            .unwrap()
            .meanings()
            .unwrap(),
        ["есть"]
    );
    assert_eq!(
        new.load_article(&new_hit.entry)
            .unwrap()
            .meanings()
            .unwrap(),
        ["новый перевод"]
    );
    assert_matches!(
        new.load_article(&old_hit.entry),
        Err(Error::SnapshotUnavailable(_))
    );
    assert!(snapshot_file(&root, &first.snapshot_id).is_file());
    assert!(snapshot_file(&root, &second.snapshot_id).is_file());
}

#[test]
fn garbage_collection_preserves_existing_sessions_and_reclaims_replaced_snapshots() {
    let temporary = tempfile::tempdir().unwrap();
    let source = temporary.path().join("source.zip");
    let root = temporary.path().join("store");
    zip(&source, index(), rows(), &[]);
    let importer = Importer::open(&root).unwrap();
    let first = importer
        .import_file(&source, &ImportOptions::default())
        .unwrap();
    let engine = Engine::open(&root).unwrap();
    let old = engine.session().unwrap();
    let old_hit = old.lookup_exact("食べる", 10).unwrap().hits.remove(0);
    let expected = old
        .load_article(&old_hit.entry)
        .unwrap()
        .meanings()
        .unwrap();
    let second = importer
        .import_file(&source, &{
            let mut options = ImportOptions::default();
            options.replace = Some(first.dictionary_id.clone());
            options
        })
        .unwrap();
    let installer = tachibana::contract::HostInstaller::open(&root).unwrap();
    installer.collect_garbage().unwrap();
    let replaced = snapshot_file(&root, &first.snapshot_id);
    #[cfg(unix)]
    assert!(!replaced.exists());
    assert!(snapshot_file(&root, &second.snapshot_id).is_file());
    let catalog = Connection::open(root.join("catalog.sqlite3")).unwrap();
    assert_eq!(
        catalog
            .query_row("SELECT count(*) FROM snapshots", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        1
    );
    assert_eq!(
        old.load_article(&old_hit.entry)
            .unwrap()
            .meanings()
            .unwrap(),
        expected
    );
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
    installer.collect_garbage().unwrap();
    assert!(!replaced.exists());
}

#[test]
fn snapshot_removal_waits_until_sessions_and_installer_lists_have_opened_their_files() {
    use std::{
        sync::mpsc,
        thread,
        time::{Duration, Instant},
    };

    for (operation, collect) in [
        ("session", false),
        ("list", false),
        ("session", true),
        ("list", true),
    ] {
        let temporary = tempfile::tempdir().unwrap();
        let root = temporary.path().join("store");
        let source = temporary.path().join("source.zip");
        let installer = tachibana::contract::HostInstaller::open(&root).unwrap();
        let importer = Importer::open(&root).unwrap();
        zip(&source, index(), rows(), &[]);
        let first = importer
            .import_file(&source, &ImportOptions::default())
            .unwrap();
        let second = importer
            .import_file(&source, &ImportOptions::default())
            .unwrap();
        let engine = Engine::open(&root).unwrap();
        let locked_snapshot = Connection::open(snapshot_file(&root, &first.snapshot_id)).unwrap();
        locked_snapshot.execute_batch("BEGIN EXCLUSIVE").unwrap();
        let snapshot_lock = File::options()
            .create(true)
            .write(true)
            .truncate(false)
            .open(root.join(".snapshots.lock"))
            .unwrap();
        thread::scope(|scope| {
            let (opened_tx, opened_rx) = mpsc::channel();
            let installer = &installer;
            scope.spawn(move || {
                let result = if operation == "session" {
                    engine
                        .session()
                        .map(|s| s.dictionaries().count())
                        .map_err(|e| e.to_string())
                } else {
                    installer
                        .list()
                        .map(|list| list.len())
                        .map_err(|e| e.to_string())
                };
                opened_tx.send(result).unwrap();
            });
            // The first SQLite file is locked, so a held shared lifecycle lock proves that IDs were selected
            // before deletion and the remaining files have not yet been opened.
            let deadline = Instant::now() + Duration::from_secs(5);
            loop {
                match snapshot_lock.try_lock() {
                    Err(std::fs::TryLockError::WouldBlock) => break,
                    Ok(()) => snapshot_lock.unlock().unwrap(),
                    Err(error) => panic!("{error}"),
                }
                assert!(
                    Instant::now() < deadline,
                    "{operation} did not enter snapshot opening"
                );
                thread::sleep(Duration::from_millis(5));
            }
            let (started_tx, started_rx) = mpsc::channel();
            let (deleted_tx, deleted_rx) = mpsc::channel();
            scope.spawn(move || {
                if collect {
                    importer
                        .import_file(&source, &{
                            let mut options = ImportOptions::default();
                            options.replace = Some(second.dictionary_id.clone());
                            options
                        })
                        .unwrap();
                }
                started_tx.send(()).unwrap();
                let result = if collect {
                    installer.collect_garbage()
                } else {
                    installer.delete(second.dictionary_id.as_str())
                };
                deleted_tx.send(result).unwrap();
            });
            started_rx.recv_timeout(Duration::from_secs(5)).unwrap();
            let deletion_waited = matches!(
                deleted_rx.recv_timeout(Duration::from_millis(50)),
                Err(mpsc::RecvTimeoutError::Timeout)
            );
            locked_snapshot.execute_batch("ROLLBACK").unwrap();
            let opened = opened_rx.recv_timeout(Duration::from_secs(5)).unwrap();
            if deletion_waited {
                deleted_rx
                    .recv_timeout(Duration::from_secs(5))
                    .unwrap()
                    .unwrap();
            }
            assert!(
                deletion_waited,
                "snapshot removal raced {operation} before it opened its files (GC: {collect})"
            );
            assert_eq!(opened.unwrap(), 2);
        });
        assert_eq!(
            Engine::open(&root)
                .unwrap()
                .session()
                .unwrap()
                .dictionaries()
                .count(),
            if collect { 2 } else { 1 }
        );
    }
}

#[test]
fn failed_and_cancelled_replacements_leave_the_installed_version_intact() {
    let temporary = tempfile::tempdir().unwrap();
    let source = temporary.path().join("source.zip");
    let root = temporary.path().join("store");
    zip(&source, index(), rows(), &[]);
    let importer = Importer::open(&root).unwrap();
    let first = importer
        .import_file(&source, &ImportOptions::default())
        .unwrap();
    let mut damaged = rows();
    damaged[1][5] = json!([42]);
    zip(&source, index(), damaged, &[]);
    let options = {
        let mut options = ImportOptions::default();
        options.replace = Some(first.dictionary_id.clone());
        options
    };
    assert_matches!(
        importer.import_file(&source, &options),
        Err(Error::InvalidEntry { .. })
    );
    zip(&source, index(), rows(), &[]);
    for phase in [ImportPhase::Terms, ImportPhase::ReadyToPublish] {
        let token = CancellationToken::default();
        let options = {
            let mut options = options.clone();
            options.cancellation = token.clone();
            options
        };
        let result = importer.import_reader(
            std::fs::File::open(&source).unwrap(),
            &options,
            |progress| {
                if progress.phase == phase && progress.entries > 0 {
                    token.cancel();
                }
            },
        );
        assert_matches!(result, Err(Error::Cancelled));
        let session = Engine::open(&root).unwrap().session().unwrap();
        assert_eq!(
            session.dictionaries().next().unwrap().snapshot_id,
            first.snapshot_id
        );
    }
    assert_eq!(fs::read_dir(root.join("snapshots")).unwrap().count(), 1);
}

#[test]
fn abrupt_exit_before_publication_keeps_the_previous_version_readable() {
    let temporary = tempfile::tempdir().unwrap();
    let source = temporary.path().join("source.zip");
    let root = temporary.path().join("store");
    zip(&source, index(), rows(), &[]);
    let info = Importer::open(&root)
        .unwrap()
        .import_file(&source, &ImportOptions::default())
        .unwrap();
    for mode in ["exit-during-terms", "exit-ready", "exit-publishing"] {
        let child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", WORKER, "--nocapture"])
            .env("TACHIBANA_TEST_MODE", mode)
            .env("TACHIBANA_TEST_ROOT", &root)
            .env("TACHIBANA_TEST_SOURCE", &source)
            .env("TACHIBANA_TEST_ID", info.dictionary_id.as_str())
            .output()
            .unwrap();
        assert_eq!(
            child.status.code(),
            Some(77),
            "{}",
            String::from_utf8_lossy(&child.stderr)
        );
        let session = Engine::open(&root).unwrap().session().unwrap();
        assert_eq!(
            session.dictionaries().next().unwrap().snapshot_id,
            info.snapshot_id
        );
        let hit = session.lookup_exact("食べる", 10).unwrap().hits.remove(0);
        assert_eq!(
            session
                .load_article(&hit.entry)
                .unwrap()
                .meanings()
                .unwrap(),
            ["есть"]
        );
    }
}

#[test]
fn subprocess_worker() {
    let Ok(mode) = std::env::var("TACHIBANA_TEST_MODE") else {
        return;
    };
    let root = std::env::var("TACHIBANA_TEST_ROOT").unwrap();
    if mode == "read" {
        let session = Engine::open(root).unwrap().session().unwrap();
        let hit = session.lookup_exact("食べる", 10).unwrap().hits.remove(0);
        println!(
            "read-after-restart: {}",
            session
                .load_article(&hit.entry)
                .unwrap()
                .meanings()
                .unwrap()[0]
        );
        return;
    }
    let source = std::env::var("TACHIBANA_TEST_SOURCE").unwrap();
    let options = {
        let mut options = ImportOptions::default();
        options.replace = Some(std::env::var("TACHIBANA_TEST_ID").unwrap().parse().unwrap());
        options
    };
    Importer::open(root)
        .unwrap()
        .import_reader(std::fs::File::open(source).unwrap(), &options, |progress| {
            if (mode == "exit-during-terms"
                && progress.phase == ImportPhase::Terms
                && progress.entries == 1)
                || (mode == "exit-ready" && progress.phase == ImportPhase::ReadyToPublish)
                || (mode == "exit-publishing" && progress.phase == ImportPhase::Publishing)
            {
                std::process::exit(77);
            }
        })
        .unwrap();
    panic!("child should have exited without running destructors");
}

#[test]
fn independent_dictionaries_with_the_same_title_preserve_order_and_limits() {
    let temporary = tempfile::tempdir().unwrap();
    let source = temporary.path().join("source.zip");
    zip(&source, index(), rows(), &[]);
    let importer = Importer::open(temporary.path().join("store")).unwrap();
    let first = importer
        .import_file(&source, &ImportOptions::default())
        .unwrap();
    let second = importer
        .import_file(&source, &ImportOptions::default())
        .unwrap();
    assert_ne!(first.dictionary_id, second.dictionary_id);
    let session = Engine::open(temporary.path().join("store"))
        .unwrap()
        .session()
        .unwrap();
    let limited = session.lookup_exact("食べる", 1).unwrap();
    assert!(limited.truncated);
    assert_eq!(limited.hits[0].entry.snapshot(), &first.snapshot_id);
    let all = session.lookup_exact("食べる", 2).unwrap();
    assert!(!all.truncated);
    assert_eq!(all.hits.len(), 2);
    assert_eq!(all.hits[1].entry.snapshot(), &second.snapshot_id);
    assert_matches!(session.lookup_exact("食べる", 0), Err(Error::InvalidLimit));
}

#[test]
fn lookup_reads_only_headers_and_corrupt_bodies_fail_when_loaded() {
    let temporary = tempfile::tempdir().unwrap();
    let source = temporary.path().join("source.zip");
    let root = temporary.path().join("store");
    zip(&source, index(), rows(), &[]);
    let info = Importer::open(&root)
        .unwrap()
        .import_file(&source, &ImportOptions::default())
        .unwrap();
    let connection = Connection::open(snapshot_file(&root, &info.snapshot_id)).unwrap();
    connection
        .execute("UPDATE bodies SET json='broken JSON' WHERE entry_id=2", [])
        .unwrap();
    drop(connection);
    let session = Engine::open(&root).unwrap().session().unwrap();
    let hit = session.lookup_exact("食べる", 10).unwrap().hits.remove(0);
    assert_matches!(
        session.load_article(&hit.entry),
        Err(Error::InvalidStore(_))
    );
}

#[test]
fn missing_and_foreign_stores_are_not_created_or_overwritten() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("missing");
    assert!(Engine::open(&root).is_err());
    assert!(!root.exists());
    fs::create_dir(&root).unwrap();
    assert!(Engine::open(&root).is_err());
    assert!(!root.join("catalog.sqlite3").exists());
    let file = root.join("catalog.sqlite3");
    fs::write(&file, b"unrelated file").unwrap();
    assert!(Engine::open(&root).is_err());
    assert!(Importer::open(&root).is_err());
    assert_eq!(fs::read(&file).unwrap(), b"unrelated file");

    let valid = temporary.path().join("valid");
    Importer::open(&valid).unwrap();
    let connection = Connection::open(valid.join("catalog.sqlite3")).unwrap();
    connection
        .pragma_update(None, "application_id", 99)
        .unwrap();
    drop(connection);
    assert_matches!(Engine::open(&valid), Err(Error::InvalidStore(_)));
    assert!(Importer::open(&valid).is_err());
}

#[test]
fn foreign_or_missing_snapshot_files_are_reported_without_recreation() {
    let temporary = tempfile::tempdir().unwrap();
    let source = temporary.path().join("source.zip");
    let root = temporary.path().join("store");
    zip(&source, index(), rows(), &[]);
    let info = Importer::open(&root)
        .unwrap()
        .import_file(&source, &ImportOptions::default())
        .unwrap();
    let path = snapshot_file(&root, &info.snapshot_id);
    let connection = Connection::open(&path).unwrap();
    connection
        .pragma_update(None, "application_id", 99)
        .unwrap();
    drop(connection);
    assert_matches!(
        Engine::open(&root).unwrap().session(),
        Err(Error::InvalidStore(_))
    );
    fs::rename(&path, path.with_extension("unavailable")).unwrap();
    assert!(Engine::open(&root).unwrap().session().is_err());
    assert!(!path.exists());
}

#[test]
fn a_catalog_or_snapshot_of_another_schema_version_asks_for_a_reinstall() {
    let temporary = tempfile::tempdir().unwrap();
    let source = temporary.path().join("source.zip");
    let root = temporary.path().join("store");
    zip(&source, index(), rows(), &[]);
    let info = Importer::open(&root)
        .unwrap()
        .import_file(&source, &ImportOptions::default())
        .unwrap();
    let set_version = |path: &Path, version: i64| {
        let connection = Connection::open(path).unwrap();
        let found: i64 = connection
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        connection
            .pragma_update(None, "user_version", version)
            .unwrap();
        found
    };
    let snapshot = snapshot_file(&root, &info.snapshot_id);
    assert_eq!(set_version(&snapshot, 0), 1);
    let error = Engine::open(&root).unwrap().session().unwrap_err();
    assert_matches!(
        error,
        Error::SchemaVersion {
            store: "snapshot",
            found: 0,
            expected: 1
        }
    );
    assert_eq!(
        ContractError::from(error).code,
        ContractErrorCode::SchemaVersion
    );
    set_version(&snapshot, 1);
    Engine::open(&root).unwrap().session().unwrap();

    assert_eq!(set_version(&root.join("catalog.sqlite3"), 2), 1);
    assert_matches!(
        Engine::open(&root),
        Err(Error::SchemaVersion {
            store: "catalog",
            ..
        })
    );
    assert_matches!(
        Importer::open(&root).err(),
        Some(Error::SchemaVersion { .. })
    );
}

#[test]
fn metadata_rows_are_limited_across_banks_for_import_and_frequency_loading() {
    let temporary = tempfile::tempdir().unwrap();
    let source = temporary.path().join("source.zip");
    let root = temporary.path().join("store");
    let importer = Importer::open(&root).unwrap();
    // Three rows in two banks; the row of an unknown mode still counts.
    let first = serde_json::to_vec(&json!([["猫", "freq", 1], ["犬", "freq", 2]])).unwrap();
    let second = serde_json::to_vec(&json!([["鳥", "unknown", 3]])).unwrap();
    zip(
        &source,
        index(),
        rows(),
        &[
            ("term_meta_bank_1.json", &first),
            ("term_meta_bank_2.json", &second),
        ],
    );
    let options = |max_meta_rows| {
        let mut options = ImportOptions::default();
        options.limits = {
            let mut limits = ImportLimits::default();
            limits.max_meta_rows = max_meta_rows;
            limits
        };
        options
    };
    assert_matches!(
        importer.import_file(&source, &options(2)),
        Err(Error::LimitExceeded {
            what: "metadata rows",
            limit: 2
        })
    );
    // The standalone frequency loader obeys the same budget (unit test in `src/frequency.rs`).
    // Exactly at the limit the importer accepts the archive.
    importer.import_file(&source, &options(3)).unwrap();
}

#[test]
fn archive_limits_and_unsafe_paths_cannot_publish_a_dictionary() {
    let temporary = tempfile::tempdir().unwrap();
    let source = temporary.path().join("source.zip");
    let root = temporary.path().join("store");
    let importer = Importer::open(&root).unwrap();
    zip(&source, index(), rows(), &[]);
    for limits in [
        {
            let mut limits = ImportLimits::default();
            limits.max_entries = 1;
            limits
        },
        {
            let mut limits = ImportLimits::default();
            limits.max_file_bytes = 1;
            limits
        },
        {
            let mut limits = ImportLimits::default();
            limits.max_row_bytes = 1;
            limits
        },
        {
            let mut limits = ImportLimits::default();
            limits.max_files = 1;
            limits
        },
    ] {
        assert_matches!(
            importer.import_file(&source, &{
                let mut options = ImportOptions::default();
                options.limits = limits;
                options
            }),
            Err(Error::LimitExceeded { .. })
        );
    }
    zip(
        &source,
        index(),
        rows(),
        &[("compressible.bin", &vec![0; 32 * 1024])],
    );
    assert_matches!(
        importer.import_file(&source, &{
            let mut options = ImportOptions::default();
            options.limits = {
                let mut limits = ImportLimits::default();
                limits.max_total_bytes = 16 * 1024;
                limits
            };
            options
        }),
        Err(Error::LimitExceeded {
            what: "decoded bytes",
            ..
        })
    );
    for name in [
        "../escape",
        "a/../../escape",
        "C:/escape",
        "term_bank_02.json",
    ] {
        zip(&source, index(), rows(), &[(name, b"[]")]);
        assert_matches!(
            importer.import_file(&source, &ImportOptions::default()),
            Err(Error::InvalidArchive(_))
        );
    }
    assert_eq!(
        Engine::open(&root)
            .unwrap()
            .session()
            .unwrap()
            .dictionaries()
            .len(),
        0
    );
    assert_eq!(fs::read_dir(root.join("snapshots")).unwrap().count(), 0);
}

#[test]
fn rejects_unknown_replacement_ids_and_pre_cancelled_imports() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    let source = temporary.path().join("source.zip");
    zip(&source, index(), rows(), &[]);
    let importer = Importer::open(&root).unwrap();
    assert_matches!(
        importer.import_file(&source, &{
            let mut options = ImportOptions::default();
            options.replace = Some("00000000-0000-0000-0000-000000000001".parse().unwrap());
            options
        }),
        Err(Error::UnknownDictionary(_))
    );
    let token = CancellationToken::default();
    token.cancel();
    assert_matches!(
        importer.import_file(&source, &{
            let mut options = ImportOptions::default();
            options.cancellation = token;
            options
        }),
        Err(Error::Cancelled)
    );
    assert!("../outside".parse::<tachibana::SnapshotId>().is_err());
}

#[test]
fn concurrent_replacements_and_searches_preserve_session_isolation() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    let source1 = temporary.path().join("source1.zip");
    let source2 = temporary.path().join("source2.zip");

    zip(&source1, index(), rows(), &[]);
    zip(&source2, index(), rows(), &[]);

    let importer = Importer::open(&root).unwrap();
    let first = importer
        .import_file(&source1, &ImportOptions::default())
        .unwrap();
    let second = importer
        .import_file(&source2, &ImportOptions::default())
        .unwrap();

    let engine = Engine::open(&root).unwrap();
    let mut old_session = engine.session().unwrap();

    let update1 = temporary.path().join("update1.zip");
    let mut changed1 = rows();
    changed1[1][5] = json!(["перевод 1 изменён"]);
    zip(&update1, index(), changed1, &[]);

    let update2 = temporary.path().join("update2.zip");
    let mut changed2 = rows();
    changed2[1][5] = json!(["перевод 2 изменён"]);
    zip(&update2, index(), changed2, &[]);

    let source3 = temporary.path().join("source3.zip");
    zip(&source3, index(), rows(), &[]);

    // The reader starts together with the imports and keeps going until all of them have committed.
    let start = std::sync::Barrier::new(4);
    let imports_done = std::sync::atomic::AtomicBool::new(false);
    std::thread::scope(|scope| {
        let imports = [
            scope.spawn(|| {
                start.wait();
                importer
                    .import_file(&update1, &{
                        let mut options = ImportOptions::default();
                        options.replace = Some(first.dictionary_id.clone());
                        options
                    })
                    .unwrap();
            }),
            scope.spawn(|| {
                start.wait();
                importer
                    .import_file(&update2, &{
                        let mut options = ImportOptions::default();
                        options.replace = Some(second.dictionary_id.clone());
                        options
                    })
                    .unwrap();
            }),
            scope.spawn(|| {
                start.wait();
                importer
                    .import_file(&source3, &ImportOptions::default())
                    .unwrap();
            }),
        ];

        let reader = scope.spawn(|| {
            // `LookupSession` is `!Sync`: the thread takes the session by exclusive borrow.
            let session = &mut old_session;
            start.wait();
            loop {
                let hits = session.lookup_exact("食べる", 10).unwrap().hits;
                assert_eq!(hits.len(), 2);
                let article = session.load_article(&hits[0].entry).unwrap();
                assert_eq!(article.meanings().unwrap(), ["есть"]);
                if imports_done.load(std::sync::atomic::Ordering::Acquire) {
                    break;
                }
            }
        });

        for import in imports {
            import.join().unwrap();
        }
        imports_done.store(true, std::sync::atomic::Ordering::Release);
        reader.join().unwrap();
    });

    assert_eq!(old_session.dictionaries().count(), 2);
    let old_hits = old_session.lookup_exact("食べる", 10).unwrap().hits;
    assert_eq!(old_hits.len(), 2);
    assert_eq!(
        old_session
            .load_article(&old_hits[0].entry)
            .unwrap()
            .meanings()
            .unwrap(),
        ["есть"]
    );

    let new_session = engine.session().unwrap();
    assert_eq!(new_session.dictionaries().count(), 3);
    let new_hits = new_session.lookup_exact("食べる", 10).unwrap().hits;
    assert_eq!(new_hits.len(), 3);
    // Hits of equal rank come in no promised order, so the meanings are compared as a set.
    let mut meanings: Vec<Vec<String>> = new_hits
        .iter()
        .map(|hit| {
            new_session
                .load_article(&hit.entry)
                .unwrap()
                .meanings()
                .unwrap()
                .iter()
                .map(|meaning| meaning.to_string())
                .collect()
        })
        .collect();
    meanings.sort();
    // The third dictionary is a fresh import of the unchanged rows.
    let mut expected = vec![
        vec!["перевод 1 изменён".to_owned()],
        vec!["перевод 2 изменён".to_owned()],
        vec!["есть".to_owned()],
    ];
    expected.sort();
    assert_eq!(meanings, expected);
}
