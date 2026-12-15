use crate::{common, particle_homophones::Fixed};
use serde_json::{Value, json};
use std::sync::Arc;
use tachibana::{
    Catalog, Engine, ImportOptions,
    eval::{
        parse_dataset_jsonl,
        words::{Options, evaluate},
    },
};

fn install(root: &std::path::Path, title: &str, rows: Value) -> Value {
    let archive = root.join(format!("{title}.zip"));
    common::write_zip(
        &archive,
        common::index(title),
        &[
            ("term_bank_1.json", serde_json::to_vec(&rows).unwrap()),
            (
                "tag_bank_1.json",
                serde_json::to_vec(&json!([
                    ["n", "partOfSpeech", 0, "noun", 0],
                    ["aux-v", "partOfSpeech", 0, "auxiliary", 0]
                ]))
                .unwrap(),
            ),
        ],
    );
    let info = Catalog::open(root.join("store"))
        .unwrap()
        .import_file(archive, &ImportOptions::default())
        .unwrap();
    json!({"title":info.title,"revision":info.revision,"source_sha256":info.source_sha256})
}

fn case(snapshot: &Value, id: &str, text: &str, position: usize) -> Value {
    json!({"id":id, "domain":"negative", "document_id":id, "split":"held_out",
        "source_text":text,"position":position,"offset_unit":"utf8_bytes",
        "accepted_spans":[], "accepted_lemmas":[], "accepted_readings":[], "accepted_entries":[],
        "dictionary_snapshot":snapshot,"phenomena":["particle"],"annotation_status":"verified",
        "reviewer":"test","source_ref":"test","usage_terms":"CC0"})
}

fn dataset(rows: &[Value]) -> tachibana::eval::EvalDataset {
    parse_dataset_jsonl(
        &rows
            .iter()
            .map(Value::to_string)
            .collect::<Vec<_>>()
            .join("\n"),
        "cards",
    )
    .unwrap()
}

#[test]
fn lemma_recovery_and_token_only_answers_are_scored_after_word_filtering() {
    let dir = tempfile::tempdir().unwrap();
    let snapshot = install(
        dir.path(),
        "reader",
        json!([
            ["増す", "ます", "", "v5", 0, ["increase"], 1, ""],
            ["まし", "まし", "", "", 0, ["request"], 2, ""],
            ["ます", "ます", "n", "", 0, ["fish"], 3, ""],
            ["ます", "ます", "aux-v", "", 0, ["polite"], 4, ""],
            ["蛾", "が", "", "", 0, ["moth"], 5, ""]
        ]),
    );
    let mut polite = case(&snapshot, "polite", "来ました", 3);
    polite["domain"] = json!("prose");
    polite["accepted_spans"] = json!([[3, 9]]);
    polite["accepted_entries"] = json!([{"bank":1,"row":4,"term":"ます","reading":"ます"}]);
    polite["reader_labels"] = json!({"sense_annotated":true,"position_span":[3,9]});
    let empty = case(&snapshot, "empty", "時間がある", 6);
    let mut forbidden = empty.clone();
    forbidden["id"] = json!("moth");
    forbidden["forbidden_lemmas"] = json!(["蛾"]);
    let mut skipped = empty.clone();
    skipped["id"] = json!("skip");
    skipped["annotation_status"] = json!("pending");
    let data = dataset(&[polite, empty, forbidden, skipped]);
    let engine = Engine::open(dir.path().join("store"))
        .unwrap()
        .with_context_analyzer(Arc::new(Fixed));
    let mut options = Options::default();
    options.without_particle_filter = true;
    options.check_utf16 = true;
    let report = evaluate(&engine, &data, &options).unwrap();
    assert_eq!(report.excluded_ids, ["skip"]);
    let current = &report.variants["reader_contextual"];
    let recovered = &current.cases[0].positions[0];
    assert_eq!(recovered.word_rank, None);
    assert_eq!(recovered.first_loaded_word(), Some("ます"));
    assert_ne!(
        recovered.first_word.as_deref(),
        recovered.first_loaded_word()
    );
    assert_eq!(current.overall.start_top_1.total, 1);
    assert_eq!(current.overall.interior_top_1.total, 1);
    assert_eq!(current.overall.labeled_top_1.total, 2);
    assert_eq!(recovered.resolved_rank, Some(1));
    assert_eq!(recovered.resolved_rank, recovered.shown_rank);
    assert!(!recovered.hit_found);
    let metrics = &current.overall;
    assert_eq!(metrics.shown_top_1.count, 1);
    assert_eq!(metrics.sense_top_1.count, 1);
    assert_eq!(metrics.recovered.count, 1);
    assert_eq!(metrics.token_only.count, 2);
    assert_eq!(metrics.replay_divergences, 0);
    assert_eq!(metrics.correct_empty.count, 1);
    assert_eq!(metrics.correct_empty.total, 1);
    assert_eq!(metrics.false_positive.total, 2);
    assert_eq!(metrics.false_positive.count, 0);
    let tap = &current.cases[1].positions[0];
    assert!(tap.shown.is_empty());
    assert_eq!(tap.token.as_ref().unwrap().lemma, "が");
    assert_eq!(tap.highlight.unwrap().utf16.start, 2);
    let off = &report.variants["reader_contextual_without_particle_filter"].overall;
    assert_eq!(off.false_positive.count, 2);
    assert_eq!(off.shown_top_1.count, 0);
    assert_eq!(off.sense_top_1.count, 0);
}

