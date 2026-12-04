use crate::common;

use jp_dictionary::contract::{ContractErrorCode, HostInstaller, ImportJob, ImportPhase};
use jp_dictionary::{DictionaryKind, Engine};
use serde_json::json;
use std::path::{Path, PathBuf};

fn collection(path: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(path)
}

fn dictionaries(name: &str) -> PathBuf {
    collection("08-app-references/reader-stack-research-2026-10-23/dictionaries").join(name)
}

fn installer(dir: &Path) -> HostInstaller {
    HostInstaller::open(dir).unwrap()
}

#[test]
#[ignore = "requires ../jiten_freq_global.zip in the collection root"]
fn frequency_only_zip_installs_with_exact_row_count() {
    let dir = tempfile::tempdir().unwrap();
    let zip = collection("jiten_freq_global.zip");
    assert!(zip.exists(), "missing {}", zip.display());
    let installed = installer(dir.path())
        .import(
            std::fs::File::open(&zip).unwrap(),
            &jp_dictionary::contract::ImportRequest::default(),
            &ImportJob::new(),
            |_| {},
        )
        .unwrap();
    assert_eq!(installed.kinds, [DictionaryKind::Frequency]);
    assert_eq!(installed.meta_count, 585_389);
    assert_eq!(installed.entry_count, 0);
    assert_eq!(
        installed.frequency_mode,
        Some(jp_dictionary::FrequencyMode::Rank)
    );
}

#[test]
#[ignore = "requires ../08-app-references/reader-stack-research-2026-10-23/dictionaries/kanjium_pitch_accents.zip"]
fn pitch_only_zip_installs_with_exact_row_count() {
    let dir = tempfile::tempdir().unwrap();
    let zip = dictionaries("kanjium_pitch_accents.zip");
    assert!(zip.exists(), "missing {}", zip.display());
    let installed = installer(dir.path())
        .import(
            std::fs::File::open(&zip).unwrap(),
            &jp_dictionary::contract::ImportRequest::default(),
            &ImportJob::new(),
            |_| {},
        )
        .unwrap();
    assert_eq!(installed.kinds, [DictionaryKind::Pitch]);
    assert_eq!(installed.meta_count, 124_137);
    assert_eq!(installed.frequency_mode, None);
}

#[test]
#[ignore = "requires ../08-app-references/reader-stack-research-2026-10-23/dictionaries/KANJIDIC_english.zip"]
fn kanji_only_zip_installs_without_term_rows_and_keeps_the_raw_bank() {
    let dir = tempfile::tempdir().unwrap();
    let zip = dictionaries("KANJIDIC_english.zip");
    assert!(zip.exists(), "missing {}", zip.display());
    let installed = installer(dir.path())
        .import(
            std::fs::File::open(&zip).unwrap(),
            &jp_dictionary::contract::ImportRequest::default(),
            &ImportJob::new(),
            |_| {},
        )
        .unwrap();
    assert_eq!(installed.kinds, [DictionaryKind::Kanji]);
    assert_eq!(installed.entry_count, 0);
    let session = Engine::open(dir.path()).unwrap().session().unwrap();
    let snapshot = installed.snapshot_id.parse().unwrap();
    let bank = session
        .load_resource(&snapshot, "kanji_bank_1.json")
        .unwrap();
    assert!(bank.is_some_and(|bytes| !bytes.is_empty()));
}

#[test]
fn terms_and_meta_in_one_archive_report_both_kinds() {
    let dir = tempfile::tempdir().unwrap();
    let zip = dir.path().join("mixed.zip");
    common::write_zip(
        &zip,
        common::index("mixed"),
        &[
            ("term_bank_1.json", serde_json::to_vec(&common::term_rows(3)).unwrap()),
            (
                "term_meta_bank_1.json",
                serde_json::to_vec(&json!([["語0", "freq", 7], ["語1", "pitch", {"reading": "ご", "pitches": [{"position": 0}]}]])).unwrap(),
            ),
            ("tag_bank_1.json", serde_json::to_vec(&json!([["n", "partOfSpeech", 0, "noun", 0]])).unwrap()),
        ],
    );
    let installed = installer(dir.path())
        .import(
            std::fs::File::open(&zip).unwrap(),
            &jp_dictionary::contract::ImportRequest::default(),
            &ImportJob::new(),
            |_| {},
        )
        .unwrap();
    assert_eq!(
        installed.kinds,
        [
            DictionaryKind::Terms,
            DictionaryKind::Frequency,
            DictionaryKind::Pitch
        ]
    );
    assert_eq!((installed.entry_count, installed.meta_count), (3, 2));
}

