use jp_dictionary::CancellationToken;
use jp_dictionary::{
    AnalyzedToken, ContextAnalyzer, ContextFallback, ContextPolicies, ContextPromotion, Engine,
    Error, ImportOptions, Importer, JapaneseLookupOptions, LookupSession, Utf8Offset, Utf8Span,
    contract::{CoordinateUnit, HostEngine, JapanesePositionLookupRequest},
};
use serde_json::json;
use std::assert_matches;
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
                Ok(AnalyzedToken::new(
                    surface.to_owned(),
                    surface.to_owned(),
                    surface.to_owned(),
                    [pos, "*", "*", "*", "*", "*"].map(str::to_owned).to_vec(),
                    span,
                    oov,
                ))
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
struct CancelledAnalyzer;

impl ContextAnalyzer for CancelledAnalyzer {
    fn analyze(&self, _: &str) -> Result<Vec<AnalyzedToken>, Error> {
        Err(Error::Cancelled)
    }
}

#[derive(Debug)]
struct OutOfText;

impl ContextAnalyzer for OutOfText {
    fn analyze(&self, _: &str) -> Result<Vec<AnalyzedToken>, Error> {
        let longer = "日本語です";
        Ok(vec![AnalyzedToken::new(
            "です".to_owned(),
            "です".to_owned(),
            "です".to_owned(),
            vec!["助動詞".to_owned()],
            Utf8Span::new(longer, 9..15)?,
            false,
        )])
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
    options.context.rerank = true;
    options
}

/// Context ranking with the uninflected reading tier enabled.
fn reading_options() -> JapaneseLookupOptions {
    let mut options = context_options();
    options.context.reading_ranking = true;
    options
}

fn terms(session: &LookupSession, options: &JapaneseLookupOptions) -> Vec<String> {
    let position = Utf8Offset::new(TEXT, TAP).unwrap();
    session
        .lookup_japanese_at(TEXT, position, options, &CancellationToken::default())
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
    let session = session(dir.path(), Some(Arc::new(analyzer)));
    assert_eq!(
        terms(&session, &JapaneseLookupOptions::default()),
        ["日本", "本"]
    );
    let position = Utf8Offset::new(TEXT, TAP).unwrap();
    let result = session
        .lookup_japanese_at(
            TEXT,
            position,
            &context_options(),
            &CancellationToken::default(),
        )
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
                Ok(AnalyzedToken::new(
                    surface.to_owned(),
                    surface.to_owned(),
                    surface.to_owned(),
                    [first, second, "*", "*", "*", "*"]
                        .map(str::to_owned)
                        .to_vec(),
                    span,
                    false,
                ))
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
    for empty_before in [false, true] {
        let mut tokens = vec![("書け", "動詞", "一般"), ("ば", "助詞", "接続助詞")];
        if empty_before {
            tokens.insert(0, ("", "名詞", "一般"));
        }
        let analyzer = Pos2(tokens);
        let session = Engine::open(&store)
            .unwrap()
            .with_context_analyzer(Arc::new(analyzer))
            .session()
            .unwrap();
        let position = Utf8Offset::new(text, 0).unwrap();
        let native = session
            .lookup_japanese_at(
                text,
                position,
                &JapaneseLookupOptions::default(),
                &CancellationToken::default(),
            )
            .unwrap();
        let spans: Vec<_> = native.hits.iter().map(|f| f.span.range()).collect();
        assert_eq!(spans[0], 0..9, "書けば (-ば) first");
        assert!(spans.contains(&(0..6)), "書け is also a hit");
        let result = session
            .lookup_japanese_at(
                text,
                position,
                &context_options(),
                &CancellationToken::default(),
            )
            .unwrap();
        assert_eq!(result.hits[0].span.range(), 0..9);
        assert!(!result.context.unwrap().reordered);

        // Without the explaining inflection the analyzer boundary still wins.
        let mut legacy = context_options();
        legacy.morphology.connective = false;
        let result = session
            .lookup_japanese_at(text, position, &legacy, &CancellationToken::default())
            .unwrap();
        assert_eq!(result.hits[0].span.range(), 0..6);
    }
}

#[derive(Debug)]
struct Tokens(Vec<AnalyzedToken>);

impl ContextAnalyzer for Tokens {
    fn analyze(&self, _: &str) -> Result<Vec<AnalyzedToken>, Error> {
        Ok(self.0.clone())
    }
}

fn expression_tokens(text: &str, rows: &[(&str, &str, &str, &str)]) -> Vec<AnalyzedToken> {
    let mut start = 0;
    rows.iter()
        .map(|&(surface, lemma, first, second)| {
            let span = Utf8Span::new(text, start..start + surface.len()).unwrap();
            start += surface.len();
            AnalyzedToken::new(
                surface,
                lemma,
                lemma,
                [first, second, "*", "*", "*", "*"]
                    .map(str::to_owned)
                    .to_vec(),
                span,
                false,
            )
        })
        .collect()
}

fn seeing_tokens(text: &str) -> Vec<AnalyzedToken> {
    expression_tokens(
        text,
        &[
            ("見", "見る", "動詞", "非自立可能"),
            ("に", "に", "助詞", "格助詞"),
            ("行き", "行く", "動詞", "非自立可能"),
            ("まし", "ます", "助動詞", "*"),
            ("た", "た", "助動詞", "*"),
        ],
    )
}

fn expression_session(
    dir: &Path,
    tokens: Vec<AnalyzedToken>,
    extra: serde_json::Value,
) -> LookupSession {
    let mut rows = vec![
        json!(["見に行く", "みにいく", null, "v5", 0, ["go to see"], 1, ""]),
        json!(["見る", "みる", null, "v1", 0, ["see"], 2, ""]),
        json!(["行く", "いく", null, "v5", 0, ["go"], 3, ""]),
        json!(["に", "に", null, "", 0, ["particle"], 4, ""]),
    ];
    rows.extend(extra.as_array().unwrap().iter().cloned());
    Engine::open(install_rows(dir, json!(rows)))
        .unwrap()
        .with_context_analyzer(Arc::new(Tokens(tokens)))
        .session()
        .unwrap()
}

#[test]
fn a_gap_in_the_analysis_does_not_confirm_an_expression() {
    // The other cases of words and expressions under the tap are in tests/cases/tap.md (tests/tap.rs); its notation
    // cannot leave a token out.
    let text = "見に行きました";
    let mut tokens = seeing_tokens(text);
    tokens.remove(1);
    let dir = tempfile::tempdir().unwrap();
    let session = expression_session(dir.path(), tokens, json!([]));
    let found = session
        .lookup_japanese_at(
            text,
            Utf8Offset::new(text, 0).unwrap(),
            &context_options(),
            &CancellationToken::default(),
        )
        .unwrap();
    assert_eq!(found.hits[0].hit.term, "見る");
    assert!(
        !found
            .context
            .unwrap()
            .promotions
            .contains(&ContextPromotion::DictionaryExpressionAtStart)
    );
}

fn frequency_archive(dir: &Path, rows: serde_json::Value) -> std::path::PathBuf {
    let path = dir.join("frequency.zip");
    let mut zip = ZipWriter::new(File::create(&path).unwrap());
    for (name, value) in [
        (
            "index.json",
            json!({"title": "Frequency Fixture", "revision": "1", "format": 3, "frequencyMode": "rank-based", "attribution": "Fixture"}),
        ),
        ("term_meta_bank_1.json", rows),
    ] {
        zip.start_file(name, SimpleFileOptions::default()).unwrap();
        zip.write_all(&serde_json::to_vec(&value).unwrap()).unwrap();
    }
    zip.finish().unwrap();
    path
}

#[test]
fn the_confirmed_phrase_leads_the_cards_of_its_span_over_an_inflected_homophone() {
    // 見るにつけ: に付け (read につけ) is the phrase; 似つく reaches the same span as the imperative につけ, and the more
    // frequent 似つく comes first in the guarded frequency order.
    let text = "見るにつけ";
    let tokens = expression_tokens(
        text,
        &[
            ("見る", "見る", "動詞", "一般"),
            ("に", "に", "助詞", "格助詞"),
            ("つけ", "付ける", "動詞", "一般"),
        ],
    );
    let dir = tempfile::tempdir().unwrap();
    let frequency = crate::common::open_frequency(frequency_archive(
        dir.path(),
        json!([
            ["似つく", "freq", 100],
            ["に付け", "freq", 90000],
            ["に", "freq", 1]
        ]),
    ))
    .unwrap();
    let root = install_rows(
        dir.path(),
        json!([
            ["似つく", "につく", null, "v5", 0, ["to resemble"], 5, ""],
            ["に付け", "につけ", null, "", 0, ["every time"], 6, ""],
            ["に", "に", null, "", 0, ["at"], 7, ""],
        ]),
    );
    let session = Engine::open(root)
        .unwrap()
        .with_frequency(jp_dictionary::FrequencySource::Archive(Arc::new(frequency)))
        .with_context_analyzer(Arc::new(Tokens(tokens)))
        .session()
        .unwrap();
    let tap = Utf8Offset::new(text, text.find("に").unwrap()).unwrap();
    let mut plain = jp_dictionary::eval::presets::contextual_core();
    plain.context.rerank = false;
    let before = session
        .lookup_japanese_at(text, tap, &plain, &CancellationToken::default())
        .unwrap();
    let span: Vec<_> = before
        .hits
        .iter()
        .filter(|h| h.span.range() == (6..text.len()))
        .map(|h| h.hit.term.as_str())
        .collect();
    assert_eq!(
        span.first(),
        Some(&"似つく"),
        "the frequency order starts with the homophone: {span:?}"
    );
    let found = session
        .lookup_japanese_at(
            text,
            tap,
            &jp_dictionary::eval::presets::contextual_core(),
            &CancellationToken::default(),
        )
        .unwrap();
    assert_eq!(found.hits[0].hit.term, "に付け");
    assert!(
        found
            .context
            .unwrap()
            .promotions
            .contains(&ContextPromotion::DictionaryExpressionAtStart)
    );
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
        let session = session(dir.path(), Some(Arc::new(Fixed(tokens))));
        let position = Utf8Offset::new(TEXT, TAP).unwrap();
        let result = session
            .lookup_japanese_at(
                TEXT,
                position,
                &context_options(),
                &CancellationToken::default(),
            )
            .unwrap();
        let found: Vec<_> = result.hits.iter().map(|f| f.hit.term.as_str()).collect();
        assert_eq!(found, ["日本", "本"]);
        let context = result.context.unwrap();
        assert!(!context.reordered);
        assert_eq!(context.fallbacks, [fallback]);
    }
}

