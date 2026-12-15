use super::*;
use crate::{
    AnalysisMode, AnalyzedUnit, Catalog, ContextAnalysis, ContextAnalyzer, Engine,
    TextCoordinateMap,
    contract::{self, CoordinateUnit, HostEngine, LoadSelectedRequest, ResolveRequest, Span},
    engine::header_batch::install,
};
use crate::{ContextPromotion, JapaneseLookupHit, diagnostics::Trace};
use serde_json::{Value, json};
use std::sync::Arc;

fn dictionary(rows: Value) -> (tempfile::TempDir, Engine) {
    let dir = tempfile::tempdir().unwrap();
    install(
        &Catalog::open(dir.path()).unwrap(),
        "A",
        rows,
        json!([]),
        None,
    );
    let engine = Engine::open(dir.path()).unwrap();
    (dir, engine)
}

#[test]
fn two_senses_each_retain_every_direct_span() {
    let (_dir, engine) = dictionary(json!([
        ["みる", "みる", null, "v1", 0, ["try"], 1, ""],
        ["みる", "みる", null, "v1", 0, ["see"], 2, ""],
    ]));
    let result = compare(&engine, "やってみてーな。", 9, &[]);
    let word = &result.words()[0];
    assert_eq!(word.term(), "みる");
    assert_eq!(word.entries().len(), 2);
    assert_ne!(word.entries()[0].entry(), word.entries()[1].entry());
    for entry in word.entries() {
        let spans: std::collections::HashSet<_> =
            entry.evidence().iter().map(|e| e.span()).collect();
        assert!(spans.len() >= 2, "{spans:?}");
        assert!(
            entry
                .evidence()
                .iter()
                .all(|e| e.origin() == MatchOrigin::Direct)
        );
    }
}

#[derive(Debug)]
struct Fixed;
impl ContextAnalyzer for Fixed {
    fn analyze(&self, text: &str) -> Result<Vec<AnalyzedToken>, Error> {
        if text == "ニャンコ" {
            return Ok(vec![
                AnalyzedToken::new(text, Utf8Span::new(text, 0..text.len())?)
                    .with_normalized("猫")
                    .with_reading("ネコ")
                    .with_pos(vec!["名詞".into()]),
            ]);
        }
        let pieces: &[(&str, &str, &str)] = match text {
            "食べました" => &[
                ("食べ", "食べる", "動詞"),
                ("まし", "ます", "助動詞"),
                ("た", "た", "助動詞"),
            ],
            "時間がある" => &[
                ("時間", "時間", "名詞"),
                ("が", "が", "助詞"),
                ("ある", "ある", "動詞"),
            ],
            "国際連合" => &[("国際連合", "国際", "名詞")],
            "甲乙丙" => &[("甲乙丙", "猫", "名詞")],
            _ => panic!("unexpected input: {text}"),
        };
        let mut start = 0;
        pieces
            .iter()
            .map(|&(surface, lemma, pos)| {
                let span = Utf8Span::new(text, start..start + surface.len())?;
                start = span.end().get();
                let form = if surface == "まし" {
                    "連用形-一般"
                } else {
                    "*"
                };
                Ok(AnalyzedToken::new(surface, span)
                    .with_lemma(lemma)
                    .with_pos([pos, "*", "*", "*", "*", form].map(String::from).to_vec()))
            })
            .collect()
    }

    fn analyze_with_units(&self, text: &str) -> Result<ContextAnalysis, Error> {
        let mut analysis = ContextAnalysis::new(self.analyze(text)?);
        if text == "国際連合" {
            analysis.units.push(AnalyzedUnit::new(
                analysis.tokens[0].span,
                AnalysisMode::A,
                vec![
                    AnalyzedToken::new("国際", Utf8Span::new(text, 0..6)?)
                        .with_pos(vec!["名詞".into()]),
                    AnalyzedToken::new("連合", Utf8Span::new(text, 6..12)?)
                        .with_pos(vec!["名詞".into()]),
                ],
            ));
        }
        Ok(analysis)
    }
}

#[derive(Default)]
struct Capture {
    hits: Vec<JapaneseLookupHit>,
    groups: Vec<(String, String, Utf8Span, Vec<JapaneseLookupHit>)>,
}
impl Observer for Capture {
    fn hits(&mut self, hits: &[JapaneseLookupHit]) {
        self.hits = hits.to_vec();
    }
    fn groups(&mut self, groups: &[WordGroup]) {
        self.groups = groups
            .iter()
            .map(|g| (g.term.clone(), g.reading.clone(), g.span, g.hits.clone()))
            .collect();
    }
}

