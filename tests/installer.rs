use crate::common;

use jp_dictionary::Engine;
use jp_dictionary::contract::{
    ContractDictionaryKind, ContractErrorCode, ContractImportPhase, HostInstaller, ImportJob,
    ImportRequest,
};
use std::path::Path;

fn add(installer: &HostInstaller, root: &Path, title: &str, rows: usize) -> String {
    let zip = root.join(format!("{title}.zip"));
    common::synthetic_zip(&zip, title, rows);
    installer
        .import(
            std::fs::File::open(&zip).unwrap(),
            &jp_dictionary::contract::ImportRequest::default(),
            &ImportJob::new(),
            |_| {},
        )
        .unwrap()
        .dictionary_id
}

fn titles(root: &Path) -> Vec<String> {
    let session = Engine::open(root).unwrap().session().unwrap();
    session.dictionaries().map(|d| d.title.clone()).collect()
}

#[test]
fn empty_installation_lists_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let installer = HostInstaller::open(dir.path()).unwrap();
    assert!(installer.list().unwrap().is_empty());
}

#[test]
fn import_reports_done_phase_counts_and_terms_kind() {
    let dir = tempfile::tempdir().unwrap();
    let installer = HostInstaller::open(dir.path()).unwrap();
    let zip = dir.path().join("a.zip");
    common::synthetic_zip(&zip, "a", 5);
    let job = ImportJob::new();
    let installed = installer
        .import(
            std::fs::File::open(&zip).unwrap(),
            &jp_dictionary::contract::ImportRequest::default(),
            &job,
            |_| {},
        )
        .unwrap();
    assert_eq!(installed.title, "a");
    assert_eq!(installed.entry_count, 5);
    assert_eq!(installed.kinds, [ContractDictionaryKind::Terms]);
    assert!(installed.enabled);
    assert_eq!(job.progress().phase, ContractImportPhase::Done);
    assert_eq!(job.progress().entries, 5);
}

#[test]
fn cancelled_job_leaves_the_installation_unchanged() {
    let dir = tempfile::tempdir().unwrap();
    let installer = HostInstaller::open(dir.path()).unwrap();
    let zip = dir.path().join("a.zip");
    common::synthetic_zip(&zip, "a", 5);
    let job = ImportJob::new();
    job.cancel();
    let error = installer
        .import(
            std::fs::File::open(&zip).unwrap(),
            &jp_dictionary::contract::ImportRequest::default(),
            &job,
            |_| {},
        )
        .unwrap_err();
    assert_eq!(error.code, ContractErrorCode::Cancelled);
    assert!(installer.list().unwrap().is_empty());
}

#[test]
fn malformed_archive_json_and_term_rows_are_invalid_archives_on_every_import_entry_point() {
    let dir = tempfile::tempdir().unwrap();
    let installer = HostInstaller::open(dir.path()).unwrap();
    let zip = dir.path().join("broken.zip");
    for (index, bank, bytes, detail) in [
        (
            serde_json::json!({"title": "broken"}),
            "term_bank_1.json",
            b"[]".to_vec(),
            "index.json",
        ),
        (
            common::index("broken"),
            "term_bank_1.json",
            b"[".to_vec(),
            "term_bank_1.json",
        ),
        (
            common::index("broken"),
            "term_bank_1.json",
            b"[[1]]".to_vec(),
            "row 1",
        ),
        (
            common::index("broken"),
            "term_meta_bank_1.json",
            b"[".to_vec(),
            "term_meta_bank_1.json",
        ),
        (
            common::index("broken"),
            "tag_bank_1.json",
            b"[".to_vec(),
            "tag_bank_1.json",
        ),
    ] {
        common::write_zip(
            &zip,
            index,
            &[(bank, bytes), ("term_bank_2.json", b"[]".to_vec())],
        );
        let input = std::fs::read(&zip).unwrap();
        let errors = [
            installer
                .import(
                    std::fs::File::open(&zip).unwrap(),
                    &jp_dictionary::contract::ImportRequest::default(),
                    &ImportJob::new(),
                    |_| {},
                )
                .unwrap_err(),
            installer
                .import(
                    std::io::Cursor::new(&input),
                    &jp_dictionary::contract::ImportRequest::default(),
                    &ImportJob::new(),
                    |_| {},
                )
                .unwrap_err(),
            installer
                .import(
                    std::io::Cursor::new(&input),
                    &jp_dictionary::contract::ImportRequest::default(),
                    &ImportJob::new(),
                    |_| {},
                )
                .unwrap_err(),
        ];
        for error in errors {
            assert_eq!(error.code, ContractErrorCode::InvalidArchive, "{error}");
            assert!(error.message.contains(detail), "{error}");
            assert_eq!(error.request_id, None);
        }
        assert!(installer.list().unwrap().is_empty());
    }
}