#[test]
fn a_grouped_word_can_contain_the_answer_but_lead_with_another_sense() {
    let dir = tempfile::tempdir().unwrap();
    let snapshot = install(
        dir.path(),
        "senses",
        json!([
            ["ます", "ます", "", "", 10, ["fish"], 1, ""],
            ["ます", "ます", "", "", 0, ["polite"], 2, ""]
        ]),
    );
    let mut row = case(&snapshot, "sense", "ます", 0);
    row["domain"] = json!("prose");
    row["accepted_spans"] = json!([[0, 6]]);
    row["accepted_entries"] = json!([{"bank":1,"row":2,"term":"ます","reading":"ます"}]);
    row["reader_labels"] = json!({"sense_annotated":true,"preferred_spellings":["ます"]});
    let mut gap = row.clone();
    gap["id"] = json!("gap");
    gap["accepted_entries"] = json!([]);
    gap["reader_labels"] = json!({});
    let engine = Engine::open(dir.path().join("store")).unwrap();
    let result = evaluate(&engine, &dataset(&[row, gap]), &Options::default()).unwrap();
    let metrics = &result.variants["reader_extended"].overall;
    assert_eq!(metrics.shown_top_1.count, 1);
    assert_eq!(metrics.shown_top_1.total, 1);
    assert_eq!(metrics.spelling_top_1.count, 1);
    assert_eq!(metrics.sense_top_1.count, 0);
    assert_eq!(metrics.sense_top_1.total, 1);
    assert_eq!(metrics.repeated_article_top_1.count, 0);
    assert_eq!(metrics.coverage_gaps, 1);
    assert_eq!(metrics.incorrect_empty.total, 1);
}

#[test]
fn a_matching_bank_and_row_in_another_dictionary_cannot_earn_credit() {
    let dir = tempfile::tempdir().unwrap();
    let rows = json!([["猫", "ねこ", "", "", 0, ["cat"], 1, ""]]);
    install(dir.path(), "first", rows.clone());
    let snapshot = install(dir.path(), "second", rows);
    let mut row = case(&snapshot, "cat", "猫", 0);
    row["domain"] = json!("prose");
    row["accepted_spans"] = json!([[0, 3]]);
    row["accepted_entries"] = json!([{"bank":1,"row":1,"term":"猫","reading":"ねこ"}]);
    let engine = Engine::open(dir.path().join("store")).unwrap();
    let mut options = Options::default();
    options.limit = 1;
    options.word_hits = Some(0);
    let mut data = dataset(&[row]);
    let result = evaluate(&engine, &data, &options).unwrap();
    assert_eq!(
        result.variants["reader_extended"].overall.shown_top_1.count,
        0
    );
    let full = evaluate(&engine, &data, &Options::default()).unwrap();
    assert_eq!(
        full.variants["reader_extended"].overall.shown_top_1.count,
        1
    );
    data.cases[0].dictionary_snapshot.revision = "unknown".into();
    assert!(evaluate(&engine, &data, &options).is_err());
}

