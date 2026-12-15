use serde_json::json;
use std::assert_matches;
use std::{fs::File, io::Write, path::Path, sync::Arc};
use tachibana::CancellationToken;
use tachibana::{
    AnalyzedToken, Catalog, ContextAnalyzer, Engine, Error, ImportOptions, LookupSession,
    Utf8Offset, Utf8Span,
    contract::{CoordinateUnit, HostEngine, JapaneseLookupAtRequest},
    search::{
        ContextFallback, ContextPolicies, ContextPromotion, JapaneseLookupOptions,
        NormalizationOptions,
    },
};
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
                Ok(AnalyzedToken::new(surface.to_owned(), span)
                    .with_pos([pos, "*", "*", "*", "*", "*"].map(str::to_owned).to_vec())
                    .with_oov(oov))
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
        Ok(vec![
            AnalyzedToken::new("です".to_owned(), Utf8Span::new(longer, 9..15)?)
                .with_pos(vec!["助動詞".to_owned()]),
        ])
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
    Catalog::open(&root)
        .unwrap()
        .import_file(&source, &ImportOptions::default())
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
                Ok(AnalyzedToken::new(surface.to_owned(), span).with_pos(
                    [first, second, "*", "*", "*", "*"]
                        .map(str::to_owned)
                        .to_vec(),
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
            AnalyzedToken::new(surface, span)
                .with_lemma(lemma)
                .with_normalized(lemma)
                .with_pos(
                    [first, second, "*", "*", "*", "*"]
                        .map(str::to_owned)
                        .to_vec(),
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
fn the_confirmed_phrase_leads_the_words_of_its_span_over_an_inflected_homophone() {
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
        .with_frequency(tachibana::FrequencySource::Archive(Arc::new(frequency)))
        .with_context_analyzer(Arc::new(Tokens(tokens)))
        .session()
        .unwrap();
    let tap = Utf8Offset::new(text, text.find("に").unwrap()).unwrap();
    let mut plain = crate::common::presets::contextual_core();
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
            &crate::common::presets::contextual_core(),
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
fn a_split_pair_follows_its_tapped_particle_ahead_of_frequent_homophones() {
    // これでいいかな: Sudachi splits かな into か + な. Without the policy the guard for a particle inside a literal word
    // keeps the lexical order, which starts with the pair span. With `split_pairs` the particle か comes first and the
    // literal かな second; 仮名 and 課 keep their relative order.
    let text = "これでいいかな";
    let tokens = expression_tokens(
        text,
        &[
            ("これ", "此れ", "代名詞", "*"),
            ("で", "で", "助詞", "格助詞"),
            ("いい", "良い", "形容詞", "非自立可能"),
            ("か", "か", "助詞", "終助詞"),
            ("な", "な", "助詞", "終助詞"),
        ],
    );
    let dir = tempfile::tempdir().unwrap();
    let frequency = crate::common::open_frequency(frequency_archive(
        dir.path(),
        json!([
            ["か", "freq", 1],
            ["課", "freq", 50],
            ["仮名", "freq", 100],
            ["かな", "freq", 90000]
        ]),
    ))
    .unwrap();
    let root = install_rows(
        dir.path(),
        json!([
            ["か", "か", null, "", 0, ["question particle"], 1, ""],
            ["課", "か", null, "", 0, ["section"], 2, ""],
            ["仮名", "かな", null, "", 0, ["kana"], 3, ""],
            ["かな", "かな", null, "", 0, ["I wonder"], 4, ""],
        ]),
    );
    let session = Engine::open(root)
        .unwrap()
        .with_frequency(tachibana::FrequencySource::Archive(Arc::new(frequency)))
        .with_context_analyzer(Arc::new(Tokens(tokens)))
        .session()
        .unwrap();
    let tap = Utf8Offset::new(text, text.find("か").unwrap()).unwrap();
    let terms = |options: &JapaneseLookupOptions| {
        let found = session
            .lookup_japanese_at(text, tap, options, &CancellationToken::default())
            .unwrap();
        let split = found
            .context
            .unwrap()
            .promotions
            .contains(&ContextPromotion::ParticleBeforeSplitPair);
        let terms: Vec<_> = found.hits.into_iter().map(|h| h.hit.term).collect();
        (terms, split)
    };
    let mut options = crate::common::presets::contextual_core();
    let (before, split) = terms(&options);
    assert!(!split);
    assert_ne!(before[..2], ["か", "かな"], "the base order: {before:?}");
    options.context.split_pairs = true;
    let (after, split) = terms(&options);
    assert!(split);
    assert_eq!(after, ["か", "かな", "仮名", "課"]);
    let rest = |terms: &[String]| -> Vec<String> {
        terms
            .iter()
            .filter(|t| !matches!(t.as_str(), "か" | "かな"))
            .cloned()
            .collect()
    };
    assert_eq!(
        rest(&after),
        rest(&before),
        "the other words keep their order"
    );
}

#[test]
fn final_particle_pair_leads_only_on_its_first_particle() {
    let dir = tempfile::tempdir().unwrap();
    let root = install_rows(
        dir.path(),
        json!([
            ["か", "か", null, "", 0, ["question particle"], 1, ""],
            ["課", "か", null, "", 0, ["section"], 2, ""],
            ["な", "な", null, "", 0, ["final particle"], 3, ""],
            ["仮名", "かな", null, "", 0, ["kana"], 4, ""],
            ["かな", "かな", null, "", 0, ["I wonder"], 5, ""],
            ["よ", "よ", null, "", 0, ["final particle"], 6, ""],
            ["よね", "よね", null, "", 0, ["right?"], 7, ""],
            ["かよ", "かよ", null, "", 0, ["really?"], 8, ""],
            ["かね", "かね", null, "", 0, ["I wonder"], 9, ""],
            ["ね", "ね", null, "", 0, ["final particle"], 10, ""],
        ]),
    );
    let kana = ("か", "か", "助詞", "終助詞");
    let na = ("な", "な", "助詞", "終助詞");
    let lookup = |text: &str, rows: &[(&str, &str, &str, &str)], tap, enabled| {
        let session = Engine::open(&root)
            .unwrap()
            .with_context_analyzer(Arc::new(Tokens(expression_tokens(text, rows))))
            .session()
            .unwrap();
        let mut options = tachibana::eval::presets::reader(true, false);
        options.context.split_pairs = true;
        if let Some(enabled) = enabled {
            options.context.final_particle_pairs = enabled;
        }
        let found = session
            .lookup_japanese_at(
                text,
                Utf8Offset::new(text, tap).unwrap(),
                &options,
                &CancellationToken::default(),
            )
            .unwrap();
        found
            .hits
            .into_iter()
            .map(|h| h.hit.term)
            .collect::<Vec<_>>()
    };

    let good = ("いい", "良い", "形容詞", "非自立可能");
    let terminal = [good, kana, na];
    assert_eq!(
        &lookup("いいかな", &terminal, 6, Some(false))[..2],
        ["か", "かな"]
    );
    assert_eq!(&lookup("いいかな", &terminal, 6, None)[..2], ["かな", "か"]);
    assert_eq!(lookup("いいかな", &terminal, 9, None)[0], "な");

    let quoted = [
        good,
        kana,
        na,
        ("と", "と", "助詞", "格助詞"),
        ("思う", "思う", "動詞", "一般"),
    ];
    assert_eq!(
        &lookup("いいかなと思う", &quoted, 6, None)[..2],
        ["かな", "か"]
    );
    // Without analysis the following verb must not decide whether と introduces a quote.
    let session = Engine::open(&root).unwrap().session().unwrap();
    let tail = |text: &str| {
        session
            .lookup_japanese_at(
                text,
                Utf8Offset::new(text, 9).unwrap(),
                &tachibana::eval::presets::reader(false, false),
                &CancellationToken::default(),
            )
            .unwrap()
            .hits[0]
            .hit
            .term
            .clone()
    };
    assert_eq!(tail("いいかなと思う"), tail("いいかなと聞く"));
    assert_eq!(tail("いいかなとおもう"), tail("いいかなと聞く"));
    assert_eq!(tail("いいかな？"), "な");
    let confirm = [
        good,
        ("よ", "よ", "助詞", "終助詞"),
        ("ね", "ね", "助詞", "終助詞"),
    ];
    assert_eq!(&lookup("いいよね", &confirm, 6, None)[..2], ["よね", "よ"]);

    let yo = ("よ", "よ", "助詞", "終助詞");
    let ne = ("ね", "ね", "助詞", "終助詞");
    let kayo = [good, kana, yo];
    assert_eq!(&lookup("いいかよ", &kayo, 6, None)[..2], ["かよ", "か"]);
    assert_eq!(lookup("いいかよ", &kayo, 9, None)[0], "よ");
    let kane = [good, kana, ne];
    assert_eq!(&lookup("いいかね", &kane, 6, None)[..2], ["かね", "か"]);
    assert_eq!(lookup("いいかね", &kane, 9, None)[0], "ね");
    let adverbial = [
        ("そう", "そう", "副詞", "*"),
        ("か", "か", "助詞", "副助詞"),
        ne,
    ];
    assert_eq!(
        lookup("そうかね", &adverbial, 6, None),
        lookup("そうかね", &adverbial, 6, Some(false))
    );

    let unrelated = [
        ("バス", "バス", "名詞", "普通名詞"),
        ("か", "か", "助詞", "副助詞"),
        ("なん", "なん", "代名詞", "*"),
        ("か", "か", "助詞", "副助詞"),
    ];
    assert_eq!(
        lookup("バスかなんか", &unrelated, 6, None),
        lookup("バスかなんか", &unrelated, 6, Some(false))
    );
}

#[test]
fn case_particle_de_leads_inside_a_clause() {
    let dir = tempfile::tempdir().unwrap();
    let root = install_rows(
        dir.path(),
        json!([
            ["で", "で", null, "", 0, ["case particle"], 1, ""],
            ["は", "は", null, "", 0, ["topic particle"], 2, ""],
            ["では", "では", null, "", 0, ["well then"], 3, ""],
            ["ではない", "ではない", null, "", 0, ["is not"], 4, ""],
        ]),
    );
    let de = ("で", "で", "助詞", "格助詞");
    let wa = ("は", "は", "助詞", "係助詞");
    let rain = ("雨", "雨", "名詞", "普通名詞");
    let go = ("行く", "行く", "動詞", "一般");
    let mut options = JapaneseLookupOptions::contextual();
    options.ranking = tachibana::search::JapaneseRanking::Lexical;
    let lookup = |text: &str, rows: &[(&str, &str, &str, &str)], tap| {
        let session = Engine::open(&root)
            .unwrap()
            .with_context_analyzer(Arc::new(Tokens(expression_tokens(text, rows))))
            .session()
            .unwrap();
        session
            .lookup_japanese_at(
                text,
                Utf8Offset::new(text, tap).unwrap(),
                &options,
                &CancellationToken::default(),
            )
            .unwrap()
            .hits
            .into_iter()
            .map(|hit| hit.hit.term)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        &lookup("雨では行く", &[rain, de, wa, go], 3)[..2],
        ["で", "では"]
    );
    assert_eq!(lookup("雨では行く", &[rain, de, wa, go], 6)[0], "は");
    assert_eq!(lookup("では行く", &[de, wa, go], 0)[0], "では");
    let negative = ("ない", "ない", "形容詞", "非自立可能");
    assert_eq!(
        lookup("雨ではない", &[rain, de, wa, negative], 3)[0],
        "ではない"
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
    let policies: [fn(&mut ContextPolicies); 7] = [
        |context| context.reading_ranking = true,
        |context| context.normalized_spelling = true,
        |context| context.particle_pairs = true,
        |context| context.kana_expressions = true,
        |context| context.split_pairs = true,
        |context| context.final_particle_pairs = true,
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
    let session = HostEngine::from(engine).session().unwrap();
    let mut request =
        JapaneseLookupAtRequest::new(7, TEXT.to_owned(), 1, CoordinateUnit::Utf16CodeUnits)
            .with_options({
                let mut options = JapaneseLookupOptions::default();
                options.context.rerank = true;
                options
            });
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
    let session = HostEngine::from(engine).session().unwrap();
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

#[test]
fn invalid_taps_never_reach_the_analyzer() {
    use crate::reader_words::FailingAnalyzer;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tachibana::Utf16Offset;

    let dir = tempfile::tempdir().unwrap();
    let calls = Arc::new(AtomicUsize::new(0));
    let session = session(dir.path(), Some(Arc::new(FailingAnalyzer(calls.clone()))));
    let text = "🍡猫";
    let options = context_options();
    let cancel = CancellationToken::default();
    for byte in [1, text.len()] {
        let offset = Utf8Offset::new("1234567", byte).unwrap();
        assert_matches!(
            session.lookup_japanese_at(text, offset, &options, &cancel),
            Err(Error::InvalidPosition { offset }) if offset == byte
        );
    }
    for unit in [1, text.encode_utf16().count()] {
        let offset = Utf16Offset::new("abc", unit).unwrap();
        assert_matches!(
            session.lookup_japanese_at(text, offset, &options, &cancel),
            Err(Error::InvalidUtf16Position { offset }) if offset == unit
        );
    }
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    let cat = Utf16Offset::new(text, 2).unwrap();
    session
        .lookup_japanese_at(text, cat, &options, &cancel)
        .unwrap();
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[test]
fn session_caches_context_analysis_for_repeated_taps_in_the_same_text() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[derive(Debug)]
    struct CountingAnalyzer(Arc<AtomicUsize>);

    impl ContextAnalyzer for CountingAnalyzer {
        fn analyze(&self, text: &str) -> Result<Vec<AnalyzedToken>, Error> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Ok(vec![
                AnalyzedToken::new(text.to_owned(), Utf8Span::new(text, 0..text.len())?)
                    .with_pos(vec!["名詞".to_owned()]),
            ])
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
                AnalyzedToken::new("これ", Utf8Span::new(text, 0..6)?)
                    .with_pos(vec![
                        "代名詞".into(),
                        "*".into(),
                        "*".into(),
                        "*".into(),
                        "*".into(),
                        "*".into(),
                    ])
                    .with_reading("コレ"),
                AnalyzedToken::new("は", Utf8Span::new(text, 6..9)?)
                    .with_pos(vec![
                        "助詞".into(),
                        "係助詞".into(),
                        "*".into(),
                        "*".into(),
                        "*".into(),
                        "*".into(),
                    ])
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
                AnalyzedToken::new("角", Utf8Span::new(text, 0..3)?)
                    .with_pos(vec![
                        "名詞".into(),
                        "普通名詞".into(),
                        "一般".into(),
                        "*".into(),
                        "*".into(),
                        "*".into(),
                    ])
                    .with_reading("カド"),
            ];
            if self.empty_before {
                tokens.insert(
                    0,
                    AnalyzedToken::new("", Utf8Span::new(text, 0..0)?)
                        .with_pos(vec!["名詞".into()])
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
                AnalyzedToken::new("よんだ", Utf8Span::new(text, 0..9)?)
                    .with_lemma("読む")
                    .with_normalized("読む")
                    .with_pos(
                        ["動詞", "一般", "*", "*", "五段-マ行", "連用形-撥音便"]
                            .map(str::to_owned)
                            .to_vec(),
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

#[derive(Debug)]
struct OverlappingInterjection;

impl ContextAnalyzer for OverlappingInterjection {
    fn analyze(&self, text: &str) -> Result<Vec<AnalyzedToken>, Error> {
        let tokens = match text {
            "新幹線ははやーい！" | "新幹線ははやーい。" => vec![
                ("新幹線", "名詞", false),
                ("はは", "感動詞", false),
                ("やーい", "感動詞", false),
                (
                    if text.ends_with('！') { "！" } else { "。" },
                    "補助記号",
                    false,
                ),
            ],
            "新幹線ははやい！" => vec![
                ("新幹線", "名詞", false),
                ("は", "助詞", false),
                ("はやい", "形容詞", false),
                ("！", "補助記号", false),
            ],
            "ははやーい！" => vec![
                ("はは", "感動詞", false),
                ("やーい", "感動詞", false),
                ("！", "補助記号", false),
            ],
            "ははやい！" => vec![
                ("はは", "感動詞", false),
                ("やい", "感動詞", false),
                ("！", "補助記号", false),
            ],
            "新幹線ははやい。" => {
                return Err(Error::ContextAnalysis("confirmation unavailable".into()));
            }
            _ => panic!("unexpected input: {text}"),
        };
        Fixed(tokens).analyze(text)
    }
}

#[test]
fn confirmed_alternative_boundary_puts_the_word_at_the_tap_second() {
    let dir = tempfile::tempdir().unwrap();
    let root = install_rows(
        dir.path(),
        json!([
            ["はは", "はは", "", "", 0, ["laughter"], 1, ""],
            ["母", "はは", "", "", 0, ["mother"], 2, ""],
            ["義母", "はは", "", "", 0, ["mother-in-law"], 3, ""],
            [
                "はやーい",
                "はやーい",
                "",
                "",
                0,
                [["早い", ["spelling"]]],
                4,
                ""
            ],
            ["早い", "はやい", "", "adj-i", 0, ["early"], 5, ""]
        ]),
    );
    let session = Engine::open(&root)
        .unwrap()
        .with_context_analyzer(Arc::new(OverlappingInterjection))
        .session()
        .unwrap();
    let mut options = JapaneseLookupOptions::extended();
    options.forward_span_chars = 0;
    options.context.rerank = true;
    let cancel = CancellationToken::default();

    for (text, prefix, expected) in [
        (
            "新幹線ははやーい！",
            "新幹線は",
            ["はは", "はやーい", "母", "義母"],
        ),
        ("ははやーい！", "は", ["はは", "母", "義母", "はやーい"]),
        (
            "新幹線ははやーい。",
            "新幹線は",
            ["はは", "母", "義母", "はやーい"],
        ),
    ] {
        let position = Utf8Offset::new(text, prefix.len()).unwrap();
        let result = session
            .lookup_japanese_at(text, position, &options, &cancel)
            .unwrap();
        let terms: Vec<_> = result
            .hits
            .iter()
            .map(|hit| hit.hit.term.as_str())
            .collect();
        assert_eq!(&terms[..4], expected, "{text}");
        assert_eq!(result.hits[0].span.end().get(), prefix.len() + "は".len());
        let word = result
            .hits
            .iter()
            .find(|hit| hit.hit.term == "はやーい")
            .unwrap();
        assert_eq!(
            word.span.range(),
            prefix.len()..prefix.len() + "はやーい".len()
        );
    }
}

/// Recorded analyses use the same syntax as tap.md. Each test supplies only its competing entries.
fn normalized_tap(
    text: &str,
    analysis: &str,
    rows: serde_json::Value,
    position: usize,
    particle_capture: bool,
) -> tachibana::search::JapaneseLookupResults {
    let tokens = crate::common::cases::tokens(text, analysis).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let session = Engine::open(install_rows(dir.path(), rows))
        .unwrap()
        .with_context_analyzer(Arc::new(Tokens(tokens)))
        .session()
        .unwrap();
    let mut options = context_options();
    options.normalization = Some(NormalizationOptions::default());
    options.context.particle_capture = particle_capture;
    session
        .lookup_japanese_at(
            text,
            Utf8Offset::new(text, position).unwrap(),
            &options,
            &CancellationToken::default(),
        )
        .unwrap()
}

#[test]
fn an_elongated_token_keeps_its_boundary_over_a_word_across_the_next_tokens() {
    let result = normalized_tap(
        "いーんじゃ",
        "いー/いー/良い:形容詞.非自立可能 ん/の:助詞.準体助詞 じゃ/だ:助動詞",
        json!([
            ["隠者", "いんじゃ", null, "", 0, ["hermit"], 1, ""],
            ["いい", "いい", null, "adj-i", 0, ["good"], 2, ""]
        ]),
        0,
        false,
    );
    assert_eq!(result.hits[0].hit.term, "いい");
    assert_eq!(result.hits[0].span.range(), 0.."いー".len());
    assert!(result.context.unwrap().fallbacks.is_empty());
}

#[test]
fn an_elongated_te_in_a_request_keeps_the_verb() {
    let result = normalized_tap(
        "みてー！",
        "み/見る:動詞.非自立可能 てー/てー/て:助詞.接続助詞 ！/!:補助記号.句点",
        json!([
            ["未定", "みてい", null, "", 0, ["undecided"], 1, ""],
            ["見る", "みる", null, "v1", 0, ["see"], 2, ""]
        ]),
        0,
        false,
    );
    assert_eq!(result.hits[0].hit.term, "見る");
}

#[test]
fn a_tap_inside_a_word_keeps_the_word_over_a_reading_from_the_tap() {
    let result = normalized_tap(
        "カンチョーしたら",
        "カンチョー:名詞.普通名詞 し/する:動詞.非自立可能 たら/た:助動詞",
        json!([
            ["諜す", "ちょうす", null, "v5", 0, ["spy"], 1, ""],
            ["カンチョー", "カンチョー", null, "", 0, ["prank"], 2, ""]
        ]),
        "カン".len(),
        false,
    );
    assert_eq!(result.hits[0].hit.term, "カンチョー");
    assert!(result.context.unwrap().fallbacks.is_empty());
}

#[test]
fn a_contracted_particle_is_not_read_into_a_loanword() {
    let result = normalized_tap(
        "ないんだから",
        "ない:形容詞.非自立可能 ん/ん/の:助詞.準体助詞 だ:助動詞 から:助詞.接続助詞",
        json!([
            ["ナイン", "ナイン", null, "", 0, ["nine"], 1, ""],
            ["ない", "ない", null, "adj-i", 0, ["not"], 2, ""]
        ]),
        0,
        true,
    );
    assert_eq!(result.hits[0].hit.term, "ない");
}

#[test]
fn emphatic_sokuon_keeps_the_complete_adverb() {
    for position in [0, 3, 6] {
        let result = normalized_tap(
            "いっつも遅い",
            "いっつ:代名詞 も:助詞.係助詞 遅い:形容詞.一般",
            json!([
                ["何時も", "いつも", null, "", 0, ["always"], 1, ""],
                ["いつ", "いつ", null, "", 0, ["when"], 2, ""],
            ]),
            position,
            true,
        );
        assert_eq!(result.hits[0].hit.term, "何時も");
        assert_eq!(result.hits[0].span.range(), 0.."いっつも".len());
    }
}

#[test]
fn normalized_spelling_is_an_explicit_tie_breaker_for_homophones() {
    let text = "ぶどうを習う";
    let mut tokens = expression_tokens(
        text,
        &[
            ("ぶどう", "ぶどう", "名詞", "普通名詞"),
            ("を", "を", "助詞", "格助詞"),
            ("習う", "習う", "動詞", "一般"),
        ],
    );
    tokens[0] = tokens[0]
        .clone()
        .with_reading("ブドウ")
        .with_normalized("葡萄");
    let dir = tempfile::tempdir().unwrap();
    let session = Engine::open(install_rows(
        dir.path(),
        json!([
            ["武道", "ぶどう", null, "", 10, ["martial arts"], 1, ""],
            ["葡萄", "ぶどう", null, "", 0, ["grapes"], 2, ""],
        ]),
    ))
    .unwrap()
    .with_context_analyzer(Arc::new(Tokens(tokens)))
    .session()
    .unwrap();
    let lookup = |options: &JapaneseLookupOptions| {
        session
            .lookup_japanese_at(
                text,
                Utf8Offset::new(text, 0).unwrap(),
                options,
                &CancellationToken::default(),
            )
            .unwrap()
            .hits
    };
    let mut options = reading_options();
    let original = lookup(&options);
    assert_eq!(original[0].hit.term, "武道");
    options.context.normalized_spelling = true;
    let promoted = lookup(&options);
    assert_eq!(promoted[0].hit.term, "葡萄");
    assert_eq!(promoted.len(), original.len());
    assert!(original.iter().all(|hit| {
        promoted
            .iter()
            .any(|h| h.hit.entry == hit.hit.entry && h.span == hit.span)
    }));
}

#[test]
fn colloquial_similarity_and_desire_have_distinct_heads_and_traces() {
    use tachibana::search::Inflection;
    let dir = tempfile::tempdir().unwrap();
    let store = install_rows(
        dir.path(),
        json!([
            ["見る", "みる", null, "v1", 10, ["see"], 1, ""],
            ["みたい", "みたい", null, "", 0, ["like"], 2, ""],
            ["未定", "みてい", null, "", 0, ["undecided"], 3, ""],
            ["て", "て", null, "", 0, ["particle"], 4, ""],
            ["診る", "みる", null, "v1", 5, ["examine"], 5, ""],
        ]),
    );
    for (text, analysis, form, expected, inflection) in [
        (
            "素人みてーな顔",
            "素人:名詞 み/みる:動詞.非自立可能 てー/てー/て:助詞.接続助詞 な/だ:助動詞 顔:名詞",
            "みてー",
            "みたい",
            None,
        ),
        (
            "嘘みてぇな顔",
            "嘘:名詞 みてぇ/みてぇ/みたい:形状詞.助動詞語幹 な/だ:助動詞 顔:名詞",
            "みてぇ",
            "みたい",
            None,
        ),
        (
            "子供みてえだ",
            "子供:名詞 みてえ/みてえ/みたい:形状詞.助動詞語幹 だ:助動詞",
            "みてえ",
            "みたい",
            None,
        ),
        (
            "映画をみてーな。",
            "映画:名詞 を:助詞.格助詞 み/みる:動詞 てー/てー/て:助詞.接続助詞 な:助詞.終助詞 。:補助記号",
            "みてー",
            "見る",
            Some(Inflection::Desiderative),
        ),
        (
            "映画をみてー！",
            "映画:名詞 を:助詞.格助詞 み/みる:動詞 てー/てー/て:助詞.接続助詞 ！:補助記号",
            "みてー",
            "見る",
            Some(Inflection::Te),
        ),
    ] {
        let tokens = crate::common::cases::tokens(text, analysis).unwrap();
        let session = Engine::open(&store)
            .unwrap()
            .with_context_analyzer(Arc::new(Tokens(tokens)))
            .session()
            .unwrap();
        let mut options = JapaneseLookupOptions::extended();
        options.context.rerank = true;
        options.forward_span_chars = 0;
        options.limit = 2;
        let start = text.find(form).unwrap();
        for (offset, _) in form
            .char_indices()
            .take(if inflection.is_none() { 3 } else { 1 })
        {
            let result = session
                .lookup_japanese_at(
                    text,
                    Utf8Offset::new(text, start + offset).unwrap(),
                    &options,
                    &CancellationToken::default(),
                )
                .unwrap();
            let first = &result.hits[0];
            assert_eq!(first.hit.term, expected, "{text} + {offset}");
            assert_eq!(&text[first.span.range()], form);
            assert_eq!(
                first.transformations.last().map(|s| s.inflection),
                inflection,
                "{text}"
            );
        }
    }
}

#[test]
fn reanalysis_can_confirm_a_copula_hidden_in_the_next_token() {
    #[derive(Debug)]
    struct Comparison;
    impl ContextAnalyzer for Comparison {
        fn analyze(&self, text: &str) -> Result<Vec<AnalyzedToken>, Error> {
            let analysis = match text {
                "素人みてーなこと" => {
                    "素人:名詞 み/みる:動詞 てー/てー/て:助詞.接続助詞 なこ/なく:動詞 と:助詞"
                }
                "素人みたいなこと" => {
                    "素人:名詞 みたい:形状詞.助動詞語幹 な/だ:助動詞 こと:名詞"
                }
                "夢みてーだ" => "夢み/夢みる:動詞 てー/てー/て:助詞.接続助詞 だ:助動詞",
                "夢みたいだ" => "夢:名詞 みたい:形状詞.助動詞語幹 だ:助動詞",
                "映画みてーな" => {
                    "映画:名詞 み/みる:動詞 てー/てー/て:助詞.接続助詞 な:助詞.終助詞"
                }
                _ => panic!("unexpected reanalysis: {text}"),
            };
            Ok(crate::common::cases::tokens(text, analysis).unwrap())
        }
    }
    let dir = tempfile::tempdir().unwrap();
    let store = install_rows(
        dir.path(),
        json!([
            ["見る", "みる", null, "v1", 10, ["see"], 1, ""],
            ["みたい", "みたい", null, "", 0, ["like"], 2, ""],
            ["夢みる", "ゆめみる", null, "v1", 0, ["dream"], 3, ""],
            ["て", "て", null, "", 0, ["particle"], 4, ""],
        ]),
    );
    let session = Engine::open(&store)
        .unwrap()
        .with_context_analyzer(Arc::new(Comparison))
        .session()
        .unwrap();
    let mut options = JapaneseLookupOptions::extended();
    options.context.rerank = true;
    options.forward_span_chars = 0;
    for (text, expected) in [
        ("素人みてーなこと", "みたい"),
        ("夢みてーだ", "みたい"),
        ("映画みてーな", "見る"),
    ] {
        let tap = Utf8Offset::new(text, text.find('み').unwrap()).unwrap();
        let result = session
            .lookup_japanese_at(text, tap, &options, &CancellationToken::default())
            .unwrap();
        assert_eq!(result.hits[0].hit.term, expected, "{text}");
        assert_eq!(&text[result.hits[0].span.range()], "みてー");
    }
}

#[test]
fn a_normalized_fragment_of_the_previous_word_cannot_swallow_the_verb() {
    let result = normalized_tap(
        "カンチョーしたら",
        "カンチョー:名詞.普通名詞 し/する:動詞.非自立可能 たら/た:助動詞",
        json!([
            ["徴する", "ちょうする", null, "vs", 0, ["collect"], 1, ""],
            ["する", "する", null, "vs", 0, ["do"], 2, ""]
        ]),
        "カンチョー".len(),
        false,
    );
    assert_eq!(result.hits[0].hit.term, "する");
    assert_eq!(
        result.hits[0].span.range(),
        "カンチョー".len().."カンチョーしたら".len()
    );
    assert!(result.context.unwrap().fallbacks.is_empty());
}

#[test]
fn a_classical_stem_reading_cannot_outrank_the_confirmed_modern_verb() {
    let text = "何をすべき";
    let mut tokens = crate::common::cases::tokens(text,
        "何:代名詞 を:助詞.格助詞 す/す/為る:動詞.非自立可能.*.*.文語サ行変格.終止形-一般 べき/べし:助動詞").unwrap();
    tokens[2] = tokens[2].clone().with_reading("ス");
    let dir = tempfile::tempdir().unwrap();
    let session = Engine::open(install_rows(
        dir.path(),
        json!([
            ["酢", "す", null, "", 0, ["vinegar"], 1, ""],
            ["為る", "する", null, "vs", 0, ["do"], 2, ""],
        ]),
    ))
    .unwrap()
    .with_context_analyzer(Arc::new(Tokens(tokens)))
    .session()
    .unwrap();
    let mut options = JapaneseLookupOptions::extended();
    options.context.rerank = true;
    options.context.reading_ranking = true;
    let result = session
        .lookup_japanese_at(
            text,
            Utf8Offset::new(text, "何を".len()).unwrap(),
            &options,
            &CancellationToken::default(),
        )
        .unwrap();
    assert_eq!(result.hits[0].hit.term, "為る");
    assert_eq!(
        result.hits[0].transformations[0].inflection,
        tachibana::search::Inflection::Obligation
    );
}

#[test]
fn a_prefixed_dictionary_key_confirms_the_noun_after_the_prefix() {
    for (text, analysis, expected) in [
        (
            "ごちそう",
            "ご/ご/御:接頭辞 ちそう/ちそう/馳走:名詞.普通名詞",
            "馳走",
        ),
        ("ちそう", "ちそう/ちそう/馳走:名詞.普通名詞", "地層"),
    ] {
        let result = normalized_tap(
            text,
            analysis,
            json!([
                ["地層", "ちそう", null, "", 0, ["stratum"], 1, ""],
                ["馳走", "ちそう", null, "", 0, ["feast"], 2, ""],
                ["ご馳走", "ごちそう", null, "", 0, ["feast"], 3, ""],
            ]),
            text.find('ち').unwrap(),
            false,
        );
        assert_eq!(result.hits[0].hit.term, expected);
    }
}
