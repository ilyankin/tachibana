use crate::common;

use serde_json::json;
use tachibana::TermKey;
use tachibana::contract::{
    Article, ArticlesRequest, ContractError, ContractErrorCode, EntryRef, ExactLookupRequest,
    HostCatalog, HostEngine, HostSession, ImportJob, Tag, TagsRequest, TermMeta, TermMetaRequest,
};

/// The batch calls of a session by their old shapes: a request id and the payload.
trait Batches {
    fn term_meta_batch(
        &self,
        request_id: u64,
        keys: &[TermKey],
    ) -> Result<Vec<TermMeta>, ContractError>;
    fn tags_of(&self, request_id: u64, snapshot_id: &str) -> Result<Vec<Tag>, ContractError>;
    fn articles_of(
        &self,
        request_id: u64,
        entries: &[EntryRef],
    ) -> Result<Vec<Article>, ContractError>;
}

impl Batches for HostSession {
    fn term_meta_batch(
        &self,
        request_id: u64,
        keys: &[TermKey],
    ) -> Result<Vec<TermMeta>, ContractError> {
        self.term_meta(&TermMetaRequest::new(request_id, keys.to_vec()))
            .map(|response| response.items)
    }

    fn tags_of(&self, request_id: u64, snapshot_id: &str) -> Result<Vec<Tag>, ContractError> {
        self.tags(&TagsRequest::new(request_id, snapshot_id.to_owned()))
            .map(|response| response.tags)
    }

    fn articles_of(
        &self,
        request_id: u64,
        entries: &[EntryRef],
    ) -> Result<Vec<Article>, ContractError> {
        self.load_articles(&ArticlesRequest::new(request_id, entries.to_vec()))
            .map(|response| response.articles)
    }
}
use std::path::{Path, PathBuf};

fn install(root: &Path, zip: &Path) -> String {
    HostCatalog::open(root)
        .unwrap()
        .import(
            std::fs::File::open(zip).unwrap(),
            &tachibana::contract::ImportRequest::default(),
            &ImportJob::new(),
            |_| {},
        )
        .unwrap()
        .snapshot_id
}

fn session(root: &Path) -> HostSession {
    HostEngine::open(root, &tachibana::contract::HostEngineOptions::default())
        .unwrap()
        .session()
        .unwrap()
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
fn frequency_lookup_returns_value_and_display() {
    let dir = tempfile::tempdir().unwrap();
    let zip = dir.path().join("frequency.zip");
    common::term_meta_zip(
        &zip,
        "frequency",
        json!([["空", "freq", {"value": 42, "displayValue": "42 (test)"}]]),
    );
    install(dir.path(), &zip);
    let meta = session(dir.path())
        .term_meta_batch(1, &[key("空", "")])
        .unwrap();
    assert_eq!(meta.len(), 1);
    let frequency = &meta[0].frequencies[0];
    assert_eq!(
        (frequency.value, frequency.display.as_str()),
        (Some(42), "42 (test)")
    );
    assert_eq!(frequency.source.title, "frequency");
    assert!(meta[0].pitches.is_empty());
}

#[test]
fn row_with_reading_only_matches_that_reading() {
    let dir = tempfile::tempdir().unwrap();
    let zip = dir.path().join("frequency.zip");
    common::term_meta_zip(
        &zip,
        "frequency",
        json!([
            ["生", "freq", {"reading": "せい", "frequency": 14}],
            ["生", "freq", {"reading": "せい", "frequency": 28}],
            ["生", "freq", {"reading": "なま", "frequency": 63}]
        ]),
    );
    install(dir.path(), &zip);
    let meta = session(dir.path())
        .term_meta_batch(
            1,
            &[
                key("生", "せい"),
                key("生", "なま"),
                key("生", "しょう"),
                key("生", ""),
            ],
        )
        .unwrap();
    let values = |index: usize| -> Vec<Option<i64>> {
        meta[index].frequencies.iter().map(|f| f.value).collect()
    };
    assert_eq!(values(0), [Some(14), Some(28)]);
    assert_eq!(values(1), [Some(63)]);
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
    let zip = dir.path().join("pitch.zip");
    common::term_meta_zip(
        &zip,
        "pitch",
        json!([["青空", "pitch", {"reading": "あおぞら", "pitches": [{"position": 3}]}]]),
    );
    install(dir.path(), &zip);
    let meta = session(dir.path())
        .term_meta_batch(1, &[key("青空", "あおぞら")])
        .unwrap();
    let pitch = &meta[0].pitches[0];
    assert_eq!(pitch.reading, "あおぞら");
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
    let tags = session(dir.path()).tags_of(1, &snapshot).unwrap();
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
                .lookup_exact(&ExactLookupRequest::new(1, *term, 5))
                .unwrap()
                .hits[0]
                .entry
                .clone()
        })
        .collect();
    let batch = session.articles_of(2, &refs).unwrap();
    let terms: Vec<_> = batch.iter().map(|article| article.term.as_str()).collect();
    assert_eq!(terms, ["語2", "語0", "語4"]);
    assert!(session.articles_of(3, &[]).unwrap().is_empty());
}

