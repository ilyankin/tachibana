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

#[test]
fn empty_installation_opens_with_an_empty_session() {
    let dir = tempfile::tempdir().unwrap();
    Importer::new(dir.path()).unwrap();
    let mut session = Engine::open(dir.path()).unwrap().session().unwrap();
    assert!(session.lookup_exact("語0", 10).unwrap().hits.is_empty());
    assert_eq!(session.dictionaries().len(), 0);
}

#[test]
fn new_catalogs_have_an_enabled_column() {
    let dir = tempfile::tempdir().unwrap();
    install(dir.path(), "a", 3);
    assert!(has_enabled_column(dir.path()));
}

#[test]
fn a_catalog_with_a_missing_required_column_is_not_rewritten() {
    let dir = tempfile::tempdir().unwrap();
    install(dir.path(), "a", 3);
    catalog(dir.path())
        .execute_batch("ALTER TABLE dictionaries DROP COLUMN enabled;")
        .unwrap();
    let path = dir.path().join("catalog.sqlite3");
    let original = std::fs::read(&path).unwrap();
    assert!(Engine::open(dir.path()).is_err());
    assert!(!has_enabled_column(dir.path()));
    assert_eq!(std::fs::read(&path).unwrap(), original);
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
