//! Session-level checks against installed Yomitan snapshots.
use super::*;
use crate::{EntryId, ImportOptions, Importer};
use serde_json::{Value, json};
use std::{
    assert_matches,
    io::{Cursor, Write},
};
use zip::{ZipWriter, write::SimpleFileOptions};

pub(crate) fn install(
    importer: &Importer,
    title: &str,
    rows: Value,
    tags: Value,
    replace: Option<DictionaryId>,
) -> DictionaryInfo {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, data) in [
        (
            "index.json",
            json!({"title": title, "format": 3, "revision": "1"}),
        ),
        ("term_bank_2.json", rows),
        ("tag_bank_1.json", tags),
    ] {
        zip.start_file(name, SimpleFileOptions::default()).unwrap();
        zip.write_all(&serde_json::to_vec(&data).unwrap()).unwrap();
    }
    let options = ImportOptions {
        replace,
        ..Default::default()
    };
    importer
        .import_reader(zip.finish().unwrap(), &options, |_| {})
        .unwrap()
}

fn dictionary(
    importer: &Importer,
    title: &str,
    category: &str,
    replace: Option<DictionaryId>,
) -> DictionaryInfo {
    install(
        importer,
        title,
        json!([
            [
                "ます",
                "",
                "x  unknown\tx",
                "v1\tv5",
                0,
                ["first"],
                1,
                "other x"
            ],
            ["ます", "ます", null, "", 0, ["second"], 2, ""]
        ]),
        json!([["x", category, 0, "", 0], ["other", "frequency", 0, "", 0]]),
        replace,
    )
}

fn references(session: &LookupSession) -> Vec<EntryRef> {
    session
        .lookup_headword("ます", 10)
        .unwrap()
        .hits
        .into_iter()
        .map(|hit| hit.entry)
        .collect()
}

#[test]
fn distinct_headers_match_bodies_and_snapshot_local_tags() {
    let dir = tempfile::tempdir().unwrap();
    let importer = Importer::open(dir.path()).unwrap();
    dictionary(&importer, "A", "partOfSpeech", None);
    dictionary(&importer, "B", "usage", None);
    let engine = Engine::open(dir.path()).unwrap();
    let session = engine.session().unwrap();
    let refs = references(&session);
    assert_eq!(refs.len(), 4);
    assert_eq!(refs[0].id(), refs[2].id());
    assert_ne!(refs[0].snapshot(), refs[2].snapshot());
    let mixed = [2, 1, 2, 0, 3, 0].map(|i| refs[i].clone());
    let headers = session
        .entry_headers(&mixed, &CancellationToken::default())
        .unwrap();
    assert_eq!(headers.len(), 4);
    assert_eq!(session.article_reads(), 0);
    for reference in &refs {
        let header = &headers[reference];
        let body = session.load_article(reference).unwrap();
        let row = body.record();
        assert_eq!(header.source, body.source());
        assert_eq!(header.term, body.term());
        assert_eq!(header.reading, body.reading());
        assert!(header.rules.iter().eq(row.rules.split_whitespace()));
        let bank = session.tags(reference.snapshot()).unwrap();
        for (tags, names) in [
            (
                &header.definition_tags,
                row.definition_tags.as_deref().unwrap_or_default(),
            ),
            (&header.term_tags, row.term_tags.as_str()),
        ] {
            assert!(
                tags.iter()
                    .map(|t| t.name.as_str())
                    .eq(names.split_whitespace())
            );
            for tag in tags {
                let expected = bank
                    .iter()
                    .find(|t| t.name == tag.name)
                    .map(|t| t.category.as_str());
                assert_eq!(tag.category.as_deref(), expected);
            }
        }
    }
    assert_eq!(session.article_reads(), 4);
    assert_eq!(engine.session().unwrap().article_reads(), 0);
}

#[test]
fn replacement_preserves_the_old_tag_bank_and_rejects_foreign_refs() {
    let dir = tempfile::tempdir().unwrap();
    let importer = Importer::open(dir.path()).unwrap();
    let first = dictionary(&importer, "A", "old", None);
    let engine = Engine::open(dir.path()).unwrap();
    let old = engine.session().unwrap();
    let before = references(&old);
    dictionary(&importer, "A", "new", Some(first.dictionary_id));
    let fresh = engine.session().unwrap();
    let after = references(&fresh);
    let cancel = CancellationToken::default();
    for (session, valid, foreign, category) in [
        (&old, &before[0], &after[0], "old"),
        (&fresh, &after[0], &before[0], "new"),
    ] {
        let headers = session
            .entry_headers(std::slice::from_ref(valid), &cancel)
            .unwrap();
        assert_eq!(
            headers[valid].definition_tags[0].category.as_deref(),
            Some(category)
        );
        assert_matches!(
            session.entry_headers(&[valid.clone(), foreign.clone()], &cancel),
            Err(Error::SnapshotUnavailable(id)) if &id == foreign.snapshot()
        );
        assert_eq!(session.article_reads(), 0);
    }
}

#[test]
fn missing_id_fails_the_batch_and_a_fresh_token_can_retry() {
    let dir = tempfile::tempdir().unwrap();
    let importer = Importer::open(dir.path()).unwrap();
    dictionary(&importer, "A", "usage", None);
    let session = Engine::open(dir.path()).unwrap().session().unwrap();
    let mut refs = references(&session);
    let missing = EntryRef {
        snapshot: refs[0].snapshot().clone(),
        entry: EntryId(i64::MAX),
    };
    refs.insert(1, missing.clone());
    let token = CancellationToken::default();
    assert!(session.entry_headers(&[], &token).unwrap().is_empty());
    assert_matches!(session.entry_headers(&refs, &token), Err(Error::EntryNotFound(e)) if e == missing);
    token.cancel();
    assert_matches!(session.entry_headers(&refs, &token), Err(Error::Cancelled));
    assert_matches!(session.entry_headers(&[], &token), Err(Error::Cancelled));
    assert_eq!(
        session
            .entry_headers(&refs[..1], &CancellationToken::default())
            .unwrap()
            .len(),
        1
    );
    assert_eq!(session.article_reads(), 0);
}
