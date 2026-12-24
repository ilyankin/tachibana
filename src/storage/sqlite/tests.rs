//! Cost invariants of the reader that results cannot show.
use super::{
    BodyCodec, FORM_OF_LINKS_SQL, FORM_OF_TARGETS_SQL, LOOKUP_SQL, RANKED_ROWS, RANKED_SQL, Reader,
    TERM_META_SQL,
};
use crate::{
    CancellationToken, Catalog, EntryId, EntryRef, Error,
    engine::header_batch::install,
    storage::{Location, body, codec::Compressor},
};
use rusqlite::{Connection, StatementStatus};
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

/// More homographs than a reader holds at once, with equal, fractional and huge scores: every limit returns a prefix of
/// the full order.
#[test]
fn ranked_key_cuts_after_ranking_all_rows() {
    let temp = tempfile::tempdir().unwrap();
    let catalog = Catalog::open(temp.path()).unwrap();
    let scores = ["0", "7", "-0.5", "7.25", "1e30", "7"];
    let mut rows: Vec<serde_json::Value> = (0..4 * RANKED_ROWS)
        .map(|i| {
            let score: serde_json::Value = serde_json::from_str(scores[i % scores.len()]).unwrap();
            json!([format!("語{i}"), "かな", "", "", score, ["x"], i, ""])
        })
        .collect();
    rows.push(json!(["かな", "", "", "", -9, ["headword"], 0, ""]));
    let count = rows.len();
    let info = install(&catalog, "Homographs", json!(rows), json!([]), None);
    let reader = Reader::open(
        &Location::Directory(temp.path().into()),
        &info.dictionary_id,
        &info.snapshot_id,
        None,
    )
    .unwrap();
    let ids = |limit| -> Vec<i64> {
        let found = reader
            .lookup_ranked_batch(&[("かな", None)], limit, false)
            .unwrap();
        found[0].iter().map(|row| row.hit.entry.entry.0).collect()
    };
    // The headword wins over any score, then scores descend, and equal ones keep archive order.
    let mut expected = vec![count as i64];
    for group in [&[4][..], &[3], &[1, 5], &[0], &[2]] {
        expected.extend(
            (0..count - 1)
                .filter(|i| group.contains(&(i % 6)))
                .map(|i| i as i64 + 1),
        );
    }
    assert_eq!(ids(count + 1), expected);
    for limit in [1, 2, 31, 32, 33, RANKED_ROWS, RANKED_ROWS + 1, count] {
        assert_eq!(ids(limit), expected[..limit], "limit {limit}");
    }
}

/// Replaces every body of the snapshot of `reader` and opens it again. The fixture is too small to have a dictionary.
fn with_bodies(
    root: &std::path::Path,
    reader: Reader,
    codec: BodyCodec,
    body: impl Fn(&crate::TermEntry) -> Vec<u8>,
) -> Reader {
    let info = reader.info.clone();
    let ids: Vec<_> = (1..=info.entry_count as i64).map(EntryId).collect();
    let articles = reader
        .articles(&ids, &CancellationToken::default())
        .unwrap();
    drop(reader);
    let file = root
        .join("snapshots")
        .join(info.snapshot_id.as_str())
        .join(super::FILE);
    let connection = Connection::open(file).unwrap();
    let mut compressor = Compressor::new(1, &[]).unwrap();
    for (id, article) in articles {
        connection
            .execute(
                "UPDATE bodies SET json = ?1 WHERE entry_id = ?2",
                (compressor.compress(&body(article.record())).unwrap(), id.0),
            )
            .unwrap();
    }
    connection
        .execute(
            "UPDATE metadata SET value = ?1 WHERE key = 'bodies_codec'",
            [codec.name()],
        )
        .unwrap();
    drop(connection);
    Reader::open(
        &Location::Directory(root.into()),
        &info.dictionary_id,
        &info.snapshot_id,
        None,
    )
    .unwrap()
}

#[test]
fn snapshots_with_json_bodies_stay_readable() {
    let temp = tempfile::tempdir().unwrap();
    let reader = snapshot(temp.path());
    let records = |reader: &Reader| -> Vec<String> {
        (1..=reader.info.entry_count as i64)
            .map(|id| {
                let entry = EntryRef {
                    snapshot: reader.info.snapshot_id.clone(),
                    entry: EntryId(id),
                };
                serde_json::to_string(reader.article(&entry).unwrap().record()).unwrap()
            })
            .collect()
    };
    let split = records(&reader);
    let old = with_bodies(temp.path(), reader, BodyCodec::Json, |record| {
        serde_json::to_vec(record).unwrap()
    });
    assert_eq!(records(&old), split);
    old.verify_integrity().unwrap();
}

/// Loading trusts the kinds and the JSON of the items, so only the scan finds a body that was written wrong.
#[test]
fn the_integrity_scan_parses_every_glossary_item() {
    // The kind and the length of the item in the header, then its JSON.
    for (from, to) in [("T\u{5}", "U\u{5}"), ("\"eat\"", "\"e\"t\"")] {
        let temp = tempfile::tempdir().unwrap();
        let reader = snapshot(temp.path());
        reader.verify_integrity().unwrap();
        let reader = with_bodies(temp.path(), reader, BodyCodec::Split, |record| {
            let mut bytes = Vec::new();
            body::encode(record, &mut bytes);
            let text = String::from_utf8(bytes).unwrap();
            text.replacen(from, to, 1).into_bytes()
        });
        let cancel = CancellationToken::default();
        assert_eq!(reader.articles(&[EntryId(1)], &cancel).unwrap().len(), 1);
        assert!(
            matches!(reader.verify_integrity(), Err(Error::InvalidStore(_))),
            "{to}"
        );
    }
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
