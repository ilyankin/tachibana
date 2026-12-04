//! Context ranking with Sudachi over installed dictionaries; the core crate tests the ranking with fixed analyzers.

use jp_dictionary::CancellationToken;
use jp_dictionary::{
    ContextAnalyzer, Engine, ImportOptions, Importer, JapaneseLookupOptions, Utf8Offset,
    contract::{HostEngine, HostEngineOptions},
};
use jp_dictionary_sudachi::SudachiAnalyzer;
use serde_json::json;
use std::{fs::File, io::Write, path::Path, sync::Arc};
use zip::{ZipWriter, write::SimpleFileOptions};

fn install_rows(dir: &Path, rows: serde_json::Value) -> std::path::PathBuf {
    let source = dir.join("context.zip");
    let mut zip = ZipWriter::new(File::create(&source).unwrap());
    for (name, value) in [
        (
            "index.json",
            json!({"title": "context", "revision": "1", "format": 3}),
        ),
        ("term_bank_1.json", rows),
    ] {
        zip.start_file(name, SimpleFileOptions::default()).unwrap();
        zip.write_all(&serde_json::to_vec(&value).unwrap()).unwrap();
    }
    zip.finish().unwrap();
    let root = dir.join("store");
    Importer::open(&root)
        .unwrap()
        .import_file(&source, &ImportOptions::default())
        .unwrap();
    root
}

fn context_options() -> JapaneseLookupOptions {
    let mut options = JapaneseLookupOptions::default();
    options.context.rerank = true;
    options
}

/// Context ranking with the uninflected reading tier enabled.
fn reading_options() -> JapaneseLookupOptions {
    let mut options = context_options();
    options.context.reading_ranking = true;
    options
}