// Compare native selection and word loading against the v2 host eager and selected paths in a separate session.
fn compare(
    engine: &Engine,
    text: &str,
    offset: usize,
    ruby: &[(Utf8Span, &str)],
) -> OwnedResolution {
    let session = engine.session().unwrap();
    let position = Utf8Offset::new(text, offset).unwrap();
    let mut observed = Capture::default();
    let result = resolve_tap(
        &session,
        TapInput {
            text,
            position,
            prepared: None,
            ruby,
            mode: ContextMode::Automatic,
            cancel: &CancellationToken::default(),
        },
        None,
        &mut observed,
    )
    .unwrap();
    assert_eq!(session.article_reads(), 0);
    let map = TextCoordinateMap::new(text);
    let dual = |span: Utf8Span| {
        contract::convert_span(
            text,
            Span::new(span.start().get() as u32, span.end().get() as u32),
            CoordinateUnit::Utf8Bytes,
        )
        .unwrap()
    };
    let host = HostEngine::from(engine.clone()).session().unwrap();
    let mut request = ResolveRequest::new(1, text, offset as u32, CoordinateUnit::Utf8Bytes);
    request.ruby = ruby
        .iter()
        .map(|&(base, reading)| contract::Ruby {
            base: dual(base).utf8,
            reading: reading.into(),
        })
        .collect();
    let cancel = CancellationToken::default();
    let resolved = host.resolve(&request, &cancel).unwrap();
    let eager = host.lookup_words(&request, &cancel).unwrap();
    let all_ids = resolved.words.iter().map(|w| w.id.clone()).collect();
    let loaded = host
        .load_selected(
            &LoadSelectedRequest::new(2, resolved.resolution_id.clone(), all_ids),
            &cancel,
        )
        .unwrap();
    host.release_resolution(&resolved.resolution_id).unwrap();
    assert_eq!(resolved.decision, eager.decision);
    assert_eq!(loaded.decision, eager.decision);
    assert_eq!(
        loaded.words.iter().map(|w| &w.details).collect::<Vec<_>>(),
        eager.words.iter().collect::<Vec<_>>()
    );
    assert_eq!(result.highlight().map(dual), eager.decision.highlight);
    assert_eq!(
        result.token().map(|t| (dual(t.span), &t.lemma, t.oov)),
        eager
            .decision
            .token
            .as_ref()
            .map(|t| (t.span, &t.lemma, t.oov))
    );
    assert_eq!(
        result
            .token()
            .map(|t| crate::language::kana::to_hiragana(&t.reading).into_owned()),
        eager.decision.token.as_ref().map(|t| t.reading.clone())
    );
    assert_eq!(result.words().len(), eager.words.len());
    // Independent multiset check: pre-filter groups partition the observed direct hits.
    let mut pool = observed.hits.clone();
    for hit in observed.groups.iter().flat_map(|(_, _, _, hits)| hits) {
        let index = pool
            .iter()
            .position(|h| {
                h.hit.entry == hit.hit.entry && h.hit.source == hit.hit.source && h.span == hit.span
            })
            .expect("group introduced a hit");
        pool.swap_remove(index);
    }
    assert!(pool.is_empty());
    let loaded_words = crate::Resolution::new(&session, result.clone())
        .load()
        .unwrap();
    assert_eq!(loaded_words.highlight(), result.highlight());
    assert_eq!(loaded_words.context_status(), result.context_status());
    assert_eq!(loaded_words.limits_reached(), result.limits_reached());
    assert!(
        loaded_words
            .words()
            .iter()
            .map(|w| w.word_id())
            .eq(result.words().iter().map(|w| w.id()))
    );
    for (native_word, wire_word) in loaded_words.words().iter().zip(&eager.words) {
        let word = native_word.word();
        assert_eq!(word.term(), wire_word.term);
        assert_eq!(word.reading(), wire_word.reading);
        assert_eq!(dual(word.span()), wire_word.span);
        assert_eq!(native_word.sections().len(), wire_word.sections.len());
        let expected_wire = contract::v2_project::word_details(&map, native_word).unwrap();
        assert_eq!(&expected_wire, wire_word);
    }
    result
}