#[test]
fn empty_tokens_do_not_supply_the_tapped_tokens_oov_or_part_of_speech() {
    for (empty_pos, empty_oov, tapped_pos, tapped_oov, expected, fallback) in [
        ("名詞", true, "名詞", false, ["本", "日本"], None),
        (
            "名詞",
            false,
            "名詞",
            true,
            ["日本", "本"],
            Some(ContextFallback::AnalyzerOov),
        ),
        (
            "名詞",
            false,
            "接尾辞",
            false,
            ["日本", "本"],
            Some(ContextFallback::SuffixInsideLiteralWord),
        ),
        ("接尾辞", false, "名詞", false, ["本", "日本"], None),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let analyzer = Fixed(vec![
            ("日", "名詞", false),
            ("", empty_pos, empty_oov),
            ("本", tapped_pos, tapped_oov),
            ("語", "名詞", false),
        ]);
        let session = session(dir.path(), Some(Arc::new(analyzer)));
        let found = session
            .lookup_japanese_at(
                TEXT,
                Utf8Offset::new(TEXT, TAP).unwrap(),
                &context_options(),
                &CancellationToken::default(),
            )
            .unwrap();
        let terms: Vec<_> = found.hits.iter().map(|hit| hit.hit.term.as_str()).collect();
        assert_eq!(
            terms, expected,
            "{empty_pos}, empty OOV={empty_oov}, {tapped_pos}, tapped OOV={tapped_oov}"
        );
        let context = found.context.unwrap();
        assert_eq!(context.fallbacks, fallback.into_iter().collect::<Vec<_>>());
        assert_eq!(context.reordered, expected[0] == "本");
    }
}

