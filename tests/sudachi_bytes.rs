//! Sudachi opened from the bytes of `system.dic`, as the browser opens it from OPFS, against Sudachi opened by path.

use jp_dictionary::CancellationToken;
use jp_dictionary::{
    AnalysisMode, ContextAnalyzer, Engine, Error, ImportOptions, Importer, JapaneseLookupOptions,
    SudachiAnalyzer, Utf8Offset,
};
use std::assert_matches;
use std::path::{Path, PathBuf};
use std::sync::Arc;

fn small_dictionary() -> PathBuf {
    std::env::var_os("JP_SDK_SUDACHI_DICTIONARY")
        .map(Into::into)
        .unwrap_or_else(|| {
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../09-experimental/context-ranking/.venv/lib/python3.12/site-packages/sudachidict_small/resources/system.dic")
        })
}

fn core_dictionary() -> PathBuf {
    std::env::var_os("JP_SDK_SUDACHI_CORE_DICTIONARY")
        .map(Into::into)
        .unwrap_or_else(|| {
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../09-experimental/context-ranking/.venv/lib/python3.12/site-packages/sudachidict_core/resources/system.dic")
        })
}

#[test]
fn bytes_that_are_not_a_sudachi_dictionary_are_refused() {
    for bytes in [
        Vec::new(),
        b"not a sudachi dictionary".to_vec(),
        vec![0; 4096],
    ] {
        let error = SudachiAnalyzer::from_bytes(bytes).unwrap_err();
        assert_matches!(error, Error::ContextAnalysis(_), "{error:?}");
    }
}

#[test]
#[ignore = "requires SudachiDict small (JP_SDK_SUDACHI_DICTIONARY or the experiment's venv)"]
fn normalization_has_a_separate_length_limit_and_errors_do_not_poison_the_analyzer() {
    let analyzer = SudachiAnalyzer::open(small_dictionary()).unwrap();
    let text = "㍿".repeat(5462);
    assert!(text.len() < 49_149);
    let error = analyzer.analyze(&text).unwrap_err();
    assert_matches!(error, Error::ContextAnalysis(_));
    assert!(format!("{error:?}").contains("65535"));
    let tokens = analyzer.analyze("㍿猫").unwrap();
    assert!(tokens.iter().any(|token| token.span.range().is_empty()));
    for token in tokens {
        assert_eq!(&"㍿猫"[token.span.range()], token.surface);
    }
}

/// Every text of the eight frozen sets gives the same tokens either way.
#[test]
#[ignore = "requires SudachiDict small (JP_SDK_SUDACHI_DICTIONARY or the experiment's venv)"]
fn the_analyzer_from_bytes_tokenizes_as_the_one_from_a_path() {
    let path = small_dictionary();
    let by_path = SudachiAnalyzer::open(&path).unwrap();
    let from_bytes = SudachiAnalyzer::from_bytes(std::fs::read(&path).unwrap()).unwrap();
    let datasets =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../docs/datasets/context-retrieval-v3");
    let mut texts = 0;
    for entry in std::fs::read_dir(datasets).unwrap() {
        let file = entry.unwrap().path();
        if !file.to_string_lossy().ends_with(".inputs.jsonl") {
            continue;
        }
        for line in std::fs::read_to_string(&file).unwrap().lines() {
            let input: serde_json::Value = serde_json::from_str(line).unwrap();
            let text = input["source_text"].as_str().unwrap();
            assert_eq!(
                from_bytes.analyze(text).unwrap(),
                by_path.analyze(text).unwrap(),
                "{text}"
            );
            texts += 1;
        }
    }
    assert_eq!(texts, 1330);
}
#[test]
#[ignore = "requires SudachiDict small (JP_SDK_SUDACHI_DICTIONARY or the experiment's venv)"]
fn nested_splits_preserve_primary_tokens_and_original_spans() {
    let analyzer = SudachiAnalyzer::open(small_dictionary()).unwrap();
    for text in [
        "😀国家公務員です",
        "東京都へ行った",
        "じかんがたつ",
        "事故に遭う",
    ] {
        let result = analyzer.analyze_with_units(text).unwrap();
        assert_eq!(result.tokens, analyzer.analyze(text).unwrap());
        for unit in &result.units {
            assert!(result.tokens.iter().any(|token| token.span == unit.parent));
            assert!(unit.tokens.len() > 1);
            assert_eq!(
                unit.tokens.first().unwrap().span.start(),
                unit.parent.start()
            );
            assert_eq!(unit.tokens.last().unwrap().span.end(), unit.parent.end());
            for token in &unit.tokens {
                assert_eq!(text[token.span.range()], token.surface);
            }
            for pair in unit.tokens.windows(2) {
                assert_eq!(pair[0].span.end(), pair[1].span.start());
            }
        }
        if text.contains("国家公務員") {
            // Small already emits short units in C; core supplies them through A.
            assert!(
                result.tokens.iter().any(|token| token.surface == "公務")
                    || result
                        .units
                        .iter()
                        .any(|unit| unit.mode == jp_dictionary::AnalysisMode::A
                            && unit.tokens.iter().any(|token| token.surface == "公務"))
            );
        }
    }
}

