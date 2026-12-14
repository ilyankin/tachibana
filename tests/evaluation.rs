use serde_json::{Value, json};
use std::assert_matches;
use std::{fs::File, io::Write, path::Path};
use tachibana::{
    AnalyzedToken, ContextAnalyzer, Engine, Error, ImportOptions, Importer, Utf8Span,
    eval::{
        AcceptedEntry, AnnotationStatus, DatasetSplit, DictionarySnapshotRef, EvalCase, OffsetUnit,
        evaluate_reader_profiles, load_dataset_jsonl, parse_dataset_jsonl,
    },
};
use zip::{ZipWriter, write::SimpleFileOptions};

#[derive(Debug)]
struct NameAnalyzer;

impl ContextAnalyzer for NameAnalyzer {
    fn analyze(&self, text: &str) -> Result<Vec<AnalyzedToken>, Error> {
        Ok(vec![
            AnalyzedToken::new(text, Utf8Span::new(text, 0..text.len())?).with_pos(vec![
                "名詞".into(),
                "固有名詞".into(),
                "人名".into(),
            ]),
        ])
    }
}

#[test]
fn name_filter_eval_preserves_controls_and_measures_any_forbidden_hit() {
    use std::sync::Arc;
    use tachibana::eval::{evaluate_reader_profiles, evaluate_reader_profiles_with_name_filter};
    let temporary = tempfile::tempdir().unwrap();
    let store = temporary.path().join("store");
    let snapshot = install_synthetic(&store);
    let case = make_case(
        "name",
        "name",
        "negative",
        DatasetSplit::HeldOut,
        "トム",
        0,
        vec![],
        vec![],
        vec![],
        vec![],
        vec![[0, 6]],
        vec!["富む"],
        &snapshot,
    );
    let dataset = parse_dataset_jsonl(&serde_json::to_string(&case).unwrap(), "names").unwrap();
    let engine = Engine::open(&store).unwrap();
    assert_matches!(
        evaluate_reader_profiles_with_name_filter(&engine, &dataset),
        Err(Error::InvalidLookupOptions(_))
    );
    let engine = engine.with_context_analyzer(Arc::new(NameAnalyzer));
    let profiles = evaluate_reader_profiles(&engine, &dataset).unwrap();
    // Decision 0039: the contextual profile filters names, the extended profile has no analyzer to do it.
    assert_eq!(
        profiles.variants["reader_extended"]
            .overall
            .false_positive_rate
            .count,
        1
    );
    assert_eq!(
        profiles.variants["reader_contextual"]
            .overall
            .false_positive_rate
            .count,
        0
    );
    let report = evaluate_reader_profiles_with_name_filter(&engine, &dataset).unwrap();
    // Experiments are measured against the pre-promotion baseline, so both baselines are included automatically.
    assert_eq!(report.variants.len(), 5);
    for name in ["reader_extended", "reader_contextual"] {
        assert_eq!(
            profiles.variants[name].overall,
            report.variants[name].overall
        );
    }
    for name in ["reader_extended_baseline", "reader_contextual_baseline"] {
        assert_eq!(report.variants[name].overall.false_positive_rate.count, 1);
    }
    let filtered = &report.variants["reader_contextual_name_filtered"];
    assert!(filtered.reader_options.context.filter_katakana_names);
    assert_eq!(filtered.overall.false_positive_rate.count, 0);
    assert!(
        report.cases[0].outcomes["reader_contextual_name_filtered"]
            .katakana_name_candidates_filtered
            > 0
    );
    let experiments = tachibana::eval::evaluate_reader_experiments(
        &engine,
        &dataset,
        &tachibana::eval::ReaderExperiments {
            baseline: true,
            name_filter: true,
            transformation_costs: true,
            nested_context: true,
            reading_ranking: true,
            normalized_spelling: true,
            particle_pairs: true,
            kana_expressions: true,
            particle_capture: true,
            hiragana_min: true,
            final_particle_pairs: true,
        },
    )
    .unwrap();
    assert_eq!(experiments.variants.len(), 16);
    for (name, variant) in &experiments.variants {
        let options = &variant.reader_options;
        if name == "reader_contextual_normalized_spelling" {
            let mut expected = tachibana::eval::presets::reader(true, false);
            expected.context.normalized_spelling = true;
            assert_eq!(options, &expected);
            continue;
        }
        assert!(!options.context.normalized_spelling);
        if name == "reader_contextual_without_final_pairs" {
            let mut expected = tachibana::eval::presets::reader(true, false);
            expected.context.final_particle_pairs = false;
            assert_eq!(options, &expected);
            continue;
        }
        let contextual = name.starts_with("reader_contextual");
        let current = name == "reader_contextual";
        assert_eq!(options.context.final_particle_pairs, current, "{name}");
        let profile = name == "reader_extended" || current;
        // A profile carries the promoted policies; every other variant is the baseline plus one policy.
        assert_eq!(
            options.context.particle_capture,
            current || name.ends_with("particle_capture"),
            "{name}"
        );
        assert_eq!(
            options.context.filter_katakana_names,
            current || name.ends_with("name_filtered"),
            "{name}"
        );
        assert_eq!(
            options.context.nested_units,
            current || name.ends_with("nested"),
            "{name}"
        );
        assert_eq!(
            options.context.reading_ranking,
            current || name.ends_with("reading"),
            "{name}"
        );
        assert_eq!(
            options.context.particle_pairs,
            current || name.ends_with("pairs"),
            "{name}"
        );
        assert_eq!(
            options.context.kana_expressions,
            current || name.ends_with("kana"),
            "{name}"
        );
        assert_eq!(
            options
                .normalization
                .as_ref()
                .map(|n| n.hiragana_to_katakana_min_chars),
            Some(if name.ends_with("hira_min") { 4 } else { 0 }),
            "{name}"
        );
        assert_eq!(
            options.transformation_ranking != tachibana::search::TransformationRanking::PathLength,
            profile || name.contains("weighted"),
            "{name}"
        );
        assert_eq!(options.context.rerank, contextual, "{name}");
        if name.ends_with("baseline") {
            assert_eq!(
                options,
                &tachibana::eval::presets::reader_baseline(contextual, false)
            );
        }
    }
}

