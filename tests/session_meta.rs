use crate::common;

use jp_dictionary::contract::{
    ContractErrorCode, ExactLookupRequest, HostEngine, HostInstaller, HostSession, ImportJob,
    TermKey,
};
use serde_json::json;
use std::path::{Path, PathBuf};

fn collection(path: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(path)
}

fn install(root: &Path, zip: &Path) -> String {
    HostInstaller::open(root)
        .unwrap()
        .import(zip, &ImportJob::new())
        .unwrap()
        .snapshot_id
}

fn session(root: &Path) -> HostSession {
    HostEngine::open(root).unwrap().session().unwrap()
}

fn key(term: &str, reading: &str) -> TermKey {
    TermKey {
        term: term.into(),
        reading: reading.into(),
    }
}

fn synthetic(dir: &Path, name: &str, extra: &[(&str, Vec<u8>)]) -> PathBuf {
    let zip = dir.join(format!("{name}.zip"));
    let mut files = vec![(
        "term_bank_1.json",
        serde_json::to_vec(&common::term_rows(5)).unwrap(),
    )];
    files.extend(extra.iter().map(|(n, b)| (*n, b.clone())));
    common::write_zip(&zip, common::index(name), &files);
    zip
}

#[test]
fn frequency_lookup_returns_value_and_display_for_no() {
    let dir = tempfile::tempdir().unwrap();
    install(dir.path(), &collection("jiten_freq_global.zip"));
    let meta = session(dir.path())
        .term_meta_batch(1, &[key("の", "")])
        .unwrap();
    assert_eq!(meta.len(), 1);
    let frequency = &meta[0].frequencies[0];
    assert_eq!(
        (frequency.value, frequency.display.as_str()),
        (Some(1), "1㋕")
    );
    assert_eq!(frequency.dictionary_title, "Jiten");
    assert!(meta[0].pitches.is_empty());
}

#[test]
fn row_with_reading_only_matches_that_reading() {
    // Jiten lists three rows for 乃: two with reading の (1㋕ and 26439) and one with いまし (75267).
    let dir = tempfile::tempdir().unwrap();
    install(dir.path(), &collection("jiten_freq_global.zip"));
    let meta = session(dir.path())
        .term_meta_batch(
            1,
            &[
                key("乃", "の"),
                key("乃", "いまし"),
                key("乃", "ひ"),
                key("乃", ""),
            ],
        )
        .unwrap();
    let values = |index: usize| -> Vec<Option<i64>> {
        meta[index].frequencies.iter().map(|f| f.value).collect()
    };
    assert_eq!(values(0), [Some(1), Some(26_439)]);
    assert_eq!(values(1), [Some(75_267)]);
    assert!(values(2).is_empty());
    assert!(values(3).is_empty());
}

#[test]
fn katakana_reading_matches_hiragana_key() {
    let dir = tempfile::tempdir().unwrap();
    let rows = serde_json::to_vec(&json!([["見る", "freq", {"reading": "ミル", "frequency": 3}]]))
        .unwrap();
    install(
        dir.path(),
        &synthetic(dir.path(), "kana", &[("term_meta_bank_1.json", rows)]),
    );
    let meta = session(dir.path())
        .term_meta_batch(1, &[key("見る", "みる")])
        .unwrap();
    assert_eq!(meta[0].frequencies[0].value, Some(3));
}

#[test]
fn pitch_lookup_returns_downstep_three() {
    let dir = tempfile::tempdir().unwrap();
    install(
        dir.path(),
        &collection(
            "08-app-references/reader-stack-research-2026-10-23/dictionaries/kanjium_pitch_accents.zip",
        ),
    );
    let meta = session(dir.path())
        .term_meta_batch(1, &[key("α化", "アルファか")])
        .unwrap();
    let pitch = &meta[0].pitches[0];
    assert_eq!(pitch.reading, "アルファか");
    assert_eq!(pitch.accents[0].downstep, Some(3));
    assert_eq!(pitch.accents[0].pattern, None);
}

