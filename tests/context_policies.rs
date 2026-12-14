use crate::common;
use serde_json::{Value, json};
use std::assert_matches;
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};
use tachibana::CancellationToken;
use tachibana::{
    AnalysisMode, AnalyzedToken, AnalyzedUnit, ContextAnalysis, ContextAnalyzer, Engine, Error,
    ImportOptions, Importer, JapaneseLookupOptions, Utf8Offset, Utf8Span,
};

fn setup(rows: Value) -> (tempfile::TempDir, Engine) {
    let directory = tempfile::tempdir().unwrap();
    let archive = directory.path().join("boundaries.zip");
    common::write_zip(
        &archive,
        common::index("boundaries"),
        &[("term_bank_1.json", serde_json::to_vec(&rows).unwrap())],
    );
    let root = directory.path().join("store");
    Importer::open(&root)
        .unwrap()
        .import_file(archive, &ImportOptions::default())
        .unwrap();
    (directory, Engine::open(root).unwrap())
}

#[derive(Debug)]
struct ZeroWidthUnit {
    offset: usize,
    invalid_surface: bool,
}

impl ContextAnalyzer for ZeroWidthUnit {
    fn analyze(&self, text: &str) -> Result<Vec<AnalyzedToken>, Error> {
        [(0, 3), (3, 6)]
            .into_iter()
            .map(|(start, end)| {
                let surface = &text[start..end];
                Ok(
                    AnalyzedToken::new(surface, Utf8Span::new(text, start..end)?)
                        .with_pos(vec!["名詞".into()]),
                )
            })
            .collect()
    }

    fn analyze_with_units(&self, text: &str) -> Result<ContextAnalysis, Error> {
        let tokens = self.analyze(text)?;
        let empty = AnalyzedToken::new(
            if self.invalid_surface { "株" } else { "" },
            Utf8Span::new(text, self.offset..self.offset)?,
        )
        .with_lemma("株")
        .with_normalized("株")
        .with_pos(vec!["名詞".into()]);
        let mut split = vec![tokens[0].clone()];
        split.insert(if self.offset == 0 { 0 } else { 1 }, empty);
        {
            let units = vec![AnalyzedUnit::new(tokens[0].span, AnalysisMode::A, split)];
            Ok(ContextAnalysis::new(tokens).with_units(units))
        }
    }
}

#[test]
fn zero_width_nested_tokens_do_not_fail_search_or_supply_tapped_spans() {
    for offset in [0, 3] {
        let (_dir, engine) = setup(json!([
            ["猫", "ねこ", "", "", 0, ["cat"], 1, ""],
            ["㍿", "かぶしきがいしゃ", "", "", 0, ["company"], 2, ""]
        ]));
        let engine = engine.with_context_analyzer(Arc::new(ZeroWidthUnit {
            offset,
            invalid_surface: false,
        }));
        let session = engine.session().unwrap();
        let text = "㍿猫";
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
        let host = tachibana::contract::HostEngine::from(engine)
            .session()
            .unwrap();
        for position in [0, 3] {
            host.lookup_reader_cards(&tachibana::contract::ReaderLookupRequest::new(
                7,
                text,
                position,
                tachibana::contract::CoordinateUnit::Utf8Bytes,
            ))
            .unwrap();
        }
    }
}

#[test]
fn empty_nested_tokens_still_require_the_original_empty_surface() {
    let (_dir, engine) = setup(json!([["猫", "ねこ", "", "", 0, ["cat"], 1, ""]]));
    let engine = engine.with_context_analyzer(Arc::new(ZeroWidthUnit {
        offset: 3,
        invalid_surface: true,
    }));
    let text = "㍿猫";
    let mut options = JapaneseLookupOptions::default();
    options.context.rerank = true;
    options.context.nested_units = true;
    assert_matches!(
        engine.session().unwrap().lookup_japanese_at(
            text,
            Utf8Offset::new(text, 3).unwrap(),
            &options,
            &CancellationToken::default()
        ),
        Err(Error::InvalidLookupOptions(_))
    );
}

#[derive(Debug)]
struct Compound {
    calls: Arc<AtomicUsize>,
    invalid: bool,
}