#[test]
fn reader_recall_distinguishes_the_bounded_response_from_the_diagnostic_probe() {
    use tachibana::eval::evaluate_reader_profiles;
    let temporary = tempfile::tempdir().unwrap();
    let store = temporary.path().join("store");
    let archive = temporary.path().join("many.zip");
    let rows: Vec<_> = (0..24)
        .map(|i| row(&format!("語{i}"), "ねこ", "", json!("meaning")))
        .collect();
    crate::common::write_zip(
        &archive,
        crate::common::index("many"),
        &[("term_bank_1.json", serde_json::to_vec(&rows).unwrap())],
    );
    let info = Importer::open(&store)
        .unwrap()
        .import_file(&archive, &ImportOptions::default())
        .unwrap();
    let snapshot = DictionarySnapshotRef {
        title: info.title,
        revision: info.revision,
        source_sha256: info.source_sha256,
    };
    let case = make_case(
        "many",
        "many",
        "prose",
        DatasetSplit::HeldOut,
        "ねこ",
        0,
        vec![[0, 6]],
        vec!["語23"],
        vec!["ねこ"],
        vec![AcceptedEntry {
            bank: 1,
            row: 24,
            term: "語23".into(),
            reading: "ねこ".into(),
        }],
        vec![],
        vec![],
        &snapshot,
    );
    let dataset = parse_dataset_jsonl(&serde_json::to_string(&case).unwrap(), "many").unwrap();
    let report = evaluate_reader_profiles(&Engine::open(store).unwrap(), &dataset).unwrap();
    let outcome = &report.cases[0].outcomes["reader_extended"];
    assert!(!outcome.returned_candidate_recall);
    assert!(outcome.recall_probe_used);
    assert!(outcome.candidate_recall);
    assert!(
        outcome
            .limits_reached
            .iter()
            .any(|limit| limit == "Results")
    );
}

fn row(term: &str, reading: &str, rules: &str, glossary: Value) -> Value {
    json!([term, reading, null, rules, 0, [glossary], 1, ""])
}

