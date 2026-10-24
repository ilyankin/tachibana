//! A tap on the first character of a word should list the words that start there before words that start earlier.
//! Without it a particle before the tapped word joins the word that follows: `ふとうしろ` gives `とうしろ`
//! before `うしろ`, and the twelve results of a phone are used up before the right word is reached.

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
        .map(|(id, &(term, reading))| json!([term, reading, "", "", 0, [format!("article: {term}")], id, ""]))
        .collect();
    let mut archive = ZipWriter::new(File::create(&path).unwrap());
    for (name, value) in [
        ("index.json", json!({"title": "test", "revision": "1", "format": 3})),
        ("term_bank_1.json", json!(rows)),
    ] {
        archive.start_file(name, SimpleFileOptions::default()).unwrap();
        archive.write_all(&serde_json::to_vec(&value).unwrap()).unwrap();
    }
    archive.finish().unwrap();
    Importer::new(root)
        .unwrap()
        .import_yomitan(&path, &ImportOptions::default())
        .unwrap();
}

fn terms_at(session: &mut LookupSession, text: &str, tap: &str, forward_span_chars: usize, limit: usize) -> Vec<String> {
    let mut options = JapaneseLookupOptions::default();
    options.forward_span_chars = forward_span_chars;
    options.limit = limit;
    let position = Utf8Offset::new(text, text.find(tap).unwrap()).unwrap();
    session
        .lookup_japanese_at(text, position, &options)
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
fn a_word_that_starts_at_the_tap_comes_before_a_word_that_started_earlier() {
    let (_keep, mut session) = session(&[("とうしろ", "とうしろ"), ("ふとう", "ふとう"), ("うしろ", "うしろ")]);

    let before = terms_at(&mut session, "ふとうしろ", "う", 0, 12);
    let after = terms_at(&mut session, "ふとうしろ", "う", 2, 12);

    assert_eq!(before.first().map(String::as_str), Some("とうしろ"), "the longest span wins when the rule is off");
    assert_eq!(after.first().map(String::as_str), Some("うしろ"));
    assert!(after.contains(&"とうしろ".to_string()), "earlier words stay in the list: {after:?}");
}

#[test]
fn a_one_character_word_at_the_tap_does_not_push_the_compound_down() {
    let (_keep, mut session) = session(&[("白熊", "しろくま"), ("熊", "くま")]);

    let hits = terms_at(&mut session, "白熊", "熊", 2, 12);

    assert_eq!(hits, vec!["白熊", "熊"], "a tap in the middle of a compound still shows the compound first");
}

#[test]
fn the_result_limit_is_spent_on_words_that_start_at_the_tap_first() {
    let homophones: Vec<(String, String)> = (0..8).map(|i| (format!("不当{i}"), "ふとう".to_string())).collect();
    let mut terms: Vec<(&str, &str)> = homophones.iter().map(|(t, r)| (t.as_str(), r.as_str())).collect();
    terms.push(("うしろ", "うしろ"));
    let (_keep, mut session) = session(&terms);

    let off = terms_at(&mut session, "ふとうしろ", "う", 0, 4);
    let on = terms_at(&mut session, "ふとうしろ", "う", 2, 4);

    assert!(!off.contains(&"うしろ".to_string()), "without the rule the homophones use the whole limit: {off:?}");
    assert_eq!(on.first().map(String::as_str), Some("うしろ"), "{on:?}");
}
