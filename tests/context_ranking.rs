use jp_dictionary::{
    AnalyzedToken, ContextAnalyzer, ContextFallback, Engine, Error, FrequencyDictionary, ImportOptions, Importer,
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

#[derive(Debug)]
struct Tokens(Vec<AnalyzedToken>);

impl ContextAnalyzer for Tokens {
    fn analyze(&self, _: &str) -> Result<Vec<AnalyzedToken>, Error> {
        Ok(self.0.clone())
    }
}

fn expression_tokens(text: &str, rows: &[(&str, &str, &str, &str)]) -> Vec<AnalyzedToken> {
    let mut start = 0;
    rows.iter().map(|&(surface, lemma, first, second)| {
        let span = Utf8Span::new(text, start..start + surface.len()).unwrap();
        start += surface.len();
        AnalyzedToken {
            surface: surface.into(), lemma: lemma.into(), normalized: lemma.into(),
            pos: [first, second, "*", "*", "*", "*"].map(str::to_owned).to_vec(),
            span, oov: false,
        }
    }).collect()
}

fn seeing_tokens(text: &str) -> Vec<AnalyzedToken> {
    expression_tokens(text, &[
        ("見", "見る", "動詞", "非自立可能"),
        ("に", "に", "助詞", "格助詞"),
        ("行き", "行く", "動詞", "非自立可能"),
        ("まし", "ます", "助動詞", "*"),
        ("た", "た", "助動詞", "*"),
    ])
}

fn expression_session(dir: &Path, tokens: Vec<AnalyzedToken>, extra: serde_json::Value) -> LookupSession {
    let mut rows = vec![
        json!(["見に行く", "みにいく", null, "v5", 0, ["go to see"], 1, ""]),
        json!(["見る", "みる", null, "v1", 0, ["see"], 2, ""]),
        json!(["行く", "いく", null, "v5", 0, ["go"], 3, ""]),
        json!(["に", "に", null, "", 0, ["particle"], 4, ""]),
    ];
    rows.extend(extra.as_array().unwrap().iter().cloned());
    Engine::open(install_rows(dir, json!(rows))).unwrap()
        .with_context_analyzer(Arc::new(Tokens(tokens))).session().unwrap()
}

#[test]
fn the_first_token_selects_the_inflected_expression_and_inner_tokens_select_their_word() {
    let text = "見に行きました";
    let dir = tempfile::tempdir().unwrap();
    let mut session = expression_session(dir.path(), seeing_tokens(text), json!([]));
    for (tap, expected, span) in [(0, "見に行く", 0..21), (3, "に", 3..6), (6, "行く", 6..21), (9, "行く", 6..21)] {
        let position = Utf8Offset::new(text, tap).unwrap();
        let native = session.lookup_japanese_at(text, position, &JapaneseLookupOptions::default()).unwrap();
        let found = session.lookup_japanese_at(text, position, &context_options()).unwrap();
        assert_eq!(found.hits[0].hit.term, expected, "tap {tap}");
        assert_eq!(found.hits[0].span.range(), span, "tap {tap}");
        // Context may only permute the pool, including the original source spans and traces.
        let keys = |hits: &[jp_dictionary::JapaneseLookupHit]| {
            let mut keys: Vec<_> = hits.iter().map(|h| format!("{h:?}")).collect();
            keys.sort();
            keys
        };
        assert_eq!(keys(&found.hits), keys(&native.hits));
        assert_eq!(found.context.unwrap().fallbacks.contains(&ContextFallback::DictionaryExpressionAtStart), tap == 0);
    }
}

#[test]
fn a_literal_expression_and_a_potential_chain_keep_their_complete_span() {
    for (text, rows) in [
        ("見に行く", vec![("見", "見る", "動詞", "非自立可能"), ("に", "に", "助詞", "格助詞"), ("行く", "行く", "動詞", "非自立可能")]),
        ("見に行けなかった", vec![("見", "見る", "動詞", "非自立可能"), ("に", "に", "助詞", "格助詞"), ("行け", "行ける", "動詞", "一般"), ("なかっ", "ない", "助動詞", "*"), ("た", "た", "助動詞", "*")]),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let mut session = expression_session(dir.path(), expression_tokens(text, &rows), json!([]));
        let found = session.lookup_japanese_at(text, Utf8Offset::new(text, 0).unwrap(), &context_options()).unwrap();
        assert_eq!(found.hits[0].hit.term, "見に行く");
        assert_eq!(found.hits[0].span.range(), 0..text.len());
    }
}

#[test]
fn a_confirmed_expression_does_not_restore_an_unrelated_longer_hit() {
    let text = "を見に行きました";
    let mut tokens = expression_tokens(text, &[("を", "を", "助詞", "格助詞")]);
    tokens.extend(seeing_tokens(&text[3..]).into_iter().map(|mut t| {
        t.span = Utf8Span::new(text, t.span.start().get() + 3..t.span.end().get() + 3).unwrap();
        t
    }));
    let dir = tempfile::tempdir().unwrap();
    let mut session = expression_session(dir.path(), tokens, json!([["を見に行く", "をみにいく", null, "v5", 0, ["unrelated"], 5, ""]]));
    let position = Utf8Offset::new(text, 3).unwrap();
    let baseline = session.lookup_japanese_at(text, position, &JapaneseLookupOptions::default()).unwrap();
    assert_eq!(baseline.hits[0].hit.term, "を見に行く");
    let found = session.lookup_japanese_at(text, position, &context_options()).unwrap();
    assert_eq!(found.hits[0].hit.term, "見に行く");
    assert_eq!(found.hits[0].span.range(), 3..text.len());
}

#[test]
fn an_expression_cannot_start_in_the_middle_of_an_analyzer_token() {
    let text = "花見に行きました";
    let tokens = expression_tokens(text, &[("花見", "花見", "名詞", "普通名詞"), ("に", "に", "助詞", "格助詞"), ("行き", "行く", "動詞", "非自立可能"), ("まし", "ます", "助動詞", "*"), ("た", "た", "助動詞", "*")]);
    let dir = tempfile::tempdir().unwrap();
    let mut session = expression_session(dir.path(), tokens, json!([["花見", "はなみ", null, "", 0, ["flower viewing"], 5, ""]]));
    let found = session.lookup_japanese_at(text, Utf8Offset::new(text, 3).unwrap(), &context_options()).unwrap();
    assert_eq!(found.hits[0].hit.term, "花見");
    assert!(!found.context.unwrap().fallbacks.contains(&ContextFallback::DictionaryExpressionAtStart));
}

#[test]
fn incomplete_or_unknown_analysis_does_not_confirm_an_expression() {
    let text = "見に行きました";
    for variant in 0..3 {
        let mut tokens = seeing_tokens(text);
        match variant {
            0 => { tokens.remove(1); }
            1 => tokens[2].oov = true,
            _ => tokens[2].lemma = "異なる".into(),
        }
        if variant == 2 { tokens[2].normalized = "異なる".into(); }
        let dir = tempfile::tempdir().unwrap();
        let mut session = expression_session(dir.path(), tokens, json!([]));
        let found = session.lookup_japanese_at(text, Utf8Offset::new(text, 0).unwrap(), &context_options()).unwrap();
        assert_eq!(found.hits[0].hit.term, "見る", "variant {variant}");
        assert!(!found.context.unwrap().fallbacks.contains(&ContextFallback::DictionaryExpressionAtStart));
    }
}

fn compound_session(dir: &Path, tokens: Vec<AnalyzedToken>) -> LookupSession {
    expression_session(dir, tokens, json!([
        ["一言二言", "ひとことふたこと", null, "", 0, ["a word or two"], 5, ""],
        ["一言", "ひとこと", null, "", 0, ["a word"], 6, ""],
        ["二言", "ふたこと", null, "", 0, ["twice said"], 7, ""],
        ["二言目", "ふたことめ", null, "", 0, ["the second word"], 8, ""],
    ]))
}

fn he_said_tokens(text: &str, nouns: &[(&str, &str, &str)]) -> Vec<AnalyzedToken> {
    let mut rows = vec![("彼", "彼", "代名詞", "*"), ("に", "に", "助詞", "格助詞")];
    rows.extend(nouns.iter().map(|&(surface, first, second)| (surface, surface, first, second)));
    rows.extend([("言っ", "言う", "動詞", "一般"), ("た", "た", "助動詞", "*")]);
    expression_tokens(text, &rows)
}

#[test]
fn a_dictionary_compound_of_whole_noun_tokens_wins_over_its_first_token() {
    let text = "彼に一言二言言った";
    let tokens = he_said_tokens(text, &[("一言", "名詞", "普通名詞"), ("二言", "名詞", "普通名詞")]);
    let dir = tempfile::tempdir().unwrap();
    let mut session = compound_session(dir.path(), tokens);
    // A tap on the first token asks for the whole compound; a tap on the second keeps the analyzer's local word.
    for (tap, term, span, expression) in [(6, "一言二言", 6..18, true), (12, "二言", 12..18, false)] {
        let found = session.lookup_japanese_at(text, Utf8Offset::new(text, tap).unwrap(), &context_options()).unwrap();
        assert_eq!(found.hits[0].hit.term, term, "tap {tap}");
        assert_eq!(found.hits[0].span.range(), span, "tap {tap}");
        assert_eq!(found.context.unwrap().fallbacks.contains(&ContextFallback::DictionaryExpressionAtStart), expression, "tap {tap}");
    }
}

#[test]
fn a_suffix_after_a_noun_belongs_to_the_compound() {
    let text = "彼に二言目言った";
    let tokens = he_said_tokens(text, &[("二言", "名詞", "普通名詞"), ("目", "接尾辞", "名詞的")]);
    let dir = tempfile::tempdir().unwrap();
    let mut session = compound_session(dir.path(), tokens);
    let found = session.lookup_japanese_at(text, Utf8Offset::new(text, 6).unwrap(), &context_options()).unwrap();
    assert_eq!(found.hits[0].hit.term, "二言目");
    assert_eq!(found.hits[0].span.range(), 6..15);
}

#[test]
fn an_unknown_token_does_not_confirm_a_noun_compound() {
    let text = "彼に一言二言言った";
    let mut tokens = he_said_tokens(text, &[("一言", "名詞", "普通名詞"), ("二言", "名詞", "普通名詞")]);
    tokens[3].oov = true;
    let dir = tempfile::tempdir().unwrap();
    let mut session = compound_session(dir.path(), tokens);
    let found = session.lookup_japanese_at(text, Utf8Offset::new(text, 6).unwrap(), &context_options()).unwrap();
    assert_eq!(found.hits[0].hit.term, "一言");
    assert!(!found.context.unwrap().fallbacks.contains(&ContextFallback::DictionaryExpressionAtStart));
}

fn set_phrase_session(dir: &Path, tokens: Vec<AnalyzedToken>) -> LookupSession {
    expression_session(dir, tokens, json!([
        ["机上の空論", "きじょうのくうろん", null, "", 0, ["armchair theory"], 5, ""],
        ["机上", "きじょう", null, "", 0, ["on the desk"], 6, ""],
        ["あまりにも", "あまりにも", null, "", 0, ["too much"], 7, ""],
        ["あまり", "あまり", null, "", 0, ["not much"], 8, ""],
        ["には", "には", null, "", 0, ["as for"], 9, ""],
    ]))
}

#[test]
fn a_literal_set_phrase_of_whole_tokens_wins_over_its_first_word() {
    // A noun, a particle and a noun; an adverb and two particles. Neither has a predicate.
    for (text, rows, term, bytes) in [
        ("机上の空論を語る", vec![("机上", "机上", "名詞", "普通名詞"), ("の", "の", "助詞", "格助詞"), ("空論", "空論", "名詞", "普通名詞"), ("を", "を", "助詞", "格助詞"), ("語る", "語る", "動詞", "一般")], "机上の空論", 15),
        ("あまりにもひどい", vec![("あまり", "あまり", "副詞", "*"), ("に", "に", "助詞", "格助詞"), ("も", "も", "助詞", "係助詞"), ("ひどい", "ひどい", "形容詞", "一般")], "あまりにも", 15),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let mut session = set_phrase_session(dir.path(), expression_tokens(text, &rows));
        let found = session.lookup_japanese_at(text, Utf8Offset::new(text, 0).unwrap(), &context_options()).unwrap();
        assert_eq!(found.hits[0].hit.term, term, "{text}");
        assert_eq!(found.hits[0].span.range(), 0..bytes, "{text}");
        assert!(found.context.unwrap().fallbacks.contains(&ContextFallback::DictionaryExpressionAtStart), "{text}");
    }
}

#[test]
fn a_set_phrase_matched_by_its_reading_wins_over_its_first_word() {
    // The text is in kana, the headwords are in kanji: あまりにも is found as 余りにも by reading, with Sudachi's own
    // analysis of 形状詞 + に (助動詞) + も.
    let text = "あまりにもひどい";
    let tokens = expression_tokens(text, &[
        ("あまり", "あまり", "形状詞", "一般"), ("に", "だ", "助動詞", "*"), ("も", "も", "助詞", "係助詞"), ("ひどい", "ひどい", "形容詞", "一般"),
    ]);
    let dir = tempfile::tempdir().unwrap();
    let mut session = expression_session(dir.path(), tokens, json!([
        ["余り", "あまり", null, "", 0, ["remainder"], 5, ""],
        ["余りにも", "あまりにも", null, "", 0, ["too much"], 6, ""],
    ]));
    let found = session.lookup_japanese_at(text, Utf8Offset::new(text, 0).unwrap(), &context_options()).unwrap();
    assert_eq!(found.hits[0].hit.term, "余りにも");
    assert_eq!(found.hits[0].span.range(), 0..15);
    assert!(found.context.unwrap().fallbacks.contains(&ContextFallback::DictionaryExpressionAtStart));
}

#[test]
fn a_noun_with_particles_in_kana_is_not_taken_for_a_kanji_set_phrase_by_reading() {
    // ときには after たとき is plain grammar ("when it was ..."), not 時には ("sometimes"): a noun that can be an adverb
    // itself (とき is 副詞可能) does not match a kanji headword by reading.
    let text = "壊したときには、";
    let tokens = expression_tokens(text, &[
        ("壊し", "壊す", "動詞", "一般"), ("た", "た", "助動詞", "*"), ("とき", "時", "名詞", "普通名詞"),
        ("に", "に", "助詞", "格助詞"), ("は", "は", "助詞", "係助詞"), ("、", "、", "補助記号", "読点"),
    ]);
    let mut tokens = tokens;
    tokens[2].pos[2] = "副詞可能".into();
    let dir = tempfile::tempdir().unwrap();
    let mut session = expression_session(dir.path(), tokens, json!([
        ["時", "とき", null, "", 0, ["time"], 5, ""],
        ["時には", "ときには", null, "", 0, ["sometimes"], 6, ""],
    ]));
    let tap = Utf8Offset::new(text, text.find("とき").unwrap()).unwrap();
    let found = session.lookup_japanese_at(text, tap, &context_options()).unwrap();
    assert!(!found.context.unwrap().fallbacks.contains(&ContextFallback::DictionaryExpressionAtStart));
}

#[test]
fn a_two_character_combination_that_starts_on_a_particle_is_not_pulled_in_by_a_tap_on_it() {
    let text = "にはならない";
    let tokens = expression_tokens(text, &[("に", "に", "助詞", "格助詞"), ("は", "は", "助詞", "係助詞"), ("ならない", "なる", "動詞", "非自立可能")]);
    let dir = tempfile::tempdir().unwrap();
    let mut session = set_phrase_session(dir.path(), tokens);
    let found = session.lookup_japanese_at(text, Utf8Offset::new(text, 0).unwrap(), &context_options()).unwrap();
    assert!(!found.context.unwrap().fallbacks.contains(&ContextFallback::DictionaryExpressionAtStart));
}

#[test]
fn a_set_phrase_of_three_characters_or_more_that_starts_on_a_particle_or_auxiliary_wins_over_it() {
    // にして starts on a particle, ざるを得ない on a classical auxiliary. A longer phrase that starts before the tap
    // (一瞬にして, 行かざるを得ない) comes first in the lexical order; a tap on the first token asks for the grammar.
    for (text, rows, term, start, end) in [
        ("一瞬にして燃えた", vec![("一瞬", "一瞬", "名詞", "普通名詞"), ("に", "に", "助詞", "格助詞"), ("し", "する", "動詞", "非自立可能"), ("て", "て", "助詞", "接続助詞"), ("燃え", "燃える", "動詞", "一般"), ("た", "た", "助動詞", "*")], "にして", 6, 15),
        ("彼は行かざるを得ない", vec![("彼", "彼", "代名詞", "*"), ("は", "は", "助詞", "係助詞"), ("行か", "行く", "動詞", "非自立可能"), ("ざる", "ず", "助動詞", "*"), ("を", "を", "助詞", "格助詞"), ("得ない", "得る", "動詞", "非自立可能")], "ざるを得ない", 12, 30),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let mut session = expression_session(dir.path(), expression_tokens(text, &rows), json!([
            ["一瞬にして", "いっしゅんにして", null, "", 0, ["in an instant"], 5, ""],
            ["にして", "にして", null, "", 0, ["being"], 6, ""],
            ["行かざるを得ない", "いかざるをえない", null, "", 0, ["have to go"], 7, ""],
            ["ざるを得ない", "ざるをえない", null, "", 0, ["cannot help but"], 8, ""],
            ["ざる", "ざる", null, "", 0, ["not"], 9, ""],
        ]));
        let tap = Utf8Offset::new(text, start).unwrap();
        let before = session.lookup_japanese_at(text, tap, &JapaneseLookupOptions::default()).unwrap();
        assert_ne!(before.hits[0].span.range().start, start, "{text}: the lexical order starts with the longer phrase");
        let found = session.lookup_japanese_at(text, tap, &context_options()).unwrap();
        assert_eq!(found.hits[0].hit.term, term, "{text}");
        assert_eq!(found.hits[0].span.range(), start..end, "{text}");
        assert!(found.context.unwrap().fallbacks.contains(&ContextFallback::DictionaryExpressionAtStart), "{text}");
    }
}

#[test]
fn a_kana_spelling_wins_when_the_tokens_spell_the_kanji_headword() {
    // とのこと is と + の + こと for との事; ことができる is こと + が + できる for ことが出来る.
    for (text, rows, term, headword_rows) in [
        ("雨とのことだ", vec![("雨", "雨", "名詞", "普通名詞"), ("と", "と", "助詞", "格助詞"), ("の", "の", "助詞", "格助詞"), ("こと", "こと", "名詞", "普通名詞"), ("だ", "だ", "助動詞", "*")], "との事",
            json!([["との事", "とのこと", null, "", 0, ["I hear that"], 5, ""], ["と", "と", null, "", 0, ["and"], 6, ""]])),
        ("行くことができる", vec![("行く", "行く", "動詞", "非自立可能"), ("こと", "こと", "名詞", "普通名詞"), ("が", "が", "助詞", "格助詞"), ("できる", "できる", "動詞", "非自立可能")], "ことが出来る",
            json!([["ことが出来る", "ことができる", null, "", 0, ["can"], 5, ""], ["こと", "こと", null, "", 0, ["thing"], 6, ""]])),
    ] {
        let mut tokens = expression_tokens(text, &rows);
        for token in &mut tokens {
            match token.surface.as_str() {
                "こと" => { token.pos[2] = "一般".into(); }
                "できる" => { token.normalized = "出来る".into(); }
                _ => {}
            }
        }
        let tap_at = text.find(if term == "との事" { "と" } else { "こと" }).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let mut session = expression_session(dir.path(), tokens, headword_rows);
        let found = session.lookup_japanese_at(text, Utf8Offset::new(text, tap_at).unwrap(), &context_options()).unwrap();
        assert_eq!(found.hits[0].hit.term, term, "{text}");
        assert!(found.context.unwrap().fallbacks.contains(&ContextFallback::DictionaryExpressionAtStart), "{text}");
    }
}

#[test]
fn a_homophone_of_the_tapped_words_is_not_taken_for_the_kana_spelling_of_a_phrase() {
    // 殊に (adverb, "especially") is read ことに, but 嬉しいことに is こと + に: two tokens, a formal noun and a particle.
    let text = "嬉しいことに、";
    let mut tokens = expression_tokens(text, &[("嬉しい", "嬉しい", "形容詞", "一般"), ("こと", "こと", "名詞", "普通名詞"), ("に", "に", "助詞", "格助詞"), ("、", "、", "補助記号", "読点")]);
    tokens[1].pos[2] = "一般".into();
    let dir = tempfile::tempdir().unwrap();
    let mut session = expression_session(dir.path(), tokens, json!([
        ["こと", "こと", null, "", 0, ["thing"], 5, ""],
        ["殊に", "ことに", null, "", 0, ["especially"], 6, ""],
    ]));
    let found = session.lookup_japanese_at(text, Utf8Offset::new(text, text.find("こと").unwrap()).unwrap(), &context_options()).unwrap();
    assert!(!found.context.unwrap().fallbacks.contains(&ContextFallback::DictionaryExpressionAtStart));
}

#[test]
fn a_homophone_headword_is_not_the_kana_spelling_of_a_phrase_that_starts_on_a_particle() {
    // 内海 is read ないかい, but 開けないかい is ない + かい; 似つく is read につけ here, but its つく is not the つけ of 見るにつけ.
    for (text, rows, tap_at, extra) in [
        ("開けないかい", vec![("開け", "開ける", "動詞", "一般"), ("ない", "ない", "助動詞", "*"), ("かい", "かい", "助詞", "終助詞")], "ない",
            json!([["内海", "ないかい", null, "", 0, ["inland sea"], 5, ""], ["ない", "ない", null, "", 0, ["not"], 6, ""]])),
        ("見るにつけ", vec![("見る", "見る", "動詞", "一般"), ("に", "に", "助詞", "格助詞"), ("つけ", "付ける", "動詞", "一般")], "に",
            json!([["似つく", "につく", null, "v5", 0, ["to resemble"], 5, ""], ["に", "に", null, "", 0, ["at"], 6, ""]])),
        // 賀する is read がする, but in 匂いがする the particle が starts the phrase: a phrase that starts on a particle keeps it in kana.
        ("匂いがする", vec![("匂い", "匂い", "名詞", "普通名詞"), ("が", "が", "助詞", "格助詞"), ("する", "する", "動詞", "非自立可能")], "が",
            json!([["賀する", "がする", null, "", 0, ["to congratulate"], 5, ""], ["が", "が", null, "", 0, ["but"], 6, ""]])),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let mut session = expression_session(dir.path(), expression_tokens(text, &rows), extra);
        let found = session.lookup_japanese_at(text, Utf8Offset::new(text, text.find(tap_at).unwrap()).unwrap(), &context_options()).unwrap();
        assert!(!found.context.unwrap().fallbacks.contains(&ContextFallback::DictionaryExpressionAtStart), "{text}");
    }
}

fn frequency_archive(dir: &Path, rows: serde_json::Value) -> std::path::PathBuf {
    let path = dir.join("frequency.zip");
    let mut zip = ZipWriter::new(File::create(&path).unwrap());
    for (name, value) in [
        ("index.json", json!({"title": "Frequency Fixture", "revision": "1", "format": 3, "frequencyMode": "rank-based", "attribution": "Fixture"})),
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
    let tokens = expression_tokens(text, &[("見る", "見る", "動詞", "一般"), ("に", "に", "助詞", "格助詞"), ("つけ", "付ける", "動詞", "一般")]);
    let dir = tempfile::tempdir().unwrap();
    let frequency = FrequencyDictionary::open_yomitan(frequency_archive(dir.path(), json!([["似つく", "freq", 100], ["に付け", "freq", 90000], ["に", "freq", 1]]))).unwrap();
    let root = install_rows(dir.path(), json!([
        ["似つく", "につく", null, "v5", 0, ["to resemble"], 5, ""],
        ["に付け", "につけ", null, "", 0, ["every time"], 6, ""],
        ["に", "に", null, "", 0, ["at"], 7, ""],
    ]));
    let mut session = Engine::open(root).unwrap()
        .with_frequency_dictionary(Arc::new(frequency))
        .with_context_analyzer(Arc::new(Tokens(tokens))).session().unwrap();
    let tap = Utf8Offset::new(text, text.find("に").unwrap()).unwrap();
    let mut plain = JapaneseLookupOptions::contextual();
    plain.context_ranking = false;
    let before = session.lookup_japanese_at(text, tap, &plain).unwrap();
    let span: Vec<_> = before.hits.iter().filter(|h| h.span.range() == (6..text.len())).map(|h| h.hit.term.as_str()).collect();
    assert_eq!(span.first(), Some(&"似つく"), "the frequency order starts with the homophone: {span:?}");
    let found = session.lookup_japanese_at(text, tap, &JapaneseLookupOptions::contextual()).unwrap();
    assert_eq!(found.hits[0].hit.term, "に付け");
    assert!(found.context.unwrap().fallbacks.contains(&ContextFallback::DictionaryExpressionAtStart));
}

/// A token with a third POS level and a normalized form, as Sudachi gives them.
fn sudachi_token(token: &mut AnalyzedToken, third: &str, normalized: &str) {
    token.pos[2] = third.into();
    token.normalized = normalized.into();
}

#[test]
fn an_inflected_dictionary_expression_that_starts_on_a_particle_or_formal_noun_is_one_word() {
    // Polite and past forms of expressions that start on a particle, an auxiliary, ない or a formal noun. The headword is
    // in kanji (ことが出来る, ずには居られない) or in kana; the verb inside is typed in its own inflected form.
    type Row = (&'static str, &'static str, &'static str, &'static str);
    let cases: Vec<(&str, Vec<Row>, &str, &str, serde_json::Value)> = vec![
        ("入場することができます", vec![("入場", "入場", "名詞", "普通名詞"), ("する", "為る", "動詞", "非自立可能"), ("こと", "こと", "名詞", "普通名詞"), ("が", "が", "助詞", "格助詞"), ("でき", "できる", "動詞", "非自立可能"), ("ます", "ます", "助動詞", "*")],
            "ことができ", "ことが出来る", json!([["ことが出来る", "ことができる", null, "v1", 0, ["can"], 5, ""], ["こと", "こと", null, "", 0, ["thing"], 6, ""]])),
        ("もう帰るしかないです", vec![("もう", "もう", "副詞", "*"), ("帰る", "帰る", "動詞", "一般"), ("しか", "しか", "助詞", "副助詞"), ("ない", "ない", "形容詞", "非自立可能"), ("です", "です", "助動詞", "*")],
            "しか", "しかない", json!([["しかない", "しかない", null, "adj-i", 0, ["nothing but"], 5, ""], ["しか", "しか", null, "", 0, ["only"], 6, ""]])),
        ("認めずにはいられなかった", vec![("認め", "認める", "動詞", "一般"), ("ず", "ず", "助動詞", "*"), ("に", "に", "助詞", "格助詞"), ("は", "は", "助詞", "係助詞"), ("いら", "居る", "動詞", "非自立可能"), ("れ", "れる", "助動詞", "*"), ("なかっ", "ない", "助動詞", "*"), ("た", "た", "助動詞", "*")],
            "ずにはいら", "ずには居られない", json!([["ずには居られない", "ずにはいられない", null, "adj-i", 0, ["cannot help"], 5, ""], ["ず", "ず", null, "", 0, ["not"], 6, ""]])),
        ("日本に住むことになっています", vec![("日本", "日本", "名詞", "固有名詞"), ("に", "に", "助詞", "格助詞"), ("住む", "住む", "動詞", "一般"), ("こと", "こと", "名詞", "普通名詞"), ("に", "に", "助詞", "格助詞"), ("なっ", "なる", "動詞", "非自立可能"), ("て", "て", "助詞", "接続助詞"), ("い", "いる", "動詞", "非自立可能"), ("ます", "ます", "助動詞", "*")],
            "ことになっ", "ことになっている", json!([["ことになっている", "ことになっている", null, "v1", 0, ["it is decided"], 5, ""], ["こと", "こと", null, "", 0, ["thing"], 6, ""]])),
        ("寝ないといけなかった", vec![("寝", "寝る", "動詞", "一般"), ("ない", "ない", "形容詞", "非自立可能"), ("と", "と", "助詞", "接続助詞"), ("いけ", "行ける", "動詞", "非自立可能"), ("なかっ", "ない", "助動詞", "*"), ("た", "た", "助動詞", "*")],
            "ないと", "ないといけない", json!([["ないといけない", "ないといけない", null, "adj-i", 0, ["must"], 5, ""], ["ない", "ない", null, "adj-i", 0, ["not"], 6, ""]])),
    ];
    for (text, rows, tap_at, term, extra) in cases {
        let mut tokens = expression_tokens(text, &rows);
        for token in &mut tokens {
            match token.surface.as_str() {
                "こと" => sudachi_token(token, "一般", "こと"),
                "でき" => sudachi_token(token, "*", "出来る"),
                "いら" => sudachi_token(token, "*", "居る"),
                _ => {}
            }
        }
        let dir = tempfile::tempdir().unwrap();
        let mut session = expression_session(dir.path(), tokens, extra);
        let start = text.find(tap_at).unwrap();
        let found = session.lookup_japanese_at(text, Utf8Offset::new(text, start).unwrap(), &context_options()).unwrap();
        assert_eq!(found.hits[0].span.range(), start..text.len(), "{text}");
        assert_eq!(found.hits[0].hit.term, term, "{text}");
        assert!(found.context.unwrap().fallbacks.contains(&ContextFallback::DictionaryExpressionAtStart), "{text}");
    }
}

#[test]
fn a_headword_may_write_the_first_auxiliary_in_kanji_as_the_analyzer_does() {
    // 無くてはいけません is read なくてはいけません; the first token なく is ない in kana for Sudachi Core, the headword writes it 無く.
    let text = "待たなくてはいけません";
    let mut tokens = expression_tokens(text, &[("待た", "待つ", "動詞", "一般"), ("なく", "ない", "助動詞", "*"), ("て", "て", "助詞", "接続助詞"), ("は", "は", "助詞", "係助詞"), ("いけ", "行ける", "動詞", "非自立可能"), ("ませ", "ます", "助動詞", "*"), ("ん", "ず", "助動詞", "*")]);
    sudachi_token(&mut tokens[1], "*", "ない");
    let dir = tempfile::tempdir().unwrap();
    let mut session = expression_session(dir.path(), tokens, json!([
        ["無くてはいけません", "なくてはいけません", null, "", 0, ["must"], 5, ""],
        ["ない", "ない", null, "adj-i", 0, ["not"], 6, ""],
    ]));
    let start = text.find("なく").unwrap();
    let found = session.lookup_japanese_at(text, Utf8Offset::new(text, start).unwrap(), &context_options()).unwrap();
    assert_eq!(found.hits[0].hit.term, "無くてはいけません");
    assert_eq!(found.hits[0].span.range(), start..text.len());
    assert!(found.context.unwrap().fallbacks.contains(&ContextFallback::DictionaryExpressionAtStart));
}

fn negative_request_session(dir: &Path) -> LookupSession {
    let text = "食べないでください";
    let mut tokens = expression_tokens(text, &[("食べ", "食べる", "動詞", "一般"), ("ない", "ない", "助動詞", "*"), ("で", "で", "助詞", "接続助詞"), ("ください", "下さる", "動詞", "非自立可能")]);
    sudachi_token(&mut tokens[1], "*", "無い");
    expression_session(dir, tokens, json!([
        ["食べる", "たべる", null, "v1", 0, ["eat"], 5, ""],
        ["ない", "ない", null, "adj-i", 0, ["not"], 6, ""],
        ["薙ぐ", "なぐ", null, "v5", 0, ["to mow down"], 7, ""],
    ]))
}

#[test]
fn a_negative_request_is_one_word_for_a_tap_on_the_verb() {
    let text = "食べないでください";
    let dir = tempfile::tempdir().unwrap();
    let mut session = negative_request_session(dir.path());
    let found = session.lookup_japanese_at(text, Utf8Offset::new(text, 0).unwrap(), &context_options()).unwrap();
    assert_eq!(found.hits[0].hit.term, "食べる");
    assert_eq!(found.hits[0].span.range(), 0..text.len());
}

#[test]
fn a_tap_on_the_negative_auxiliary_is_not_taken_for_the_request_of_a_verb_that_sounds_the_same() {
    // 薙いでください is read ないでください, but after 食べ the analyzer knows ない as the negative auxiliary: closed-class
    // tokens are not second-guessed by a verb form that starts inside them.
    let text = "食べないでください";
    let dir = tempfile::tempdir().unwrap();
    let mut session = negative_request_session(dir.path());
    let found = session.lookup_japanese_at(text, Utf8Offset::new(text, "食べ".len()).unwrap(), &context_options()).unwrap();
    assert_eq!(found.hits[0].hit.term, "ない");
}

#[test]
fn the_te_form_of_a_verb_is_not_taken_for_a_homophone_headword_by_reading() {
    // 手負い is read ておい, but in やっておいた the て belongs to やって and おい to おく.
    let text = "やっておいた";
    let tokens = expression_tokens(text, &[("やっ", "やる", "動詞", "一般"), ("て", "て", "助詞", "接続助詞"), ("おい", "置く", "動詞", "非自立可能"), ("た", "た", "助動詞", "*")]);
    let dir = tempfile::tempdir().unwrap();
    let mut session = expression_session(dir.path(), tokens, json!([
        ["手負い", "ておい", null, "", 0, ["wounded"], 5, ""],
        ["て", "て", null, "", 0, ["and"], 6, ""],
    ]));
    let found = session.lookup_japanese_at(text, Utf8Offset::new(text, text.find("て").unwrap()).unwrap(), &context_options()).unwrap();
    assert!(!found.context.unwrap().fallbacks.contains(&ContextFallback::DictionaryExpressionAtStart));
}

#[test]
fn a_te_form_with_a_subsidiary_verb_is_one_word_with_the_whole_chain() {
    // 支えておいた is 支える through 支えておく (Past) and 支える (Preparation): the proposal must not stop at て.
    for (text, rows) in [
        ("支えておいた", vec![("支え", "支える", "動詞", "一般"), ("て", "て", "助詞", "接続助詞"), ("おい", "おく", "動詞", "非自立可能"), ("た", "た", "助動詞", "*")]),
        ("支えている", vec![("支え", "支える", "動詞", "一般"), ("て", "て", "助詞", "接続助詞"), ("いる", "いる", "動詞", "非自立可能")]),
        ("支えてしまった", vec![("支え", "支える", "動詞", "一般"), ("て", "て", "助詞", "接続助詞"), ("しまっ", "しまう", "動詞", "非自立可能"), ("た", "た", "助動詞", "*")]),
        ("支えてみた", vec![("支え", "支える", "動詞", "一般"), ("て", "て", "助詞", "接続助詞"), ("み", "みる", "動詞", "非自立可能"), ("た", "た", "助動詞", "*")]),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let mut session = expression_session(dir.path(), expression_tokens(text, &rows), json!([
            ["支える", "ささえる", null, "v1", 0, ["support"], 5, ""],
        ]));
        let found = session.lookup_japanese_at(text, Utf8Offset::new(text, 0).unwrap(), &context_options()).unwrap();
        assert_eq!(found.hits[0].hit.term, "支える", "{text}");
        assert_eq!(found.hits[0].span.range(), 0..text.len(), "{text}");
    }
}

#[test]
fn the_polite_negative_of_an_i_adjective_is_one_word_with_the_whole_chain() {
    // Sudachi splits 高くありません into 高く|あり|ませ|ん; the first card must still cover all of it, not stop at 高く.
    for (text, rows) in [
        ("高くありません", vec![("高く", "高い", "形容詞", "一般"), ("あり", "ある", "動詞", "非自立可能"), ("ませ", "ます", "助動詞", "*"), ("ん", "ず", "助動詞", "*")]),
        ("高くありませんでした", vec![("高く", "高い", "形容詞", "一般"), ("あり", "ある", "動詞", "非自立可能"), ("ませ", "ます", "助動詞", "*"), ("ん", "ず", "助動詞", "*"), ("でし", "です", "助動詞", "*"), ("た", "た", "助動詞", "*")]),
        ("食べたくありません", vec![("食べ", "食べる", "動詞", "一般"), ("たく", "たい", "助動詞", "*"), ("あり", "ある", "動詞", "非自立可能"), ("ませ", "ます", "助動詞", "*"), ("ん", "ず", "助動詞", "*")]),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let mut session = expression_session(dir.path(), expression_tokens(text, &rows), json!([
            ["高い", "たかい", null, "adj-i", 0, ["high"], 5, ""],
            ["食べる", "たべる", null, "v1", 0, ["eat"], 6, ""],
        ]));
        let found = session.lookup_japanese_at(text, Utf8Offset::new(text, 0).unwrap(), &context_options()).unwrap();
        assert_eq!(found.hits[0].span.range(), 0..text.len(), "{text}");
    }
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