#[test]
fn tap_outside_analyzer_tokens_keeps_the_order() {
    let dir = tempfile::tempdir().unwrap();
    let session = session(
        dir.path(),
        Some(Arc::new(Fixed(vec![("日", "名詞", false)]))),
    );
    assert_eq!(terms(&session, &context_options()), ["日本", "本"]);
}

#[test]
fn context_ranking_is_opt_in_and_validated() {
    let dir = tempfile::tempdir().unwrap();
    let without = session(dir.path(), None);
    let position = Utf8Offset::new(TEXT, TAP).unwrap();
    assert!(
        without
            .lookup_japanese_at(
                TEXT,
                position,
                &JapaneseLookupOptions::default(),
                &CancellationToken::default()
            )
            .unwrap()
            .context
            .is_none()
    );
    assert_matches!(
        without.lookup_japanese_at(
            TEXT,
            position,
            &context_options(),
            &CancellationToken::default()
        ),
        Err(Error::InvalidLookupOptions(_))
    );

    let dir = tempfile::tempdir().unwrap();
    let session = session(dir.path(), Some(Arc::new(Fixed(Vec::new()))));
    assert_matches!(
        session.lookup_japanese(TEXT, &context_options(), &CancellationToken::default()),
        Err(Error::InvalidLookupOptions(_))
    );

    // Each policy that adjusts the context order needs context ranking.
    let policies: [fn(&mut ContextPolicies); 4] = [
        |context| context.reading_ranking = true,
        |context| context.particle_pairs = true,
        |context| context.kana_expressions = true,
        |context| context.particle_capture = true,
    ];
    for enable in policies {
        let mut options = JapaneseLookupOptions::default();
        enable(&mut options.context);
        assert_matches!(
            session.lookup_japanese_at(TEXT, position, &options, &CancellationToken::default()),
            Err(Error::InvalidLookupOptions(_))
        );
    }
}