/// Replays the frozen experiment end to end: SDK Top-20, Sudachi C, context rules.
/// When the rules were ported (ADR 0010), the Top-20 pools and the context order matched the saved pools and the Python
/// predictor `boundaries_refined.predict(..., "combined")` 1330/1330. The deinflection of ADR 0020 changed pools and
/// the rules of ADR 0018-0023 changed orders on purpose, so the test now checks that context only permutes the pool and
/// counts the queries that differ from the saved data. The quality of the
/// order is measured on the frozen sets by `09-experimental/engine-comparison/score_profiles.py`.
/// Requires both installed dictionaries, the Jiten ZIP and SudachiDict small 20261015
/// (`JP_SDK_SUDACHI_DICTIONARY`).
#[test]
#[ignore = "requires Kolobok/NYARS installations, Jiten frequencies and SudachiDict small"]
fn replays_frozen_context_boundaries_v2_pools() {
    use serde_json::Value;
    use std::time::Instant;

    let root = crate::repository();
    let root = root.as_path();
    let datasets = root.join("../docs/datasets");
    let read = |path: &Path| -> Vec<Value> {
        std::fs::read_to_string(path)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    };
    let dictionary = crate::small_dictionary();
    let protocol: Value = serde_json::from_str(
        &std::fs::read_to_string(datasets.join("context-boundaries-v2/protocol.json")).unwrap(),
    )
    .unwrap();
    let digest = crate::common::sha256_hex(std::fs::read(&dictionary).unwrap());
    assert_eq!(digest, protocol["analyzer_dictionary_sha256"]);

    let analyzer: Arc<dyn ContextAnalyzer> = Arc::new(SudachiAnalyzer::open(&dictionary).unwrap());
    let frequency = Arc::new(
        crate::common::open_frequency(datasets.join("jiten-frequency/jiten-global-2026-10-21.zip"))
            .unwrap(),
    );
    // The frozen orders predate the optional morphology groups of ADR 0011-0013
    // and the orthographic normalizations of ADR 0014.
    let mut contextual = crate::common::presets::contextual_core();
    contextual.morphology.stem = false;
    contextual.morphology.connective = false;
    contextual.morphology.auxiliary = false;
    contextual.morphology.kansai = false;
    contextual.normalization = Some(crate::common::presets::context_retrieval_v3());
    let mut native = contextual.clone();
    native.context.rerank = false;
    let key = |bank: &Value, row: &Value, term: &Value, reading: &Value, span: Value| {
        json!([bank, row, term, reading, span])
    };
    let (mut total, mut reordered, mut fallbacks, mut promoted) = (0, 0, 0, 0);
    let (mut pools_changed, mut diverged) = (0, 0);
    let (mut native_ms, mut context_ms) = (Vec::new(), Vec::new());
    for name in [
        "v1-kolobok",
        "v1-nyars",
        "v2-kolobok",
        "v2-nyars",
        "pud-kolobok",
        "pud-nyars",
        "human-kolobok",
        "human-nyars",
    ] {
        let store = root.join("data").join(name.split('-').nth(1).unwrap());
        let session = Engine::open(store)
            .unwrap()
            .with_frequency(jp_dictionary::FrequencySource::Archive(Arc::clone(
                &frequency,
            )))
            .with_context_analyzer(Arc::clone(&analyzer))
            .session()
            .unwrap();
        let inputs = read(&datasets.join(format!("context-retrieval-v3/{name}.inputs.jsonl")));
        let pools =
            read(&datasets.join(format!("context-retrieval-v3/{name}.diverse.pools.jsonl")));
        let predictions =
            read(&datasets.join(format!("context-boundaries-v2/{name}.predictions.jsonl")));
        assert_eq!(inputs.len(), pools.len());
        assert_eq!(inputs.len(), predictions.len());
        for ((input, pool), prediction) in inputs.iter().zip(&pools).zip(&predictions) {
            assert_eq!(input["id"], pool["id"]);
            assert_eq!(input["id"], prediction["id"]);
            let text = input["source_text"].as_str().unwrap();
            let position =
                Utf8Offset::new(text, input["position"].as_u64().unwrap() as usize).unwrap();
            let saved: Vec<Value> = pool["pools"]["20"]["hits"]
                .as_array()
                .unwrap()
                .iter()
                .map(|h| {
                    let e = &h["entry"];
                    key(
                        &e["bank"],
                        &e["row"],
                        &e["term"],
                        &e["reading"],
                        h["span"].clone(),
                    )
                })
                .collect();
            let order = prediction["methods"]["combined"]["order"]
                .as_array()
                .unwrap();
            let expected: Vec<Value> = order
                .iter()
                .map(|i| saved[i.as_u64().unwrap() as usize].clone())
                .collect();
            let run = |options: &JapaneseLookupOptions, times: &mut Vec<f64>| {
                let started = Instant::now();
                let result = session
                    .lookup_japanese_at(text, position, options, &CancellationToken::default())
                    .unwrap();
                times.push(started.elapsed().as_secs_f64() * 1000.0);
                let hits: Vec<Value> = result
                    .hits
                    .iter()
                    .map(|f| {
                        key(
                            &json!(f.hit.source.bank),
                            &json!(f.hit.source.row),
                            &json!(f.hit.term),
                            &json!(f.hit.reading),
                            json!([f.span.start().get(), f.span.end().get()]),
                        )
                    })
                    .collect();
                (hits, result.context)
            };
            // Untimed warm-up, then alternate which path is measured first.
            let (baseline, _) = run(&native, &mut Vec::new());
            pools_changed += usize::from(baseline != saved);
            let (hits, context) = if total % 2 == 0 {
                run(&native, &mut native_ms);
                run(&contextual, &mut context_ms)
            } else {
                let found = run(&contextual, &mut context_ms);
                run(&native, &mut native_ms);
                found
            };
            // Context ranking only permutes the pool.
            let (mut sorted, mut pool) = (hits.clone(), baseline.clone());
            sorted.sort_by_key(Value::to_string);
            pool.sort_by_key(Value::to_string);
            assert_eq!(
                sorted, pool,
                "{name} {} context order is not a permutation",
                input["id"]
            );
            diverged += usize::from(hits != expected);
            let context = context.unwrap();
            total += 1;
            reordered += usize::from(context.reordered);
            fallbacks += usize::from(!context.fallbacks.is_empty());
            promoted += usize::from(!context.promotions.is_empty());
        }
    }
    assert_eq!(total, 1330);
    let p50 = |values: &mut Vec<f64>| {
        values.sort_by(f64::total_cmp);
        values[values.len() / 2]
    };
    eprintln!(
        "replayed {total} requests; reordered {reordered}; guarded {fallbacks}; promoted {promoted}; \
         Top-20 pool differs from the saved one in {pools_changed}, \
         order from the Python predictor in {diverged}; \
         lookup p50 native {:.3} ms, with context {:.3} ms",
        p50(&mut native_ms),
        p50(&mut context_ms)
    );
}