#[test]
fn list_reports_order_enabled_and_size() {
    let dir = tempfile::tempdir().unwrap();
    let installer = HostInstaller::open(dir.path()).unwrap();
    add(&installer, dir.path(), "a", 3);
    add(&installer, dir.path(), "b", 4);
    let list = installer.list().unwrap();
    let names: Vec<_> = list.iter().map(|d| d.title.as_str()).collect();
    assert_eq!(names, ["a", "b"]);
    assert!(list.iter().all(|d| d.enabled && d.size_bytes > 0));
    assert_eq!(list[1].entry_count, 4);
}

#[test]
fn set_order_changes_new_sessions_only() {
    let dir = tempfile::tempdir().unwrap();
    let installer = HostInstaller::open(dir.path()).unwrap();
    let a = add(&installer, dir.path(), "a", 3);
    let b = add(&installer, dir.path(), "b", 3);
    let old_session = Engine::open(dir.path()).unwrap().session().unwrap();
    installer.set_order(&[b, a]).unwrap();
    assert_eq!(titles(dir.path()), ["b", "a"]);
    let old: Vec<_> = old_session
        .dictionaries()
        .map(|d| d.title.clone())
        .collect();
    assert_eq!(old, ["a", "b"]);
    let listed: Vec<_> = installer
        .list()
        .unwrap()
        .into_iter()
        .map(|d| d.title)
        .collect();
    assert_eq!(listed, ["b", "a"]);
}

#[test]
fn set_order_rejects_missing_and_unknown_ids() {
    let dir = tempfile::tempdir().unwrap();
    let installer = HostInstaller::open(dir.path()).unwrap();
    let a = add(&installer, dir.path(), "a", 3);
    let b = add(&installer, dir.path(), "b", 3);
    let missing = installer.set_order(std::slice::from_ref(&b)).unwrap_err();
    assert_eq!(missing.code, ContractErrorCode::InvalidId);
    let unknown = installer
        .set_order(&[
            a.clone(),
            b.clone(),
            "00000000-0000-4000-8000-000000000000".into(),
        ])
        .unwrap_err();
    assert_eq!(unknown.code, ContractErrorCode::UnknownDictionary);
    assert_eq!(titles(dir.path()), ["a", "b"]);
}

#[test]
fn disabled_dictionary_is_listed_but_absent_from_new_sessions() {
    let dir = tempfile::tempdir().unwrap();
    let installer = HostInstaller::open(dir.path()).unwrap();
    let a = add(&installer, dir.path(), "a", 3);
    add(&installer, dir.path(), "b", 3);
    installer.set_enabled(&a, false).unwrap();
    assert_eq!(titles(dir.path()), ["b"]);
    let list = installer.list().unwrap();
    assert_eq!(list.len(), 2);
    assert!(!list[0].enabled);
    installer.set_enabled(&a, true).unwrap();
    assert_eq!(titles(dir.path()), ["a", "b"]);
    let unknown = installer
        .set_enabled("00000000-0000-4000-8000-000000000000", true)
        .unwrap_err();
    assert_eq!(unknown.code, ContractErrorCode::UnknownDictionary);
}