fn install_synthetic(root: &Path) -> DictionarySnapshotRef {
    let source = root.parent().unwrap().join("synthetic-eval.zip");
    let mut zip = ZipWriter::new(File::create(&source).unwrap());
    for (name, value) in [
        (
            "index.json",
            json!({"title": "synthetic-eval", "revision": "1", "format": 3}),
        ),
        ("term_bank_1.json", synthetic_rows()),
    ] {
        zip.start_file(name, SimpleFileOptions::default()).unwrap();
        zip.write_all(&serde_json::to_vec(&value).unwrap()).unwrap();
    }
    zip.finish().unwrap();
    let info = Importer::open(root)
        .unwrap()
        .import_file(&source, &ImportOptions::default())
        .unwrap();
    DictionarySnapshotRef {
        title: info.title,
        revision: info.revision,
        source_sha256: info.source_sha256,
    }
}

#[allow(clippy::too_many_arguments)]
fn make_case(
    id: &str,
    doc_id: &str,
    domain: &str,
    split: DatasetSplit,
    text: &str,
    position: usize,
    spans: Vec<[usize; 2]>,
    lemmas: Vec<&str>,
    readings: Vec<&str>,
    entries: Vec<AcceptedEntry>,
    forbidden_spans: Vec<[usize; 2]>,
    forbidden_lemmas: Vec<&str>,
    snapshot: &DictionarySnapshotRef,
) -> EvalCase {
    EvalCase {
        id: id.to_owned(),
        document_id: doc_id.to_owned(),
        domain: domain.to_owned(),
        split,
        source_text: text.to_owned(),
        position,
        offset_unit: OffsetUnit::Utf8Bytes,
        accepted_spans: spans,
        accepted_lemmas: lemmas.into_iter().map(str::to_owned).collect(),
        accepted_readings: readings.into_iter().map(str::to_owned).collect(),
        accepted_entries: entries,
        card_labels: Default::default(),
        forbidden_spans,
        forbidden_lemmas: forbidden_lemmas.into_iter().map(str::to_owned).collect(),
        dictionary_snapshot: snapshot.clone(),
        phenomena: vec!["test".to_owned()],
        annotation_status: AnnotationStatus::Verified,
        reviewer: "test".to_owned(),
        source_ref: "synthetic".to_owned(),
        usage_terms: "CC0-1.0".to_owned(),
    }
}

#[test]
fn rejects_document_split_leakage_and_invalid_utf8_coordinates() {
    let snap = DictionarySnapshotRef {
        title: "t".to_owned(),
        revision: "1".to_owned(),
        source_sha256: "00".to_owned(),
    };
    let c1 = make_case(
        "c1",
        "shared-doc",
        "prose",
        DatasetSplit::Tuning,
        "猫",
        0,
        vec![[0, 3]],
        vec!["猫"],
        vec!["ねこ"],
        vec![],
        vec![],
        vec![],
        &snap,
    );
    let c2 = make_case(
        "c2",
        "shared-doc",
        "prose",
        DatasetSplit::HeldOut,
        "猫",
        0,
        vec![[0, 3]],
        vec!["猫"],
        vec!["ねこ"],
        vec![],
        vec![],
        vec![],
        &snap,
    );
    let jsonl = format!(
        "{}\n{}\n",
        serde_json::to_string(&c1).unwrap(),
        serde_json::to_string(&c2).unwrap()
    );
    assert_matches!(
        parse_dataset_jsonl(&jsonl, "leak.jsonl"),
        Err(Error::InvalidArchive(msg)) if msg.contains("shared-doc"));

    let bad_pos = make_case(
        "c3",
        "doc-3",
        "prose",
        DatasetSplit::Tuning,
        "猫",
        1,
        vec![[0, 3]],
        vec!["猫"],
        vec!["ねこ"],
        vec![],
        vec![],
        vec![],
        &snap,
    );
    let bad_jsonl = serde_json::to_string(&bad_pos).unwrap();
    assert_matches!(
        parse_dataset_jsonl(&bad_jsonl, "bad_pos.jsonl"),
        Err(Error::InvalidPosition { offset: 1 })
    );
}