impl ContextAnalyzer for Compound {
    fn analyze(&self, text: &str) -> Result<Vec<AnalyzedToken>, Error> {
        Ok(self.analyze_with_units(text)?.tokens)
    }
    fn analyze_with_units(&self, text: &str) -> Result<ContextAnalysis, Error> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let start = text.find("国家公務員").unwrap();
        let token = |range: std::ops::Range<usize>| -> Result<AnalyzedToken, Error> {
            let span = Utf8Span::new(text, start + range.start..start + range.end)?;
            let surface = text[span.range()].to_owned();
            Ok(AnalyzedToken::new(surface.clone(), span)
                .with_normalized(surface)
                .with_pos(vec!["名詞".into()]))
        };
        let parent = token(0..15)?;
        let mut a = vec![token(0..6)?, token(6..12)?, token(12..15)?];
        if self.invalid {
            a.remove(0);
        }
        Ok(ContextAnalysis::new(vec![parent.clone()]).with_units(vec![
            AnalyzedUnit::new(parent.span, AnalysisMode::A, a),
            AnalyzedUnit::new(
                parent.span,
                AnalysisMode::B,
                vec![token(0..6)?, token(6..15)?],
            ),
        ]))
    }
}

#[test]
fn nested_components_and_whole_word_survive_small_hit_limits_and_repeated_taps() {
    let rows = json!([
        [
            "国家公務員",
            "こっかこうむいん",
            "",
            "",
            0,
            ["whole"],
            1,
            ""
        ],
        [
            "国家公務員",
            "こっかこうむいん",
            "",
            "",
            0,
            ["whole 2"],
            2,
            ""
        ],
        ["国家", "こっか", "", "", 0, ["state"], 3, ""],
        ["公務", "こうむ", "", "", 0, ["duties"], 4, ""],
        ["公務員", "こうむいん", "", "", 0, ["servant"], 5, ""]
    ]);
    let (_dir, engine) = setup(rows);
    let extra = _dir.path().join("extra.zip");
    common::write_zip(
        &extra,
        common::index("extra"),
        &[(
            "term_bank_1.json",
            serde_json::to_vec(&json!([
                [
                    "国家公務員",
                    "こっかこうむいん",
                    "",
                    "",
                    0,
                    ["other dictionary"],
                    1,
                    ""
                ],
                ["公務", "こうむ", "", "", 0, ["other dictionary"], 2, ""]
            ]))
            .unwrap(),
        )],
    );
    Importer::open(_dir.path().join("store"))
        .unwrap()
        .import_file(extra, &ImportOptions::default())
        .unwrap();
    let calls = Arc::new(AtomicUsize::new(0));
    let engine = engine.with_context_analyzer(Arc::new(Compound {
        calls: calls.clone(),
        invalid: false,
    }));
    let session = engine.session().unwrap();
    let text = "😀国家公務員です";
    let mut options = JapaneseLookupOptions::default();
    options.context.rerank = true;
    options.context.nested_units = true;
    for (tap, expected) in [(4, ["国家公務員", "国家"]), (10, ["公務", "国家公務員"])]
    {
        for diversify in [false, true] {
            options.diversify_spans = diversify;
            for limit in [1, 2, 8] {
                options.limit = limit;
                let found = session
                    .lookup_japanese_at(
                        text,
                        Utf8Offset::new(text, tap).unwrap(),
                        &options,
                        &CancellationToken::default(),
                    )
                    .unwrap();
                let terms: Vec<_> = found
                    .hits
                    .iter()
                    .take(2)
                    .map(|hit| hit.hit.term.as_str())
                    .collect();
                assert_eq!(
                    terms,
                    expected[..limit.min(2) as usize],
                    "{tap}:{limit}:{diversify}"
                );
            }
        }
    }
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    // Reader grouping must preserve the same first two cards despite duplicate articles.
    let host = tachibana::contract::HostEngine::from(engine)
        .session()
        .unwrap();
    let config = {
        let mut config = tachibana::contract::ReaderLookupOptions::default();
        config.nested_units = Some(true);
        config.limit = 2;
        config
    };
    let request = tachibana::contract::ReaderLookupRequest::new(
        1,
        text,
        4,
        tachibana::contract::CoordinateUnit::Utf16CodeUnits,
    );
    let response = host
        .lookup_reader(&request.clone().with_options(config.clone()))
        .unwrap();
    assert_eq!(
        response
            .words
            .iter()
            .map(|word| word.term.as_str())
            .collect::<Vec<_>>(),
        ["公務", "国家公務員"]
    );
    assert_eq!(response.highlight.unwrap().utf8.start, 10);
}