#[test]
#[ignore = "requires SudachiDict core (JP_SDK_SUDACHI_CORE_DICTIONARY or the experiment's venv)"]
fn core_nested_splits_produce_zero_width_tokens_and_nested_search_succeeds() {
    let analyzer = Arc::new(SudachiAnalyzer::open(core_dictionary()).unwrap());
    let text = "㍿猫";
    let result = analyzer.analyze_with_units(text).unwrap();
    assert_eq!(result.tokens, analyzer.analyze(text).unwrap());
    assert!(
        !result
            .tokens
            .iter()
            .any(|token| token.span.range().is_empty())
    );
    let a_unit = result
        .units
        .iter()
        .find(|unit| unit.mode == AnalysisMode::A)
        .expect("core splits ㍿ into mode A units");
    assert_eq!(a_unit.tokens.len(), 2);
    assert_eq!(a_unit.tokens[0].surface, "㍿");
    assert_eq!(a_unit.tokens[0].span.range(), 0..3);
    assert_eq!(a_unit.tokens[1].surface, "");
    assert_eq!(a_unit.tokens[1].span.range(), 3..3);
    assert!(a_unit.tokens[1].span.range().is_empty());
    for unit in &result.units {
        assert!(result.tokens.iter().any(|token| token.span == unit.parent));
        assert!(unit.tokens.len() > 1);
        assert_eq!(
            unit.tokens.first().unwrap().span.start(),
            unit.parent.start()
        );
        assert_eq!(unit.tokens.last().unwrap().span.end(), unit.parent.end());
        for token in &unit.tokens {
            assert_eq!(text[token.span.range()], token.surface);
        }
        for pair in unit.tokens.windows(2) {
            assert_eq!(pair[0].span.end(), pair[1].span.start());
        }
    }

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    let zip = dir.path().join("dict.zip");
    super::common::write_zip(
        &zip,
        super::common::index("core-test"),
        &[(
            "term_bank_1.json",
            serde_json::to_vec(&serde_json::json!([
                ["猫", "ねこ", "", "", 0, ["cat"], 1, ""],
                ["㍿", "かぶしきがいしゃ", "", "", 0, ["company"], 2, ""]
            ]))
            .unwrap(),
        )],
    );
    Importer::new(&root)
        .unwrap()
        .import_yomitan(&zip, &ImportOptions::default())
        .unwrap();
    let engine = Engine::open(root).unwrap().with_context_analyzer(analyzer);
    let session = engine.session().unwrap();
    let mut options = JapaneseLookupOptions::default();
    options.context.rerank = true;
    options.context.nested_units = true;
    for (tap, term) in [(0, "㍿"), (3, "猫")] {
        let found = session
            .lookup_japanese_at(
                text,
                Utf8Offset::new(text, tap).unwrap(),
                &options,
                &CancellationToken::default(),
            )
            .unwrap();
        assert!(found.hits.iter().any(|hit| hit.hit.term == term));
        assert!(found.hits.iter().all(|hit| !hit.span.range().is_empty()));
    }
}