#[test]
fn recovery_and_nested_unit_share_rows_but_preserve_both_paths() {
    let (_dir, engine) = dictionary(json!([
        ["国際", "こくさい", null, "", 0, ["international"], 1, ""],
        [
            "国際",
            "こくさい",
            null,
            "",
            0,
            ["international affairs"],
            2,
            ""
        ],
    ]));
    let result = compare(
        &engine.with_context_analyzer(Arc::new(Fixed)),
        "国際連合",
        0,
        &[],
    );
    assert_eq!(result.words().len(), 1);
    let word = &result.words()[0];
    assert!(word.uses_token_tags());
    assert_eq!(word.span().range(), 0..12);
    assert_eq!(word.entries().len(), 2);
    for entry in word.entries() {
        assert_eq!(
            entry
                .evidence()
                .iter()
                .map(|e| (e.origin(), e.span().range()))
                .collect::<Vec<_>>(),
            [(MatchOrigin::Lemma, 0..12), (MatchOrigin::Direct, 0..6)]
        );
    }
}

#[test]
fn recovered_auxiliary_filters_mixed_pos_before_merging_and_keeps_alternatives() {
    let dir = tempfile::tempdir().unwrap();
    let catalog = Catalog::open(dir.path()).unwrap();
    install(
        &catalog,
        "A",
        json!([
            ["食べる", "たべる", null, "v1", 0, ["eat"], 1, ""],
            ["増し", "まし", null, "", 0, ["increase"], 2, ""],
            ["ます", "ます", "n", "v5", 0, ["fish"], 3, ""],
            ["ます", "ます", "", "v5", 0, ["polite"], 4, "aux-v"],
        ]),
        json!([
            ["n", "partOfSpeech", 0, "", 0],
            ["aux-v", "partOfSpeech", 0, "", 0]
        ]),
        None,
    );
    install(
        &catalog,
        "B",
        json!([["食べる", "たべる", null, "v1", 0, ["consume"], 1, ""]]),
        json!([]),
        None,
    );
    let engine = Engine::open(dir.path())
        .unwrap()
        .with_context_analyzer(Arc::new(Fixed));
    let stem = compare(&engine, "食べました", 0, &[]);
    assert_eq!(stem.words()[0].entries().len(), 2);
    let result = compare(&engine, "食べました", 6, &[]);
    assert_eq!(
        result.words().iter().map(|w| w.term()).collect::<Vec<_>>(),
        ["ます", "増し", "食べる"]
    );
    let word = &result.words()[0];
    assert_eq!(word.entries().len(), 1);
    assert_eq!(
        word.primary_evidence().origin(),
        MatchOrigin::AuxiliaryLemma
    );
    assert_eq!(word.span().range(), 6..12);
    assert!(
        word.entries()[0]
            .evidence()
            .iter()
            .all(|e| e.hit().hit.source.row == 4)
    );
}

#[test]
fn homophones_leave_only_the_particle_highlight() {
    let (_dir, engine) = dictionary(json!([
        ["蛾", "が", null, "", 0, ["moth"], 1, ""],
        ["芽", "が", null, "", 0, ["bud"], 2, ""]
    ]));
    let result = compare(
        &engine.with_context_analyzer(Arc::new(Fixed)),
        "時間がある",
        6,
        &[],
    );
    assert!(result.words().is_empty());
    assert_eq!(result.highlight().unwrap().range(), 6..9);
}

#[test]
fn ruby_moves_the_agreeing_reading_and_extends_only_display_bounds() {
    let (_dir, engine) = dictionary(json!([
        ["皆", "みな", null, "", 0, ["all"], 1, ""],
        ["皆", "みんな", null, "", 0, ["all"], 2, ""]
    ]));
    let text = "🍡皆な";
    let result = compare(
        &engine,
        text,
        4,
        &[(Utf8Span::new(text, 4..7).unwrap(), "みん")],
    );
    assert_eq!(result.words()[0].reading(), "みんな");
    assert_eq!(result.highlight().unwrap().range(), 4..10);
    assert_eq!(result.words()[0].primary_evidence().span().range(), 4..7);
}