#[test]
fn grouping_hides_a_shorter_valid_span_without_losing_the_article() {
    let dir = tempfile::tempdir().unwrap();
    let snapshot = install(
        dir.path(),
        "grouped",
        json!([["食べる", "たべる", "", "v1", 0, ["eat"], 1, ""]]),
    );
    let mut row = case(&snapshot, "stem", "食べている", 0);
    row["domain"] = json!("prose");
    row["accepted_entries"] = json!([{"bank":1,"row":1,"term":"食べる","reading":"たべる"}]);
    row["accepted_spans"] = json!([[0, 9]]);
    let engine = Engine::open(dir.path().join("store")).unwrap();
    let result = evaluate(&engine, &dataset(&[row]), &Options::default()).unwrap();
    let extended = &result.variants["reader_extended"];
    let metrics = &extended.overall;
    assert_eq!(metrics.hit_recall.count, 1);
    assert_eq!(metrics.grouped_span_miss.count, 1);
    assert_eq!(metrics.repeated_article_top_1.count, 0);
    assert_eq!(extended.cases[0].positions[0].resolved_rank, None);
    assert_eq!(extended.cases[0].positions[0].shown[0].articles.len(), 1);
    assert_eq!(metrics.word_recall.count, 0);
    assert_eq!(metrics.article_top_1.count, 1);
    assert_eq!(metrics.shown_top_1.count, 0);
}

#[test]
fn filtering_a_labeled_homophone_registers_a_loss_and_an_unexpected_empty() {
    // A deliberately conflicting label checks the evaluator even when the reader is right to drop 蛾.
    let dir = tempfile::tempdir().unwrap();
    let snapshot = install(
        dir.path(),
        "target",
        json!([["蛾", "が", "", "", 0, ["moth"], 1, ""]]),
    );
    let mut row = case(&snapshot, "moth", "時間がある", 6);
    row["domain"] = json!("prose");
    row["accepted_entries"] = json!([{"bank":1,"row":1,"term":"蛾","reading":"が"}]);
    row["accepted_spans"] = json!([[6, 9]]);
    let engine = Engine::open(dir.path().join("store"))
        .unwrap()
        .with_context_analyzer(Arc::new(Fixed));
    let result = evaluate(&engine, &dataset(&[row]), &Options::default()).unwrap();
    let metrics = &result.variants["reader_contextual"].overall;
    assert_eq!(metrics.lost.count, 1);
    assert_eq!(metrics.incorrect_empty.count, 1);
    assert_eq!(metrics.shown_span.count, 0);
    assert_eq!(metrics.highlight_span.count, 1);
    assert_eq!(result.comparisons[0].shown_top_1.regressed, ["moth"]);
}

#[test]
fn a_forbidden_alternative_is_visible_even_when_the_right_particle_leads() {
    let dir = tempfile::tempdir().unwrap();
    let snapshot = install(
        dir.path(),
        "topic",
        json!([
            ["はい", "はい", "", "", 0, ["yes"], 1, ""],
            ["は", "は", "", "", 0, ["topic"], 2, ""]
        ]),
    );
    let mut row = case(&snapshot, "topic", "トムはいつも", 6);
    row["domain"] = json!("prose");
    row["accepted_entries"] = json!([{"bank":1,"row":2,"term":"は","reading":"は"}]);
    row["accepted_spans"] = json!([[6, 9]]);
    row["forbidden_lemmas"] = json!(["はい"]);
    let engine = Engine::open(dir.path().join("store"))
        .unwrap()
        .with_context_analyzer(Arc::new(Fixed));
    let result = evaluate(&engine, &dataset(&[row]), &Options::default()).unwrap();
    let metrics = &result.variants["reader_contextual"].overall;
    assert_eq!(metrics.shown_top_1.count, 1);
    assert_eq!(metrics.forbidden_hit.count, 1);
    assert_eq!(metrics.false_positive.total, 0);
}

#[test]
fn reader_contrasts_are_tuning_only_and_keep_both_sides_of_homophones() {
    for data in [
        include_str!("fixtures/eval/reader-contrast-kolobok.jsonl"),
        include_str!("fixtures/eval/reader-contrast-nyars.jsonl"),
    ] {
        let data = parse_dataset_jsonl(data, "contrasts").unwrap();
        assert!(
            data.cases
                .iter()
                .all(|c| c.split == tachibana::eval::DatasetSplit::Tuning)
        );
        for (first, other) in [
            ("rain", "candy"),
            ("bridge", "chopsticks"),
            ("grapes", "martial-arts"),
        ] {
            let get = |id: &str| data.cases.iter().find(|c| c.id == id).unwrap();
            let (a, b) = (get(first), get(other));
            assert!(a.reader_labels.sense_annotated && b.reader_labels.sense_annotated);
            assert_eq!(a.accepted_readings, b.accepted_readings);
            assert!(
                a.accepted_entries
                    .iter()
                    .all(|e| !b.accepted_entries.contains(e))
            );
        }
    }
}