#[test]
fn analyzer_failures_keep_dictionary_hits_and_foreign_spans_are_reported() {
    let dir = tempfile::tempdir().unwrap();
    let position = Utf8Offset::new(TEXT, TAP).unwrap();
    let failing = session(dir.path(), Some(Arc::new(Failing)));
    let mut options = context_options();
    options.context.filter_katakana_names = true;
    options.context.nested_units = true;
    options.context.reading_ranking = true;
    options.context.particle_pairs = true;
    let result = failing
        .lookup_japanese_at(TEXT, position, &options, &CancellationToken::default())
        .unwrap();
    assert_eq!(result.hits[0].hit.term, "日本");
    assert!(result.context.is_none());
    let dir = tempfile::tempdir().unwrap();
    let foreign = session(dir.path(), Some(Arc::new(OutOfText)));
    assert_matches!(
        foreign.lookup_japanese_at(
            TEXT,
            position,
            &context_options(),
            &CancellationToken::default()
        ),
        Err(Error::InvalidSpan { start: 9, end: 15 })
    );
    let dir = tempfile::tempdir().unwrap();
    let cancelled = session(dir.path(), Some(Arc::new(CancelledAnalyzer)));
    assert_matches!(
        cancelled.lookup_japanese_at(
            TEXT,
            position,
            &context_options(),
            &CancellationToken::default()
        ),
        Err(Error::Cancelled)
    );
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
        options: JapaneseLookupOptions {
            context: ContextPolicies {
                rerank: true,
                ..Default::default()
            },
            ..Default::default()
        },
    };
    let response = session.lookup_japanese_at(&request).unwrap();
    assert_eq!(response.hits[0].hit.term, "本");
    assert!(response.context.as_ref().unwrap().reordered);
    let encoded = serde_json::to_value(&response).unwrap();
    assert_eq!(
        encoded["context"],
        json!({"reordered": true, "fallbacks": [], "promotions": []})
    );

    let options: JapaneseLookupOptions = serde_json::from_value(json!({
        "limit": 20, "max_word_chars": 32, "max_source_candidates": 1024,
        "max_candidates": 4096, "max_depth": 4, "normalization": null, "form_of": null
    }))
    .unwrap();
    assert!(!options.context.rerank);

    let dir = tempfile::tempdir().unwrap();
    let engine = Engine::open(install(dir.path()))
        .unwrap()
        .with_context_analyzer(Arc::new(Failing));
    let session = HostEngine::from_engine(engine).session().unwrap();
    request.request_id = 8;
    let fallback = session.lookup_japanese_at(&request).unwrap();
    assert_eq!(fallback.request_id, 8);
    assert!(fallback.context.is_none());
    request.options.context.rerank = false;
    assert_eq!(fallback, session.lookup_japanese_at(&request).unwrap());
}

