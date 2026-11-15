//! A tap on the first character of a word should list the words that start there before words that start earlier.
//! The orders themselves are in tests/cases/tap.md; this file checks how the rule spends the result limit.
//! Without it a particle before the tapped word joins the word that follows: `ふとうしろ` gives `とうしろ`
//! before `うしろ`, and the twelve results of a phone are used up before the right word is reached.

use jp_dictionary::CancellationToken;
use jp_dictionary::{
    Engine, ImportOptions, Importer, JapaneseLookupOptions, LookupSession, Utf8Offset,
};
use serde_json::json;
use std::{fs::File, io::Write, path::Path};
use zip::{ZipWriter, write::SimpleFileOptions};

fn install(root: &Path, terms: &[(&str, &str)]) {
    let path = root.parent().unwrap().join("source.zip");
    let rows: Vec<_> = terms
        .iter()
        .enumerate()
        .map(|(id, &(term, reading))| {
            json!([
                term,
                reading,
                "",
                "",
                0,
                [format!("article: {term}")],
                id,
                ""
            ])
        })
        .collect();
    let mut archive = ZipWriter::new(File::create(&path).unwrap());
    for (name, value) in [
        (
            "index.json",
            json!({"title": "test", "revision": "1", "format": 3}),
        ),
        ("term_bank_1.json", json!(rows)),
    ] {
        archive
            .start_file(name, SimpleFileOptions::default())
            .unwrap();
        archive
            .write_all(&serde_json::to_vec(&value).unwrap())
            .unwrap();
    }
    archive.finish().unwrap();
    Importer::new(root)
        .unwrap()
        .import_yomitan(&path, &ImportOptions::default())
        .unwrap();
}

fn terms_at(
    session: &LookupSession,
    text: &str,
    tap: &str,
    forward_span_chars: u32,
    limit: u32,
) -> Vec<String> {
    let mut options = JapaneseLookupOptions::default();
    options.forward_span_chars = forward_span_chars;
    options.limit = limit;
    let position = Utf8Offset::new(text, text.find(tap).unwrap()).unwrap();
    session
        .lookup_japanese_at(text, position, &options, &CancellationToken::default())
        .unwrap()
        .hits
        .into_iter()
        .map(|found| found.hit.term)
        .collect()
}

fn session(terms: &[(&str, &str)]) -> (tempfile::TempDir, LookupSession) {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    install(&root, terms);
    let session = Engine::open(&root).unwrap().session().unwrap();
    (temporary, session)
}

#[test]
fn the_result_limit_is_spent_on_words_that_start_at_the_tap_first() {
    let homophones: Vec<(String, String)> = (0..8)
        .map(|i| (format!("不当{i}"), "ふとう".to_string()))
        .collect();
    let mut terms: Vec<(&str, &str)> = homophones
        .iter()
        .map(|(t, r)| (t.as_str(), r.as_str()))
        .collect();
    terms.push(("うしろ", "うしろ"));
    let (_keep, session) = session(&terms);

    let off = terms_at(&session, "ふとうしろ", "う", 0, 4);
    let on = terms_at(&session, "ふとうしろ", "う", 2, 4);

    assert!(
        !off.contains(&"うしろ".to_string()),
        "without the rule the homophones use the whole limit: {off:?}"
    );
    assert_eq!(on.first().map(String::as_str), Some("うしろ"), "{on:?}");
}
