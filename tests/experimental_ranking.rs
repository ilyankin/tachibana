use crate::common;
use jp_dictionary::CancellationToken;
use jp_dictionary::{
    AnalysisMode, AnalyzedToken, AnalyzedUnit, ContextAnalysis, ContextAnalyzer, Engine, Error,
    ImportOptions, Importer, JapaneseLookupOptions, NormalizationOptions, Utf8Offset, Utf8Span,
};
use serde_json::{Value, json};
use std::assert_matches;
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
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
    Importer::new(&root)
        .unwrap()
        .import_yomitan(archive, &ImportOptions::default())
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
                Ok(AnalyzedToken::new(
                    surface,
                    surface,
                    surface,
                    vec!["名詞".into()],
                    Utf8Span::new(text, start..end)?,
                    false,
                ))
            })
            .collect()
    }

    fn analyze_with_units(&self, text: &str) -> Result<ContextAnalysis, Error> {
        let tokens = self.analyze(text)?;
        let empty = AnalyzedToken::new(
            if self.invalid_surface { "株" } else { "" },
            "株",
            "株",
            vec!["名詞".into()],
            Utf8Span::new(text, self.offset..self.offset)?,
            false,
        );
        let mut split = vec![tokens[0].clone()];
        split.insert(if self.offset == 0 { 0 } else { 1 }, empty);
        Ok(ContextAnalysis {
            units: vec![AnalyzedUnit {
                parent: tokens[0].span,
                mode: AnalysisMode::A,
                tokens: split,
            }],
            tokens,
        })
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
        let host = jp_dictionary::contract::HostEngine::from_engine(engine)
            .session()
            .unwrap();
        for position in [0, 3] {
            host.lookup_reader_cards(&jp_dictionary::contract::ReaderLookupRequest {
                request_id: 7,
                text: text.into(),
                position,
                unit: jp_dictionary::contract::CoordinateUnit::Utf8Bytes,
                ruby: vec![],
            })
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

#[test]
fn particle_capture_is_ranked_before_the_hit_limit_without_removing_paths() {
    let (_dir, engine) = setup(json!([
        ["早める", "はやめる", "", "v1", 0, ["hasten"], 1, ""],
        ["止める", "やめる", "", "v1", 0, ["stop"], 2, ""],
        ["すごいの", "すごいの", "", "", 0, ["captured tail"], 3, ""],
        ["すごい", "すごい", "", "adj-i", 0, ["great"], 4, ""]
    ]));
    let session = engine.session().unwrap();
    for (text, tap, expected) in [
        ("😀はやめて", 7, "止める"),
        ("はやめて", 3, "止める"),
        ("すごーいの", 0, "すごい"),
    ] {
        let mut options = JapaneseLookupOptions::default();
        options.normalization = Some(NormalizationOptions::default());
        let position = Utf8Offset::new(text, tap).unwrap();
        let before = session
            .lookup_japanese_at(text, position, &options, &CancellationToken::default())
            .unwrap();
        assert_ne!(before.hits[0].hit.term, expected);
        options.experimental.boundary_ranking = true;
        let after = session
            .lookup_japanese_at(text, position, &options, &CancellationToken::default())
            .unwrap();
        assert_eq!(after.hits[0].hit.term, expected);
        let identities = |hits: &[jp_dictionary::JapaneseLookupHit]| {
            let mut result: Vec<_> = hits
                .iter()
                .map(|h| {
                    (
                        h.hit.entry.id().get(),
                        h.span.start().get(),
                        h.span.end().get(),
                        h.transformations.len(),
                        h.normalizations.len(),
                    )
                })
                .collect();
            result.sort();
            result
        };
        assert_eq!(identities(&before.hits), identities(&after.hits));
        options.limit = 1;
        let limited = session
            .lookup_japanese_at(text, position, &options, &CancellationToken::default())
            .unwrap();
        assert_eq!(limited.hits[0].hit.term, expected);
        assert!(limited.truncated());
    }
}

#[test]
fn literal_expressions_technical_equivalence_and_predicate_chains_are_protected() {
    let (_dir, engine) = setup(json!([
        ["と金", "ときん", "", "", 0, ["promoted pawn"], 1, ""],
        ["金", "きん", "", "", 0, ["gold"], 2, ""],
        ["目の前", "めのまえ", "", "", 0, ["before"], 3, ""],
        ["前", "まえ", "", "", 0, ["front"], 4, ""],
        ["火の粉", "ひのこ", "", "", 0, ["sparks"], 5, ""],
        ["粉", "こな", "", "", 0, ["powder"], 6, ""],
        ["国の", "くにの", "", "", 0, ["literal expression"], 7, ""],
        ["国", "くに", "", "", 0, ["country"], 8, ""],
        ["食べる", "たべる", "", "v1", 0, ["eat"], 9, ""]
    ]));
    let session = engine.session().unwrap();
    let mut options = JapaneseLookupOptions::default();
    options.normalization = Some(NormalizationOptions::default());
    for text in ["と金", "目の前", "火の粉", "國の", "食べていた"] {
        for (tap, _) in text.char_indices() {
            let position = Utf8Offset::new(text, tap).unwrap();
            options.experimental.boundary_ranking = false;
            let before = session
                .lookup_japanese_at(text, position, &options, &CancellationToken::default())
                .unwrap();
            options.experimental.boundary_ranking = true;
            let after = session
                .lookup_japanese_at(text, position, &options, &CancellationToken::default())
                .unwrap();
            assert_eq!(
                before.hits.first().map(|h| (&h.hit.term, h.span)),
                after.hits.first().map(|h| (&h.hit.term, h.span)),
                "{text}:{tap}"
            );
        }
    }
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
            Ok(AnalyzedToken::new(
                surface.clone(),
                surface.clone(),
                surface,
                vec!["名詞".into()],
                span,
                false,
            ))
        };
        let parent = token(0..15)?;
        let mut a = vec![token(0..6)?, token(6..12)?, token(12..15)?];
        if self.invalid {
            a.remove(0);
        }
        Ok(ContextAnalysis {
            tokens: vec![parent.clone()],
            units: vec![
                AnalyzedUnit {
                    parent: parent.span,
                    mode: AnalysisMode::A,
                    tokens: a,
                },
                AnalyzedUnit {
                    parent: parent.span,
                    mode: AnalysisMode::B,
                    tokens: vec![token(0..6)?, token(6..15)?],
                },
            ],
        })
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
    Importer::new(_dir.path().join("store"))
        .unwrap()
        .import_yomitan(extra, &ImportOptions::default())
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
    let host = jp_dictionary::contract::HostEngine::from_engine(engine)
        .session()
        .unwrap();
    let config = jp_dictionary::contract::ReaderLookupConfig {
        nested_units: Some(true),
        limit: 2,
        ..Default::default()
    };
    let request = jp_dictionary::contract::ReaderLookupRequest {
        request_id: 1,
        text: text.into(),
        position: 4,
        unit: jp_dictionary::contract::CoordinateUnit::Utf16CodeUnits,
        ruby: vec![],
    };
    let response = host.lookup_reader_at_with(&request, &config).unwrap();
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
            Ok(AnalyzedToken::new(
                surface.clone(),
                surface.clone(),
                surface,
                vec!["名詞".into()],
                span,
                false,
            ))
        };
        let head = token(0..9)?;
        Ok(ContextAnalysis {
            tokens: vec![head.clone(), token(9..15)?],
            units: vec![AnalyzedUnit {
                parent: head.span,
                mode: AnalysisMode::A,
                tokens: vec![token(0..6)?, token(6..9)?],
            }],
        })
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
            Ok(AnalyzedToken::new(
                surface.clone(),
                surface.clone(),
                surface,
                vec!["名詞".into()],
                span,
                false,
            ))
        };
        let parent = token(0..21)?;
        Ok(ContextAnalysis {
            tokens: vec![parent.clone()],
            units: vec![
                AnalyzedUnit {
                    parent: parent.span,
                    mode: AnalysisMode::B,
                    tokens: vec![token(0..12)?, token(12..21)?],
                },
                AnalyzedUnit {
                    parent: parent.span,
                    mode: AnalysisMode::A,
                    tokens: vec![token(0..9)?, token(9..12)?, token(12..18)?, token(18..21)?],
                },
            ],
        })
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