#[test]
fn divergent_replay_never_supplies_a_word_rank_for_the_timed_answer() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tachibana::{AnalyzedToken, ContextAnalyzer, Error, Utf8Span};

    #[derive(Debug)]
    struct Transient {
        calls: AtomicUsize,
        fail_on: usize,
    }
    impl ContextAnalyzer for Transient {
        fn analyze(&self, text: &str) -> Result<Vec<AnalyzedToken>, Error> {
            if self.calls.fetch_add(1, Ordering::Relaxed) == self.fail_on {
                return Err(Error::ContextAnalysis("offline".into()));
            }
            Ok(vec![
                AnalyzedToken::new(text, Utf8Span::new(text, 0..text.len())?)
                    .with_pos(vec!["名詞".into()]),
            ])
        }
    }

    let dir = tempfile::tempdir().unwrap();
    let snapshot = install(
        dir.path(),
        "retry",
        json!([["猫", "ねこ", "", "", 0, ["cat"], 1, ""]]),
    );
    let mut row = case(&snapshot, "cat", "猫", 0);
    row["domain"] = json!("prose");
    row["accepted_entries"] = json!([{"bank":1,"row":1,"term":"猫","reading":"ねこ"}]);
    row["accepted_spans"] = json!([[0, 3]]);
    let data = dataset(&[row]);
    // Call 0 is the timed v2 lookup; call 1 is the separate untimed native replay.
    for fail_on in [0, 1] {
        let engine = Engine::open(dir.path().join("store"))
            .unwrap()
            .with_context_analyzer(Arc::new(Transient {
                calls: AtomicUsize::new(0),
                fail_on,
            }));
        let report = evaluate(&engine, &data, &Options::default()).unwrap();
        let variant = &report.variants["reader_contextual"];
        let tap = &variant.cases[0].positions[0];
        assert!(tap.replay_diverged);
        assert_eq!(variant.overall.replay_divergences, 1);
        assert_eq!(tap.shown_rank, Some(1));
        assert_eq!(tap.resolved_rank, Some(1));
        assert_eq!(tap.word_rank, None);
        assert_eq!(variant.overall.shown_recall.count, 1);
        assert_eq!(variant.overall.word_recall.total, 0);
        assert_eq!(variant.overall.hit_recall.total, 0);
        assert_eq!(variant.overall.recovered.total, 0);
        assert_eq!(
            tap.context_status,
            Some(if fail_on == 0 {
                tachibana::ContextStatus::Failed
            } else {
                tachibana::ContextStatus::Applied
            })
        );
        assert_eq!(tap.token.is_none(), fail_on == 0);
    }
}

