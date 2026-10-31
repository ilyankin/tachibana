use crate::common;

use jp_dictionary::{Engine, Error, ImportOptions, Importer};
use rusqlite::Connection;
use serde_json::Value;
use std::{
    fs::File,
    io::BufReader,
    path::{Path, PathBuf},
};
use zip::ZipArchive;

fn collection(path: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(path)
}

fn snapshot_file(root: &Path, snapshot: &jp_dictionary::SnapshotId) -> PathBuf {
    root.join("snapshots")
        .join(snapshot.as_str())
        .join("dictionary.sqlite3")
}

fn user_version(file: &Path) -> i64 {
    Connection::open(file)
        .unwrap()
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap()
}

/// Terms of the first banks of a Yomitan ZIP, evenly spaced, `count` of them.
fn sample_terms(zip: &Path, count: usize) -> Vec<String> {
    let mut archive = ZipArchive::new(BufReader::new(File::open(zip).unwrap())).unwrap();
    let mut terms = Vec::new();
    for bank in 1..=4 {
        let rows: Vec<Value> =
            serde_json::from_reader(archive.by_name(&format!("term_bank_{bank}.json")).unwrap())
                .unwrap();
        terms.extend(rows.iter().map(|row| row[0].as_str().unwrap().to_owned()));
    }
    let stride = (terms.len() / count).max(1);
    terms.into_iter().step_by(stride).take(count).collect()
}

#[test]
fn small_dictionaries_round_trip_and_are_version_three() {
    let dir = tempfile::tempdir().unwrap();
    let zip = dir.path().join("a.zip");
    common::synthetic_zip(&zip, "a", 5);
    let info = Importer::new(dir.path())
        .unwrap()
        .import_yomitan(&zip, &ImportOptions::default())
        .unwrap();
    assert_eq!(
        user_version(&snapshot_file(dir.path(), &info.snapshot_id)),
        3
    );
    let mut session = Engine::open(dir.path()).unwrap().session().unwrap();
    let hit = session.lookup_exact("語3", 5).unwrap().hits.remove(0);
    let entry = session.load_article(&hit.entry).unwrap();
    assert_eq!(entry.term(), "語3");
    assert_eq!(entry.meanings().unwrap(), ["значение 3"]);
}

#[test]
fn version_two_snapshots_still_open_and_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let zip = dir.path().join("a.zip");
    common::synthetic_zip(&zip, "a", 5);
    let info = Importer::new(dir.path())
        .unwrap()
        .import_yomitan(&zip, &ImportOptions::default())
        .unwrap();
    let file = snapshot_file(dir.path(), &info.snapshot_id);
    let connection = Connection::open(&file).unwrap();
    connection
        .execute_batch(
            "ALTER TABLE entries ADD COLUMN effective_reading TEXT NOT NULL DEFAULT '';
             UPDATE entries SET effective_reading = CASE WHEN reading = '' THEN term ELSE reading END;
             ALTER TABLE entries ADD COLUMN score TEXT NOT NULL DEFAULT '0';
             UPDATE entries SET score = COALESCE(score_frac, CAST(score_int AS TEXT));
             ALTER TABLE codec DROP COLUMN filter;
             PRAGMA user_version = 2;",
        )
        .unwrap();
    drop(connection);
    assert_eq!(user_version(&file), 2);
    let mut session = Engine::open(dir.path()).unwrap().session().unwrap();
    let hit = session.lookup_exact("語3", 5).unwrap().hits.remove(0);
    let entry = session.load_article(&hit.entry).unwrap();
    assert_eq!(entry.term(), "語3");
    assert_eq!(entry.meanings().unwrap(), ["значение 3"]);
    let jp = session
        .lookup_japanese("語3", &jp_dictionary::JapaneseLookupOptions::default())
        .unwrap();
    assert_eq!(jp.hits[0].hit.term, "語3");
}

#[test]
fn corrupt_compressed_bodies_fail_as_invalid_store() {
    let dir = tempfile::tempdir().unwrap();
    let zip = dir.path().join("a.zip");
    common::synthetic_zip(&zip, "a", 3);
    let info = Importer::new(dir.path())
        .unwrap()
        .import_yomitan(&zip, &ImportOptions::default())
        .unwrap();
    let connection = Connection::open(snapshot_file(dir.path(), &info.snapshot_id)).unwrap();
    connection
        .execute(
            "UPDATE bodies SET json = x'00ff00ff' WHERE entry_id = 1",
            [],
        )
        .unwrap();
    connection
        .execute(
            "UPDATE bodies SET json = 'plain text' WHERE entry_id = 2",
            [],
        )
        .unwrap();
    drop(connection);
    let mut session = Engine::open(dir.path()).unwrap().session().unwrap();
    for term in ["語0", "語1"] {
        let hit = session.lookup_exact(term, 5).unwrap().hits.remove(0);
        assert!(
            matches!(
                session.load_article(&hit.entry),
                Err(Error::InvalidStore(_))
            ),
            "{term}"
        );
    }
    let intact = session.lookup_exact("語2", 5).unwrap().hits.remove(0);
    assert!(session.load_article(&intact.entry).is_ok());
    drop(session);

    let connection = Connection::open(snapshot_file(dir.path(), &info.snapshot_id)).unwrap();
    connection
        .execute("UPDATE codec SET filter = x'010203'", [])
        .unwrap();
    drop(connection);
    assert!(matches!(
        Engine::open(dir.path()).unwrap().session(),
        Err(Error::InvalidStore(_))
    ));
}

#[test]
#[ignore = "imports the complete user-provided Kolobok ZIP: about 60 s in a debug build, 8 s in release"]
fn kolobok_import_is_compact_and_identical_to_the_old_installation() {
    let zip = collection("jp-ru-kolobok-400k-v1.0.1-yomitan.zip");
    let old_root = collection("jp-dictionary/data/kolobok");
    let dir = tempfile::tempdir().unwrap();
    let info = Importer::new(dir.path())
        .unwrap()
        .import_yomitan(&zip, &ImportOptions::default())
        .unwrap();
    // Counts and size.
    assert_eq!(info.entry_count, 433_885);
    assert_eq!(info.resource_count, 238);
    let file = snapshot_file(dir.path(), &info.snapshot_id);
    assert_eq!(user_version(&file), 3);
    let size = std::fs::metadata(&file).unwrap().len();
    assert!(size <= 300 * 1024 * 1024, "snapshot is {size} bytes");
    // Bodies equal the ones of the pre-wave installation.
    let mut new = Engine::open(dir.path()).unwrap().session().unwrap();
    let mut old = Engine::open(&old_root).unwrap().session().unwrap();
    let terms = sample_terms(&zip, 1000);
    assert_eq!(terms.len(), 1000);
    for term in terms {
        let new_hits = new.lookup_exact(&term, 200).unwrap().hits;
        let old_hits = old.lookup_exact(&term, 200).unwrap().hits;
        assert_eq!(new_hits.len(), old_hits.len(), "{term}");
        for (a, b) in new_hits.iter().zip(&old_hits) {
            let a = serde_json::to_string(new.load_article(&a.entry).unwrap().record()).unwrap();
            let b = serde_json::to_string(old.load_article(&b.entry).unwrap().record()).unwrap();
            assert_eq!(a, b, "{term}");
        }
    }
}
