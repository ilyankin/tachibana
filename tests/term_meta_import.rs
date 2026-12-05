use crate::common;

use serde_json::json;
use std::path::Path;
use tachibana::contract::{ContractErrorCode, HostInstaller, ImportJob, ImportPhase};
use tachibana::{DictionaryKind, Engine};

fn installer(dir: &Path) -> HostInstaller {
    HostInstaller::open(dir).unwrap()
}

fn import_archive(root: &Path, zip: &Path) -> tachibana::contract::InstalledDictionary {
    installer(root)
        .import(
            std::fs::File::open(zip).unwrap(),
            &tachibana::contract::ImportRequest::default(),
            &ImportJob::new(),
            |_| {},
        )
        .unwrap()
}

#[test]
fn frequency_only_zip_installs_with_exact_row_count() {
    let dir = tempfile::tempdir().unwrap();
    let zip = dir.path().join("frequency.zip");
    let mut index = common::index("frequency");
    index["frequencyMode"] = json!("rank-based");
    common::write_zip(
        &zip,
        index,
        &[
            (
                "term_meta_bank_1.json",
                serde_json::to_vec(&json!([["空", "freq", 17], ["海", "freq", 20]])).unwrap(),
            ),
            (
                "term_meta_bank_2.json",
                serde_json::to_vec(&json!([
                    ["空", "freq", {"reading": "そら", "frequency": 24}]
                ]))
                .unwrap(),
            ),
        ],
    );
    let installed = import_archive(dir.path(), &zip);
    assert_eq!(installed.kinds, [DictionaryKind::Frequency]);
    assert_eq!((installed.entry_count, installed.meta_count), (0, 3));
    assert_eq!(
        installed.frequency_mode,
        Some(tachibana::FrequencyMode::Rank)
    );
}

#[test]
fn pitch_only_zip_installs_with_exact_row_count() {
    let dir = tempfile::tempdir().unwrap();
    let zip = dir.path().join("pitch.zip");
    common::term_meta_zip(
        &zip,
        "pitch",
        json!([
            ["空", "pitch", {"reading": "そら", "pitches": [{"position": 0}, {"position": 1}]}],
            ["海", "pitch", {"reading": "うみ", "pitches": [{"position": 1}]}]
        ]),
    );
    let installed = import_archive(dir.path(), &zip);
    assert_eq!(installed.kinds, [DictionaryKind::Pitch]);
    assert_eq!((installed.entry_count, installed.meta_count), (0, 2));
    assert_eq!(installed.frequency_mode, None);
}

#[test]
fn kanji_only_zip_installs_without_term_rows_and_keeps_the_raw_bank() {
    let dir = tempfile::tempdir().unwrap();
    let zip = dir.path().join("kanji.zip");
    let bank = "[\n  [\"空\", \"クウ\", \"そら\", \"\", [\"sky\"], {}]\n]\n".as_bytes();
    common::write_zip(
        &zip,
        common::index("kanji"),
        &[("kanji_bank_1.json", bank.to_vec())],
    );
    let installed = import_archive(dir.path(), &zip);
    assert_eq!(installed.kinds, [DictionaryKind::Kanji]);
    assert_eq!(installed.entry_count, 0);
    let session = Engine::open(dir.path()).unwrap().session().unwrap();
    let snapshot = installed.snapshot_id.parse().unwrap();
    let stored = session
        .load_resource(&snapshot, "kanji_bank_1.json")
        .unwrap()
        .unwrap();
    assert_eq!(stored, bank);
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
            &tachibana::contract::ImportRequest::default(),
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
            &tachibana::contract::ImportRequest::default(),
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
            &tachibana::contract::ImportRequest::default(),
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
            &tachibana::contract::ImportRequest::default(),
            &ImportJob::new(),
            |_| {},
        )
        .unwrap_err();
    assert_eq!(error.code, ContractErrorCode::InvalidArchive);
}

#[test]
fn cancel_during_meta_phase_leaves_no_trace() {
    let dir = tempfile::tempdir().unwrap();
    let zip = dir.path().join("cancel.zip");
    common::term_meta_zip(
        &zip,
        "cancel",
        json!([["空", "freq", 17], ["海", "freq", 20], ["山", "freq", 42]]),
    );
    let installer = installer(dir.path());
    let job = ImportJob::new();
    let result = installer.import(
        std::fs::File::open(&zip).unwrap(),
        &tachibana::contract::ImportRequest::default(),
        &job,
        |progress| {
            if progress.phase == ImportPhase::Meta && progress.meta_rows == 1 {
                job.cancel();
            }
        },
    );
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