#[test]
fn a_transient_analyzer_failure_is_retried_on_the_next_request() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[derive(Debug)]
    struct Flaky(Arc<AtomicUsize>);
    impl ContextAnalyzer for Flaky {
        fn analyze(&self, text: &str) -> Result<Vec<AnalyzedToken>, Error> {
            if self.0.fetch_add(1, Ordering::SeqCst) == 0 {
                return Err(Error::ContextAnalysis("temporarily unavailable".into()));
            }
            Fixed(vec![
                ("日", "名詞", false),
                ("本", "名詞", false),
                ("語", "名詞", false),
            ])
            .analyze(text)
        }
    }
    let dir = tempfile::tempdir().unwrap();
    let calls = Arc::new(AtomicUsize::new(0));
    let session = session(dir.path(), Some(Arc::new(Flaky(calls.clone()))));
    let position = Utf8Offset::new(TEXT, TAP).unwrap();
    let fallback = session
        .lookup_japanese_at(
            TEXT,
            position,
            &context_options(),
            &CancellationToken::default(),
        )
        .unwrap();
    assert_eq!(fallback.hits[0].hit.term, "日本");
    assert!(fallback.context.is_none());
    for _ in 0..2 {
        let recovered = session
            .lookup_japanese_at(
                TEXT,
                position,
                &context_options(),
                &CancellationToken::default(),
            )
            .unwrap();
        assert_eq!(recovered.hits[0].hit.term, "本");
        assert!(recovered.context.is_some());
    }
    assert_eq!(calls.load(Ordering::SeqCst), 2);
}

