use crate::common;
use jp_dictionary::CancellationToken;
use jp_dictionary::{
    AnalyzedToken, ContextAnalyzer, Engine, Error, ImportOptions, Importer, JapaneseLookupOptions,
    JapaneseRanking, NormalizationOptions, Utf8Offset, Utf8Span,
    contract::{
        CoordinateUnit, HostEngine, ReaderLookupConfig, ReaderLookupProfile, ReaderLookupRequest,
    },
};
use serde_json::{Value, json};
use std::assert_matches;
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

#[derive(Debug)]
struct Token {
    surface: &'static str,
    lemma: &'static str,
    normalized: &'static str,
    pos: &'static str,
    kind: &'static str,
    oov: bool,
    calls: Arc<AtomicUsize>,
}

impl Token {
    fn name(surface: &'static str) -> Self {
        Self {
            surface,
            lemma: surface,
            normalized: surface,
            pos: "固有名詞",
            kind: "人名",
            oov: false,
            calls: Arc::default(),
        }
    }
}

impl ContextAnalyzer for Token {
    fn analyze(&self, text: &str) -> Result<Vec<AnalyzedToken>, Error> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let start = text.find(self.surface).unwrap();
        Ok(vec![AnalyzedToken::new(
            self.surface,
            self.lemma,
            self.normalized,
            vec!["名詞".into(), self.pos.into(), self.kind.into()],
            Utf8Span::new(text, start..start + self.surface.len())?,
            self.oov,
        )])
    }
}

fn setup(rows: Value) -> (tempfile::TempDir, Engine) {
    let directory = tempfile::tempdir().unwrap();
    let archive = directory.path().join("names.zip");
    common::write_zip(
        &archive,
        common::index("names"),
        &[("term_bank_1.json", serde_json::to_vec(&rows).unwrap())],
    );
    let root = directory.path().join("store");
    Importer::new(&root)
        .unwrap()
        .import_yomitan(archive, &ImportOptions::default())
        .unwrap();
    let engine = Engine::open(root).unwrap();
    (directory, engine)
}

fn options() -> JapaneseLookupOptions {
    let mut options = JapaneseLookupOptions::default();
    options.normalization = Some(NormalizationOptions::default());
    options.context.filter_katakana_names = true;
    options
}

#[test]
fn known_names_lose_unsupported_noun_and_verb_folds_in_both_ranked_orders() {
    let (_directory, engine) = setup(json!([
        ["富む", "とむ", null, "v5", 0, ["rich"], 1, ""],
        ["皿", "さら", null, "", 0, ["plate"], 2, ""],
        ["花", "はな", null, "", 0, ["flower"], 3, ""],
        ["玉", "たま", null, "", 0, ["ball"], 4, ""]
    ]));
    for (name, word) in [
        ("トム", "富む"),
        ("サラ", "皿"),
        ("ハナ", "花"),
        ("タマ", "玉"),
    ] {
        let session = engine
            .clone()
            .with_context_analyzer(Arc::new(Token::name(name)))
            .session()
            .unwrap();
        for ranking in [JapaneseRanking::Lexical, JapaneseRanking::SourceOrder] {
            let mut opts = options();
            opts.ranking = ranking;
            opts.context.filter_katakana_names = false;
            let before = session
                .lookup_japanese(name, &opts, &CancellationToken::default())
                .unwrap();
            assert!(before.hits.iter().any(|hit| hit.hit.term == word));
            opts.context.filter_katakana_names = true;
            let after = session
                .lookup_japanese(name, &opts, &CancellationToken::default())
                .unwrap();
            assert!(after.hits.is_empty());
            assert!(after.stats.katakana_name_candidates_filtered > 0);
            assert_eq!(
                before.stats.candidates_generated,
                after.stats.candidates_generated
            );
        }
    }
}