#[test]
#[ignore = "requires SudachiDict small (JP_SDK_SUDACHI_DICTIONARY)"]
fn sudachi_empty_token_does_not_replace_the_tapped_reading() {
    let dictionary = crate::small_dictionary();
    let analyzer = Arc::new(SudachiAnalyzer::open(dictionary).unwrap());
    let dir = tempfile::tempdir().unwrap();
    let root = install_rows(
        dir.path(),
        json!([
            ["角", "つの", null, "", 10, ["horn"], 1, ""],
            ["角", "かく", null, "", 5, ["angle"], 2, ""],
        ]),
    );
    let session = Engine::open(root)
        .unwrap()
        .with_context_analyzer(analyzer.clone())
        .session()
        .unwrap();
    for prefix in ["", "🍡"] {
        // Sudachi expands ㍘ into 0点; 点 has an empty original span at the start of the following word.
        let text = format!("{prefix}㍘角");
        let tap = text.find('角').unwrap();
        let tokens = analyzer.analyze(&text).unwrap();
        assert!(
            tokens
                .iter()
                .any(|token| token.span.range() == (tap..tap) && token.lemma == "点")
        );
        let offset = Utf8Offset::new(&text, tap).unwrap();
        let plain = session
            .lookup_japanese_at(
                &text,
                offset,
                &context_options(),
                &CancellationToken::default(),
            )
            .unwrap();
        assert_eq!(plain.hits[0].hit.reading, "つの");
        let found = session
            .lookup_japanese_at(
                &text,
                offset,
                &reading_options(),
                &CancellationToken::default(),
            )
            .unwrap();
        assert_eq!(found.hits[0].hit.reading, "かく");
        assert_eq!(found.hits[0].span.range(), tap..text.len());
    }
}

#[test]
#[ignore = "requires SudachiDict small (JP_SDK_SUDACHI_DICTIONARY)"]
fn the_word_of_the_analyzer_is_given_for_unknown_words_with_sudachi() {
    let dir = tempfile::tempdir().unwrap();
    // Install a dictionary that has NO entry for これ or こる
    let root = install_rows(
        dir.path(),
        json!([["猫", "ねこ", null, "", 0, ["cat"], 1, ""],]),
    );

    let engine = HostEngine::open(&root, &HostEngineOptions::default())
        .unwrap()
        .with_context_analyzer(Arc::new(
            SudachiAnalyzer::open(crate::small_dictionary()).unwrap(),
        ));
    let session = engine.session().unwrap();

    let request = jp_dictionary::contract::ReaderLookupRequest::new(
        1,
        "これは猫です".to_string(),
        0,
        jp_dictionary::contract::CoordinateUnit::Utf8Bytes,
    );

    let response = session.lookup_reader_cards(&request).unwrap();
    // No dictionary has これ, so there is no card; the analyzer's word is what the response has.
    assert!(response.cards.is_empty());
    let token = response.token.unwrap();
    assert_eq!(token.lemma, "これ");
    assert!(!token.oov);
    assert_eq!(token.tags[0].name, "代名詞");
    assert_eq!(token.tags[0].category, "partOfSpeech");
    assert_eq!(token.span.utf8.start, 0);
    assert_eq!(token.span.utf8.end, 6); // "これ" is 6 bytes in UTF-8
    assert_eq!(response.highlight, Some(token.span));
}