#[test]
fn rename_changes_title_in_list_and_new_sessions() {
    let dir = tempfile::tempdir().unwrap();
    let installer = HostInstaller::open(dir.path()).unwrap();
    let a = add(&installer, dir.path(), "a", 3);
    add(&installer, dir.path(), "b", 3);
    assert_eq!(installer.list().unwrap()[0].custom_title, None);

    installer.rename(&a, Some("  Custom A  ")).unwrap();
    assert_eq!(titles(dir.path()), ["Custom A", "b"]);
    let listed = installer.list().unwrap();
    assert_eq!(listed[0].title, "a");
    assert_eq!(listed[0].custom_title.as_deref(), Some("Custom A"));
    assert_eq!(listed[1].title, "b");
    assert_eq!(listed[1].custom_title, None);

    let blank = installer.rename(&a, Some("   ")).unwrap_err();
    assert_eq!(blank.code, ContractErrorCode::InvalidArgument);
    let unknown = installer
        .rename("00000000-0000-4000-8000-000000000000", Some("X"))
        .unwrap_err();
    assert_eq!(unknown.code, ContractErrorCode::UnknownDictionary);

    installer.rename(&a, None).unwrap();
    assert_eq!(titles(dir.path()), ["a", "b"]);
    let reset = installer.list().unwrap();
    assert_eq!(reset[0].title, "a");
    assert_eq!(reset[0].custom_title, None);
}

#[test]
fn catalog_without_title_column_migrates_and_stays_readable() {
    let dir = tempfile::tempdir().unwrap();
    let installer = HostInstaller::open(dir.path()).unwrap();
    let a = add(&installer, dir.path(), "a", 3);
    add(&installer, dir.path(), "b", 3);
    drop(installer);

    let connection = rusqlite::Connection::open(dir.path().join("catalog.sqlite3")).unwrap();
    connection
        .execute("ALTER TABLE dictionaries DROP COLUMN title", [])
        .unwrap();
    drop(connection);

    // Read-only sessions work before a writer opens and migrates the catalog.
    assert_eq!(titles(dir.path()), ["a", "b"]);

    // Concurrent writable opens race safely under BEGIN IMMEDIATE.
    std::thread::scope(|scope| {
        let one = scope.spawn(|| HostInstaller::open(dir.path()).unwrap().list().unwrap());
        let two = scope.spawn(|| HostInstaller::open(dir.path()).unwrap().list().unwrap());
        assert_eq!(one.join().unwrap().len(), 2);
        assert_eq!(two.join().unwrap().len(), 2);
    });

    let reopened = HostInstaller::open(dir.path()).unwrap();
    assert_eq!(reopened.list().unwrap()[0].custom_title, None);
    reopened.rename(&a, Some("Migrated A")).unwrap();
    assert_eq!(titles(dir.path()), ["Migrated A", "b"]);
}

#[test]
fn replace_preserves_custom_title() {
    let dir = tempfile::tempdir().unwrap();
    let installer = HostInstaller::open(dir.path()).unwrap();
    let id = add(&installer, dir.path(), "a", 5);
    installer.rename(&id, Some("Custom A")).unwrap();

    let updated = dir.path().join("a-v2.zip");
    common::synthetic_zip(&updated, "a v2", 2);
    let replaced = installer
        .import(
            std::fs::File::open(&updated).unwrap(),
            &ImportRequest {
                replace: Some(id.clone()),
            },
            &ImportJob::new(),
            |_| {},
        )
        .unwrap();
    assert_eq!(replaced.dictionary_id, id);
    assert_eq!(replaced.title, "a v2");
    assert_eq!(replaced.custom_title.as_deref(), Some("Custom A"));
    assert_eq!(titles(dir.path()), ["Custom A"]);
}

#[test]
fn delete_keeps_an_open_session_working_and_hides_the_dictionary_from_new_ones() {
    let dir = tempfile::tempdir().unwrap();
    let installer = HostInstaller::open(dir.path()).unwrap();
    let a = add(&installer, dir.path(), "a", 3);
    add(&installer, dir.path(), "b", 3);
    let snapshot_dir = dir
        .path()
        .join("snapshots")
        .join(installer.list().unwrap()[0].snapshot_id.clone());
    assert!(snapshot_dir.is_dir());
    let old_session = Engine::open(dir.path()).unwrap().session().unwrap();
    installer.delete(&a).unwrap();
    assert!(!old_session.lookup_exact("語0", 10).unwrap().hits.is_empty());
    assert_eq!(titles(dir.path()), ["b"]);
    assert_eq!(installer.list().unwrap().len(), 1);
    assert!(!snapshot_dir.exists());
}