#[test]
fn malformed_nested_units_are_errors_and_source_budgets_remain_bounded() {
    let (_dir, engine) = setup(json!([[
        "国家公務員",
        "こっかこうむいん",
        "",
        "",
        0,
        ["whole"],
        1,
        ""
    ]]));
    let text = "国家公務員";
    let mut options = JapaneseLookupOptions::default();
    options.context.rerank = true;
    options.context.nested_units = true;
    for invalid in [true, false] {
        let session = engine
            .clone()
            .with_context_analyzer(Arc::new(Compound {
                calls: Arc::default(),
                invalid,
            }))
            .session()
            .unwrap();
        options.max_source_candidates = 1;
        options.max_candidates = 1;
        let found = session.lookup_japanese_at(
            text,
            Utf8Offset::new(text, 0).unwrap(),
            &options,
            &CancellationToken::default(),
        );
        if invalid {
            assert!(found.is_err());
        } else {
            let found = found.unwrap();
            assert!(found.stats.source_candidates <= 1 && found.stats.candidates_generated <= 1);
            assert!(found.truncated());
        }
    }
}

/// The analyzer has no token for 日本語教育: its primary tokens are 日本語 and 教育, as SudachiDict Core splits them.
#[derive(Debug)]
struct SplitHead;

impl ContextAnalyzer for SplitHead {
    fn analyze(&self, text: &str) -> Result<Vec<AnalyzedToken>, Error> {
        Ok(self.analyze_with_units(text)?.tokens)
    }
    fn analyze_with_units(&self, text: &str) -> Result<ContextAnalysis, Error> {
        let token = |range: std::ops::Range<usize>| -> Result<AnalyzedToken, Error> {
            let span = Utf8Span::new(text, range)?;
            let surface = text[span.range()].to_owned();
            Ok(AnalyzedToken::new(surface.clone(), span)
                .with_normalized(surface)
                .with_pos(vec!["名詞".into()]))
        };
        let head = token(0..9)?;
        Ok(
            ContextAnalysis::new(vec![head.clone(), token(9..15)?]).with_units(vec![
                AnalyzedUnit::new(head.span, AnalysisMode::A, vec![token(0..6)?, token(6..9)?]),
            ]),
        )
    }
}

#[test]
fn a_dictionary_word_longer_than_the_primary_token_stays_first_at_its_start() {
    // 日本語教育 is a dictionary word although the analyzer splits it: a tap on 日 must give it before 日本語 and 日本.
    let (_dir, engine) = setup(json!([
        [
            "日本語教育",
            "にほんごきょういく",
            "",
            "",
            0,
            ["whole"],
            1,
            ""
        ],
        ["日本語", "にほんご", "", "", 0, ["language"], 2, ""],
        ["日本", "にほん", "", "", 0, ["Japan"], 3, ""]
    ]));
    let session = engine
        .with_context_analyzer(Arc::new(SplitHead))
        .session()
        .unwrap();
    let text = "日本語教育について";
    let mut options = JapaneseLookupOptions::default();
    options.context.rerank = true;
    options.context.nested_units = true;
    for diversify in [false, true] {
        options.diversify_spans = diversify;
        for limit in [1, 2, 8] {
            options.limit = limit;
            let found = session
                .lookup_japanese_at(
                    text,
                    Utf8Offset::new(text, 0).unwrap(),
                    &options,
                    &CancellationToken::default(),
                )
                .unwrap();
            let terms: Vec<_> = found
                .hits
                .iter()
                .take(3)
                .map(|hit| hit.hit.term.as_str())
                .collect();
            let expected = ["日本語教育", "日本語", "日本"];
            assert_eq!(
                terms,
                expected[..limit.min(3) as usize],
                "{limit}:{diversify}"
            );
        }
    }
}