#[test]
fn recovery_reports_a_cut_even_with_no_direct_hits() {
    let rows = (1..=65)
        .map(|id| json!(["猫", "ねこ", null, "", 0, ["cat"], id, ""]))
        .collect();
    let (_dir, engine) = dictionary(Value::Array(rows));
    let result = compare(
        &engine.with_context_analyzer(Arc::new(Fixed)),
        "甲乙丙",
        0,
        &[],
    );
    assert_eq!(result.words()[0].entries().len(), 64);
    assert!(result.limits_reached().contains(&LimitReason::LemmaHits));
}

#[test]
fn invalid_tap_precedes_cancellation_and_cancelled_groups_never_reach_recovery() {
    struct Stop(CancellationToken);
    impl Observer for Stop {
        fn groups(&mut self, _: &[WordGroup]) {
            self.0.cancel();
        }
        fn recovery(&mut self, _: &[WordGroup]) {
            panic!("cancelled lookup reached recovery");
        }
    }
    let (_dir, engine) = dictionary(json!([["猫", "ねこ", null, "", 0, ["cat"], 1, ""]]));
    let session = engine
        .with_context_analyzer(Arc::new(Fixed))
        .session()
        .unwrap();
    let cancel = CancellationToken::default();
    let text = "甲乙丙";
    let input = |byte| TapInput {
        text,
        position: Utf8Offset::new(text, byte).unwrap(),
        prepared: None,
        ruby: &[],
        mode: ContextMode::Automatic,
        cancel: &cancel,
    };
    std::assert_matches!(
        resolve_tap(&session, input(0), None, &mut Stop(cancel.clone())),
        Err(Error::Cancelled)
    );
    std::assert_matches!(
        resolve_tap(&session, input(text.len()), None, &mut ()),
        Err(Error::InvalidPosition { .. })
    );
    assert_eq!(session.article_reads(), 0);
}

#[test]
fn primary_evidence_is_independent_of_dictionary_section_order() {
    let (dir, engine) = dictionary(json!([["猫", "ねこ", null, "", 0, ["cat"], 1, ""]]));
    install(
        &Catalog::open(dir.path()).unwrap(),
        "B",
        json!([["猫", "ねこ", null, "", 0, ["feline"], 1, ""]]),
        json!([]),
        None,
    );
    let session = engine.session().unwrap();
    let mut hits = session
        .lookup_japanese_at(
            "猫",
            Utf8Offset::new("猫", 0).unwrap(),
            &session.reader_options(),
            &CancellationToken::default(),
        )
        .unwrap()
        .hits;
    assert_eq!(hits.len(), 2);
    hits.reverse();
    let first = hits[0].hit.entry.clone();
    let result = OwnedResolution::from_groups(
        grouped(hits, MatchOrigin::Direct),
        None,
        crate::ContextStatus::Disabled,
        None,
        vec![],
        &session,
        &mut (),
    );
    let word = &result.words()[0];
    assert_ne!(word.entries()[0].entry(), &first);
    assert_eq!(word.primary_evidence().hit().hit.entry, first);
    assert_eq!(word.primary_evidence().rank(), 0);
}

#[test]
fn normalized_headword_preserves_alternative_readings_with_the_preferred_one_first() {
    let (_dir, engine) = dictionary(json!([
        ["猫", "みょう", null, "", 0, ["archaic"], 1, ""],
        ["猫", "ねこ", null, "", 0, ["cat"], 2, ""],
    ]));
    let result = compare(
        &engine.with_context_analyzer(Arc::new(Fixed)),
        "ニャンコ",
        0,
        &[],
    );
    assert_eq!(
        result
            .words()
            .iter()
            .map(|w| w.reading())
            .collect::<Vec<_>>(),
        ["ねこ", "みょう"]
    );
    assert!(
        result
            .words()
            .iter()
            .all(|w| w.primary_evidence().origin() == MatchOrigin::Normalized)
    );
    assert!(!result.is_truncated());
}

#[test]
fn ordinary_queries_collect_no_events() {
    use crate::diagnostics::COLLECTED_EVENTS;

    let (_dir, engine) = dictionary(json!([
        ["蛾", "が", null, "", 0, ["moth"], 1, ""],
        ["芽", "が", null, "", 0, ["bud"], 2, ""]
    ]));
    let session = engine
        .with_context_analyzer(Arc::new(Fixed))
        .session()
        .unwrap();
    let before = COLLECTED_EVENTS.get();
    let tap = || session.at_utf8("時間がある", 6);
    assert!(!tap().candidates().unwrap().hits().is_empty());
    assert!(tap().resolve().unwrap().words().is_empty());
    assert!(tap().load().unwrap().words().is_empty());
    let query = || session.search("が");
    assert!(!query().candidates().unwrap().hits().is_empty());
    assert!(!query().resolve().unwrap().words().is_empty());
    assert!(!query().load().unwrap().words().is_empty());
    assert_eq!(COLLECTED_EVENTS.get(), before);
    let tap_trace = tap().explain().unwrap();
    let text_trace = query().explain().unwrap();
    assert_eq!(
        COLLECTED_EVENTS.get() - before,
        tap_trace.events().len() + text_trace.events().len()
    );
    assert_eq!(tap_trace.resolution().highlight().unwrap().range(), 6..9);
}