/// Replays the frozen experiment end to end: SDK Top-20, Sudachi C, context rules.
/// When the rules were ported (ADR 0010), the Top-20 pools and the context order matched the saved pools and the Python
/// predictor `boundaries_refined.predict(..., "combined")` 1330/1330. The deinflection of ADR 0020 changed pools and
/// the rules of ADR 0018-0023 changed orders on purpose, so the test now checks that context only permutes the pool and
/// counts the queries that differ from the saved data. The quality of the
/// order is measured on the frozen sets by `09-experimental/engine-comparison/score_profiles.py`.
/// Requires both installed dictionaries, the Jiten ZIP and SudachiDict small 20261015
/// (`JP_SDK_SUDACHI_DICTIONARY` or the experiment's venv).
#[cfg(feature = "sudachi")]
#[test]
#[ignore = "requires Kolobok/NYARS installations, Jiten frequencies and SudachiDict small"]
fn replays_frozen_context_boundaries_v2_pools() {
    use jp_dictionary::SudachiAnalyzer;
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
        crate::common::open_frequency(datasets.join("jiten-frequency/jiten-global-2026-10-21.zip"))
            .unwrap(),
    );
    // The frozen orders predate the optional morphology groups of ADR 0011-0013
    // and the orthographic normalizations of ADR 0014.
    let mut contextual = jp_dictionary::eval::presets::contextual_core();
    contextual.morphology.stem = false;
    contextual.morphology.connective = false;
    contextual.morphology.auxiliary = false;
    contextual.morphology.kansai = false;
    contextual.normalization = Some(jp_dictionary::eval::presets::context_retrieval_v3());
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
fn session_caches_context_analysis_for_repeated_taps_in_the_same_text() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[derive(Debug)]
    struct CountingAnalyzer(Arc<AtomicUsize>);

    impl ContextAnalyzer for CountingAnalyzer {
        fn analyze(&self, text: &str) -> Result<Vec<AnalyzedToken>, Error> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Ok(vec![AnalyzedToken::new(
                text.to_owned(),
                text.to_owned(),
                text.to_owned(),
                vec!["名詞".to_owned()],
                Utf8Span::new(text, 0..text.len())?,
                false,
            )])
        }
    }

    let dir = tempfile::tempdir().unwrap();
    let count = Arc::new(AtomicUsize::new(0));
    let session = session(dir.path(), Some(Arc::new(CountingAnalyzer(count.clone()))));
    let options = context_options();

    for offset in [0, 3, 0] {
        let pos = Utf8Offset::new(TEXT, offset).unwrap();
        session
            .lookup_japanese_at(TEXT, pos, &options, &CancellationToken::default())
            .unwrap();
    }
    assert_eq!(count.load(Ordering::SeqCst), 1);

    let other = "日本";
    let pos = Utf8Offset::new(other, 0).unwrap();
    session
        .lookup_japanese_at(other, pos, &options, &CancellationToken::default())
        .unwrap();
    assert_eq!(count.load(Ordering::SeqCst), 2);
}

#[test]
fn a_pronoun_token_keeps_the_conjugated_homophone_below_it() {
    let dir = tempfile::tempdir().unwrap();
    let root = install_rows(
        dir.path(),
        json!([
            ["これ", "これ", null, "", 0, ["this"], 1, ""],
            ["凝る", "こる", null, "v5", 0, ["stiff"], 2, ""],
        ]),
    );

    #[derive(Debug)]
    struct PronounAnalyzer;
    impl ContextAnalyzer for PronounAnalyzer {
        fn analyze(&self, text: &str) -> Result<Vec<AnalyzedToken>, Error> {
            Ok(vec![
                AnalyzedToken::new(
                    "これ",
                    "これ",
                    "これ",
                    vec![
                        "代名詞".into(),
                        "*".into(),
                        "*".into(),
                        "*".into(),
                        "*".into(),
                        "*".into(),
                    ],
                    Utf8Span::new(text, 0..6)?,
                    false,
                )
                .with_reading("コレ"),
                AnalyzedToken::new(
                    "は",
                    "は",
                    "は",
                    vec![
                        "助詞".into(),
                        "係助詞".into(),
                        "*".into(),
                        "*".into(),
                        "*".into(),
                        "*".into(),
                    ],
                    Utf8Span::new(text, 6..9)?,
                    false,
                )
                .with_reading("ワ"),
            ])
        }
    }

    let session = Engine::open(&root)
        .unwrap()
        .with_context_analyzer(Arc::new(PronounAnalyzer))
        .session()
        .unwrap();

    let text = "これは";
    let pos = Utf8Offset::new(text, 0).unwrap();
    let results = session
        .lookup_japanese_at(text, pos, &context_options(), &CancellationToken::default())
        .unwrap();
    assert!(!results.hits.is_empty());
    assert_eq!(results.hits[0].hit.term, "これ");
    assert_eq!(results.hits[0].hit.reading, "これ");
}

