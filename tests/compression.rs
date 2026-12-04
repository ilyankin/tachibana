use crate::common;
use std::assert_matches;

use jp_dictionary::SourceLocation;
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

/// Source rows of the first banks of a Yomitan ZIP, evenly spaced, `count` of them.
fn sample_rows(zip: &Path, count: usize) -> Vec<(SourceLocation, Value)> {
    let mut archive = ZipArchive::new(BufReader::new(File::open(zip).unwrap())).unwrap();
    let mut samples = Vec::new();
    for bank in 1..=4 {
        let rows: Vec<Value> =
            serde_json::from_reader(archive.by_name(&format!("term_bank_{bank}.json")).unwrap())
                .unwrap();
        samples.extend(rows.into_iter().enumerate().map(|(row, value)| {
            (
                SourceLocation {
                    bank,
                    row: row as u64 + 1,
                },
                value,
            )
        }));
    }
    let stride = (samples.len() / count).max(1);
    samples.into_iter().step_by(stride).take(count).collect()
}

#[test]
fn small_dictionaries_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let zip = dir.path().join("a.zip");
    common::synthetic_zip(&zip, "a", 5);
    Importer::open(dir.path())
        .unwrap()
        .import_file(&zip, &ImportOptions::default())
        .unwrap();
    let session = Engine::open(dir.path()).unwrap().session().unwrap();
    let hit = session.lookup_exact("語3", 5).unwrap().hits.remove(0);
    let entry = session.load_article(&hit.entry).unwrap();
    assert_eq!(entry.term(), "語3");
    assert_eq!(entry.meanings().unwrap(), ["значение 3"]);
}

#[test]
fn current_snapshots_require_their_codec_and_manifest_fields() {
    for damage in [
        "DELETE FROM metadata WHERE key = 'bodies_codec'",
        "UPDATE metadata SET value = json_remove(value, '$.meta_rows') WHERE key = 'manifest'",
        "UPDATE metadata SET value = json_remove(value, '$.kinds') WHERE key = 'manifest'",
    ] {
        let dir = tempfile::tempdir().unwrap();
        let zip = dir.path().join("a.zip");
        common::synthetic_zip(&zip, "a", 5);
        let info = Importer::open(dir.path())
            .unwrap()
            .import_file(&zip, &ImportOptions::default())
            .unwrap();
        let connection = Connection::open(snapshot_file(dir.path(), &info.snapshot_id)).unwrap();
        connection.execute(damage, []).unwrap();
        drop(connection);
        assert!(
            Engine::open(dir.path()).unwrap().session().is_err(),
            "{damage}"
        );
    }
}

#[test]
fn corrupt_compressed_bodies_fail_as_invalid_store() {
    let dir = tempfile::tempdir().unwrap();
    let zip = dir.path().join("a.zip");
    common::synthetic_zip(&zip, "a", 3);
    let info = Importer::open(dir.path())
        .unwrap()
        .import_file(&zip, &ImportOptions::default())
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
    let session = Engine::open(dir.path()).unwrap().session().unwrap();
    for term in ["語0", "語1"] {
        let hit = session.lookup_exact(term, 5).unwrap().hits.remove(0);
        assert_matches!(
            session.load_article(&hit.entry),
            Err(Error::InvalidStore(_)),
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
    assert_matches!(
        Engine::open(dir.path()).unwrap().session(),
        Err(Error::InvalidStore(_))
    );
}

#[test]
#[ignore = "imports the complete user-provided Kolobok ZIP: about 60 s in a debug build, 8 s in release"]
fn kolobok_import_is_compact_and_preserves_source_articles() {
    let zip = collection("jp-ru-kolobok-400k-v1.0.1-yomitan.zip");
    let dir = tempfile::tempdir().unwrap();
    let info = Importer::open(dir.path())
        .unwrap()
        .import_file(&zip, &ImportOptions::default())
        .unwrap();
    // Counts and size.
    assert_eq!(info.entry_count, 433_885);
    assert_eq!(info.resource_count, 238);
    let file = snapshot_file(dir.path(), &info.snapshot_id);
    let size = std::fs::metadata(&file).unwrap().len();
    assert!(size <= 300 * 1024 * 1024, "snapshot is {size} bytes");
    let session = Engine::open(dir.path()).unwrap().session().unwrap();
    let samples = sample_rows(&zip, 1000);
    assert_eq!(samples.len(), 1000);
    for (source, original) in samples {
        let term = original[0].as_str().unwrap();
        let hits = session.lookup_headword(term, 1000).unwrap().hits;
        let hit = hits.iter().find(|hit| hit.source == source).unwrap();
        let article = session.load_article(&hit.entry).unwrap();
        assert_eq!(
            serde_json::to_value(article.record()).unwrap(),
            original,
            "{term}"
        );
    }
}