#[test]
fn all_calls_on_an_empty_installation_return_empty_results() {
    let dir = tempfile::tempdir().unwrap();
    HostCatalog::open(dir.path()).unwrap();
    let session = session(dir.path());
    let meta = session.term_meta_batch(1, &[key("語", "ご")]).unwrap();
    assert!(meta[0].frequencies.is_empty() && meta[0].pitches.is_empty() && meta[0].ipa.is_empty());
    assert!(session.articles_of(2, &[]).unwrap().is_empty());
    let error = session
        .tags_of(3, "00000000-0000-4000-8000-000000000000")
        .unwrap_err();
    assert_eq!(error.code, ContractErrorCode::SnapshotUnavailable);
}

#[test]
fn dictionaries_without_metadata_and_tags_return_empty_results() {
    let dir = tempfile::tempdir().unwrap();
    install(dir.path(), &synthetic(dir.path(), "plain", &[]));
    let session = session(dir.path());
    let snapshot = session.dictionaries()[0].snapshot_id.clone();
    let meta = session.term_meta_batch(1, &[key("語0", "ご0")]).unwrap();
    assert!(meta[0].frequencies.is_empty() && meta[0].pitches.is_empty() && meta[0].ipa.is_empty());
    assert!(session.tags_of(2, &snapshot).unwrap().is_empty());
}

#[test]
fn reader_words_join_articles_metadata_and_tags_in_dictionary_order() {
    use tachibana::{
        CancellationToken,
        contract::{CoordinateUnit, ResolveRequest},
    };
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
    let installer = HostCatalog::open(&root).unwrap();
    let a = installer
        .import(
            std::fs::File::open(dictionary("A", "n x", "P")).unwrap(),
            &tachibana::contract::ImportRequest::default(),
            &ImportJob::new(),
            |_| {},
        )
        .unwrap();
    let b = installer
        .import(
            std::fs::File::open(dictionary("B", "n", "P")).unwrap(),
            &tachibana::contract::ImportRequest::default(),
            &ImportJob::new(),
            |_| {},
        )
        .unwrap();
    installer
        .import(
            std::fs::File::open(&frequency).unwrap(),
            &tachibana::contract::ImportRequest::default(),
            &ImportJob::new(),
            |_| {},
        )
        .unwrap();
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
        .lookup_words(
            &ResolveRequest::new(7, "白熊が", 0, CoordinateUnit::Utf8Bytes),
            &CancellationToken::default(),
        )
        .unwrap();
    assert_eq!(response.request_id, 7);
    let word = &response.words[0];
    assert_eq!(
        (word.term.as_str(), word.reading.as_str()),
        ("白熊", "しろくま")
    );
    assert_eq!(response.decision.highlight, Some(word.span));
    let titles: Vec<&str> = word
        .sections
        .iter()
        .map(|section| section.title.as_str())
        .collect();
    assert_eq!(titles, ["B", "A"]);
    assert_eq!(word.sections[0].dictionary_id, b.dictionary_id);
    assert_eq!(word.sections[1].snapshot_id, a.snapshot_id);
    assert_eq!(word.sections[1].articles[0].definition_tags, ["n", "x"]);
    let tags: Vec<(&str, &str)> = word.sections[1]
        .tags
        .iter()
        .map(|tag| (tag.name.as_str(), tag.category.as_str()))
        .collect();
    assert_eq!(tags, [("n", "partOfSpeech"), ("x", "")]);
    let term_tags: Vec<&str> = word
        .term_tags
        .iter()
        .map(|tag| tag.notes.as_str())
        .collect();
    assert_eq!(term_tags, ["common word"]);
    let ranks: Vec<Option<i64>> = word.meta.frequencies.iter().map(|f| f.value).collect();
    assert_eq!(ranks, [Some(900)]);
}

#[test]
fn reader_words_fold_the_entries_of_one_dictionary_into_one_section() {
    use tachibana::{
        CancellationToken,
        contract::{CoordinateUnit, ResolveRequest},
    };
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
        .lookup_words(
            &ResolveRequest::new(1, "橋", 0, CoordinateUnit::Utf16CodeUnits),
            &CancellationToken::default(),
        )
        .unwrap();
    let word = &response.words[0];
    assert_eq!(word.hits.len(), 2);
    assert_eq!(word.sections.len(), 1);
    let mut glossaries: Vec<&tachibana::contract::GlossaryItem> = word.sections[0]
        .articles
        .iter()
        .map(|article| &article.glossary[0])
        .collect();
    glossaries.sort_by_key(|item| format!("{item:?}"));
    assert_eq!(
        glossaries,
        [
            &tachibana::contract::GlossaryItem::Text {
                text: "мост".into()
            },
            &tachibana::contract::GlossaryItem::Text {
                text: "переправа".into()
            },
        ]
    );
}