/// One primary token 神奈川県横浜市 that is not a dictionary word, with the A and B splits SudachiDict Core gives it.
#[derive(Debug)]
struct Prefecture;

impl ContextAnalyzer for Prefecture {
    fn analyze(&self, text: &str) -> Result<Vec<AnalyzedToken>, Error> {
        Ok(self.analyze_with_units(text)?.tokens)
    }
    fn analyze_with_units(&self, text: &str) -> Result<ContextAnalysis, Error> {
        let token = |range: std::ops::Range<usize>| -> Result<AnalyzedToken, Error> {
            let span = Utf8Span::new(text, range)?;
            let surface = text[span.range()].to_owned();
            Ok(AnalyzedToken::new(surface.clone(), span)
                .with_normalized(surface)
                .with_pos(vec!["名詞".into()]))
        };
        let parent = token(0..21)?;
        Ok(ContextAnalysis::new(vec![parent.clone()]).with_units(vec![
            AnalyzedUnit::new(
                parent.span,
                AnalysisMode::B,
                vec![token(0..12)?, token(12..21)?],
            ),
            AnalyzedUnit::new(
                parent.span,
                AnalysisMode::A,
                vec![token(0..9)?, token(9..12)?, token(12..18)?, token(18..21)?],
            ),
        ]))
    }
}

#[test]
fn at_the_start_of_a_compound_the_longest_dictionary_component_comes_first() {
    let (_dir, engine) = setup(json!([
        ["神奈川", "かながわ", "", "", 0, ["Kanagawa"], 1, ""],
        [
            "神奈川県",
            "かながわけん",
            "",
            "",
            0,
            ["Kanagawa Prefecture"],
            2,
            ""
        ],
        ["横浜市", "よこはまし", "", "", 0, ["Yokohama"], 3, ""]
    ]));
    let session = engine
        .with_context_analyzer(Arc::new(Prefecture))
        .session()
        .unwrap();
    let text = "神奈川県横浜市に所在する";
    let mut options = JapaneseLookupOptions::default();
    options.context.rerank = true;
    options.context.nested_units = true;
    for limit in [1, 2, 8] {
        options.limit = limit;
        let found = session
            .lookup_japanese_at(
                text,
                Utf8Offset::new(text, 0).unwrap(),
                &options,
                &CancellationToken::default(),
            )
            .unwrap();
        let terms: Vec<_> = found
            .hits
            .iter()
            .take(2)
            .map(|hit| hit.hit.term.as_str())
            .collect();
        let expected = ["神奈川県", "神奈川"];
        assert_eq!(terms, expected[..limit.min(2) as usize], "{limit}");
    }
}

#[test]
fn nested_units_cannot_restore_a_fragment_of_a_number() {
    #[derive(Debug)]
    struct Number;
    impl ContextAnalyzer for Number {
        fn analyze(&self, text: &str) -> Result<Vec<AnalyzedToken>, Error> {
            Ok(common::cases::tokens(text, "２5歳:名詞").unwrap())
        }
        fn analyze_with_units(&self, text: &str) -> Result<ContextAnalysis, Error> {
            let tokens = self.analyze(text)?;
            let parts = common::cases::tokens(text, "２:名詞 5歳:名詞").unwrap();
            let unit = AnalyzedUnit::new(tokens[0].span, AnalysisMode::A, parts);
            Ok(ContextAnalysis::new(tokens).with_units(vec![unit]))
        }
    }
    let (_dir, engine) = setup(json!([
        ["5歳", "ごさい", "", "", 0, ["five"], 1, ""],
        ["２5歳", "にじゅうごさい", "", "", 0, ["twenty-five"], 2, ""],
    ]));
    let session = engine
        .with_context_analyzer(Arc::new(Number))
        .session()
        .unwrap();
    let text = "２5歳";
    let mut options = JapaneseLookupOptions::extended();
    options.context.rerank = true;
    options.context.nested_units = true;
    let result = session
        .lookup_japanese_at(
            text,
            Utf8Offset::new(text, 4).unwrap(),
            &options,
            &CancellationToken::default(),
        )
        .unwrap();
    assert_eq!(result.hits[0].hit.term, text);
    assert!(result.hits.iter().all(|hit| hit.hit.term != "5歳"));
}