#[test]
fn analyzer_reading_disambiguates_readings() {
    let dir = tempfile::tempdir().unwrap();
    let root = install_rows(
        dir.path(),
        json!([
            ["角", "つの", null, "", 10, ["horn"], 1, ""],
            ["角", "かど", null, "", 5, ["corner"], 2, ""],
        ]),
    );

    #[derive(Debug)]
    struct CornerAnalyzer {
        empty_before: bool,
    }
    impl ContextAnalyzer for CornerAnalyzer {
        fn analyze(&self, text: &str) -> Result<Vec<AnalyzedToken>, Error> {
            let mut tokens = vec![
                AnalyzedToken::new(
                    "角",
                    "角",
                    "角",
                    vec![
                        "名詞".into(),
                        "普通名詞".into(),
                        "一般".into(),
                        "*".into(),
                        "*".into(),
                        "*".into(),
                    ],
                    Utf8Span::new(text, 0..3)?,
                    false,
                )
                .with_reading("カド"),
            ];
            if self.empty_before {
                tokens.insert(
                    0,
                    AnalyzedToken::new(
                        "",
                        "",
                        "",
                        vec!["名詞".into()],
                        Utf8Span::new(text, 0..0)?,
                        false,
                    )
                    .with_reading("ツノ"),
                );
            }
            Ok(tokens)
        }
    }

    for empty_before in [false, true] {
        let session = Engine::open(&root)
            .unwrap()
            .with_context_analyzer(Arc::new(CornerAnalyzer { empty_before }))
            .session()
            .unwrap();

        let text = "角";
        let pos = Utf8Offset::new(text, 0).unwrap();
        let results = session
            .lookup_japanese_at(text, pos, &reading_options(), &CancellationToken::default())
            .unwrap();
        assert!(!results.hits.is_empty());
        // Even though "つの" has higher score (10 vs 5), analyzer reading "カド" promotes "かど":
        assert_eq!(results.hits[0].hit.reading, "かど");
        // The tier is a policy: context ranking alone leaves the order of the dictionary.
        let plain = session
            .lookup_japanese_at(text, pos, &context_options(), &CancellationToken::default())
            .unwrap();
        assert_eq!(plain.hits[0].hit.reading, "つの");
    }
}

#[cfg(feature = "sudachi")]
#[test]
#[ignore = "requires SudachiDict small (JP_SDK_SUDACHI_DICTIONARY or the experiment's venv)"]
fn sudachi_empty_token_does_not_replace_the_tapped_reading() {
    let dictionary = std::env::var_os("JP_SDK_SUDACHI_DICTIONARY")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join(
            "../09-experimental/context-ranking/.venv/lib/python3.12/site-packages/sudachidict_small/resources/system.dic",
        ));
    let analyzer = Arc::new(jp_dictionary::SudachiAnalyzer::open(dictionary).unwrap());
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
fn the_reading_of_a_conjugated_token_does_not_pick_an_entry_of_its_lemma() {
    let dir = tempfile::tempdir().unwrap();
    // Two entries of the lemma 読む; the second has the reading of the inflected form itself.
    let root = install_rows(
        dir.path(),
        json!([
            ["読む", "よむ", null, "v5", 5, ["read"], 1, ""],
            ["読む", "よんだ", null, "", 1, ["odd reading"], 2, ""],
        ]),
    );

    // よんだ is the past of 読む. The analyzer reads the form (ヨンダ), which says nothing about the entry's reading.
    #[derive(Debug)]
    struct PastAnalyzer(&'static str);
    impl ContextAnalyzer for PastAnalyzer {
        fn analyze(&self, text: &str) -> Result<Vec<AnalyzedToken>, Error> {
            Ok(vec![
                AnalyzedToken::new(
                    "よんだ",
                    "読む",
                    "読む",
                    ["動詞", "一般", "*", "*", "五段-マ行", "連用形-撥音便"]
                        .map(str::to_owned)
                        .to_vec(),
                    Utf8Span::new(text, 0..9)?,
                    false,
                )
                .with_reading(self.0),
            ])
        }
    }

    let first_reading = |reading: &'static str| {
        let session = Engine::open(&root)
            .unwrap()
            .with_context_analyzer(Arc::new(PastAnalyzer(reading)))
            .session()
            .unwrap();
        let text = "よんだ";
        let pos = Utf8Offset::new(text, 0).unwrap();
        let results = session
            .lookup_japanese_at(text, pos, &reading_options(), &CancellationToken::default())
            .unwrap();
        results.hits[0].hit.reading.clone()
    };
    assert_eq!(first_reading(""), "よむ");
    assert_eq!(first_reading("ヨンダ"), "よむ");
}