fn validation_case() -> Value {
    json!({
        "id": "case", "document_id": "document", "domain": "prose", "split": "tuning",
        "source_text": "猫がいる", "position": 0, "offset_unit": "utf8_bytes",
        "accepted_spans": [[0, 3]], "accepted_lemmas": ["猫"], "accepted_readings": ["ねこ"],
        "accepted_entries": [{"bank": 1, "row": 1, "term": "猫", "reading": "ねこ"}],
        "dictionary_snapshot": {"title": "test", "revision": "1", "source_sha256": "00"},
        "phenomena": [], "annotation_status": "verified", "reviewer": "test",
        "source_ref": "synthetic", "usage_terms": "CC0"
    })
}

#[test]
fn dataset_typos_domains_and_missing_positive_answers_are_rejected() {
    for path in ["case", "snapshot", "entry"] {
        let mut case = validation_case();
        match path {
            "case" => case["forbiden_lemmas"] = json!(["犬"]),
            "snapshot" => case["dictionary_snapshot"]["soruce_sha256"] = json!("00"),
            _ => case["accepted_entries"][0]["rows"] = json!(2),
        }
        assert_matches!(
            parse_dataset_jsonl(&case.to_string(), "typo"),
            Err(Error::Json { .. })
        );
    }
    for domain in ["", "negativ", " prose "] {
        let mut case = validation_case();
        case["domain"] = json!(domain);
        assert_matches!(
            parse_dataset_jsonl(&case.to_string(), "domain"),
            Err(Error::InvalidArchive(_))
        );
    }
    let mut case = validation_case();
    case["accepted_spans"] = json!([]);
    assert_matches!(
        parse_dataset_jsonl(&case.to_string(), "answers"),
        Err(Error::InvalidArchive(_))
    );
    case["domain"] = json!("negative");
    parse_dataset_jsonl(&case.to_string(), "negative").unwrap();
}

#[test]
fn split_leakage_cannot_be_hidden_by_ids_or_text_variants() {
    let case = validation_case();
    for field in ["id", "document_id"] {
        for value in ["", " ", "document ", "\u{3000}document"] {
            let mut bad = case.clone();
            bad[field] = json!(value);
            assert!(parse_dataset_jsonl(&bad.to_string(), "id").is_err());
        }
    }
    for (source, duplicate) in [
        ("猫がいる", "猫がいる"),
        ("猫 がいる", "猫\tがいる "),
        ("ガ", "カ\u{3099}"),
    ] {
        let mut first = case.clone();
        first["source_text"] = json!(source);
        let mut second = first.clone();
        second["id"] = json!("other");
        second["document_id"] = json!("another-document");
        second["source_text"] = json!(duplicate);
        let same_split = format!("{first}\n{second}");
        parse_dataset_jsonl(&same_split, "same split").unwrap();
        second["split"] = json!("held_out");
        assert_matches!(parse_dataset_jsonl(&format!("{first}\n{second}"), "leak"), Err(Error::InvalidArchive(message)) if message.contains("source text"));
    }
}

#[test]
fn a_unimorph_lemma_stays_in_one_split_while_other_domains_may_share_lemmas() {
    for (domain, shared) in [("unimorph", false), ("prose", true)] {
        let mut first = validation_case();
        first["domain"] = json!(domain);
        let mut second = first.clone();
        second["id"] = json!("other");
        second["document_id"] = json!("another-document");
        second["source_text"] = json!("猫が寝る");
        parse_dataset_jsonl(&format!("{first}\n{second}"), "same split").unwrap();
        second["split"] = json!("held_out");
        let parsed = parse_dataset_jsonl(&format!("{first}\n{second}"), "lemma");
        if shared {
            parsed.unwrap();
        } else {
            assert_matches!(parsed, Err(Error::InvalidArchive(message)) if message.contains("unimorph lemma 猫"));
        }
    }
}

