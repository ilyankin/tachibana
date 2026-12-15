use serde_json::{Value, json};
use std::assert_matches;
use std::process::Command;
use std::{fs::File, io::Write, path::Path};
use tachibana::{
    AnalyzedToken, Catalog, ContextAnalyzer, Engine, Error, ImportOptions, Utf8Span,
    eval::{
        AcceptedEntry, AnnotationStatus, DatasetSplit, DictionarySnapshotRef, EvalCase, EvalReport,
        EvalVariant, FailureBucket, OffsetUnit, ReaderExperiments, evaluate_reader_experiments,
        load_dataset_jsonl, parse_dataset_jsonl,
    },
};
use zip::{ZipWriter, write::SimpleFileOptions};

#[test]
fn reader_profiles_record_the_actual_policy_and_compare_context() {
    use std::sync::Arc;
    use tachibana::eval::evaluate_reader_profiles;

    let temporary = tempfile::tempdir().unwrap();
    let store = temporary.path().join("store");
    let snapshot = install_synthetic(&store);
    let case = make_case(
        "reader",
        "reader",
        "prose",
        DatasetSplit::HeldOut,
        "みました",
        0,
        vec![[0, 12]],
        vec!["見る"],
        vec!["みる"],
        vec![AcceptedEntry {
            bank: 1,
            row: 8,
            term: "見る".into(),
            reading: "みる".into(),
        }],
        vec![],
        vec![],
        &snapshot,
    );
    let dataset = parse_dataset_jsonl(&serde_json::to_string(&case).unwrap(), "reader").unwrap();
    let engine = Engine::open(&store).unwrap();
    let extended = evaluate_reader_profiles(&engine, &dataset).unwrap();
    assert_eq!(extended.variants.len(), 1);
    assert_eq!(extended.metadata.result_limit, 16);
    assert!(!extended.metadata.has_context_analyzer);
    let sdk_commit = extended.metadata.sdk_commit.as_deref().unwrap();
    assert!(matches!(sdk_commit.len(), 40 | 64));
    assert!(sdk_commit.bytes().all(|byte| byte.is_ascii_hexdigit()));
    assert!(extended.metadata.sdk_dirty.is_some());
    assert!(extended.metadata.rustc.starts_with("rustc "));
    assert!(extended.metadata.rustc.contains("commit-hash:"));
    assert!(extended.metadata.target.contains(std::env::consts::ARCH));
    assert_eq!(
        extended.variants["reader_extended"].reader_options,
        tachibana::eval::presets::reader(false, false)
    );

    let engine = engine.with_context_analyzer(Arc::new(ReaderAnalyzer));
    let report = evaluate_reader_profiles(&engine, &dataset).unwrap();
    assert_eq!(report.variants.len(), 2);
    assert!(report.metadata.has_context_analyzer);
    assert_eq!(
        report.variants["reader_contextual"].reader_options,
        tachibana::eval::presets::reader(true, false)
    );
    let outcome = &report.cases[0].outcomes["reader_contextual"];
    assert!(outcome.top_1);
    assert!(outcome.returned_candidate_recall);
    assert!(!outcome.recall_probe_used);
    assert!(outcome.candidates_generated.unwrap() > 0);
    let comparison = report
        .paired_comparisons
        .iter()
        .find(|item| item.scope == "held_out")
        .unwrap();
    assert_eq!(comparison.top_1_in_dict.improved_cases, 1);
    assert_eq!(comparison.top_1_in_dict.regressed_cases, 0);
    {
        let dataset_path = temporary.path().join("reader.jsonl");
        std::fs::write(&dataset_path, serde_json::to_string(&case).unwrap()).unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_tachibana"))
            .arg("eval")
            .arg(&store)
            .arg(&dataset_path)
            .args(["--format", "json"])
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let json: Value = serde_json::from_slice(&output.stdout).unwrap();
        let cli: EvalReport = serde_json::from_value(json["result"].clone()).unwrap();
        assert_eq!(
            cli.variants["reader_extended"].overall,
            extended.variants["reader_extended"].overall
        );
        let output = Command::new(env!("CARGO_BIN_EXE_tachibana"))
            .arg("eval")
            .arg(&store)
            .arg(&dataset_path)
            .arg("--nested-context")
            .output()
            .unwrap();
        assert!(!output.status.success());
        let error = String::from_utf8_lossy(&output.stderr);
        assert!(
            error.contains("required") && error.contains("--context"),
            "{error}"
        );
    }
    let mut incompatible = dataset.clone();
    incompatible.cases[0].dictionary_snapshot.source_sha256 = "different".into();
    assert_matches!(
        evaluate_reader_profiles(&engine, &incompatible),
        Err(Error::InvalidArchive(_))
    );
    {
        let dataset_path = temporary.path().join("incompatible.jsonl");
        std::fs::write(
            &dataset_path,
            serde_json::to_string(&incompatible.cases[0]).unwrap(),
        )
        .unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_tachibana"))
            .arg("eval")
            .arg(&store)
            .arg(&dataset_path)
            .output()
            .unwrap();
        assert!(!output.status.success());
        assert!(
            String::from_utf8_lossy(&output.stderr)
                .contains("does not match an installed dictionary snapshot")
        );
    }
    incompatible.cases.clear();
    assert_matches!(
        evaluate_reader_profiles(&engine, &incompatible),
        Err(Error::InvalidArchive(_))
    );
}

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
    let info = Catalog::open(root)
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
        reader_labels: Default::default(),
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
fn evaluates_failure_buckets_bootstrap_and_cli_on_the_reader_profiles() {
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
        // 1. Direct match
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
            vec![neko.clone()],
            vec![],
            vec![],
            &snap,
        ),
        // 2. Inflected + FormOf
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
        // 3. Colloquial contraction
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
        // 4. Normalization + deinflection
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
        // 5. Prolonged sound normalization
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
        // 6. Iteration mark normalization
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
        // 9. The particle は + やめて reads as 早める [3..15]; the reader profile keeps やめて -> 止める [6..15] first
        // (it was a WrongSpan case for the earlier source-order variants).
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
        // 10. WrongSpan bucket: the accepted span claims 猫だ, but the entry 猫 comes back on 猫 alone.
        make_case(
            "case-wrong-span-cat",
            "doc-held-wrong-span",
            "prose",
            DatasetSplit::HeldOut,
            "猫だ",
            0,
            vec![[0, 6]],
            vec!["猫"],
            vec!["ねこ"],
            vec![neko.clone()],
            vec![],
            vec![],
            &snap,
        ),
        // 11. MissingCandidate bucket: the entry exists, but nothing in the text leads to it.
        make_case(
            "case-missing-candidate",
            "doc-held-missing",
            "prose",
            DatasetSplit::HeldOut,
            "zz",
            0,
            vec![[0, 2]],
            vec!["猫"],
            vec!["ねこ"],
            vec![neko.clone()],
            vec![],
            vec![],
            &snap,
        ),
        // 12. Negative grammatical trap (行いた must not deinflect to 行く on [0, 9])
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
        // 13. Negative katakana homophone trap: トム -> 富む is a false positive of the reader profile.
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
    let engine = Engine::open(&store).unwrap();
    let experiments = ReaderExperiments {
        baseline: true,
        ..Default::default()
    };
    let report = evaluate_reader_experiments(&engine, &dataset, &experiments).unwrap();
    let report_again = evaluate_reader_experiments(&engine, &dataset, &experiments).unwrap();
    // Bootstrap confidence intervals are deterministic across runs.
    assert_eq!(report.paired_comparisons, report_again.paired_comparisons);
    assert!(report.paired_comparisons.iter().any(|comparison| {
        comparison.baseline == EvalVariant::ReaderExtendedBaseline
            && comparison.candidate == EvalVariant::ReaderExtended
    }));

    let extended = &report.variants["reader_extended"].overall;
    assert_eq!(extended.top_1_in_dict.count, 7);
    assert_eq!(extended.hit_at_5_in_dict.count, 8); // case-ranking at rank 2
    assert_eq!(extended.false_positive_rate.count, 1); // トム -> 富む

    // Every failure bucket on its case and in the aggregate.
    let bucket = |case: usize| report.cases[case].outcomes["reader_extended"].failure_bucket;
    assert_eq!(bucket(6), Some(FailureBucket::MissingEntry));
    assert_eq!(bucket(7), Some(FailureBucket::RankingError));
    assert_eq!(bucket(9), Some(FailureBucket::WrongSpan));
    assert_eq!(bucket(10), Some(FailureBucket::MissingCandidate));
    assert_eq!(extended.failure_buckets.missing_entry, 1);
    assert_eq!(extended.failure_buckets.ranking_error, 1);
    assert_eq!(extended.failure_buckets.wrong_span, 1);
    assert_eq!(extended.failure_buckets.missing_candidate, 1);
    {
        let output_json = temporary.path().join("report.json");
        let status = Command::new(env!("CARGO_BIN_EXE_tachibana"))
            .arg("eval")
            .arg(&store)
            .arg(&dataset_path)
            .arg("--baseline")
            .arg("--output")
            .arg(&output_json)
            .status()
            .unwrap();
        assert!(status.success());
        let loaded: EvalReport =
            serde_json::from_slice(&std::fs::read(&output_json).unwrap()).unwrap();
        assert_eq!(loaded.metadata.dataset_sha256, dataset.sha256);
        assert!(loaded.metadata.frequency.is_none());
        for name in ["reader_extended", "reader_extended_baseline"] {
            assert_eq!(loaded.variants[name].overall, report.variants[name].overall);
        }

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
        let output = Command::new(env!("CARGO_BIN_EXE_tachibana"))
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
        let loaded: EvalReport =
            serde_json::from_slice(&std::fs::read(&output_json).unwrap()).unwrap();
        let envelope: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(envelope["command"], "eval");
        let saved: Value = serde_json::from_slice(&std::fs::read(&output_json).unwrap()).unwrap();
        assert_eq!(envelope["result"], saved);
        assert!(output.stderr.is_empty());
        assert_eq!(
            loaded.metadata.frequency.as_ref().unwrap().title,
            "Eval Frequencies"
        );
        // The frequency prior puts 見る (rank 10) over 看る (rank 1000) on みました.
        let frequency = &loaded.variants["reader_extended"].overall;
        assert_eq!(frequency.top_1_in_dict.count, 8);
        assert_eq!(frequency.failure_buckets.ranking_error, 0);
    }
}

