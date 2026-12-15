use super::LookupSession;
use crate::{
    AnalysisMode, AnalyzedToken, AnalyzedUnit, CancellationToken, ContextAnalysis, ContextAnalyzer,
    ContextMode, ContextStatus, Error, Utf8Offset, Utf8Span,
};
use std::{
    assert_matches,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

fn session(context: Option<Arc<dyn ContextAnalyzer>>) -> LookupSession {
    LookupSession {
        identity: Default::default(),
        readers: Vec::new(),
        frequency: None,
        context,
        analysis_cache: Default::default(),
    }
}

const MODES: [ContextMode; 3] = [
    ContextMode::Automatic,
    ContextMode::Required,
    ContextMode::Disabled,
];

#[test]
fn alternating_prepared_documents_index_and_analyze_once_each() {
    use crate::text::COORDINATE_MAP_BUILDS;

    let analyzer = Counting::new(First::Success);
    let session = session(Some(analyzer.clone()));
    let before = COORDINATE_MAP_BUILDS.get();
    let first = session.prepare("𠮷野").unwrap();
    let second = session.prepare("😀猫").unwrap();
    assert_eq!(COORDINATE_MAP_BUILDS.get() - before, 2);
    assert_eq!(analyzer.calls(), 0);

    for (document, text) in [
        (&first, "𠮷野"),
        (&second, "😀猫"),
        (&first, "𠮷野"),
        (&second, "😀猫"),
    ] {
        let tap = document.at_utf16(2).resolve().unwrap();
        assert_eq!(tap.token().unwrap().surface, text);
        assert_eq!(document.tokens().unwrap()[1].surface, text);
    }

    assert_eq!(COORDINATE_MAP_BUILDS.get() - before, 2);
    assert_eq!(analyzer.calls(), 2);
    assert!(session.analysis_cache.borrow().is_none());
}

#[test]
fn modes_without_analyzer() {
    let session = session(None);
    let cancel = CancellationToken::default();
    for (mode, status) in [
        (ContextMode::Disabled, ContextStatus::Disabled),
        (ContextMode::Automatic, ContextStatus::Unavailable),
    ] {
        let context = session
            .reader_context("日本語", mode, &cancel, None)
            .unwrap();
        assert_eq!(context.status(), status);
        assert!(context.analysis().is_none());
    }
    assert_matches!(
        session.reader_context("日本語", ContextMode::Required, &cancel, None),
        Err(Error::ContextUnavailable)
    );
    assert_matches!(session.analyze("日本語"), Err(Error::ContextUnavailable));
}

#[derive(Debug)]
enum First {
    Success,
    Failed,
    WrongSurface,
    ForeignSpan,
    Overlap,
    BadSplit,
    Cancelled,
    Cancel(CancellationToken),
}

#[derive(Debug)]
struct Counting {
    first: First,
    calls: AtomicUsize,
}

impl Counting {
    fn new(first: First) -> Arc<Self> {
        Arc::new(Self {
            first,
            calls: AtomicUsize::new(0),
        })
    }

    fn calls(&self) -> usize {
        self.calls.load(Ordering::Relaxed)
    }
}

impl ContextAnalyzer for Counting {
    fn analyze(&self, text: &str) -> Result<Vec<AnalyzedToken>, Error> {
        let span = Utf8Span::new(text, 0..text.len())?;
        if self.calls.fetch_add(1, Ordering::Relaxed) == 0 {
            match &self.first {
                First::Failed => return Err(Error::ContextAnalysis("offline".into())),
                First::Cancelled => return Err(Error::Cancelled),
                First::Cancel(cancel) => cancel.cancel(),
                First::WrongSurface => return Ok(vec![AnalyzedToken::new("犬", span)]),
                First::ForeignSpan => {
                    return Ok(vec![AnalyzedToken::new(
                        "日本語",
                        Utf8Span::new("日本語", 0..9)?,
                    )]);
                }
                First::Overlap => return Ok(vec![AnalyzedToken::new(text, span); 2]),
                First::Success | First::BadSplit => {}
            }
        }
        Ok(vec![
            AnalyzedToken::new("", Utf8Span::new(text, 0..0)?),
            AnalyzedToken::new(text, span)
                .with_oov(text == "ヌヌ")
                .with_pos(vec![
                    if text == "。" {
                        "補助記号"
                    } else {
                        "名詞"
                    }
                    .into(),
                ]),
        ])
    }

    fn analyze_with_units(&self, text: &str) -> Result<ContextAnalysis, Error> {
        let tokens = self.analyze(text)?;
        let mut analysis = ContextAnalysis::new(tokens);
        if text == "日本語" {
            analysis.units.push(AnalyzedUnit::new(
                analysis.tokens[1].span,
                AnalysisMode::A,
                vec![
                    AnalyzedToken::new("日本", Utf8Span::new(text, 0..6)?),
                    AnalyzedToken::new("語", Utf8Span::new(text, 6..9)?),
                ],
            ));
        }
        if matches!(self.first, First::BadSplit) && self.calls() == 1 {
            analysis.units.push(AnalyzedUnit::new(
                analysis.tokens[1].span,
                AnalysisMode::A,
                vec![],
            ));
        }
        Ok(analysis)
    }
}

#[test]
fn successful_analysis_includes_symbols_and_oov_and_skips_inserted_tokens() {
    for text in ["猫", "ヌヌ", "。"] {
        let analyzer = Counting::new(First::Success);
        let session = session(Some(analyzer.clone()));
        for mode in MODES {
            let context = session
                .reader_context(text, mode, &CancellationToken::default(), None)
                .unwrap();
            if mode == ContextMode::Disabled {
                assert_eq!(context.status(), ContextStatus::Disabled);
                assert!(context.analysis().is_none());
                continue;
            }
            assert_eq!(context.status(), ContextStatus::Applied);
            let analysis = context.analysis().unwrap();
            let token = analysis
                .token_at(Utf8Offset::new(text, 0).unwrap())
                .unwrap();
            assert_eq!(token.surface, text);
            assert_eq!(token.oov, text == "ヌヌ");
            assert!(
                analysis
                    .token_at(Utf8Offset::new(text, text.len()).unwrap())
                    .is_none()
            );
            assert!(analysis.units().is_empty());
            assert_eq!(analysis.tokens(), session.analyze(text).unwrap().tokens());
        }
        assert_eq!(analyzer.calls(), 1);
    }
}

#[test]
fn failed_primary_is_retryable_and_disabled_never_calls_the_analyzer() {
    for mode in MODES {
        let analyzer = Counting::new(First::Failed);
        let session = session(Some(analyzer.clone()));
        let cancel = CancellationToken::default();
        let result = session.reader_context("猫", mode, &cancel, None);
        match mode {
            ContextMode::Disabled => {
                assert_eq!(result.unwrap().status(), ContextStatus::Disabled);
                assert_eq!(analyzer.calls(), 0);
                assert_matches!(session.analyze("猫"), Err(Error::ContextAnalysis(_)));
            }
            ContextMode::Automatic => {
                let context = result.unwrap();
                assert_eq!(context.status(), ContextStatus::Failed);
                assert!(context.analysis().is_none());
            }
            ContextMode::Required => {
                assert_matches!(result, Err(Error::ContextAnalysis(e)) if e.to_string() == "offline")
            }
        }
        assert_eq!(
            session
                .reader_context("猫", ContextMode::Automatic, &cancel, None)
                .unwrap()
                .status(),
            ContextStatus::Applied
        );
        assert_eq!(analyzer.calls(), 2);
        assert_eq!(session.analyze("犬").unwrap().tokens()[1].surface, "犬");
        assert_eq!(analyzer.calls(), 3);
    }
}

#[test]
fn malformed_output_is_fatal_and_never_cached() {
    for mode in MODES {
        for invalid in [
            First::WrongSurface,
            First::ForeignSpan,
            First::Overlap,
            First::BadSplit,
        ] {
            let analyzer = Counting::new(invalid);
            let session = session(Some(analyzer.clone()));
            let result = session.reader_context("猫", mode, &CancellationToken::default(), None);
            if mode == ContextMode::Disabled {
                assert_eq!(result.unwrap().status(), ContextStatus::Disabled);
                assert_eq!(analyzer.calls(), 0);
                assert_matches!(
                    session.analyze("猫"),
                    Err(Error::InvalidLookupOptions(_) | Error::InvalidSpan { .. })
                );
            } else {
                assert_matches!(
                    result,
                    Err(Error::InvalidLookupOptions(_) | Error::InvalidSpan { .. })
                );
            }
            assert_eq!(session.analyze("猫").unwrap().tokens()[1].surface, "猫");
            assert_eq!(analyzer.calls(), 2);
        }
    }
}

#[test]
fn cancellation_stops_before_analysis_and_after_the_callback() {
    for mode in MODES {
        let cancel = CancellationToken::default();
        cancel.cancel();
        let analyzer = Counting::new(First::Success);
        let session = session(Some(analyzer.clone()));
        assert_matches!(
            session.reader_context("猫", mode, &cancel, None),
            Err(Error::Cancelled)
        );
        assert_eq!(analyzer.calls(), 0);
    }
    for mode in [ContextMode::Automatic, ContextMode::Required] {
        let cancel = CancellationToken::default();
        for first in [First::Cancelled, First::Cancel(cancel.clone())] {
            let analyzer = Counting::new(first);
            let session = session(Some(analyzer.clone()));
            assert_matches!(
                session.reader_context("猫", mode, &cancel, None),
                Err(Error::Cancelled)
            );
            session.analyze("猫").unwrap();
            assert_eq!(analyzer.calls(), 2);
        }
    }
}

#[cfg(all(feature = "import", not(target_family = "wasm")))]
mod ranking {
    use super::*;
    use crate::{
        Catalog, Engine, diagnostics::Observer, engine::header_batch::install, query::AnalysisEvent,
    };

    struct Observe<F>(F);

    impl<F: FnMut(AnalysisEvent)> Observer for Observe<F> {
        fn analysis(&mut self, event: AnalysisEvent) {
            (self.0)(event);
        }
    }
    use serde_json::json;

    #[test]
    fn an_empty_dictionary_lookup_keeps_primary_tokens_and_nested_units() {
        let analyzer = Counting::new(First::Success);
        let session = session(Some(analyzer.clone()));
        let text = "日本語";
        let position = Utf8Offset::new(text, 6).unwrap();
        let first = session.analyze(text).unwrap();
        let (context, crate::japanese_lookup::RankedLookup { result, .. }, _) = session
            .reader_candidates(
                text,
                position,
                ContextMode::Required,
                &CancellationToken::default(),
                None,
                None,
                &mut Observe(|_| panic!()),
            )
            .unwrap();
        assert!(result.hits.is_empty());
        assert_eq!(context.status(), ContextStatus::Applied);
        let analysis = context.analysis().unwrap();
        assert_eq!(analysis.token_at(position).unwrap().surface, text);
        assert_eq!(analysis.units()[0].tokens[1].surface, "語");
        assert!(std::ptr::eq(first.tokens(), analysis.tokens()));
        assert_eq!(analyzer.calls(), 1);
    }

    #[test]
    fn both_automatic_fallbacks_use_the_entire_disabled_profile() {
        let dir = tempfile::tempdir().unwrap();
        install(
            &Catalog::open(dir.path()).unwrap(),
            "test",
            json!([
                ["日本語", "にほんご", null, "", 0, ["Japanese"], 1, ""],
                ["本語", "ほんご", null, "", 0, ["fragment"], 2, ""],
            ]),
            json!([]),
            None,
        );
        let engine = Engine::open(dir.path()).unwrap();
        let missing = engine.session().unwrap();
        let analyzer = Counting::new(First::Failed);
        let attached = engine
            .with_context_analyzer(analyzer.clone())
            .session()
            .unwrap();
        let text = "日本語";
        let position = Utf8Offset::new(text, 3).unwrap();
        let lookup = |session: &LookupSession, mode, status| {
            let (context, crate::japanese_lookup::RankedLookup { result, .. }, _) = session
                .reader_candidates(
                    text,
                    position,
                    mode,
                    &CancellationToken::default(),
                    None,
                    None,
                    &mut Observe(|_| panic!()),
                )
                .unwrap();
            assert_eq!(context.status(), status);
            assert!(context.analysis().is_none());
            assert!(result.context.is_none());
            assert_eq!(result.hits[0].hit.term, "本語");
            assert_eq!(result.hits[0].span.range(), 3..9);
            (
                result
                    .hits
                    .into_iter()
                    .map(|h| (h.hit.entry, h.span))
                    .collect::<Vec<_>>(),
                result.stats,
                result.limits_reached,
            )
        };
        let disabled = lookup(&attached, ContextMode::Disabled, ContextStatus::Disabled);
        assert_eq!(analyzer.calls(), 0);
        assert_eq!(
            disabled,
            lookup(&missing, ContextMode::Automatic, ContextStatus::Unavailable)
        );
        assert_eq!(
            disabled,
            lookup(&attached, ContextMode::Automatic, ContextStatus::Failed)
        );
        assert_eq!(analyzer.calls(), 1);
        let (context, ranked, _) = attached
            .reader_candidates(
                text,
                position,
                ContextMode::Automatic,
                &CancellationToken::default(),
                None,
                None,
                &mut Observe(|_| panic!()),
            )
            .unwrap();
        assert!(ranked.result.context.is_some());
        assert_eq!(
            context
                .analysis()
                .unwrap()
                .token_at(position)
                .unwrap()
                .surface,
            text
        );
        assert_eq!(analyzer.calls(), 2);
    }

    #[derive(Debug, Default)]
    struct Comparison(AtomicUsize);

    impl ContextAnalyzer for Comparison {
        fn analyze(&self, text: &str) -> Result<Vec<AnalyzedToken>, Error> {
            self.0.fetch_add(1, Ordering::Relaxed);
            if text == "夢みたいだ" {
                return Err(Error::ContextAnalysis("confirmation unavailable".into()));
            }
            assert_eq!(text, "夢みてーだ");
            Ok(vec![
                AnalyzedToken::new("夢み", Utf8Span::new(text, 0..6)?)
                    .with_lemma("夢みる")
                    .with_pos(vec!["動詞".into()]),
                AnalyzedToken::new("てー", Utf8Span::new(text, 6..12)?)
                    .with_normalized("て")
                    .with_pos(vec!["助詞".into(), "接続助詞".into()]),
                AnalyzedToken::new("だ", Utf8Span::new(text, 12..15)?)
                    .with_pos(vec!["助動詞".into()]),
            ])
        }
    }

    #[test]
    fn failed_secondary_spelling_is_trace_only_even_in_required_mode() {
        let dir = tempfile::tempdir().unwrap();
        install(
            &Catalog::open(dir.path()).unwrap(),
            "test",
            json!([
                ["みたい", "みたい", null, "", 0, ["like"], 2, ""],
                ["夢みる", "ゆめみる", null, "v1", 0, ["dream"], 3, ""],
            ]),
            json!([]),
            None,
        );
        let analyzer = Arc::new(Comparison::default());
        let session = Engine::open(dir.path())
            .unwrap()
            .with_context_analyzer(analyzer.clone())
            .session()
            .unwrap();
        let text = "夢みてーだ";
        let position = Utf8Offset::new(text, 3).unwrap();
        let mut events = vec![];
        let (context, crate::japanese_lookup::RankedLookup { result, .. }, _) = session
            .reader_candidates(
                text,
                position,
                ContextMode::Required,
                &CancellationToken::default(),
                None,
                None,
                &mut Observe(|event| events.push(event)),
            )
            .unwrap();
        assert_eq!(context.status(), ContextStatus::Applied);
        assert_eq!(
            context
                .analysis()
                .unwrap()
                .token_at(position)
                .unwrap()
                .surface,
            "夢み"
        );
        assert!(result.context.is_some());
        assert!(!result.hits.is_empty());
        assert_eq!(events, [AnalysisEvent::SpellingFailed]);
        assert_eq!(analyzer.0.load(Ordering::Relaxed), 2);
    }
}

#[test]
fn tokens_are_addressable_only_at_original_scalar_boundaries() {
    let analyzer = Counting::new(First::Success);
    let session = session(Some(analyzer));
    let text = "𠮷野";
    let analysis = session.analyze(text).unwrap();
    assert!(
        analysis
            .token_at(Utf8Offset::new("abc", 1).unwrap())
            .is_none()
    );
    assert_eq!(
        analysis
            .token_at(Utf8Offset::new(text, 4).unwrap())
            .unwrap()
            .surface,
        text
    );
}