#[test]
fn programmatic_datasets_are_validated_before_evaluation() {
    let dir = tempfile::tempdir().unwrap();
    let store = dir.path().join("store");
    let snapshot = install_synthetic(&store);
    let mut case = validation_case();
    case["dictionary_snapshot"] = serde_json::to_value(snapshot).unwrap();
    let mut dataset = parse_dataset_jsonl(&case.to_string(), "valid").unwrap();
    dataset.cases[0].domain = "negativ".into();
    assert_matches!(
        evaluate_reader_profiles(&Engine::open(store).unwrap(), &dataset),
        Err(Error::InvalidArchive(message)) if message.contains("domain")
    );
}

#[test]
fn frozen_guarded_control_has_disjoint_documents_and_target_lexemes() {
    use std::collections::HashSet;
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/eval");
    let old = load_dataset_jsonl(root.join("sdk-eval-v1.jsonl")).unwrap();
    let control = load_dataset_jsonl(root.join("sdk-eval-guarded-v2-kolobok.jsonl")).unwrap();
    let nyars = load_dataset_jsonl(root.join("sdk-eval-guarded-v2-nyars.jsonl")).unwrap();
    let old_documents: HashSet<_> = old.cases.iter().map(|c| &c.source_text).collect();
    let old_lemmas: HashSet<_> = old.cases.iter().flat_map(|c| &c.accepted_lemmas).collect();
    let old_readings: HashSet<_> = old
        .cases
        .iter()
        .flat_map(|c| &c.accepted_readings)
        .collect();
    assert_eq!(control.cases.len(), 203);
    assert_eq!(
        control.sha256,
        "8c8844dd3c82aaec14228007e5272e23b700e3b7546385dd7dda8c74c45a25f0"
    );
    assert_eq!(
        nyars.sha256,
        "dcb48d96355e4a0e47bb30b5657225afc5812d55292657914c33bb883c1b2949"
    );
    for (case, other) in control.cases.iter().zip(&nyars.cases) {
        assert_eq!(case.id, other.id);
        assert_eq!(case.source_text, other.source_text);
        assert_eq!(case.accepted_spans, other.accepted_spans);
        assert_eq!(case.accepted_lemmas, other.accepted_lemmas);
        assert_eq!(case.accepted_readings, other.accepted_readings);
        assert!(!old_documents.contains(&case.source_text));
        assert!(case.accepted_lemmas.iter().all(|l| !old_lemmas.contains(l)));
        assert!(
            case.accepted_readings
                .iter()
                .all(|r| !old_readings.contains(r))
        );
        assert!(!case.accepted_entries.is_empty());
        assert!(!other.accepted_entries.is_empty());
        assert_eq!(case.split, DatasetSplit::HeldOut);
    }
}

#[test]
fn validates_committed_corpus_evaluation_dataset_schema_and_splits() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/eval/sdk-eval-v1.jsonl");
    let dataset = load_dataset_jsonl(&path).unwrap();
    assert_eq!(dataset.cases.len(), 360);
    assert_eq!(
        dataset.sha256,
        "fa5aa4cee57b4ff3923e5c25497c458076c23542c65d7dfa5c2aec9203e66dd7"
    );
    let tuning_count = dataset
        .cases
        .iter()
        .filter(|c| c.split == DatasetSplit::Tuning)
        .count();
    let held_out_count = dataset
        .cases
        .iter()
        .filter(|c| c.split == DatasetSplit::HeldOut)
        .count();
    assert_eq!(tuning_count, 180);
    assert_eq!(held_out_count, 180);
}

fn synthetic_rows() -> Value {
    json!([
        row("食べる", "たべる", "v1", json!("eat")),
        row("喰べる", "", "v1", json!(["食べる", ["v1"]])),
        row("書く", "かく", "v5", json!("write")),
        row("高い", "たかい", "adj-i", json!("high")),
        row("心", "こころ", "", json!("heart")),
        row("猫", "ねこ", "", json!("cat")),
        row("看る", "みる", "v1", json!("nurse")),
        row("見る", "みる", "v1", json!("see")),
        row("早める", "はやめる", "v1", json!("hasten")),
        row("止める", "やめる", "v1", json!("stop")),
        row("行く", "いく", "v5", json!("go")),
        row("富む", "とむ", "v5", json!("be rich")),
    ])
}
