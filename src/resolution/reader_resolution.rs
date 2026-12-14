use super::*;
use crate::{
    AnalysisMode, AnalyzedUnit, ContextAnalysis, ContextAnalyzer, Engine, Importer,
    TextCoordinateMap,
    contract::{self, CoordinateUnit, HostEngine, ReaderLookupRequest, Span},
    engine::header_batch::install,
};
use serde_json::{Value, json};
use std::sync::Arc;

fn dictionary(rows: Value) -> (tempfile::TempDir, Engine) {
    let dir = tempfile::tempdir().unwrap();
    install(
        &Importer::open(dir.path()).unwrap(),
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
    fn groups(&mut self, groups: &[Group]) {
        self.groups = groups
            .iter()
            .map(|g| (g.term.clone(), g.reading.clone(), g.span, g.hits.clone()))
            .collect();
    }
}

// Compare against the eager oracle in a separate session. Collapse only repeated word and section keys.
// Every v1 hit must still appear in v2, including repeats of the same row and span.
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
    let dto = |hit: &JapaneseLookupHit| contract::convert_japanese_hit(&map, hit, None).unwrap();
    let dual = |span: Utf8Span| {
        contract::convert_span(
            text,
            Span::new(span.start().get() as u32, span.end().get() as u32),
            CoordinateUnit::Utf8Bytes,
        )
        .unwrap()
    };
    let host = HostEngine::from(engine.clone()).session().unwrap();
    let request = ReaderLookupRequest::new(1, text, offset as u32, CoordinateUnit::Utf8Bytes)
        .with_ruby(
            ruby.iter()
                .map(|&(base, reading)| contract::Ruby {
                    base: dual(base).utf8,
                    reading: reading.into(),
                })
                .collect(),
        );
    let before = host.lookup_reader(&request).unwrap();
    let after = host.lookup_reader_cards(&request).unwrap();
    assert_eq!(result.highlight().map(dual), after.highlight);
    assert_eq!(
        result.token().map(|t| (dual(t.span), &t.lemma, t.oov)),
        after.token.as_ref().map(|t| (t.span, &t.lemma, t.oov))
    );
    assert_eq!(
        result
            .token()
            .map(|t| crate::language::kana::to_hiragana(&t.reading).into_owned()),
        after.token.as_ref().map(|t| t.reading.clone())
    );
    assert_eq!(result.context_ranking(), after.context.as_ref());
    assert_eq!(
        result
            .limits_reached()
            .iter()
            .filter_map(|l| match l {
                LimitReason::Lookup(reason) => Some(*reason),
                _ => None,
            })
            .collect::<Vec<_>>(),
        after.limits_reached
    );
    assert_eq!(observed.groups.len(), before.words.len());
    for ((term, reading, span, hits), word) in observed.groups.iter().zip(&before.words) {
        assert_eq!(
            (term, reading, dual(*span)),
            (&word.term, &word.reading, word.span)
        );
        assert_eq!(hits.iter().map(dto).collect::<Vec<_>>(), word.hits);
    }
    // Independent multiset check including transformations and FormOf paths.
    let mut pool: Vec<_> = observed.hits.iter().map(dto).collect();
    for hit in before.words.iter().flat_map(|w| &w.hits) {
        let index = pool
            .iter()
            .position(|h| h == hit)
            .expect("group introduced a hit");
        pool.swap_remove(index);
    }
    assert!(pool.is_empty());
    let mut expected = Vec::new();
    for card in &after.cards {
        let key = (&card.word.term, &card.word.reading);
        if !expected.contains(&key) {
            expected.push(key);
        }
    }
    assert_eq!(result.words().len(), expected.len());
    for (word, (term, reading)) in result.words().iter().zip(expected) {
        assert_eq!(
            (word.term(), word.reading()),
            (term.as_str(), reading.as_str())
        );
        let cards: Vec<_> = after
            .cards
            .iter()
            .filter(|c| c.word.term == *term && c.word.reading == *reading)
            .collect();
        assert_eq!(dual(word.span()), cards[0].word.span);
        let hits: Vec<_> = cards.iter().flat_map(|c| &c.word.hits).collect();
        let mut evidence: Vec<_> = word.entries().iter().flat_map(|e| e.evidence()).collect();
        evidence.sort_by_key(|e| e.rank());
        assert_eq!(dto(word.primary_evidence().hit()), *hits[0]);
        assert_eq!(
            evidence.iter().map(|e| dto(e.hit())).collect::<Vec<_>>(),
            hits.into_iter().cloned().collect::<Vec<_>>()
        );
        let mut entries = vec![];
        for article in cards
            .iter()
            .flat_map(|c| &c.sections)
            .flat_map(|s| &s.articles)
        {
            if !entries.contains(&article.entry) {
                entries.push(article.entry.clone());
            }
        }
        assert_eq!(
            word.entries()
                .iter()
                .map(|e| contract::EntryRef::from(e.entry()))
                .collect::<Vec<_>>(),
            entries
        );
    }
    let cards = crate::Resolution::new(&session, result.clone())
        .load_cards()
        .unwrap();
    assert_eq!(cards.highlight(), result.highlight());
    assert_eq!(cards.context_status(), result.context_status());
    assert_eq!(cards.limits_reached(), result.limits_reached());
    assert!(
        cards
            .cards()
            .iter()
            .map(|c| c.word_id())
            .eq(result.words().iter().map(|w| w.id()))
    );
    contract::card_parity::compare_cards(&cards, &after, dual);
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
    let importer = Importer::open(dir.path()).unwrap();
    install(
        &importer,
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
        &importer,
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
        fn groups(&mut self, _: &[Group]) {
            self.0.cancel();
        }
        fn recovery(&mut self, _: &[Group]) {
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
        &Importer::open(dir.path()).unwrap(),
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
    assert!(tap().load_cards().unwrap().cards().is_empty());
    let query = || session.search("が");
    assert!(!query().candidates().unwrap().hits().is_empty());
    assert!(!query().resolve().unwrap().words().is_empty());
    assert!(!query().load_cards().unwrap().cards().is_empty());
    assert_eq!(COLLECTED_EVENTS.get(), before);
    let tap_trace = tap().explain().unwrap();
    let text_trace = query().explain().unwrap();
    assert_eq!(
        COLLECTED_EVENTS.get() - before,
        tap_trace.events().len() + text_trace.events().len()
    );
    assert_eq!(tap_trace.resolution().highlight().unwrap().range(), 6..9);
}
