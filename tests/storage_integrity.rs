use crate::common;
use jp_dictionary::{
    Engine, ImportOptions, Importer,
    contract::{ContractErrorCode, HostEngine},
};
use rusqlite::Connection;
use serde_json::json;
use std::{
    fs,
    io::{Seek, SeekFrom, Write},
    path::{Path, PathBuf},
};

fn install(root: &Path, rows: serde_json::Value, meta: serde_json::Value) -> PathBuf {
    let archive = root.join("source.zip");
    common::write_zip(
        &archive,
        common::index("integrity"),
        &[
            ("term_bank_1.json", serde_json::to_vec(&rows).unwrap()),
            ("term_meta_bank_1.json", serde_json::to_vec(&meta).unwrap()),
            ("kanji_bank_1.json", b"[]".to_vec()),
        ],
    );
    let info = Importer::open(root)
        .unwrap()
        .import_file(&archive, &ImportOptions::default())
        .unwrap();
    root.join("snapshots")
        .join(info.snapshot_id.as_str())
        .join("dictionary.sqlite3")
}

fn terms() -> serde_json::Value {
    json!([["猫", "ねこ", "", "", 0, ["cat"], 1, ""]])
}

#[test]
fn nonempty_dictionaries_require_term_and_metadata_filters() {
    for column in ["filter", "meta_filter"] {
        let dir = tempfile::tempdir().unwrap();
        let path = install(dir.path(), terms(), json!([["猫", "freq", 12]]));
        Connection::open(path)
            .unwrap()
            .execute(&format!("UPDATE codec SET {column}=x''"), [])
            .unwrap();
        let error = HostEngine::open(
            dir.path(),
            &jp_dictionary::contract::HostEngineOptions::default(),
        )
        .unwrap()
        .session()
        .unwrap_err();
        assert_eq!(
            error.code,
            ContractErrorCode::CorruptData,
            "{column}: {error}"
        );
    }
}

#[test]
fn kanji_and_metadata_only_dictionaries_keep_valid_empty_filters() {
    for meta in [json!([]), json!([["猫", "freq", 12]])] {
        let dir = tempfile::tempdir().unwrap();
        install(dir.path(), json!([]), meta);
        let engine = Engine::open(dir.path()).unwrap();
        assert!(
            engine
                .session()
                .unwrap()
                .lookup_exact("猫", 10)
                .unwrap()
                .hits
                .is_empty()
        );
        assert_eq!(engine.verify_integrity().unwrap(), 1);
    }
}

#[test]
fn partial_and_whole_missing_pages_fail_when_a_snapshot_opens() {
    for removed in [1, 64, 4096] {
        let dir = tempfile::tempdir().unwrap();
        let path = install(dir.path(), terms(), json!([]));
        let len = fs::metadata(&path).unwrap().len();
        fs::OpenOptions::new()
            .write(true)
            .open(path)
            .unwrap()
            .set_len(len - removed)
            .unwrap();
        let error = HostEngine::open(
            dir.path(),
            &jp_dictionary::contract::HostEngineOptions::default(),
        )
        .unwrap()
        .session()
        .unwrap_err();
        assert_eq!(
            error.code,
            ContractErrorCode::CorruptData,
            "{removed}: {error}"
        );
    }
}

#[test]
fn explicit_verification_finds_damage_in_an_unqueried_table() {
    let dir = tempfile::tempdir().unwrap();
    let path = install(dir.path(), terms(), json!([]));
    let connection = Connection::open(&path).unwrap();
    let page: u64 = connection
        .query_row(
            "SELECT rootpage FROM sqlite_master WHERE name='resources'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    let size: u64 = connection
        .pragma_query_value(None, "page_size", |row| row.get(0))
        .unwrap();
    drop(connection);
    let mut file = fs::OpenOptions::new().write(true).open(path).unwrap();
    file.seek(SeekFrom::Start((page - 1) * size)).unwrap();
    file.write_all(&[0xff; 64]).unwrap();
    drop(file);
    let engine = HostEngine::open(
        dir.path(),
        &jp_dictionary::contract::HostEngineOptions::default(),
    )
    .unwrap();
    engine.session().unwrap();
    assert_eq!(
        engine.verify_integrity().unwrap_err().code,
        ContractErrorCode::CorruptData
    );
}

#[test]
fn explicit_verification_checks_bodies_filters_and_manifest_counts() {
    for damage in [
        "UPDATE bodies SET json=x'00ff'",
        "UPDATE codec SET filter=zeroblob(length(filter))",
        "UPDATE metadata SET value=json_set(value, '$.entries', 9) WHERE key='manifest'",
        "DELETE FROM bodies",
    ] {
        let dir = tempfile::tempdir().unwrap();
        let path = install(dir.path(), terms(), json!([]));
        Connection::open(path).unwrap().execute(damage, []).unwrap();
        let engine = HostEngine::open(
            dir.path(),
            &jp_dictionary::contract::HostEngineOptions::default(),
        )
        .unwrap();
        engine.session().unwrap();
        assert_eq!(
            engine.verify_integrity().unwrap_err().code,
            ContractErrorCode::CorruptData,
            "{damage}"
        );
    }
}

#[test]
fn an_entry_without_a_body_is_a_damaged_snapshot_not_a_missing_entry() {
    let dir = tempfile::tempdir().unwrap();
    let path = install(dir.path(), terms(), json!([]));
    let engine = Engine::open(dir.path()).unwrap();
    let hit = engine
        .session()
        .unwrap()
        .lookup_exact("猫", 10)
        .unwrap()
        .hits
        .remove(0);
    Connection::open(path)
        .unwrap()
        .execute("DELETE FROM bodies", [])
        .unwrap();
    let error = engine
        .session()
        .unwrap()
        .load_article(&hit.entry)
        .unwrap_err();
    assert!(
        matches!(error, jp_dictionary::Error::InvalidStore(_)),
        "{error}"
    );
}

/// A session holds its snapshot's shared lock across queries (`locking_mode = EXCLUSIVE` on read-only snapshot
/// connections), blocking concurrent writers until both the session and engine drop.
#[test]
fn a_session_holds_the_shared_lock_of_its_snapshot_until_it_is_dropped() {
    let dir = tempfile::tempdir().unwrap();
    let path = install(dir.path(), terms(), json!([["猫", "freq", 12]]));
    let writer = Connection::open(&path).unwrap();
    writer.busy_timeout(std::time::Duration::ZERO).unwrap();

    let engine = Engine::open(dir.path()).unwrap();
    let session = engine.session().unwrap();
    assert_eq!(session.lookup_exact("猫", 5).unwrap().hits.len(), 1);
    let blocked = writer.execute_batch("BEGIN EXCLUSIVE; ROLLBACK;");
    assert!(blocked.is_err(), "the snapshot lock was released");

    drop(session);
    drop(engine);
    writer.execute_batch("BEGIN EXCLUSIVE; ROLLBACK;").unwrap();
}