#[test]
fn reader_words_interleave_multiple_dictionaries_and_prevent_starvation() {
    use tachibana::{
        CancellationToken,
        contract::{CoordinateUnit, ResolveRequest},
    };
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    let zip_a = dir.path().join("dict_a.zip");
    let zip_b = dir.path().join("dict_b.zip");

    // Dictionary A has 10 entries across various readings (similar to NYARS for 一日)
    let rows_a = json!([
        ["一日", "いちにち", null, "", 0, ["день первый"], 1, ""],
        ["一日", "いちにち", null, "", 0, ["день второй"], 2, ""],
        ["一日", "いちじつ", null, "", 0, ["один день 1"], 3, ""],
        ["一日", "いちじつ", null, "", 0, ["один день 2"], 4, ""],
        ["一日", "ついたち", null, "", 0, ["первое число 1"], 5, ""],
        ["一日", "ついたち", null, "", 0, ["первое число 2"], 6, ""],
        ["一日", "ひとひ", null, "", 0, ["день 1"], 7, ""],
        ["一日", "ひとひ", null, "", 0, ["день 2"], 8, ""],
        ["一日", "いっぴ", null, "", 0, ["первое число архив"], 9, ""],
        [
            "一日",
            "つきたち",
            null,
            "",
            0,
            ["первое число стар."],
            10,
            ""
        ]
    ]);
    common::write_zip(
        &zip_a,
        common::index("Dict A (High Homophones)"),
        &[("term_bank_1.json", serde_json::to_vec(&rows_a).unwrap())],
    );

    // Dictionary B has 1 primary entry for 一日 / いちにち (similar to Kolobok)
    let rows_b = json!([[
        "一日",
        "いちにち",
        null,
        "",
        200,
        ["сутки, целый день (Колобок)"],
        1,
        "★"
    ]]);
    common::write_zip(
        &zip_b,
        common::index("Dict B (Kolobok)"),
        &[("term_bank_1.json", serde_json::to_vec(&rows_b).unwrap())],
    );

    let installer = HostCatalog::open(&root).unwrap();
    installer
        .import(
            std::fs::File::open(&zip_a).unwrap(),
            &tachibana::contract::ImportRequest::default(),
            &ImportJob::new(),
            |_| {},
        )
        .unwrap();
    installer
        .import(
            std::fs::File::open(&zip_b).unwrap(),
            &tachibana::contract::ImportRequest::default(),
            &ImportJob::new(),
            |_| {},
        )
        .unwrap();

    let response = session(&root)
        .lookup_words(
            &ResolveRequest::new(
                1,
                "きょう一日なんぎしたけれど",
                3,
                CoordinateUnit::Utf16CodeUnits,
            ),
            &CancellationToken::default(),
        )
        .unwrap();

    // Find the word for (一日, いちにち)
    let word = response
        .words
        .iter()
        .find(|c| c.term == "一日" && c.reading == "いちにち")
        .expect("word for 一日 (いちにち) should exist");

    // Must have sections from BOTH dictionaries!
    let section_titles: Vec<&str> = word.sections.iter().map(|s| s.title.as_str()).collect();
    assert_eq!(
        section_titles,
        ["Dict A (High Homophones)", "Dict B (Kolobok)"],
        "Secondary dictionary (Dict B) should not be starved by Dict A's multiple rows/readings"
    );
}

#[test]
fn a_batch_with_repeated_terms_matches_one_request_per_key() {
    let dir = tempfile::tempdir().unwrap();
    for (name, rows) in [
        (
            "first",
            json!([
                ["生", "freq", {"reading": "せい", "frequency": 14}],
                ["生", "freq", {"reading": "なま", "frequency": 63}],
                ["空", "freq", 7]
            ]),
        ),
        (
            "second",
            json!([["生", "freq", 3], ["空", "freq", {"reading": "そら", "frequency": 5}]]),
        ),
    ] {
        let zip = dir.path().join(format!("{name}.zip"));
        common::term_meta_zip(&zip, name, rows);
        install(dir.path(), &zip);
    }
    let session = session(dir.path());
    let keys = [
        key("生", "せい"),
        key("空", "そら"),
        key("生", "なま"),
        key("無", ""),
        key("生", "せい"),
        key("空", "から"),
    ];
    let single: Vec<TermMeta> = keys
        .iter()
        .flat_map(|key| {
            session
                .term_meta_batch(1, std::slice::from_ref(key))
                .unwrap()
        })
        .collect();
    assert_eq!(session.term_meta_batch(2, &keys).unwrap(), single);
    assert_eq!(single[0].frequencies.len(), 2);
}
