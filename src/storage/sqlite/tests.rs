//! Cost invariants of the reader that results cannot show.
use super::{
    FORM_OF_LINKS_SQL, FORM_OF_TARGETS_SQL, LOOKUP_SQL, RANKED_SQL, Reader, TERM_META_SQL,
};
use crate::{
    CancellationToken, Catalog, EntryId, EntryRef, engine::header_batch::install, storage::Location,
};
use rusqlite::StatementStatus;
use serde_json::json;

fn snapshot(root: &std::path::Path) -> Reader {
    let catalog = Catalog::open(root).unwrap();
    let info = install(
        &catalog,
        "Cost fixture",
        json!([
            ["食べる", "たべる", "common", "v1", 0, ["eat"], 1, ""],
            ["飲む", "のむ", "", "v5", 0, ["drink"], 2, ""],
            ["はし", "はし", "", "", 1, ["kana"], 3, ""],
            ["橋", "はし", "", "", 5, ["bridge"], 4, ""],
            ["箸", "はし", "", "", 5, ["chopsticks"], 5, ""]
        ]),
        json!([["common", "frequency", 0, "", 0]]),
        None,
    );
    Reader::open(
        &Location::Directory(root.into()),
        &info.dictionary_id,
        &info.snapshot_id,
        None,
    )
    .unwrap()
}

fn reprepared(reader: &Reader, sql: &str) -> i32 {
    reader
        .connection
        .prepare_cached(sql)
        .unwrap()
        .get_status(StatementStatus::RePrepare)
}

/// SQLite replans a statement when a parameter it estimated with is rebound, unless the parameter is written `+?N`.
#[test]
fn cached_statements_are_not_recompiled_for_new_parameters() {
    let temp = tempfile::tempdir().unwrap();
    let reader = snapshot(temp.path());
    for (entry, term) in [(1, "食べる"), (2, "飲む"), (1, "たべる"), (2, "のむ")] {
        let entry = EntryRef {
            snapshot: reader.info.snapshot_id.clone(),
            entry: EntryId(entry),
        };
        assert!(!reader.lookup(term, 8).unwrap().is_empty());
        assert!(
            !reader
                .form_of_target_ranks(term, 8, false)
                .unwrap()
                .is_empty()
        );
        assert!(reader.form_of_links(&entry, 8).unwrap().is_empty());
        assert!(
            !reader
                .lookup_ranked_batch(&[(term, None)], 8, false)
                .unwrap()[0]
                .is_empty()
        );
        let cancel = CancellationToken::default();
        assert_eq!(
            reader.entry_headers(&[entry.id()], &cancel).unwrap().len(),
            1
        );
        assert_eq!(reader.articles(&[entry.id()], &cancel).unwrap().len(), 1);
        reader
            .connection
            .prepare_cached(TERM_META_SQL)
            .unwrap()
            .exists([term])
            .unwrap();
    }
    for sql in [
        LOOKUP_SQL,
        RANKED_SQL,
        FORM_OF_TARGETS_SQL,
        FORM_OF_LINKS_SQL,
        TERM_META_SQL,
        "SELECT name,category FROM tags WHERE name IN (?)",
    ] {
        assert_eq!(reprepared(&reader, sql), 0, "{sql}");
    }
}

#[test]
fn keyed_statements_search_an_index() {
    let temp = tempfile::tempdir().unwrap();
    let reader = snapshot(temp.path());
    for sql in [
        LOOKUP_SQL,
        RANKED_SQL,
        FORM_OF_TARGETS_SQL,
        FORM_OF_LINKS_SQL,
        TERM_META_SQL,
    ] {
        let mut statement = reader
            .connection
            .prepare(&format!("EXPLAIN QUERY PLAN {sql}"))
            .unwrap();
        let nulls = vec![rusqlite::types::Null; statement.parameter_count()];
        let plan: Vec<String> = statement
            .query_map(rusqlite::params_from_iter(nulls), |row| row.get(3))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert!(
            !plan.iter().any(|step| step.starts_with("SCAN")),
            "{sql}: {plan:?}"
        );
    }
}

#[test]
fn ranked_batch_shares_one_budget_across_keys_in_key_order() {
    let temp = tempfile::tempdir().unwrap();
    let reader = snapshot(temp.path());
    let queries = [("はし", None), ("ない", None), ("飲む", None)];
    let found = |limit| -> Vec<Vec<String>> {
        reader
            .lookup_ranked_batch(&queries, limit, false)
            .unwrap()
            .into_iter()
            .map(|hits| hits.into_iter().map(|ranked| ranked.hit.term).collect())
            .collect()
    };
    let expect = |rows: [&[&str]; 3]| {
        rows.map(|row| row.iter().map(|&term| term.to_owned()).collect::<Vec<_>>())
            .to_vec()
    };
    assert_eq!(found(0), expect([&[], &[], &[]]));
    assert_eq!(found(2), expect([&["はし", "橋"], &[], &[]]));
    assert_eq!(found(4), expect([&["はし", "橋", "箸"], &[], &["飲む"]]));
    assert_eq!(found(99), expect([&["はし", "橋", "箸"], &[], &["飲む"]]));
}

#[test]
fn a_reader_reads_the_tag_bank_once() {
    let temp = tempfile::tempdir().unwrap();
    let reader = snapshot(temp.path());
    let first = reader.tags().unwrap();
    // A second read of the table would fail on this view.
    reader
        .connection
        .execute_batch(
            "CREATE TEMP VIEW tags AS
             SELECT name, category, ord, json('invalid note') AS notes, score FROM main.tags;",
        )
        .unwrap();
    assert_eq!(reader.tags().unwrap(), first);
}