#[test]
#[ignore = "requires SudachiDict small (JP_SDK_SUDACHI_DICTIONARY)"]
fn sub_morpheme_fragment_filtering_and_normalized_retrieval() {
    let dir = tempfile::tempdir().unwrap();
    // Dictionary contains prefix 'こ' (which should NOT mask 'これ'), and kanji '今日'
    let root = install_rows(
        dir.path(),
        json!([
            ["子", "こ", null, "", 0, ["child"], 1, ""],
            ["今日", "きょう", null, "", 0, ["today"], 2, ""],
            ["猫", "ねこ", null, "", 10, ["cat"], 3, "P ichi news6k"],
        ]),
    );

    let engine = HostEngine::open(&root, &HostEngineOptions::default())
        .unwrap()
        .with_context_analyzer(Arc::new(
            SudachiAnalyzer::open(crate::small_dictionary()).unwrap(),
        ));
    let session = engine.session().unwrap();

    // 1. Tapping 'これ' in 'これは猫です' must NOT return 'こ' (child)
    let req1 = jp_dictionary::contract::ReaderLookupRequest::new(
        1,
        "これは猫です".to_string(),
        0,
        jp_dictionary::contract::CoordinateUnit::Utf8Bytes,
    );
    let res1 = session.lookup_reader_cards(&req1).unwrap();
    assert!(res1.cards.is_empty());
    let token1 = res1.token.unwrap();
    assert_eq!(token1.lemma, "これ");
    assert_eq!(res1.highlight, Some(token1.span));
    assert_eq!(token1.span.utf8.end, 6);

    // 2. Tapping kana 'きょう' in 'きょうは猫です' retrieves kanji '今日' from dictionary
    let req2 = jp_dictionary::contract::ReaderLookupRequest::new(
        2,
        "きょうは猫です".to_string(),
        0,
        jp_dictionary::contract::CoordinateUnit::Utf8Bytes,
    );
    let res2 = session.lookup_reader_cards(&req2).unwrap();
    assert_eq!(res2.cards.len(), 1);
    assert_eq!(res2.cards[0].word.term, "今日");
    assert_eq!(res2.highlight.unwrap().utf8.start, 0);
    assert_eq!(res2.highlight.unwrap().utf8.end, 9); // covers "きょう" in the source text
    assert_eq!(res2.cards[0].term_tags[0].name, "名詞");
    assert_eq!(res2.cards[0].term_tags[0].category, "partOfSpeech");

    // 3. Tapping '猫' in 'きょうは猫です' has the tags of the article under their own names (this dictionary has no tag
    //    bank, so no category), plus Sudachi POS tag '名詞'
    let req3 = jp_dictionary::contract::ReaderLookupRequest::new(
        3,
        "きょうは猫です".to_string(),
        12,
        jp_dictionary::contract::CoordinateUnit::Utf8Bytes,
    );
    let res3 = session.lookup_reader_cards(&req3).unwrap();
    assert_eq!(res3.cards.len(), 1);
    assert_eq!(res3.cards[0].word.term, "猫");
    let tag_names: Vec<&str> = res3.cards[0]
        .term_tags
        .iter()
        .map(|t| t.name.as_str())
        .collect();
    assert_eq!(tag_names, vec!["P", "ichi", "news6k", "名詞"]);
    let categories: Vec<&str> = res3.cards[0]
        .term_tags
        .iter()
        .map(|t| t.category.as_str())
        .collect();
    assert_eq!(categories, vec!["", "", "", "partOfSpeech"]);
}
