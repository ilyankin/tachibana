use jp_dictionary::{
    AnalyzedToken, ContextAnalyzer, ContextFallback, Engine, Error, ImportOptions, Importer,
    JapaneseLookupOptions, LookupSession, Utf8Offset, Utf8Span,
    contract::{
        ContractErrorCode, ContractJapaneseLookupOptions, CoordinateUnit, HostEngine,
        JapanesePositionLookupRequest,
    },
};
use serde_json::json;
use std::{fs::File, io::Write, path::Path, sync::Arc};
use zip::{ZipWriter, write::SimpleFileOptions};

/// Consecutive tokens (surface, first POS level, OOV) from the start of the text.
#[derive(Debug)]
struct Fixed(Vec<(&'static str, &'static str, bool)>);

impl ContextAnalyzer for Fixed {
    fn analyze(&self, text: &str) -> Result<Vec<AnalyzedToken>, Error> {
        let mut start = 0;
        self.0
            .iter()
            .map(|&(surface, pos, oov)| {
                let span = Utf8Span::new(text, start..start + surface.len())?;
                start += surface.len();
                Ok(AnalyzedToken {
                    surface: surface.to_owned(),
                    lemma: surface.to_owned(),
                    normalized: surface.to_owned(),
                    pos: [pos, "*", "*", "*", "*", "*"].map(str::to_owned).to_vec(),
                    span,
                    oov,
                })
            })
            .collect()
    }
}

#[derive(Debug)]
struct Failing;

impl ContextAnalyzer for Failing {
    fn analyze(&self, _: &str) -> Result<Vec<AnalyzedToken>, Error> {
        Err(Error::ContextAnalysis("analyzer unavailable".into()))
    }
}

#[derive(Debug)]
struct OutOfText;

impl ContextAnalyzer for OutOfText {
    fn analyze(&self, _: &str) -> Result<Vec<AnalyzedToken>, Error> {
        let longer = "日本語です";
        Ok(vec![AnalyzedToken {
            surface: "です".to_owned(),
            lemma: "です".to_owned(),
            normalized: "です".to_owned(),
            pos: vec!["助動詞".to_owned()],
            span: Utf8Span::new(longer, 9..15)?,
            oov: false,
        }])
    }
}

const TEXT: &str = "日本語";
const TAP: usize = 3; // 本

fn install(dir: &Path) -> std::path::PathBuf {
    install_rows(
        dir,
        json!([
            ["日本", "にほん", null, "", 0, ["Japan"], 1, ""],
            ["本", "ほん", null, "", 0, ["book"], 2, ""]
        ]),
    )
}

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
    Importer::new(&root)
        .unwrap()
        .import_yomitan(&source, &ImportOptions::default())
        .unwrap();
    root
}

fn session(dir: &Path, analyzer: Option<Arc<dyn ContextAnalyzer>>) -> LookupSession {
    let mut engine = Engine::open(install(dir)).unwrap();
    if let Some(analyzer) = analyzer {
        engine = engine.with_context_analyzer(analyzer);
    }
    engine.session().unwrap()
}

fn context_options() -> JapaneseLookupOptions {
    let mut options = JapaneseLookupOptions::default();
    options.context_ranking = true;
    options
}

fn terms(session: &mut LookupSession, options: &JapaneseLookupOptions) -> Vec<String> {
    let position = Utf8Offset::new(TEXT, TAP).unwrap();
    session
        .lookup_japanese_at(TEXT, position, options)
        .unwrap()
        .hits
        .into_iter()
        .map(|found| found.hit.term)
        .collect()
}

#[test]
fn analyzer_token_boundary_promotes_the_tapped_word() {
    let dir = tempfile::tempdir().unwrap();
    let analyzer = Fixed(vec![
        ("日", "名詞", false),
        ("本", "名詞", false),
        ("語", "名詞", false),
    ]);
    let mut session = session(dir.path(), Some(Arc::new(analyzer)));
    assert_eq!(
        terms(&mut session, &JapaneseLookupOptions::default()),
        ["日本", "本"]
    );
    let position = Utf8Offset::new(TEXT, TAP).unwrap();
    let result = session
        .lookup_japanese_at(TEXT, position, &context_options())
        .unwrap();
    let found: Vec<_> = result
        .hits
        .iter()
        .map(|found| (found.hit.term.as_str(), found.span.range()))
        .collect();
    assert_eq!(found, [("本", 3..6), ("日本", 0..6)]);
    let context = result.context.unwrap();
    assert!(context.reordered);
    assert!(context.fallbacks.is_empty());
}