#[test]
fn tags_return_category_and_notes() {
    let dir = tempfile::tempdir().unwrap();
    let bank = serde_json::to_vec(&json!([["n", "partOfSpeech", 0, "noun", 0]])).unwrap();
    let snapshot = install(
        dir.path(),
        &synthetic(dir.path(), "tagged", &[("tag_bank_1.json", bank)]),
    );
    let tags = session(dir.path()).tags(1, &snapshot).unwrap();
    assert_eq!(tags.len(), 1);
    assert_eq!(
        (
            tags[0].name.as_str(),
            tags[0].category.as_str(),
            tags[0].notes.as_str()
        ),
        ("n", "partOfSpeech", "noun")
    );
}

#[test]
fn articles_batch_matches_single_loads_and_keeps_order() {
    let dir = tempfile::tempdir().unwrap();
    install(dir.path(), &synthetic(dir.path(), "plain", &[]));
    let session = session(dir.path());
    let refs: Vec<_> = ["語2", "語0", "語4"]
        .iter()
        .map(|term| {
            session
                .lookup_exact(&ExactLookupRequest {
                    request_id: 1,
                    query: (*term).into(),
                    limit: 5,
                })
                .unwrap()
                .hits[0]
                .entry
                .clone()
        })
        .collect();
    let batch = session.articles(2, &refs).unwrap();
    let terms: Vec<_> = batch.iter().map(|article| article.term.as_str()).collect();
    assert_eq!(terms, ["語2", "語0", "語4"]);
    assert!(session.articles(3, &[]).unwrap().is_empty());
}

#[test]
fn all_calls_on_an_empty_installation_return_empty_results() {
    let dir = tempfile::tempdir().unwrap();
    HostInstaller::open(dir.path()).unwrap();
    let session = session(dir.path());
    let meta = session.term_meta_batch(1, &[key("語", "ご")]).unwrap();
    assert!(meta[0].frequencies.is_empty() && meta[0].pitches.is_empty() && meta[0].ipa.is_empty());
    assert!(session.articles(2, &[]).unwrap().is_empty());
    let error = session
        .tags(3, "00000000-0000-4000-8000-000000000000")
        .unwrap_err();
    assert_eq!(error.code, ContractErrorCode::SnapshotUnavailable);
}

#[test]
fn snapshots_written_before_wave_one_have_no_metadata_and_no_tags() {
    let root = collection("jp-dictionary/data/kolobok");
    let session = session(&root);
    let snapshot = session.dictionaries()[0].snapshot_id.clone();
    let meta = session.term_meta_batch(1, &[key("見る", "みる")]).unwrap();
    assert!(meta[0].frequencies.is_empty() && meta[0].pitches.is_empty());
    assert!(session.tags(2, &snapshot).unwrap().is_empty());
}