#[test]
fn a_later_promotion_preserves_the_selected_path_and_its_alternatives() {
    let (_dir, engine) = dictionary(json!([
        ["食べる", "たべる", "", "v1", 0, ["eat"], 1, ""],
        ["食", "しょく", "", "", 0, ["food"], 2, ""]
    ]));
    let session = engine.session().unwrap();
    let text = "食べている";
    let hits = session
        .lookup_japanese_at(
            text,
            Utf8Offset::new(text, 0).unwrap(),
            &session.reader_options(),
            &CancellationToken::default(),
        )
        .unwrap()
        .hits;
    let get = |end| {
        hits.iter()
            .find(|h| h.span.end().get() == end)
            .unwrap()
            .clone()
    };
    let hits = vec![get(9), get(3), get(15)];
    let mut trace = Trace::default();
    trace.direct(&hits);
    let initial = [0, 1, 2];
    let promoted = [1, 0, 2];
    trace.order(
        &hits,
        &initial,
        &promoted,
        Reason::ContextPromotion(ContextPromotion::DictionaryExpressionAtStart),
    );
    trace.order(&hits, &promoted, &initial, Reason::TappedAdjective);
    trace.commit_order(&initial);
    trace.hits(&hits);
    let mut groups = grouped(hits, MatchOrigin::Direct);
    trace.match_ids(&mut groups);
    let paths = groups[0].paths();
    assert_eq!(paths.len(), 2);
    assert_eq!(paths[0].hit.entry, paths[1].hit.entry);
    let token = Utf8Span::new(text, 0..15).unwrap();
    assert_eq!(paths.iter().position(|hit| hit.span == token), Some(1));
    assert_eq!(groups[0].span.range(), 0..9);
    let result = OwnedResolution::from_groups(
        groups,
        None,
        crate::ContextStatus::Disabled,
        None,
        vec![],
        &session,
        &mut trace,
    );
    let explanation = crate::diagnostics::Explanation::new(result, trace);
    let events = explanation.events();
    let chosen = events
        .iter()
        .find(|e| e.reason == Reason::SelectedWord)
        .unwrap();
    let first = events
        .iter()
        .find(|e| e.reason == Reason::DictionaryHit)
        .unwrap();
    assert_eq!(Some(chosen.parents[1]), first.candidate);
    assert_eq!(chosen.old_span.unwrap().range(), 0..9);
    assert_eq!(
        explanation.resolution().words()[0].entries()[0]
            .evidence()
            .len(),
        2
    );
}