#[cfg(feature = "sudachi")]
#[test]
fn the_word_of_the_analyzer_is_given_for_unknown_words_with_sudachi() {
    let dir = tempfile::tempdir().unwrap();
    // Install a dictionary that has NO entry for これ or こる
    let root = install_rows(
        dir.path(),
        json!([["猫", "ねこ", null, "", 0, ["cat"], 1, ""],]),
    );

    let system_dic = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../09-experimental/context-ranking/.venv/lib/python3.12/site-packages/sudachidict_small/resources/system.dic");

    let config = jp_dictionary::contract::HostEngineConfig {
        sudachi_dictionary: Some(system_dic.to_str().unwrap().to_owned()),
        ..Default::default()
    };

    let engine = jp_dictionary::contract::HostEngine::open(&root, &config).unwrap();
    let session = engine.session().unwrap();

    let request = jp_dictionary::contract::ReaderLookupRequest {
        request_id: 1,
        text: "これは猫です".to_string(),
        position: 0,
        unit: jp_dictionary::contract::CoordinateUnit::Utf8Bytes,
        ruby: Vec::new(),
    };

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

#[cfg(feature = "sudachi")]
#[test]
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

    let system_dic = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../09-experimental/context-ranking/.venv/lib/python3.12/site-packages/sudachidict_small/resources/system.dic");

    let config = jp_dictionary::contract::HostEngineConfig {
        sudachi_dictionary: Some(system_dic.to_str().unwrap().to_owned()),
        ..Default::default()
    };

    let engine = jp_dictionary::contract::HostEngine::open(&root, &config).unwrap();
    let session = engine.session().unwrap();

    // 1. Tapping 'これ' in 'これは猫です' must NOT return 'こ' (child)
    let req1 = jp_dictionary::contract::ReaderLookupRequest {
        request_id: 1,
        text: "これは猫です".to_string(),
        position: 0,
        unit: jp_dictionary::contract::CoordinateUnit::Utf8Bytes,
        ruby: Vec::new(),
    };
    let res1 = session.lookup_reader_cards(&req1).unwrap();
    assert!(res1.cards.is_empty());
    let token1 = res1.token.unwrap();
    assert_eq!(token1.lemma, "これ");
    assert_eq!(res1.highlight, Some(token1.span));
    assert_eq!(token1.span.utf8.end, 6);

    // 2. Tapping kana 'きょう' in 'きょうは猫です' retrieves kanji '今日' from dictionary
    let req2 = jp_dictionary::contract::ReaderLookupRequest {
        request_id: 2,
        text: "きょうは猫です".to_string(),
        position: 0,
        unit: jp_dictionary::contract::CoordinateUnit::Utf8Bytes,
        ruby: Vec::new(),
    };
    let res2 = session.lookup_reader_cards(&req2).unwrap();
    assert_eq!(res2.cards.len(), 1);
    assert_eq!(res2.cards[0].word.term, "今日");
    assert_eq!(res2.highlight.unwrap().utf8.start, 0);
    assert_eq!(res2.highlight.unwrap().utf8.end, 9); // covers "きょう" in the source text
    assert_eq!(res2.cards[0].term_tags[0].name, "名詞");
    assert_eq!(res2.cards[0].term_tags[0].category, "partOfSpeech");

    // 3. Tapping '猫' in 'きょうは猫です' has the tags of the article under their own names (this dictionary has no tag
    //    bank, so no category), plus Sudachi POS tag '名詞'
    let req3 = jp_dictionary::contract::ReaderLookupRequest {
        request_id: 3,
        text: "きょうは猫です".to_string(),
        position: 12, // byte offset of "猫"
        unit: jp_dictionary::contract::CoordinateUnit::Utf8Bytes,
        ruby: Vec::new(),
    };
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