#[test]
fn reader_cards_join_articles_metadata_and_tags_in_dictionary_order() {
    use jp_dictionary::contract::{CoordinateUnit, ReaderLookupRequest};
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    let dictionary = |name: &str, definition_tags: &str, term_tags: &str| {
        let zip = dir.path().join(format!("{name}.zip"));
        let rows = json!([[
            "白熊",
            "しろくま",
            definition_tags,
            "",
            0,
            [format!("{name}: белый медведь")],
            1,
            term_tags
        ]]);
        let tags = json!([
            ["n", "partOfSpeech", 0, "noun", 0],
            ["P", "popular", -5, "common word", 10]
        ]);
        common::write_zip(
            &zip,
            common::index(name),
            &[
                ("term_bank_1.json", serde_json::to_vec(&rows).unwrap()),
                ("tag_bank_1.json", serde_json::to_vec(&tags).unwrap()),
            ],
        );
        zip
    };
    let frequency = dir.path().join("freq.zip");
    let ranks = json!([["白熊", "freq", 900], ["白熊", "freq", 900]]);
    common::write_zip(
        &frequency,
        common::index("freq"),
        &[("term_meta_bank_1.json", serde_json::to_vec(&ranks).unwrap())],
    );
    let installer = HostInstaller::open(&root).unwrap();
    let a = installer
        .import(&dictionary("A", "n x", "P"), &ImportJob::new())
        .unwrap();
    let b = installer
        .import(&dictionary("B", "n", "P"), &ImportJob::new())
        .unwrap();
    installer.import(&frequency, &ImportJob::new()).unwrap();
    let order: Vec<String> = installer
        .list()
        .unwrap()
        .into_iter()
        .map(|d| d.dictionary_id)
        .collect();
    installer
        .set_order(&[order[1].clone(), order[0].clone(), order[2].clone()])
        .unwrap();

    let response = session(&root)
        .lookup_reader_cards(&ReaderLookupRequest {
            request_id: 7,
            text: "白熊が".into(),
            position: 0,
            unit: CoordinateUnit::Utf8Bytes,
            ruby: Vec::new(),
        })
        .unwrap();
    assert_eq!(response.request_id, 7);
    let card = &response.cards[0];
    assert_eq!(
        (card.word.term.as_str(), card.word.reading.as_str()),
        ("白熊", "しろくま")
    );
    assert_eq!(response.highlight, Some(card.word.span));
    let titles: Vec<&str> = card
        .sections
        .iter()
        .map(|section| section.title.as_str())
        .collect();
    assert_eq!(titles, ["B", "A"]);
    assert_eq!(card.sections[0].dictionary_id, b.dictionary_id);
    assert_eq!(card.sections[1].snapshot_id, a.snapshot_id);
    let tags: Vec<(&str, &str)> = card.sections[1].articles[0]
        .definition_tags
        .iter()
        .map(|tag| (tag.name.as_str(), tag.category.as_str()))
        .collect();
    assert_eq!(tags, [("n", "partOfSpeech"), ("x", "")]);
    let term_tags: Vec<&str> = card
        .term_tags
        .iter()
        .map(|tag| tag.notes.as_str())
        .collect();
    assert_eq!(term_tags, ["common word"]);
    let ranks: Vec<Option<i64>> = card.meta.frequencies.iter().map(|f| f.value).collect();
    assert_eq!(ranks, [Some(900)]);
}

#[test]
fn reader_cards_fold_the_entries_of_one_dictionary_into_one_section() {
    use jp_dictionary::contract::{CoordinateUnit, ReaderLookupRequest};
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    let zip = dir.path().join("a.zip");
    let rows = json!([
        ["橋", "はし", null, "", 0, ["мост"], 1, ""],
        ["橋", "はし", null, "", 0, ["переправа"], 2, ""]
    ]);
    common::write_zip(
        &zip,
        common::index("a"),
        &[("term_bank_1.json", serde_json::to_vec(&rows).unwrap())],
    );
    install(&root, &zip);
    let response = session(&root)
        .lookup_reader_cards(&ReaderLookupRequest {
            request_id: 1,
            text: "橋".into(),
            position: 0,
            unit: CoordinateUnit::Utf16CodeUnits,
            ruby: Vec::new(),
        })
        .unwrap();
    let card = &response.cards[0];
    assert_eq!(card.word.hits.len(), 2);
    assert_eq!(card.sections.len(), 1);
    let mut glossaries: Vec<&jp_dictionary::contract::ContractGlossaryItem> = card.sections[0]
        .articles
        .iter()
        .map(|article| &article.article.glossary[0])
        .collect();
    glossaries.sort_by_key(|item| format!("{item:?}"));
    assert_eq!(
        glossaries,
        [
            &jp_dictionary::contract::ContractGlossaryItem::Text {
                text: "мост".into()
            },
            &jp_dictionary::contract::ContractGlossaryItem::Text {
                text: "переправа".into()
            },
        ]
    );
}