#[derive(Debug)]
struct BoundaryAnalysis;
impl ContextAnalyzer for BoundaryAnalysis {
    fn analyze(&self, text: &str) -> Result<Vec<AnalyzedToken>, Error> {
        let pieces: &[(&str, &str, &str, &str)] = match text {
            "熱を出して行けなかった会" | "熱を出して行けなかった。" => &[
                ("熱", "熱", "名詞", "普通名詞"),
                ("を", "を", "助詞", "格助詞"),
                ("出し", "出す", "動詞", "一般"),
                ("て", "て", "助詞", "接続助詞"),
                ("行け", "行ける", "動詞", "非自立可能"),
                ("なかっ", "ない", "助動詞", "*"),
                ("た", "た", "助動詞", "*"),
                if text.ends_with('会') {
                    ("会", "会", "名詞", "普通名詞")
                } else {
                    ("。", "。", "補助記号", "句点")
                },
            ],
            "泳いで行けなかった岸" => &[
                ("泳い", "泳ぐ", "動詞", "一般"),
                ("で", "で", "助詞", "接続助詞"),
                ("行け", "行ける", "動詞", "非自立可能"),
                ("なかっ", "ない", "助動詞", "*"),
                ("た", "た", "助動詞", "*"),
                ("岸", "岸", "名詞", "普通名詞"),
            ],
            "もっとはっきり" => &[
                ("もっと", "もっと", "副詞", "一般"),
                ("はっきり", "はっきり", "副詞", "一般"),
            ],
            "小さいくつを" => &[
                ("小", "小", "接頭辞", "*"),
                ("さいくつ", "さいくつ", "名詞", "普通名詞"),
                ("を", "を", "助詞", "格助詞"),
            ],
            "小さい靴を" => &[
                ("小さい", "小さい", "形容詞", "一般"),
                ("靴", "靴", "名詞", "普通名詞"),
                ("を", "を", "助詞", "格助詞"),
            ],
            "青いくつを" => &[
                ("青", "青", "名詞", "普通名詞"),
                ("いく", "いく", "名詞", "数詞"),
                ("つ", "つ", "接尾辞", "名詞的"),
                ("を", "を", "助詞", "格助詞"),
            ],
            "青い靴を" => &[
                ("青い", "青い", "形容詞", "一般"),
                ("靴", "靴", "名詞", "普通名詞"),
                ("を", "を", "助詞", "格助詞"),
            ],
            "白いくつを" => &[
                ("白", "白", "名詞", "普通名詞"),
                ("いくつ", "いくつ", "名詞", "普通名詞"),
                ("を", "を", "助詞", "格助詞"),
            ],
            "白い靴を" => &[
                ("白い", "白い", "形容詞", "一般"),
                ("靴", "靴", "名詞", "普通名詞"),
                ("を", "を", "助詞", "格助詞"),
            ],
            "箱いくつを" => &[
                ("箱", "箱", "名詞", "普通名詞"),
                ("いくつ", "いくつ", "名詞", "普通名詞"),
                ("を", "を", "助詞", "格助詞"),
            ],
            "箱い靴を" => &[
                ("箱", "箱", "名詞", "普通名詞"),
                ("い", "いる", "動詞", "一般"),
                ("靴", "靴", "名詞", "普通名詞"),
                ("を", "を", "助詞", "格助詞"),
            ],
            _ => panic!("unexpected analysis {text}"),
        };
        let mut start = 0;
        pieces
            .iter()
            .map(|&(s, l, p, q)| {
                let end = start + s.len();
                let t = AnalyzedToken::new(s, Utf8Span::new(text, start..end)?)
                    .with_lemma(l)
                    .with_normalized(if l == "行ける" { "行く" } else { l })
                    .with_reading(if s == "靴" { "クツ" } else { "" })
                    .with_pos(vec![p.into(), q.into()]);
                start = end;
                Ok(t)
            })
            .collect()
    }
}
#[test]
fn failed_trip_uses_an_existing_short_path_without_losing_directional_evidence() {
    let (_dir, engine) = dictionary(json!([
        ["出す", "だす", "", "v5", 0, ["put out"], 1, ""],
        [
            "熱を出す",
            "ねつをだす",
            "",
            "v5",
            0,
            ["develop a fever"],
            2,
            ""
        ]
    ]));
    let engine = engine.with_context_analyzer(Arc::new(BoundaryAnalysis));
    let result = compare(&engine, "熱を出して行けなかった会", 6, &[]);
    let word = &result.words()[0];
    assert_eq!(word.span().range(), 6..15);
    assert_eq!(word.primary_evidence().span(), word.span());
    assert!(
        word.entries()[0]
            .evidence()
            .iter()
            .any(|e| e.span().range() == (6..33))
    );
    let session = engine.session().unwrap();
    let trace = session
        .at_utf8("熱を出して行けなかった会", 6)
        .explain()
        .unwrap();
    let selected = trace
        .events()
        .iter()
        .find(|e| e.reason == Reason::SelectedWord)
        .unwrap();
    let path = trace
        .events()
        .iter()
        .find(|e| e.candidate == Some(selected.parents[1]) && e.reason == Reason::DictionaryHit)
        .unwrap();
    assert_eq!(path.new_span, Some(word.span()));
    let unchanged = compare(&engine, "熱を出して行けなかった。", 6, &[]);
    assert_eq!(unchanged.words()[0].span().range(), 6..33);
}
#[test]
fn crossing_reading_requires_an_adjective_and_a_confirmed_noun() {
    let (_dir, engine) = dictionary(json!([
        ["靴", "くつ", "", "", 0, ["shoe"], 1, ""],
        ["幾つ", "いくつ", "", "", 0, ["how many"], 2, ""],
        ["つ", "つ", "", "", 0, ["suffix"], 3, ""]
    ]));
    let engine = engine.with_context_analyzer(Arc::new(BoundaryAnalysis));
    for offset in [6, 9] {
        assert_eq!(
            compare(&engine, "青いくつを", offset, &[]).words()[0].term(),
            "靴"
        );
        let resolved = compare(&engine, "白いくつを", offset, &[]);
        assert_eq!(resolved.words()[0].term(), "靴");
        assert_eq!(resolved.words()[0].span().range(), 6..12);
        assert_eq!(
            compare(&engine, "箱いくつを", offset, &[]).words()[0].term(),
            "幾つ"
        );
    }
}