/// Tokens with two POS levels, consecutive from the start of the text.
#[derive(Debug)]
struct Pos2(Vec<(&'static str, &'static str, &'static str)>);

impl ContextAnalyzer for Pos2 {
    fn analyze(&self, text: &str) -> Result<Vec<AnalyzedToken>, Error> {
        let mut start = 0;
        self.0
            .iter()
            .map(|&(surface, first, second)| {
                let span = Utf8Span::new(text, start..start + surface.len())?;
                start += surface.len();
                Ok(AnalyzedToken {
                    surface: surface.to_owned(),
                    lemma: surface.to_owned(),
                    normalized: surface.to_owned(),
                    pos: [first, second, "*", "*", "*", "*"]
                        .map(str::to_owned)
                        .to_vec(),
                    span,
                    oov: false,
                })
            })
            .collect()
    }
}

#[test]
fn a_tail_explained_by_the_hit_keeps_the_whole_inflected_word() {
    let text = "書けば";
    let dir = tempfile::tempdir().unwrap();
    let store = install_rows(
        dir.path(),
        json!([["書く", "かく", null, "v5", 0, ["write"], 1, ""]]),
    );
    let analyzer = Pos2(vec![("書け", "動詞", "一般"), ("ば", "助詞", "接続助詞")]);
    let mut session = Engine::open(store)
        .unwrap()
        .with_context_analyzer(Arc::new(analyzer))
        .session()
        .unwrap();
    let position = Utf8Offset::new(text, 0).unwrap();
    let native = session
        .lookup_japanese_at(text, position, &JapaneseLookupOptions::default())
        .unwrap();
    let spans: Vec<_> = native.hits.iter().map(|f| f.span.range()).collect();
    assert_eq!(spans[0], 0..9, "書けば (-ば) first");
    assert!(spans.contains(&(0..6)), "書け is also a hit");
    let result = session
        .lookup_japanese_at(text, position, &context_options())
        .unwrap();
    assert_eq!(result.hits[0].span.range(), 0..9);
    assert!(!result.context.unwrap().reordered);

    // Without the explaining inflection the analyzer boundary still wins.
    let mut legacy = context_options();
    legacy.connective_morphology = false;
    let result = session.lookup_japanese_at(text, position, &legacy).unwrap();
    assert_eq!(result.hits[0].span.range(), 0..6);
}

#[test]
fn guards_keep_the_lexical_order() {
    for (tokens, fallback) in [
        (
            vec![
                ("日", "名詞", false),
                ("本", "接尾辞", false),
                ("語", "名詞", false),
            ],
            ContextFallback::SuffixInsideLiteralWord,
        ),
        (
            vec![
                ("日", "名詞", false),
                ("本", "名詞", true),
                ("語", "名詞", false),
            ],
            ContextFallback::AnalyzerOov,
        ),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let mut session = session(dir.path(), Some(Arc::new(Fixed(tokens))));
        let position = Utf8Offset::new(TEXT, TAP).unwrap();
        let result = session
            .lookup_japanese_at(TEXT, position, &context_options())
            .unwrap();
        let found: Vec<_> = result.hits.iter().map(|f| f.hit.term.as_str()).collect();
        assert_eq!(found, ["日本", "本"]);
        let context = result.context.unwrap();
        assert!(!context.reordered);
        assert_eq!(context.fallbacks, [fallback]);
    }
}

#[test]
fn tap_outside_analyzer_tokens_keeps_the_order() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = session(
        dir.path(),
        Some(Arc::new(Fixed(vec![("日", "名詞", false)]))),
    );
    assert_eq!(terms(&mut session, &context_options()), ["日本", "本"]);
}

#[test]
fn context_ranking_is_opt_in_and_validated() {
    let dir = tempfile::tempdir().unwrap();
    let mut without = session(dir.path(), None);
    let position = Utf8Offset::new(TEXT, TAP).unwrap();
    assert!(
        without
            .lookup_japanese_at(TEXT, position, &JapaneseLookupOptions::default())
            .unwrap()
            .context
            .is_none()
    );
    assert!(matches!(
        without.lookup_japanese_at(TEXT, position, &context_options()),
        Err(Error::InvalidLookupOptions(_))
    ));

    let dir = tempfile::tempdir().unwrap();
    let mut session = session(dir.path(), Some(Arc::new(Fixed(Vec::new()))));
    assert!(matches!(
        session.lookup_japanese(TEXT, &context_options()),
        Err(Error::InvalidLookupOptions(_))
    ));
}

#[test]
fn analyzer_errors_and_foreign_spans_are_reported() {
    let dir = tempfile::tempdir().unwrap();
    let position = Utf8Offset::new(TEXT, TAP).unwrap();
    let mut failing = session(dir.path(), Some(Arc::new(Failing)));
    assert!(matches!(
        failing.lookup_japanese_at(TEXT, position, &context_options()),
        Err(Error::ContextAnalysis(_))
    ));
    let dir = tempfile::tempdir().unwrap();
    let mut foreign = session(dir.path(), Some(Arc::new(OutOfText)));
    assert!(matches!(
        foreign.lookup_japanese_at(TEXT, position, &context_options()),
        Err(Error::InvalidSpan { start: 9, end: 15 })
    ));
}

#[test]
fn host_contract_carries_context_ranking() {
    let dir = tempfile::tempdir().unwrap();
    let engine = Engine::open(install(dir.path()))
        .unwrap()
        .with_context_analyzer(Arc::new(Fixed(vec![
            ("日", "名詞", false),
            ("本", "名詞", false),
            ("語", "名詞", false),
        ])));
    let session = HostEngine::from_engine(engine).session().unwrap();
    let mut request = JapanesePositionLookupRequest {
        request_id: 7,
        text: TEXT.to_owned(),
        position: 1,
        unit: CoordinateUnit::Utf16CodeUnits,
        options: ContractJapaneseLookupOptions {
            context_ranking: true,
            ..Default::default()
        },
    };
    let response = session.lookup_japanese_at(&request).unwrap();
    assert_eq!(response.hits[0].hit.term, "本");
    assert!(response.context.as_ref().unwrap().reordered);
    let encoded = serde_json::to_value(&response).unwrap();
    assert_eq!(
        encoded["context"],
        json!({"reordered": true, "fallbacks": []})
    );

    let options: ContractJapaneseLookupOptions = serde_json::from_value(json!({
        "limit": 20, "max_word_chars": 32, "max_source_candidates": 1024,
        "max_candidates": 4096, "max_depth": 4, "normalization": null, "form_of": null
    }))
    .unwrap();
    assert!(!options.context_ranking);

    let dir = tempfile::tempdir().unwrap();
    let engine = Engine::open(install(dir.path()))
        .unwrap()
        .with_context_analyzer(Arc::new(Failing));
    let session = HostEngine::from_engine(engine).session().unwrap();
    request.request_id = 8;
    let error = session.lookup_japanese_at(&request).unwrap_err();
    assert_eq!(error.code, ContractErrorCode::ContextAnalysis);
    assert_eq!(error.request_id, Some(8));
}

/// Replays the frozen experiment end to end: SDK Top-20, Sudachi C, context rules.
/// Requires both installed dictionaries, the Jiten ZIP and SudachiDict small 20261015
/// (`JP_SDK_SUDACHI_DICTIONARY` or the experiment's venv).
#[cfg(feature = "sudachi")]
#[test]
#[ignore = "requires Kolobok/NYARS installations, Jiten frequencies and SudachiDict small"]
fn reproduces_frozen_context_boundaries_v2_orders() {
    use jp_dictionary::{FrequencyDictionary, SudachiAnalyzer};
    use serde_json::Value;
    use sha2::{Digest, Sha256};
    use std::time::Instant;

    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let datasets = root.join("../docs/datasets");
    let read = |path: &Path| -> Vec<Value> {
        std::fs::read_to_string(path)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    };
    let dictionary = std::env::var_os("JP_SDK_SUDACHI_DICTIONARY")
        .map(Into::into)
        .unwrap_or_else(|| {
            root.join("../09-experimental/context-ranking/.venv/lib/python3.12/site-packages/sudachidict_small/resources/system.dic")
        });
    let protocol: Value = serde_json::from_str(
        &std::fs::read_to_string(datasets.join("context-boundaries-v2/protocol.json")).unwrap(),
    )
    .unwrap();
    let digest = format!("{:x}", Sha256::digest(std::fs::read(&dictionary).unwrap()));
    assert_eq!(digest, protocol["analyzer_dictionary_sha256"]);

    let analyzer: Arc<dyn ContextAnalyzer> = Arc::new(SudachiAnalyzer::open(&dictionary).unwrap());
    let frequency = Arc::new(
        FrequencyDictionary::open_yomitan(
            datasets.join("jiten-frequency/jiten-global-2026-10-21.zip"),
        )
        .unwrap(),
    );
    // The frozen orders predate the optional morphology groups of ADR 0011-0013
    // and the orthographic normalizations of ADR 0014.
    let mut contextual = JapaneseLookupOptions::contextual();
    contextual.stem_morphology = false;
    contextual.connective_morphology = false;
    contextual.auxiliary_morphology = false;
    contextual.kansai_morphology = false;
    contextual.normalization = Some(jp_dictionary::NormalizationOptions::context_retrieval_v3());
    let mut native = contextual.clone();
    native.context_ranking = false;
    let key = |bank: &Value, row: &Value, term: &Value, reading: &Value, span: Value| {
        json!([bank, row, term, reading, span])
    };
    let (mut total, mut reordered, mut fallbacks) = (0, 0, 0);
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
        let mut session = Engine::open(store)
            .unwrap()
            .with_frequency_dictionary(Arc::clone(&frequency))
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
            let mut run = |options: &JapaneseLookupOptions, times: &mut Vec<f64>| {
                let started = Instant::now();
                let result = session.lookup_japanese_at(text, position, options).unwrap();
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
            assert_eq!(baseline, saved, "{name} {} native pool", input["id"]);
            let (hits, context) = if total % 2 == 0 {
                run(&native, &mut native_ms);
                run(&contextual, &mut context_ms)
            } else {
                let found = run(&contextual, &mut context_ms);
                run(&native, &mut native_ms);
                found
            };
            assert_eq!(hits, expected, "{name} {} context order", input["id"]);
            let context = context.unwrap();
            let combined = &prediction["methods"]["combined"];
            let mut reasons = Vec::new();
            if combined["fallback"] == true {
                reasons.push("InflectionPosConflict");
            }
            for reason in combined["confidence_reasons"].as_array().unwrap() {
                reasons.push(match reason.as_str().unwrap() {
                    "raw_analyzer_oov" => "AnalyzerOov",
                    "raw_analyzer_changes_normalized_span" => "UnsupportedNormalizedSpan",
                    other => panic!("unknown reason {other}"),
                });
            }
            if combined["direct_entry_particle_guard"] == true {
                reasons.push("ParticleInsideLiteralWord");
            }
            for reason in combined["whole_entry_protection"].as_array().unwrap() {
                reasons.push(match reason.as_str().unwrap() {
                    "suffix_inside_literal_dictionary_word" => "SuffixInsideLiteralWord",
                    "fragment_of_literal_formof_entry" => "LiteralFormOfFragment",
                    "same_article_same_normalized_key_shortening" => "SameArticleNormalization",
                    other => panic!("unknown reason {other}"),
                });
            }
            assert_eq!(
                serde_json::to_value(&context.fallbacks).unwrap(),
                json!(reasons),
                "{name} {} fallbacks",
                input["id"]
            );
            total += 1;
            reordered += usize::from(context.reordered);
            fallbacks += usize::from(!context.fallbacks.is_empty());
        }
    }
    assert_eq!(total, 1330);
    let p50 = |values: &mut Vec<f64>| {
        values.sort_by(f64::total_cmp);
        values[values.len() / 2]
    };
    eprintln!(
        "replayed {total} requests; reordered {reordered}; guarded {fallbacks}; \
         lookup p50 native {:.3} ms, with context {:.3} ms",
        p50(&mut native_ms),
        p50(&mut context_ms)
    );
}