#[derive(Debug)]
struct ReaderAnalyzer;

impl ContextAnalyzer for ReaderAnalyzer {
    fn analyze(&self, text: &str) -> Result<Vec<AnalyzedToken>, Error> {
        Ok(vec![
            AnalyzedToken::new(text.to_owned(), Utf8Span::new(text, 0..text.len())?)
                .with_lemma("見る".to_owned())
                .with_normalized("見る".to_owned())
                .with_pos(vec!["動詞".to_owned(), "一般".to_owned()]),
        ])
    }
}

#[test]
fn eval_words_scores_each_annotated_character_but_counts_a_word_once() {
    let dir = tempfile::tempdir().unwrap();
    let store = dir.path().join("store");
    let snapshot = install_synthetic(&store);
    let dataset = dir.path().join("cards.jsonl");
    let report = dir.path().join("results.json");
    let parity = dir.path().join("taps.tsv");
    let mut label = json!({
        "id":"eat", "domain":"prose", "document_id":"page", "split":"held_out",
        "source_text":"🍡食べる", "position":4, "offset_unit":"utf8_bytes",
        "accepted_spans":[[4,13]], "accepted_lemmas":["食べる"], "accepted_readings":["たべる"],
        "accepted_entries":[{"bank":1,"row":1,"term":"食べる","reading":"たべる"}],
        "reader_labels":{"position_span":[4,13],"preferred_spellings":["食べる"]},
        "dictionary_snapshot":snapshot,"phenomena":["verb"],"annotation_status":"verified",
        "reviewer":"test","source_ref":"test","usage_terms":"CC0"
    });
    let run = || {
        Command::new(env!("CARGO_BIN_EXE_tachibana"))
            .arg("eval-words")
            .arg(&store)
            .arg(&dataset)
            .arg("--output")
            .arg(&report)
            .arg("--parity-output")
            .arg(&parity)
            .args(["--check-utf16", "--format", "json"])
            .output()
            .unwrap()
    };
    std::fs::write(&dataset, label.to_string()).unwrap();
    let output = run();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let json: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(json["command"], "eval-words");
    let file: Value = serde_json::from_slice(&std::fs::read(&report).unwrap()).unwrap();
    assert_eq!(file, json["result"]);
    assert_eq!(file["schema"], "reader-words-v1");
    assert_eq!(file["measured_call"], "HostSession::lookup_words");
    let extended = &file["variants"]["reader_extended"];
    assert_eq!(extended["overall"]["replay_divergences"], 0);
    assert_eq!(
        extended["cases"][0]["positions"].as_array().unwrap().len(),
        3
    );
    for tap in extended["cases"][0]["positions"].as_array().unwrap() {
        assert_eq!(tap["resolved_rank"], 1);
        assert_eq!(tap["resolved_rank"], tap["shown_rank"]);
        assert_eq!(tap["replay_diverged"], false);
    }
    let metrics = &extended["by_split"]["held_out"];
    assert_eq!(metrics["shown_top_1"]["count"], 1);
    assert_eq!(metrics["shown_top_1"]["total"], 1);
    assert_eq!(metrics["all_character_span"]["total"], 3);
    assert_eq!(metrics["spelling_top_1"]["count"], 1);
    assert_eq!(metrics["sense_top_1"]["total"], 0);
    assert_eq!(extended["cases"][0]["positions"][2]["position"]["utf16"], 4);
    let dump = std::fs::read_to_string(&parity).unwrap();
    let records: Vec<Value> = dump
        .lines()
        .map(|line| {
            use sha2::{Digest, Sha256};
            let (digest, body) = line.split_once('\t').unwrap();
            let mut expected = String::new();
            for byte in Sha256::digest(body) {
                use std::fmt::Write;
                write!(&mut expected, "{byte:02x}").unwrap();
            }
            assert_eq!(digest, expected);
            serde_json::from_str(body).unwrap()
        })
        .collect();
    assert_eq!(records.len(), 4);
    assert_eq!(records[0]["taps"], 3);
    assert_eq!(records[1]["case"], "eat");
    assert_eq!(records[3]["byte"], 10);
    assert!(records[1]["direct"]["hits"].is_array());
    assert!(records[1]["grouped"]["words"].is_array());
    assert!(records[1]["reader"]["words"][0]["sections"][0]["articles"][0]["glossary"].is_array());
    assert!(!dump.contains(file["snapshots"][0]["snapshot_id"].as_str().unwrap()));
    assert!(!run().status.success());
    assert_eq!(std::fs::read_to_string(&parity).unwrap(), dump);
    let compare = || {
        Command::new(env!("CARGO_BIN_EXE_tachibana"))
            .arg("eval-words")
            .arg(&store)
            .arg(&dataset)
            .arg("--compare-with")
            .arg(&report)
            .args(["--format", "json"])
            .output()
            .unwrap()
    };
    let mut prior = file.clone();
    prior["variants"]["reader_extended"]["cases"][0]["positions"][0]["resolved_rank"] = json!(2);
    prior["variants"]["reader_extended"]["cases"][0]["positions"][0]["shown_rank"] = json!(2);
    std::fs::write(&report, prior.to_string()).unwrap();
    let compared = compare();
    assert!(
        compared.status.success(),
        "{}",
        String::from_utf8_lossy(&compared.stderr)
    );
    let compared: Value = serde_json::from_slice(&compared.stdout).unwrap();
    assert_eq!(
        compared["result"]["previous"][0]["shown_top_1"]["improved"],
        json!(["eat"])
    );
    assert_eq!(
        compared["result"]["previous"][0]["shown_top_3"]["improved"],
        json!([])
    );
    prior["variants"]["reader_extended"]["cases"][0]["positions"] = json!([]);
    std::fs::write(&report, prior.to_string()).unwrap();
    let broken = compare();
    assert!(!broken.status.success());
    assert!(String::from_utf8_lossy(&broken.stderr).contains("positions"));
    std::fs::write(&report, file.to_string()).unwrap();
    label["id"] = json!("new-label");
    std::fs::write(&dataset, label.to_string()).unwrap();
    let changed = compare();
    assert!(!changed.status.success());
    assert!(String::from_utf8_lossy(&changed.stderr).contains("dataset"));
    label["reader_labels"]["position_span"] = json!([0, 13]);
    std::fs::write(&dataset, label.to_string()).unwrap();
    let invalid = run();
    assert!(!invalid.status.success());
    assert!(String::from_utf8_lossy(&invalid.stderr).contains("position_span"));
}