#[test]
fn malformed_meta_row_reports_bank_and_row() {
    let dir = tempfile::tempdir().unwrap();
    let zip = dir.path().join("bad.zip");
    common::write_zip(
        &zip,
        common::index("bad"),
        &[
            (
                "term_bank_1.json",
                serde_json::to_vec(&common::term_rows(1)).unwrap(),
            ),
            (
                "term_meta_bank_2.json",
                serde_json::to_vec(&json!([
                    ["語", "freq", 1],
                    ["語", "freq", 2],
                    ["語", "freq"]
                ]))
                .unwrap(),
            ),
        ],
    );
    let installer = installer(dir.path());
    let error = installer
        .import(
            std::fs::File::open(&zip).unwrap(),
            &jp_dictionary::contract::ImportRequest::default(),
            &ImportJob::new(),
            |_| {},
        )
        .unwrap_err();
    assert_eq!(error.code, ContractErrorCode::InvalidArchive);
    assert!(
        error.message.contains("term_meta_bank_2.json"),
        "{}",
        error.message
    );
    assert!(error.message.contains('3'), "{}", error.message);
    assert!(installer.list().unwrap().is_empty());
}

#[test]
fn archive_without_known_banks_is_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let zip = dir.path().join("empty.zip");
    common::write_zip(
        &zip,
        common::index("empty"),
        &[("readme.txt", b"hi".to_vec())],
    );
    let error = installer(dir.path())
        .import(
            std::fs::File::open(&zip).unwrap(),
            &jp_dictionary::contract::ImportRequest::default(),
            &ImportJob::new(),
            |_| {},
        )
        .unwrap_err();
    assert_eq!(error.code, ContractErrorCode::InvalidArchive);
    assert!(error.message.contains("no term"), "{}", error.message);
}

#[test]
fn non_zip_file_is_rejected_with_corrupt_data() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("text.zip");
    std::fs::write(&file, "this is not a zip").unwrap();
    let error = installer(dir.path())
        .import(
            std::fs::File::open(&file).unwrap(),
            &jp_dictionary::contract::ImportRequest::default(),
            &ImportJob::new(),
            |_| {},
        )
        .unwrap_err();
    assert_eq!(error.code, ContractErrorCode::InvalidArchive);
}

#[test]
#[ignore = "requires ../jiten_freq_global.zip in the collection root"]
fn cancel_during_meta_phase_leaves_no_trace() {
    let dir = tempfile::tempdir().unwrap();
    let zip = collection("jiten_freq_global.zip");
    let installer = installer(dir.path());
    let job = ImportJob::new();
    let result = std::thread::scope(|scope| {
        let worker = scope.spawn(|| {
            installer.import(
                std::fs::File::open(&zip).unwrap(),
                &jp_dictionary::contract::ImportRequest::default(),
                &job,
                |_| {},
            )
        });
        loop {
            let progress = job.progress();
            if progress.phase == ImportPhase::Meta && progress.meta_rows > 1000 {
                job.cancel();
                break;
            }
            if worker.is_finished() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        worker.join().unwrap()
    });
    assert_eq!(result.unwrap_err().code, ContractErrorCode::Cancelled);
    let reopened = HostInstaller::open(dir.path()).unwrap();
    assert!(reopened.list().unwrap().is_empty());
    assert_eq!(
        std::fs::read_dir(dir.path().join("snapshots"))
            .unwrap()
            .count(),
        0
    );
}
