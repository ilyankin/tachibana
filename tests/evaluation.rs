use jp_dictionary::{
    Error, ImportOptions, Importer,
    eval::{
        AcceptedEntry, AnnotationStatus, DatasetSplit, DictionarySnapshotRef, EvalCase, EvalReport,
        EvalVariant, FailureBucket, OffsetUnit, evaluate_store, load_dataset_jsonl,
        parse_dataset_jsonl,
    },
};
use serde_json::{Value, json};
use std::{fs::File, io::Write, path::Path, process::Command};
use zip::{ZipWriter, write::SimpleFileOptions};

fn row(term: &str, reading: &str, rules: &str, glossary: Value) -> Value {
    json!([term, reading, null, rules, 0, [glossary], 1, ""])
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
    let info = Importer::new(root)
        .unwrap()
        .import_yomitan(&source, &ImportOptions::default())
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
    assert!(matches!(
        parse_dataset_jsonl(&jsonl, "leak.jsonl"),
        Err(Error::InvalidArchive(msg)) if msg.contains("shared-doc")
    ));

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
    assert!(matches!(
        parse_dataset_jsonl(&bad_jsonl, "bad_pos.jsonl"),
        Err(Error::InvalidPosition { offset: 1 })
    ));
}

#[test]
fn evaluates_variants_failure_buckets_bootstrap_and_cli() {
    let temporary = tempfile::tempdir().unwrap();
    let store = temporary.path().join("store");
    let snap = install_synthetic(&store);

    let taberu = AcceptedEntry {
        bank: 1,
        row: 1,
        term: "食べる".to_owned(),
        reading: "たべる".to_owned(),
    };
    let kaku = AcceptedEntry {
        bank: 1,
        row: 3,
        term: "書く".to_owned(),
        reading: "かく".to_owned(),
    };
    let takai = AcceptedEntry {
        bank: 1,
        row: 4,
        term: "高い".to_owned(),
        reading: "たかい".to_owned(),
    };
    let kokoro = AcceptedEntry {
        bank: 1,
        row: 5,
        term: "心".to_owned(),
        reading: "こころ".to_owned(),
    };
    let neko = AcceptedEntry {
        bank: 1,
        row: 6,
        term: "猫".to_owned(),
        reading: "ねこ".to_owned(),
    };
    let miru_see = AcceptedEntry {
        bank: 1,
        row: 8,
        term: "見る".to_owned(),
        reading: "みる".to_owned(),
    };
    let yameru = AcceptedEntry {
        bank: 1,
        row: 10,
        term: "止める".to_owned(),
        reading: "やめる".to_owned(),
    };

    let cases = [
        // 1. Direct match (succeeds in A, B, C)
        make_case(
            "case-direct",
            "doc-tune-1",
            "prose",
            DatasetSplit::Tuning,
            "猫がいる",
            0,
            vec![[0, 3]],
            vec!["猫"],
            vec!["ねこ"],
            vec![neko],
            vec![],
            vec![],
            &snap,
        ),
        // 2. Inflected + FormOf (fails in A as MissingCandidate, succeeds in B and C)
        make_case(
            "case-inflect-formof",
            "doc-tune-2",
            "prose",
            DatasetSplit::Tuning,
            "喰べました",
            0,
            vec![[0, 15]],
            vec!["食べる"],
            vec!["たべる"],
            vec![taberu.clone()],
            vec![],
            vec![],
            &snap,
        ),
        // 3. Colloquial contraction (fails in A as MissingCandidate, succeeds in B and C)
        make_case(
            "case-contraction",
            "doc-held-1",
            "subtitles",
            DatasetSplit::HeldOut,
            "食べちゃった",
            0,
            vec![[0, 18]],
            vec!["食べる"],
            vec!["たべる"],
            vec![taberu],
            vec![],
            vec![],
            &snap,
        ),
        // 4. Normalization + deinflection (fails in A & B as MissingCandidate, succeeds in C)
        make_case(
            "case-norm-hw",
            "doc-held-2",
            "colloquial",
            DatasetSplit::HeldOut,
            "ｶｷﾏｼﾀ",
            0,
            vec![[0, 15]],
            vec!["書く"],
            vec!["かく"],
            vec![kaku],
            vec![],
            vec![],
            &snap,
        ),
        // 5. Prolonged sound normalization (fails in A & B, succeeds in C)
        make_case(
            "case-norm-prolonged",
            "doc-held-3",
            "colloquial",
            DatasetSplit::HeldOut,
            "たかーい",
            0,
            vec![[0, 12]],
            vec!["高い"],
            vec!["たかい"],
            vec![takai],
            vec![],
            vec![],
            &snap,
        ),
        // 6. Iteration mark normalization (fails in A & B, succeeds in C)
        make_case(
            "case-norm-iter",
            "doc-tune-3",
            "colloquial",
            DatasetSplit::Tuning,
            "こゝろ",
            0,
            vec![[0, 9]],
            vec!["心"],
            vec!["こころ"],
            vec![kokoro],
            vec![],
            vec![],
            &snap,
        ),
        // 7. MissingEntry bucket (OOV word absent from dictionary)
        make_case(
            "case-oov",
            "doc-held-4",
            "prose",
            DatasetSplit::HeldOut,
            "スマートフォン",
            0,
            vec![[0, 21]],
            vec!["スマートフォン"],
            vec!["すまーとふぉん"],
            vec![],
            vec![],
            vec![],
            &snap,
        ),
        // 8. RankingError bucket (看る is row 7, 見る is row 8; on みました, 看る ranks 1st and 見る ranks 2nd)
        make_case(
            "case-ranking",
            "doc-held-5",
            "prose",
            DatasetSplit::HeldOut,
            "みました",
            0,
            vec![[0, 12]],
            vec!["見る"],
            vec!["みる"],
            vec![miru_see],
            vec![],
            vec![],
            &snap,
        ),
        // 9. WrongSpan bucket (particle は + やめて forms longer はやめて -> 早める [3..15], beating やめて -> 止める [6..15])
        make_case(
            "case-wrong-span",
            "doc-held-6",
            "prose",
            DatasetSplit::HeldOut,
            "今はやめて",
            6,
            vec![[6, 15]],
            vec!["止める"],
            vec!["やめる"],
            vec![yameru],
            vec![],
            vec![],
            &snap,
        ),
        // 10. Negative grammatical trap (行いた must not deinflect to 行く on [0, 9])
        make_case(
            "case-neg-gram",
            "doc-tune-neg",
            "negative",
            DatasetSplit::Tuning,
            "行いた",
            0,
            vec![],
            vec![],
            vec![],
            vec![],
            vec![[0, 9]],
            vec!["行く"],
            &snap,
        ),
        // 11. Negative katakana homophone trap (トム -> 富む only triggers in Variant C)
        make_case(
            "case-neg-kata",
            "doc-held-neg",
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
            &snap,
        ),
    ];

    let dataset_path = temporary.path().join("synthetic.jsonl");
    let content = cases
        .iter()
        .map(|c| serde_json::to_string(c).unwrap())
        .collect::<Vec<_>>()
        .join("\n")
        + "\n";
    std::fs::write(&dataset_path, &content).unwrap();

    let dataset = load_dataset_jsonl(&dataset_path).unwrap();
    let report = evaluate_store(&store, &dataset).unwrap();
    let report_again = evaluate_store(&store, &dataset).unwrap();

    // Verify deterministic bootstrap confidence intervals across runs.
    assert_eq!(report.paired_comparisons, report_again.paired_comparisons);

    let va = &report.variants["A"].overall;
    let vb = &report.variants["B"].overall;
    let vc = &report.variants["C"].overall;

    assert_eq!(va.top_1_in_dict.count, 1);
    assert_eq!(vb.top_1_in_dict.count, 3);
    assert_eq!(vc.top_1_in_dict.count, 6);
    assert_eq!(vc.hit_at_5_in_dict.count, 8); // includes case-ranking and case-wrong-span at rank 2
    assert_eq!(vc.candidate_recall_in_dict.count, 8);
    let lexical = &report.variants["C_lexical"].overall;
    assert_eq!(lexical.top_1_in_dict.count, 6);
    assert_eq!(
        lexical.candidate_recall_in_dict.count,
        vc.candidate_recall_in_dict.count
    );
    assert_eq!(
        lexical.false_positive_rate.count,
        vc.false_positive_rate.count
    );
    assert!(report.paired_comparisons.iter().any(|comparison| {
        comparison.baseline == EvalVariant::VariantC
            && comparison.candidate == EvalVariant::VariantCLexical
    }));

    // Verify all 4 failure buckets on individual cases and aggregates:
    assert_eq!(
        report.cases[1].outcomes["A"].failure_bucket,
        Some(FailureBucket::MissingCandidate)
    );
    assert_eq!(
        report.cases[6].outcomes["C"].failure_bucket,
        Some(FailureBucket::MissingEntry)
    );
    assert_eq!(
        report.cases[7].outcomes["C"].failure_bucket,
        Some(FailureBucket::RankingError)
    );
    assert_eq!(
        report.cases[8].outcomes["C"].failure_bucket,
        Some(FailureBucket::WrongSpan)
    );
    assert_eq!(vc.failure_buckets.missing_entry, 1);
    assert_eq!(vc.failure_buckets.ranking_error, 1);
    assert_eq!(vc.failure_buckets.wrong_span, 1);
    assert_eq!(vc.failure_buckets.missing_candidate, 0);

    // Verify negative FP rate: 0/2 in A and B, 1/2 in C (due to トム -> 富む)
    assert_eq!(va.false_positive_rate.count, 0);
    assert_eq!(vb.false_positive_rate.count, 0);
    assert_eq!(vc.false_positive_rate.count, 1);

    // Verify CLI subcommand `jpdict eval`
    let output_json = temporary.path().join("report.json");
    let status = Command::new(env!("CARGO_BIN_EXE_jpdict"))
        .arg("eval")
        .arg(&store)
        .arg(&dataset_path)
        .arg("--output")
        .arg(&output_json)
        .status()
        .unwrap();
    assert!(status.success());
    let loaded: EvalReport = serde_json::from_slice(&std::fs::read(&output_json).unwrap()).unwrap();
    assert_eq!(loaded.metadata.dataset_sha256, dataset.sha256);
    assert_eq!(
        loaded.variants[EvalVariant::VariantC.code()]
            .overall
            .top_1_in_dict
            .count,
        6
    );
    assert!(loaded.metadata.frequency.is_none());
    assert!(!loaded.variants.contains_key("C_frequency"));
    assert!(loaded.variants.contains_key("C_morphology"));

    let frequency_path = temporary.path().join("frequency.zip");
    let mut zip = ZipWriter::new(File::create(&frequency_path).unwrap());
    for (name, value) in [
        (
            "index.json",
            json!({"title":"Eval Frequencies", "revision":"1", "format":3, "frequencyMode":"rank-based"}),
        ),
        (
            "term_meta_bank_1.json",
            json!([["看る", "freq", 1000], ["見る", "freq", 10]]),
        ),
    ] {
        zip.start_file(name, SimpleFileOptions::default()).unwrap();
        zip.write_all(&serde_json::to_vec(&value).unwrap()).unwrap();
    }
    zip.finish().unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_jpdict"))
        .args(["--format", "json", "--quiet"])
        .arg("eval")
        .arg(&store)
        .arg(&dataset_path)
        .arg("--frequency")
        .arg(&frequency_path)
        .arg("--output")
        .arg(&output_json)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let loaded: EvalReport = serde_json::from_slice(&std::fs::read(&output_json).unwrap()).unwrap();
    let envelope: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(envelope["command"], "eval");
    let saved: Value = serde_json::from_slice(&std::fs::read(&output_json).unwrap()).unwrap();
    assert_eq!(envelope["result"], saved);
    assert!(output.stderr.is_empty());
    assert_eq!(loaded.variants.len(), 9);
    assert_eq!(
        loaded.metadata.frequency.as_ref().unwrap().title,
        "Eval Frequencies"
    );
    assert_eq!(
        loaded.variants["C_frequency"].overall.top_1_in_dict.count,
        7
    );
    assert_eq!(
        loaded.variants["C_morphology_frequency_guarded"]
            .overall
            .top_1_in_dict
            .count,
        7
    );
    for name in ["A", "B", "C", "C_lexical", "C_morphology"] {
        assert_eq!(loaded.variants[name].overall, report.variants[name].overall);
    }
    assert!(
        loaded
            .paired_comparisons
            .iter()
            .any(|c| c.candidate == EvalVariant::VariantCMorphologyFrequency)
    );
}