#[test]
fn expression_protection_follows_the_group_when_ruby_changes_the_leader() {
    let (_dir, engine) = dictionary(json!([
        ["皆", "みな", "", "", 0, ["all"], 1, ""],
        ["皆", "みんな", "", "", 0, ["everyone"], 2, ""]
    ]));
    let session = engine.session().unwrap();
    let hits = session
        .lookup_japanese_at(
            "皆",
            Utf8Offset::new("皆", 0).unwrap(),
            &session.reader_options(),
            &CancellationToken::default(),
        )
        .unwrap()
        .hits;
    let mut groups = grouped(hits, MatchOrigin::Direct);
    groups[0].leading.expression = true;
    assert!(eligibility::expression_first(&groups));
    let reading = groups[1].reading.clone();
    let groups = apply_ruby(
        groups,
        "皆",
        &[ruby::Ruby {
            base: 0..3,
            reading: &reading,
        }],
        &mut (),
    )
    .unwrap();
    assert_eq!(groups[0].reading, reading);
    assert!(!eligibility::expression_first(&groups));
    assert!(groups[1].leading.expression);
}

#[test]
fn an_object_alone_does_not_prove_a_separate_trip() {
    let (_dir, engine) = dictionary(json!([["出す", "だす", "", "v5", 0, ["put out"], 1, ""]]));
    let engine = engine.with_context_analyzer(Arc::new(BoundaryAnalysis));
    let unresolved = compare(&engine, "熱を出して行けなかった会", 6, &[]);
    assert_eq!(unresolved.words()[0].span().range(), 6..33);
}

#[test]
fn negative_motion_without_independent_phrase_evidence_keeps_direction() {
    let (_dir, engine) = dictionary(json!([["泳ぐ", "およぐ", "", "v5", 0, ["swim"], 1, ""]]));
    let engine = engine.with_context_analyzer(Arc::new(BoundaryAnalysis));
    for offset in [0, 3] {
        let result = compare(&engine, "泳いで行けなかった岸", offset, &[]);
        assert_eq!(
            result.words()[0].span().range(),
            0.."泳いで行けなかった".len()
        );
    }
}

#[test]
fn emphatic_normalization_does_not_consume_part_of_the_next_word() {
    let (_dir, engine) = dictionary(json!([
        ["元は", "もとは", "", "", 0, ["originally"], 1, ""],
        ["もっと", "もっと", "", "", 0, ["more"], 2, ""]
    ]));
    let engine = engine.with_context_analyzer(Arc::new(BoundaryAnalysis));
    for offset in [0, 3, 6] {
        let result = compare(&engine, "もっとはっきり", offset, &[]);
        assert_eq!(result.words()[0].term(), "もっと");
        assert!(result.words().iter().any(|w| w.term() == "元は"));
    }
}

#[test]
fn adjective_ending_inside_a_noun_survives_fragment_filtering() {
    for complete in [false, true] {
        let mut entries = vec![
            json!(["靴", "くつ", "", "", 0, ["shoe"], 1, ""]),
            json!(["幾つ", "いくつ", "", "", 0, ["how many"], 2, ""]),
        ];
        if complete {
            entries.push(json!(["採掘", "さいくつ", "", "", 0, ["mining"], 3, ""]));
        }
        let (_dir, engine) = dictionary(json!(entries));
        let engine = engine.with_context_analyzer(Arc::new(BoundaryAnalysis));
        for offset in [9, 12] {
            let result = compare(&engine, "小さいくつを", offset, &[]);
            assert_eq!(result.words().first().map(|w| w.term()), Some("靴"));
        }
    }
}