#[test]
fn open_removes_staging_directories_and_unreferenced_snapshots() {
    let dir = tempfile::tempdir().unwrap();
    let installer = HostInstaller::open(dir.path()).unwrap();
    add(&installer, dir.path(), "a", 3);
    let snapshots = dir.path().join("snapshots");
    std::fs::create_dir(snapshots.join(".staging-leftover")).unwrap();
    std::fs::create_dir(snapshots.join("00000000-0000-4000-8000-0000000000aa")).unwrap();
    let active = installer.list().unwrap()[0].snapshot_id.clone();
    let reopened = HostInstaller::open(dir.path()).unwrap();
    let mut left: Vec<_> = std::fs::read_dir(&snapshots)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    left.sort();
    assert_eq!(left, [active]);
    assert_eq!(reopened.list().unwrap().len(), 1);
}

#[test]
fn concurrent_imports_of_multiple_dictionary_types_succeed() {
    let dir = tempfile::tempdir().unwrap();
    let installer = HostInstaller::open(dir.path()).unwrap();

    let zip1 = dir.path().join("terms1.zip");
    common::synthetic_zip(&zip1, "terms1", 20);

    let zip2 = dir.path().join("terms2.zip");
    common::write_zip(
        &zip2,
        common::index("terms2"),
        &[(
            "term_bank_1.json",
            serde_json::to_vec(&serde_json::json!([[
                "猫",
                "ねこ",
                null,
                "",
                0,
                ["кот"],
                1,
                ""
            ]]))
            .unwrap(),
        )],
    );

    let zip3 = dir.path().join("freq.zip");
    let mut freq_index = common::index("freq");
    freq_index["frequencyMode"] = serde_json::json!("rank-based");
    common::write_zip(
        &zip3,
        freq_index,
        &[(
            "term_meta_bank_1.json",
            serde_json::to_vec(&serde_json::json!([["語0", "freq", 1], ["猫", "freq", 5]]))
                .unwrap(),
        )],
    );

    let zip4 = dir.path().join("pitch.zip");
    common::write_zip(
        &zip4,
        common::index("pitch"),
        &[(
            "term_meta_bank_1.json",
            serde_json::to_vec(&serde_json::json!([
                ["語0", "pitch", {"reading": "ご", "pitches": [{"position": 1}]}]
            ]))
            .unwrap(),
        )],
    );

    let zip5 = dir.path().join("kanji.zip");
    common::write_zip(
        &zip5,
        common::index("kanji"),
        &[("kanji_bank_1.json", b"[]".to_vec())],
    );

    let archives = [&zip1, &zip2, &zip3, &zip4, &zip5];
    let installed = std::thread::scope(|scope| {
        let mut handles = Vec::new();
        let installer = &installer;
        for zip in &archives {
            handles.push(scope.spawn(move || {
                let job = ImportJob::new();
                installer.import(
                    std::fs::File::open(zip).unwrap(),
                    &jp_dictionary::contract::ImportRequest::default(),
                    &job,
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

    assert_eq!(installed.len(), 5);
    let list = installer.list().unwrap();
    assert_eq!(list.len(), 5);

    let engine = Engine::open(dir.path()).unwrap();
    let session = engine.session().unwrap();
    assert_eq!(session.dictionaries().count(), 5);

    let hit1 = session.lookup_exact("語0", 10).unwrap();
    assert!(!hit1.hits.is_empty());
    let hit2 = session.lookup_exact("猫", 10).unwrap();
    assert!(!hit2.hits.is_empty());

    let meta = session.term_meta(&[("語0", "ご"), ("猫", "ねこ")]).unwrap();
    assert_eq!(meta.len(), 2);
    assert!(!meta[0].frequencies.is_empty(), "no frequency for 語0");
    assert!(!meta[0].pitches.is_empty(), "no pitch for 語0");
    assert!(!meta[1].frequencies.is_empty(), "no frequency for 猫");
    assert!(meta[1].pitches.is_empty());

    let mut titles: Vec<String> = list.into_iter().map(|d| d.title).collect();
    titles.sort();
    assert_eq!(titles, ["freq", "kanji", "pitch", "terms1", "terms2"]);
}

/// A reopening installer collects garbage while imports run. The staging directory, the renamed snapshot and the
/// catalog commit must stay out of its reach.
#[test]
fn garbage_collection_during_imports_keeps_their_snapshots() {
    let dir = tempfile::tempdir().unwrap();
    let installer = HostInstaller::open(dir.path()).unwrap();
    let archives: Vec<_> = (0..12)
        .map(|n| {
            let zip = dir.path().join(format!("d{n}.zip"));
            common::synthetic_zip(&zip, &format!("d{n}"), 200);
            zip
        })
        .collect();

    let done = std::sync::atomic::AtomicBool::new(false);
    std::thread::scope(|scope| {
        let collector = scope.spawn(|| {
            while !done.load(std::sync::atomic::Ordering::Acquire) {
                installer.collect_garbage().unwrap();
            }
        });
        let importers: Vec<_> = archives
            .chunks(3)
            .map(|chunk| {
                let installer = &installer;
                scope.spawn(move || {
                    for zip in chunk {
                        installer
                            .import(
                                std::fs::File::open(zip).unwrap(),
                                &jp_dictionary::contract::ImportRequest::default(),
                                &ImportJob::new(),
                                |_| {},
                            )
                            .unwrap();
                    }
                })
            })
            .collect();
        // Joined without unwrapping first: a failed import must not leave the collector spinning forever.
        let results: Vec<_> = importers.into_iter().map(|h| h.join()).collect();
        done.store(true, std::sync::atomic::Ordering::Release);
        collector.join().unwrap();
        for result in results {
            result.unwrap();
        }
    });

    assert_eq!(installer.list().unwrap().len(), 12);
    let engine = Engine::open(dir.path()).unwrap();
    let session = engine.session().unwrap();
    assert_eq!(session.dictionaries().count(), 12);
    let leftovers: Vec<_> = std::fs::read_dir(dir.path().join("snapshots"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(leftovers.len(), 12, "unexpected entries: {leftovers:?}");
}

#[test]
fn a_missing_catalog_never_discards_orphaned_snapshots_on_repeated_opens() {
    let dir = tempfile::tempdir().unwrap();
    let installer = HostInstaller::open(dir.path()).unwrap();
    add(&installer, dir.path(), "preserved", 3);
    let snapshot = installer.list().unwrap()[0].snapshot_id.clone();
    drop(installer);
    let path = dir
        .path()
        .join("snapshots")
        .join(snapshot)
        .join("dictionary.sqlite3");
    let bytes = std::fs::read(&path).unwrap();
    let catalog = dir.path().join("catalog.sqlite3");
    rusqlite::Connection::open(&catalog)
        .unwrap()
        .pragma_update(None, "journal_mode", "DELETE")
        .unwrap();
    std::fs::remove_file(&catalog).unwrap();
    for _ in 0..2 {
        let error = HostInstaller::open(dir.path()).err().unwrap();
        assert_eq!(error.code, ContractErrorCode::CorruptData);
        assert!(!catalog.exists());
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        assert!(jp_dictionary::Importer::new(dir.path()).is_err());
    }
}

#[test]
fn entries_without_lookup_keys_are_rejected_before_publication() {
    let dir = tempfile::tempdir().unwrap();
    let installer = HostInstaller::open(dir.path()).unwrap();
    for (bank, row) in [
        (
            "term_bank_1.json",
            serde_json::json!([["", "", "", "", 0, ["empty"], 1, ""]]),
        ),
        (
            "term_meta_bank_1.json",
            serde_json::json!([["", "freq", 12]]),
        ),
    ] {
        let archive = dir.path().join("empty-keys.zip");
        common::write_zip(
            &archive,
            common::index("empty keys"),
            &[(bank, serde_json::to_vec(&row).unwrap())],
        );
        let error = installer
            .import(
                std::fs::File::open(&archive).unwrap(),
                &jp_dictionary::contract::ImportRequest::default(),
                &ImportJob::new(),
                |_| {},
            )
            .unwrap_err();
        assert_eq!(error.code, ContractErrorCode::InvalidArchive);
        assert!(installer.list().unwrap().is_empty());
    }
}

#[test]
fn an_import_request_can_replace_an_installed_dictionary_and_reports_progress() {
    let dir = tempfile::tempdir().unwrap();
    let installer = HostInstaller::open(dir.path()).unwrap();
    let id = add(&installer, dir.path(), "A", 2);
    let before = installer.list().unwrap();
    let zip = dir.path().join("A2.zip");
    common::synthetic_zip(&zip, "A", 3);
    let mut seen = Vec::new();
    let replaced = installer
        .import(
            std::fs::File::open(&zip).unwrap(),
            &ImportRequest {
                replace: Some(id.clone()),
            },
            &ImportJob::new(),
            |progress| seen.push(progress.phase),
        )
        .unwrap();
    assert_eq!(replaced.dictionary_id, id);
    assert_ne!(replaced.snapshot_id, before[0].snapshot_id);
    assert_eq!(replaced.entry_count, 3);
    assert_eq!(installer.list().unwrap().len(), 1);
    assert_eq!(seen.last(), Some(&ContractImportPhase::Done));
    let unknown = installer
        .import(
            std::fs::File::open(&zip).unwrap(),
            &ImportRequest {
                replace: Some("00000000-0000-4000-8000-0000000000aa".into()),
            },
            &ImportJob::new(),
            |_| {},
        )
        .unwrap_err();
    assert_eq!(unknown.code, ContractErrorCode::UnknownDictionary);
}

#[test]
fn import_reports_determinate_byte_progress_across_terms_meta_tags_and_resources() {
    let dir = tempfile::tempdir().unwrap();
    let zip = dir.path().join("mixed.zip");
    let terms = serde_json::to_vec(&common::term_rows(700)).unwrap();
    let meta = serde_json::to_vec(&serde_json::json!(
        (0..600)
            .map(|i| serde_json::json!([format!("語{i}"), "freq", i]))
            .collect::<Vec<_>>()
    ))
    .unwrap();
    let tags =
        serde_json::to_vec(&serde_json::json!([["n", "partOfSpeech", 0, "noun", 0]])).unwrap();
    common::write_zip(
        &zip,
        common::index("mixed"),
        &[
            ("term_bank_1.json", terms.clone()),
            ("term_meta_bank_1.json", meta.clone()),
            ("tag_bank_1.json", tags.clone()),
            ("image.png", vec![7; 5000]),
        ],
    );
    let index_len = serde_json::to_vec(&common::index("mixed")).unwrap().len() as u64;
    // A tag bank is read as a bank and kept as a resource, so it counts twice.
    let expected_total = index_len + (terms.len() + meta.len() + 2 * tags.len() + 5000) as u64;

    let installer = HostInstaller::open(dir.path()).unwrap();
    let job = ImportJob::new();
    let mut seen = Vec::new();
    installer
        .import(
            std::fs::File::open(&zip).unwrap(),
            &ImportRequest::default(),
            &job,
            |progress| seen.push(progress),
        )
        .unwrap();

    // The totals come with the first read of the archive, and nothing precedes them but the first call.
    assert_eq!(seen[0].total_bytes, 0);
    let known: Vec<_> = seen.iter().filter(|p| p.total_bytes > 0).collect();
    assert!(!known.is_empty());
    for progress in &known {
        assert_eq!(progress.total_bytes, expected_total);
        assert!(progress.processed_bytes <= progress.total_bytes);
    }
    assert!(
        seen.windows(2)
            .all(|pair| pair[0].processed_bytes <= pair[1].processed_bytes),
        "processed bytes never go back"
    );
    // Rows of the term bank and of the meta bank both move the value between file boundaries.
    let terms_end = index_len + terms.len() as u64;
    let during_terms = known
        .iter()
        .filter(|p| p.phase == ContractImportPhase::Terms)
        .map(|p| p.processed_bytes)
        .filter(|bytes| *bytes > index_len && *bytes < terms_end)
        .count();
    assert!(during_terms > 3, "term rows report partial bank bytes");
    let during_meta = known
        .iter()
        .filter(|p| p.phase == ContractImportPhase::Meta)
        .map(|p| p.processed_bytes)
        .filter(|bytes| *bytes > terms_end && *bytes < terms_end + meta.len() as u64)
        .count();
    assert!(during_meta > 3, "meta rows report partial bank bytes");
    // The resource phase ends on the full total: every file, tag bank twice, was counted.
    let last = seen.last().unwrap();
    assert_eq!(last.phase, ContractImportPhase::Done);
    assert_eq!(last.processed_bytes, expected_total);
    assert_eq!(job.progress().processed_bytes, expected_total);
    assert_eq!(job.progress().total_bytes, expected_total);
}