#[test]
fn filtering_before_the_limit_refills_results_and_reuses_analysis_for_reranking() {
    let (_directory, engine) = setup(json!([
        ["富む", "とむ", null, "v5", 0, ["rich"], 1, ""],
        ["ム", "", null, "", 0, ["literal fragment"], 2, ""]
    ]));
    let analyzer = Token::name("トム");
    let calls = analyzer.calls.clone();
    let session = engine
        .with_context_analyzer(Arc::new(analyzer))
        .session()
        .unwrap();
    let text = "🙂トム";
    let mut opts = options();
    opts.limit = 1;
    opts.context.rerank = true;
    opts.context.filter_katakana_names = false;
    let tap = Utf8Offset::new(text, 7).unwrap();
    assert_eq!(
        session
            .lookup_japanese_at(text, tap, &opts, &CancellationToken::default())
            .unwrap()
            .hits[0]
            .hit
            .term,
        "富む"
    );
    opts.context.filter_katakana_names = true;
    let found = session
        .lookup_japanese_at(text, tap, &opts, &CancellationToken::default())
        .unwrap();
    assert_eq!(found.hits[0].hit.term, "ム");
    assert_eq!(found.hits[0].span.range(), 7..10);
    assert!(found.stats.katakana_name_candidates_filtered > 0);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[test]
fn literal_names_stylistic_katakana_oov_and_analyzer_supported_kanji_are_retained() {
    let (_directory, engine) = setup(json!([
        ["花", "はな", null, "", 0, ["flower"], 1, ""],
        ["トム", "", null, "", 0, ["Tom"], 2, ""],
        ["泳ぐ", "およぐ", null, "v5", 0, ["swim"], 3, ""]
    ]));
    let mut scenarios = vec![
        Token::name("トム"),
        Token::name("ハナ"),
        Token::name("ハナ"),
        Token::name("ハナ"),
        Token::name("オヨギマシタ"),
        Token::name("ハナ"),
    ];
    scenarios[1].pos = "普通名詞";
    scenarios[2].oov = true;
    scenarios[3].normalized = "花";
    scenarios[4].pos = "普通名詞";
    scenarios[5].kind = "";
    for (analyzer, word) in scenarios
        .into_iter()
        .zip(["トム", "花", "花", "花", "泳ぐ", "花"])
    {
        let text = analyzer.surface;
        let session = engine
            .clone()
            .with_context_analyzer(Arc::new(analyzer))
            .session()
            .unwrap();
        let found = session
            .lookup_japanese(text, &options(), &CancellationToken::default())
            .unwrap();
        assert!(
            found.hits.iter().any(|hit| hit.hit.term == word),
            "{text}: {found:?}"
        );
    }
    let mut analyzer = Token::name("ﾊﾅ");
    analyzer.lemma = "ハナ";
    analyzer.normalized = "ハナ";
    let session = engine
        .with_context_analyzer(Arc::new(analyzer))
        .session()
        .unwrap();
    assert!(
        session
            .lookup_japanese("ﾊﾅ", &options(), &CancellationToken::default())
            .unwrap()
            .hits
            .is_empty()
    );
}

#[test]
fn a_place_name_interpretation_does_not_remove_a_stylistic_verb() {
    let (_directory, engine) = setup(json!([["食べる", "たべる", null, "v1", 0, ["eat"], 1, ""]]));
    let mut analyzer = Token::name("ﾀﾍﾞﾙ");
    analyzer.lemma = "タベル";
    analyzer.normalized = "タベル";
    analyzer.kind = "地名";
    let session = engine
        .with_context_analyzer(Arc::new(analyzer))
        .session()
        .unwrap();
    let text = "早くﾀﾍﾞﾙなよ。";
    let result = session
        .lookup_japanese_at(
            text,
            Utf8Offset::new(text, 6).unwrap(),
            &options(),
            &CancellationToken::default(),
        )
        .unwrap();
    assert_eq!(result.hits[0].hit.term, "食べる");
    assert_eq!(result.hits[0].span.range(), 6..18);
    assert_eq!(result.stats.katakana_name_candidates_filtered, 0);
}

#[test]
fn reader_config_follows_the_profile_can_turn_the_filter_off_and_recall_preserves_all_paths() {
    let (_directory, engine) = setup(json!([["富む", "とむ", null, "v5", 0, ["rich"], 1, ""]]));
    let session =
        HostEngine::from_engine(engine.with_context_analyzer(Arc::new(Token::name("トム"))))
            .session()
            .unwrap();
    let request = ReaderLookupRequest {
        request_id: 1,
        text: "🙂トム".into(),
        position: 2,
        unit: CoordinateUnit::Utf16CodeUnits,
        ruby: Vec::new(),
    };
    let old_config: ReaderLookupConfig =
        serde_json::from_value(json!({"profile": "Contextual", "limit": 16})).unwrap();
    // The contextual profile enables the katakana-name filter by default, so an unset config still filters names.
    assert_eq!(old_config.filter_katakana_names, None);
    assert!(
        session
            .lookup_reader_at_with(&request, &old_config)
            .unwrap()
            .words
            .is_empty()
    );
    let off = {
        let mut config = old_config.clone();
        config.filter_katakana_names = Some(false);
        config
    };
    assert!(
        !session
            .lookup_reader_at_with(&request, &off)
            .unwrap()
            .words
            .is_empty()
    );
    let config = {
        let mut config = old_config;
        config.filter_katakana_names = Some(true);
        config
    };
    assert!(
        session
            .lookup_reader_at_with(&request, &config)
            .unwrap()
            .words
            .is_empty()
    );
    let recall = {
        let mut config = config;
        config.profile = ReaderLookupProfile::Recall;
        config
    };
    assert!(
        !session
            .reader_options_with(&recall)
            .context
            .filter_katakana_names
    );
    assert!(
        !session
            .lookup_reader_at_with(&request, &recall)
            .unwrap()
            .words
            .is_empty()
    );
}

#[test]
fn a_name_filter_requires_an_analyzer_and_rejects_foreign_spans() {
    let (_directory, engine) = setup(json!([["富む", "とむ", null, "v5", 0, ["rich"], 1, ""]]));
    assert_matches!(
        engine.session().unwrap().lookup_japanese(
            "トム",
            &options(),
            &CancellationToken::default()
        ),
        Err(Error::InvalidLookupOptions(_))
    );
    #[derive(Debug)]
    struct ForeignSpan;
    impl ContextAnalyzer for ForeignSpan {
        fn analyze(&self, _: &str) -> Result<Vec<AnalyzedToken>, Error> {
            Ok(vec![AnalyzedToken::new(
                "トム",
                "トム",
                "トム",
                vec!["名詞".into(), "固有名詞".into()],
                Utf8Span::new("長いテキスト", 6..15)?,
                false,
            )])
        }
    }
    let session = engine
        .with_context_analyzer(Arc::new(ForeignSpan))
        .session()
        .unwrap();
    assert_matches!(
        session.lookup_japanese("トム", &options(), &CancellationToken::default()),
        Err(Error::InvalidSpan { .. })
    );
}
