use super::*;
use crate::{Catalog, engine::header_batch::install};
use serde_json::json;
use std::assert_matches;

#[test]
fn resolve_is_lazy_and_load_reads_each_selected_row_once() {
    let dir = tempfile::tempdir().unwrap();
    let catalog = Catalog::open(dir.path()).unwrap();
    install(
        &catalog,
        "A",
        json!([
            ["みる", "みる", null, "v1", 0, ["try"], 1, ""],
            ["みる", "みる", null, "v1", 0, ["see"], 2, ""],
            ["見る", "みる", null, "v1", 0, ["watch"], 3, ""]
        ]),
        json!([]),
        None,
    );
    let session = Engine::open(dir.path()).unwrap().session().unwrap();
    let result = session.at_utf8("やってみてーな。", 9).resolve().unwrap();
    let target = result.words().iter().find(|w| w.term() == "みる").unwrap();
    assert!(target.entries().iter().all(|e| e.evidence().len() > 1));
    let other = session.at_utf8("みる", 0).resolve().unwrap();
    assert_matches!(
        result.load_selected(&[target.id(), other.first().unwrap().id()]),
        Err(Error::InvalidWordId)
    );
    assert!(result.load_selected(&[]).unwrap().words().is_empty());
    assert_eq!(session.article_reads(), 0);
    let one = result.load_selected(&[target.id(), target.id()]).unwrap();
    assert_eq!(one.words()[0].sections()[0].articles().len(), 2);
    assert_eq!(session.article_reads(), 2);
    assert_eq!(result.load().unwrap().words().len(), 2);
    assert_eq!(session.article_reads(), 3);
    // The session keeps decoded articles; a new session starts empty.
    assert_eq!(result.load().unwrap().words().len(), 2);
    assert_eq!(session.article_reads(), 3);
}

#[test]
fn a_broken_article_fails_the_batch_and_preserves_the_selection() {
    let dir = tempfile::tempdir().unwrap();
    let catalog = Catalog::open(dir.path()).unwrap();
    let info = install(
        &catalog,
        "A",
        json!([
            ["猫", "ねこ", null, "", 0, ["cat"], 1, ""],
            ["猫", "みょう", null, "", 0, ["archaic"], 2, ""]
        ]),
        json!([]),
        None,
    );
    let path = dir
        .path()
        .join("snapshots")
        .join(info.snapshot_id.as_str())
        .join("dictionary.sqlite3");
    let changed = rusqlite::Connection::open(path)
        .unwrap()
        .execute(
            "UPDATE bodies SET json=x'00' WHERE entry_id IN (SELECT id FROM entries WHERE row=2)",
            [],
        )
        .unwrap();
    assert_eq!(changed, 1);
    let session = Engine::open(dir.path()).unwrap().session().unwrap();
    let query = || session.search("猫").exact().max_words(1);
    assert_eq!(query().candidates().unwrap().hits().len(), 2);
    assert_eq!(query().resolve().unwrap().words().len(), 1);
    assert_eq!(
        session.at_utf8("猫", 0).candidates().unwrap().hits().len(),
        2
    );
    let result = session.at_utf8("猫", 0).resolve().unwrap();
    assert_eq!(session.article_reads(), 0);
    // The corrupt second row belongs to a word outside the display cap.
    assert_eq!(query().load().unwrap().words().len(), 1);
    assert_eq!(session.article_reads(), 1);
    let good = result
        .words()
        .iter()
        .find(|w| w.reading() == "ねこ")
        .unwrap();
    assert_matches!(result.load(), Err(Error::InvalidStore(_)));
    assert_eq!(result.words().len(), 2);
    assert_eq!(
        good.load().unwrap().sections()[0].articles()[0]
            .body()
            .meanings()
            .unwrap(),
        ["cat"]
    );
}

#[test]
fn detached_rows_are_revalidated_before_loading_any_bodies() {
    let dir = tempfile::tempdir().unwrap();
    let catalog = Catalog::open(dir.path()).unwrap();
    let info = install(
        &catalog,
        "A",
        json!([
            ["猫", "ねこ", null, "", 0, ["cat"], 1, ""],
            ["猫", "みょう", null, "", 0, ["archaic"], 2, ""]
        ]),
        json!([]),
        None,
    );
    let engine = Engine::open(dir.path()).unwrap();
    let selection = engine
        .session()
        .unwrap()
        .at_utf8("猫", 0)
        .resolve()
        .unwrap()
        .into_owned();
    let ids = selection.words().iter().map(|w| w.id()).collect::<Vec<_>>();
    assert_eq!(ids.len(), 2);
    let path = dir
        .path()
        .join("snapshots")
        .join(info.snapshot_id.as_str())
        .join("dictionary.sqlite3");
    let changed = rusqlite::Connection::open(path)
        .unwrap()
        .execute("UPDATE entries SET reading='みょうじ' WHERE row=2", [])
        .unwrap();
    assert_eq!(changed, 1);
    let session = engine.session().unwrap();
    assert_matches!(
        session.load_selected(&selection, &ids),
        Err(Error::StaleResolution)
    );
    assert_eq!(session.article_reads(), 0);
}