#[test]
fn eval_words_distinguishes_hit_budgets_and_matches_mixed_unicode_v2_host() {
    let fixture: Value =
        serde_json::from_str(include_str!("../../../tests/fixtures/contract-v2.json")).unwrap();
    assert_eq!(fixture["tap"]["text"], "🍡生");
    assert_eq!(fixture["tap"]["position"], 2);

    let bin = env!("CARGO_BIN_EXE_tachibana");
    let help = Command::new(bin)
        .args(["eval-words", "--help"])
        .output()
        .unwrap();
    assert!(help.status.success());
    let help_text = String::from_utf8(help.stdout).unwrap();
    assert!(
        help_text.contains("hit budget") && help_text.contains("word cap"),
        "{help_text}"
    );

    let dir = tempfile::tempdir().unwrap();
    let store = dir.path().join("store");
    let archive = dir.path().join("unicode-fixture.zip");
    {
        let mut writer = ZipWriter::new(File::create(&archive).unwrap());
        let opts = SimpleFileOptions::default();
        writer.start_file("index.json", opts).unwrap();
        writer
            .write_all(
                &serde_json::to_vec(&json!({
                    "title": "Unicode Fixture",
                    "revision": "1",
                    "format": 3
                }))
                .unwrap(),
            )
            .unwrap();
        writer.start_file("term_bank_1.json", opts).unwrap();
        writer
            .write_all(
                &serde_json::to_vec(&json!([
                    ["生", "せい", null, "", 10, ["life"], 1, ""],
                    ["生", "しょう", null, "", 5, ["birth"], 2, ""]
                ]))
                .unwrap(),
            )
            .unwrap();
        writer.finish().unwrap();
    }
    let installed = Catalog::open(&store)
        .unwrap()
        .import_file(&archive, &ImportOptions::default())
        .unwrap();
    let snapshot = DictionarySnapshotRef {
        title: installed.title,
        revision: installed.revision,
        source_sha256: installed.source_sha256,
    };

    let dataset = dir.path().join("unicode.jsonl");
    let case = json!({
        "id": "unicode-tap",
        "domain": "prose",
        "document_id": "unicode-doc",
        "split": "held_out",
        "source_text": fixture["tap"]["text"],
        "position": 4,
        "offset_unit": "utf8_bytes",
        "accepted_spans": [[4, 7]],
        "accepted_lemmas": ["生"],
        "accepted_readings": ["せい"],
        "accepted_entries": [{"bank": 1, "row": 1, "term": "生", "reading": "せい"}],
        "dictionary_snapshot": snapshot,
        "phenomena": ["unicode"],
        "annotation_status": "verified",
        "reviewer": "test",
        "source_ref": "contract-v2",
        "usage_terms": "CC0"
    });
    std::fs::write(&dataset, case.to_string()).unwrap();

    let out = Command::new(bin)
        .args([
            "eval-words",
            store.to_str().unwrap(),
            dataset.to_str().unwrap(),
            "--check-utf16",
            "--limit",
            "16",
            "--format",
            "json",
            "-q",
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let json: Value = serde_json::from_slice(&out.stdout).unwrap();
    let result = &json["result"];
    assert_eq!(result["schema"], "reader-words-v1");
    assert_eq!(result["measured_call"], "HostSession::lookup_words");
    assert_eq!(result["options"]["limit"], 16);
    assert_eq!(result["options"]["without_particle_filter"], false);
    assert_eq!(result["options"]["normalized_spelling"], false);
    let tap = &result["variants"]["reader_extended"]["cases"][0]["positions"][0];
    assert_eq!(tap["position"]["utf8"], 4);
    assert_eq!(tap["position"]["utf16"], 2);
    assert_eq!(tap["resolved_rank"], 1);
    assert_eq!(tap["shown_rank"], 1);
    assert_eq!(tap["replay_diverged"], false);
}
