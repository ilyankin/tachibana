use crate::common;

use jp_dictionary::{DictionaryInfo, Engine, ImportOptions, Importer};
use rusqlite::Connection;
use std::path::Path;

fn install(root: &Path, title: &str, rows: usize) -> DictionaryInfo {
    let zip = root.join(format!("{title}.zip"));
    common::synthetic_zip(&zip, title, rows);
    Importer::new(root)
        .unwrap()
        .import_yomitan(&zip, &ImportOptions::default())
        .unwrap()
}

fn catalog(root: &Path) -> Connection {
    Connection::open(root.join("catalog.sqlite3")).unwrap()
}

fn user_version(root: &Path) -> i64 {
    catalog(root)
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap()
}

fn has_enabled_column(root: &Path) -> bool {
    let connection = catalog(root);
    let mut statement = connection
        .prepare("SELECT name FROM pragma_table_info('dictionaries')")
        .unwrap();
    statement
        .query_map([], |row| row.get::<_, String>(0))
        .unwrap()
        .any(|name| name.unwrap() == "enabled")
}

/// Rewrites a current catalog into the layout shipped before wave 1.
fn downgrade_to_version_one(root: &Path) {
    let connection = catalog(root);
    if has_enabled_column(root) {
        connection
            .execute_batch("ALTER TABLE dictionaries DROP COLUMN enabled;")
            .unwrap();
    }
    connection.pragma_update(None, "user_version", 1).unwrap();
}

#[test]
fn empty_installation_opens_with_an_empty_session() {
    let dir = tempfile::tempdir().unwrap();
    Importer::new(dir.path()).unwrap();
    let mut session = Engine::open(dir.path()).unwrap().session().unwrap();
    assert!(session.lookup_exact("語0", 10).unwrap().hits.is_empty());
    assert_eq!(session.dictionaries().len(), 0);
}

#[test]
fn new_catalogs_are_version_two_with_an_enabled_column() {
    let dir = tempfile::tempdir().unwrap();
    install(dir.path(), "a", 3);
    assert_eq!(user_version(dir.path()), 2);
    assert!(has_enabled_column(dir.path()));
}

#[test]
fn version_one_catalog_still_opens_read_only_and_lists_every_dictionary() {
    let dir = tempfile::tempdir().unwrap();
    install(dir.path(), "a", 3);
    install(dir.path(), "b", 3);
    downgrade_to_version_one(dir.path());
    assert_eq!(user_version(dir.path()), 1);
    let mut session = Engine::open(dir.path()).unwrap().session().unwrap();
    assert_eq!(session.dictionaries().len(), 2);
    assert!(!session.lookup_exact("語0", 10).unwrap().hits.is_empty());
    // A read-only open never rewrites the catalog.
    assert_eq!(user_version(dir.path()), 1);
}

#[test]
fn importer_migrates_a_version_one_catalog_to_two() {
    let dir = tempfile::tempdir().unwrap();
    install(dir.path(), "a", 3);
    downgrade_to_version_one(dir.path());
    Importer::new(dir.path()).unwrap();
    assert_eq!(user_version(dir.path()), 2);
    assert!(has_enabled_column(dir.path()));
    let session = Engine::open(dir.path()).unwrap().session().unwrap();
    assert_eq!(session.dictionaries().len(), 1);
}

#[test]
fn a_disabled_dictionary_is_absent_from_new_sessions_but_the_catalog_stays_consistent() {
    let dir = tempfile::tempdir().unwrap();
    let first = install(dir.path(), "a", 3);
    install(dir.path(), "b", 3);
    catalog(dir.path())
        .execute(
            "UPDATE dictionaries SET enabled = 0 WHERE id = ?1",
            [first.dictionary_id.as_str()],
        )
        .unwrap();
    let engine = Engine::open(dir.path()).unwrap();
    let session = engine.session().unwrap();
    let titles: Vec<_> = session.dictionaries().map(|d| d.title.clone()).collect();
    assert_eq!(titles, ["b"]);
}

#[test]
fn installation_of_version_one_with_real_data_is_unchanged() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("data/kolobok");
    let mut session = Engine::open(&root).unwrap().session().unwrap();
    let hits = session.lookup_exact("見る", 50).unwrap().hits;
    assert!(hits.iter().any(|hit| hit.reading == "みる"));
}
