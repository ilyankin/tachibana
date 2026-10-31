//! Sudachi opened from the bytes of `system.dic`, as the browser opens it from OPFS, against Sudachi opened by path.

use jp_dictionary::{ContextAnalyzer, Error, SudachiAnalyzer};
use std::path::{Path, PathBuf};

fn small_dictionary() -> PathBuf {
    std::env::var_os("JP_SDK_SUDACHI_DICTIONARY")
        .map(Into::into)
        .unwrap_or_else(|| {
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../09-experimental/context-ranking/.venv/lib/python3.12/site-packages/sudachidict_small/resources/system.dic")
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
        assert!(matches!(error, Error::ContextAnalysis(_)), "{error:?}");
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