#[test]
fn frozen_guarded_control_has_disjoint_documents_and_target_lexemes() {
    use std::collections::HashSet;
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../docs/datasets");
    let old = load_dataset_jsonl(root.join("sdk-eval-v1.jsonl")).unwrap();
    let control =
        load_dataset_jsonl(root.join("frequency-guarded/sdk-eval-guarded-v2-kolobok.jsonl"))
            .unwrap();
    let nyars =
        load_dataset_jsonl(root.join("frequency-guarded/sdk-eval-guarded-v2-nyars.jsonl")).unwrap();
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
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../docs/datasets/sdk-eval-v1.jsonl");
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

#[test]
#[ignore = "evaluates the 360-case corpus dataset against the full Kolobok SQLite installation"]
fn evaluates_kolobok_corpus_dataset_variants_a_b_c_and_lexical_ranking() {
    let dataset_path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../docs/datasets/sdk-eval-v1.jsonl");
    let dataset = load_dataset_jsonl(&dataset_path).unwrap();
    let installed = Path::new(env!("CARGO_MANIFEST_DIR")).join("data/kolobok");
    let report = evaluate_store(&installed, &dataset).unwrap();

    let va = &report.variants["A"].overall;
    let vb = &report.variants["B"].overall;
    let vc = &report.variants["C"].overall;

    assert_eq!(va.top_1_in_dict.count, 86);
    assert_eq!(vb.top_1_in_dict.count, 186);
    assert_eq!(vc.top_1_in_dict.count, 228);

    assert_eq!(va.candidate_recall_in_dict.count, 94);
    assert_eq!(vb.candidate_recall_in_dict.count, 221);
    assert_eq!(vc.candidate_recall_in_dict.count, 278);

    assert_eq!(va.false_positive_rate.count, 0);
    assert_eq!(vb.false_positive_rate.count, 0);
    assert_eq!(vc.false_positive_rate.count, 4);
    let lexical = &report.variants["C_lexical"].overall;
    assert_eq!(lexical.top_1_in_dict.count, 239);
    assert_eq!(lexical.candidate_recall_in_dict.count, 278);
    assert_eq!(lexical.false_positive_rate.count, 4);
    let held = &report.variants["C_lexical"].by_split["held_out"];
    assert_eq!(held.top_1_in_dict.count, 110);
    let morphology = &report.variants["C_morphology"].overall;
    assert_eq!(morphology.top_1_in_dict.count, 255);
    assert_eq!(morphology.candidate_recall_in_dict.count, 294);
    assert_eq!(morphology.false_positive_rate.count, 4);
}

#[test]
#[ignore = "requires the full Kolobok installation and pinned Jiten frequency ZIP"]
fn evaluates_pinned_frequency_and_extended_morphology_ablations() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let dataset = load_dataset_jsonl(root.join("../docs/datasets/sdk-eval-v1.jsonl")).unwrap();
    let frequency = std::sync::Arc::new(
        jp_dictionary::FrequencyDictionary::open_yomitan(
            root.join("../docs/datasets/jiten-frequency/jiten-global-2026-10-21.zip"),
        )
        .unwrap(),
    );
    assert_eq!(
        frequency.info().source_sha256,
        "579e07a99d71eb20a7350515b9187b3687ce7b3014fcc72f13427cc7b80ea226"
    );
    let report = jp_dictionary::eval::evaluate_store_with_frequency(
        root.join("data/kolobok"),
        &dataset,
        Some(frequency),
    )
    .unwrap();
    assert_eq!(
        report.variants["C_frequency"].overall.top_1_in_dict.count,
        244
    );
    let combined = &report.variants["C_morphology_frequency"].overall;
    assert_eq!(combined.top_1_in_dict.count, 260);
    assert_eq!(combined.candidate_recall_in_dict.count, 294);
    assert_eq!(combined.false_positive_rate.count, 4);
    // Reverse-kana retrieval moves eval-0082 from a wrong span to a wrong article on the right span.
    assert_eq!(combined.failure_buckets.wrong_span, 23);
    assert_eq!(
        report.variants["C_morphology_frequency"].by_split["held_out"]
            .top_1_in_dict
            .count,
        121
    );
    let guarded = &report.variants["C_morphology_frequency_guarded"].overall;
    assert_eq!(guarded.top_1_in_dict.count, 263);
    assert_eq!(guarded.candidate_recall_in_dict.count, 294);
    assert_eq!(guarded.false_positive_rate.count, 4);
    assert_eq!(guarded.failure_buckets.ranking_error, 8);
    let comparison = report
        .paired_comparisons
        .iter()
        .find(|c| {
            c.baseline == EvalVariant::VariantCMorphologyFrequency
                && c.candidate == EvalVariant::VariantCMorphologyFrequencyGuarded
                && c.scope == "all"
        })
        .unwrap();
    assert_eq!(comparison.top_1_in_dict.improved_cases, 3);
    assert_eq!(comparison.top_1_in_dict.regressed_cases, 0);
}