#[test]
fn old_reports_compare_only_host_results_and_new_reports_check_native_inputs() {
    use tachibana::eval::words::Report;
    let dir = tempfile::tempdir().unwrap();
    let snapshot = install(
        dir.path(),
        "baseline",
        json!([["猫", "ねこ", "", "", 0, ["cat"], 1, ""]]),
    );
    let engine = Engine::open(dir.path().join("store")).unwrap();
    let mut report = evaluate(
        &engine,
        &dataset(&[case(&snapshot, "empty", "犬", 0)]),
        &Options::default(),
    )
    .unwrap();
    let now = serde_json::to_value(&report).unwrap();
    assert_eq!(now["schema"], "reader-words-v1");
    assert_eq!(now["measured_call"], "HostSession::lookup_words");
    assert!(now.get("native_v2").is_none());
    // Legacy reader-cards-v2 migration report compares against its native_v2 section.
    let mut task10 = now.clone();
    task10["schema"] = json!("reader-cards-v2");
    task10.as_object_mut().unwrap().remove("measured_call");
    task10["native_v2"] = json!({
        "measured_call": "HostSession::lookup_words",
        "variants": now["variants"],
        "comparisons": [],
        "versus_host": [],
        "previous": [],
    });
    report
        .compare_with(&serde_json::from_value(task10).unwrap())
        .unwrap();
    assert!(!report.previous.is_empty());
    // Legacy reader-cards-v1 report (no schema field) compares against top-level variants.
    let mut legacy = now.clone();
    legacy.as_object_mut().unwrap().remove("schema");
    legacy.as_object_mut().unwrap().remove("measured_call");
    let old_tap = legacy["variants"]["reader_extended"]["cases"][0]["positions"][0]
        .as_object_mut()
        .unwrap();
    for key in ["resolved_rank", "replay_diverged", "lemma_hits_exhausted"] {
        old_tap.remove(key);
    }
    let old: Report = serde_json::from_value(legacy).unwrap();
    report.compare_with(&old).unwrap();
    assert!(!report.previous.is_empty());
    report
        .compare_with(&serde_json::from_value(now.clone()).unwrap())
        .unwrap();
    assert!(!report.previous.is_empty());
    for (path, value) in [
        ("/variants/reader_extended/reader_options/limit", json!(7)),
        (
            "/variants/reader_extended/cases/0/positions/0/position/utf16",
            json!(1),
        ),
        (
            "/variants/reader_extended/cases/0/positions/0/resolved_rank",
            json!(2),
        ),
        ("/options/limit", json!(7)),
    ] {
        let mut changed = now.clone();
        *changed.pointer_mut(path).unwrap() = value;
        assert!(
            report
                .compare_with(&serde_json::from_value(changed).unwrap())
                .is_err(),
            "{path}"
        );
    }
    let mut mismatched = now.clone();
    mismatched["native_v2"] = json!({
        "variants": now["variants"],
        "comparisons": [],
        "versus_host": [],
        "previous": [],
    });
    assert!(
        report
            .compare_with(&serde_json::from_value(mismatched).unwrap())
            .is_err()
    );
    let mut future = now;
    future["schema"] = json!("reader-cards-v777");
    assert!(serde_json::from_value::<Report>(future).is_err());
}

/// Rename object keys recursively, as an older writer would have emitted them.
fn with_earlier_names(value: &mut Value) {
    const PAIRS: [(&str, &str); 9] = [
        ("shown_top_1", "card_top_1"),
        ("shown_top_3", "card_top_3"),
        ("shown_recall", "card_recall"),
        ("shown_span", "card_span"),
        ("shown_rank", "card_rank"),
        ("all_positions_top_1", "all_taps_top_1"),
        ("shown", "cards"),
        ("positions", "taps"),
        ("position_span", "tap_span"),
    ];
    match value {
        Value::Object(map) => {
            for (new, old) in PAIRS {
                if let Some(inner) = map.remove(new) {
                    map.insert(old.to_owned(), inner);
                }
            }
            map.values_mut().for_each(with_earlier_names);
        }
        Value::Array(items) => items.iter_mut().for_each(with_earlier_names),
        _ => {}
    }
}

#[test]
fn earlier_field_names_still_load() {
    let dir = tempfile::tempdir().unwrap();
    let snapshot = install(
        dir.path(),
        "earlier",
        json!([["猫", "ねこ", "", "", 0, ["cat"], 1, ""]]),
    );
    let mut row = case(&snapshot, "cat", "猫", 0);
    row["domain"] = json!("prose");
    row["accepted_spans"] = json!([[0, 3]]);
    row["accepted_entries"] = json!([{"bank":1,"row":1,"term":"猫","reading":"ねこ"}]);
    row["card_labels"] = json!({"tap_span":[0, 3]});
    let data = dataset(&[row]);
    assert_eq!(data.cases[0].reader_labels.position_span, Some([0, 3]));

    let engine = Engine::open(dir.path().join("store")).unwrap();
    let mut report = evaluate(&engine, &data, &Options::default()).unwrap();
    let mut earlier = serde_json::to_value(&report).unwrap();
    earlier["schema"] = json!("reader-cards-v3");
    with_earlier_names(&mut earlier);
    let text = earlier.to_string();
    assert!(
        text.contains("\"card_top_1\"")
            && text.contains("\"taps\"")
            && !text.contains("\"positions\"")
    );
    let old: tachibana::eval::words::Report = serde_json::from_str(&text).unwrap();
    assert_eq!(old.variants["reader_extended"].cases[0].positions.len(), 1);
    report.compare_with(&old).unwrap();
    assert!(!report.previous.is_empty());
}
