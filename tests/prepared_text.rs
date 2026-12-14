//! A prepared document shares validated analysis and coordinates across reader queries.
use crate::reader_cards::{Compound, install};
use serde_json::json;
use std::{
    assert_matches,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};
use tachibana::{
    AnalyzedToken, CancellationToken, ContextAnalysis, ContextAnalyzer, ContextMode, ContextStatus,
    Engine, Error, Resolution, Ruby, Utf8Offset, Utf8Span, Utf16Offset,
};

fn fixture() -> (tempfile::TempDir, Engine) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("store");
    install(
        &root,
        &[(
            "A",
            json!([
                ["生", "なま", null, "", 0, ["raw"], 1, ""],
                ["生", "せい", null, "", 0, ["life"], 2, ""],
                ["国際", "こくさい", null, "", 0, ["international"], 3, ""],
                ["連合", "れんごう", null, "", 0, ["union"], 4, ""]
            ]),
            json!([]),
        )],
    );
    (dir, Engine::open(&root).unwrap())
}

#[test]
fn analysis_is_optional_and_resolutions_outlive_the_document_and_source() {
    let (_dir, engine) = fixture();
    let session = engine.session().unwrap();
    let result = {
        let text = String::from("🍡生");
        let doc = session.prepare(&text).unwrap();
        assert_matches!(doc.tokens(), Err(Error::ContextUnavailable));
        assert_matches!(
            doc.at_utf16(2).context(ContextMode::Required).resolve(),
            Err(Error::ContextUnavailable)
        );
        doc.at_utf8(4).resolve().unwrap()
    };
    assert_eq!(result.context_status(), ContextStatus::Unavailable);
    assert_eq!(result.highlight().unwrap().range(), 4..7);
    assert_eq!(result.load_cards().unwrap().cards().len(), 2);
}

#[derive(Debug, Default)]
enum First {
    #[default]
    Success,
    Fail,
    Cancel(CancellationToken),
    Malformed,
    Inconsistent,
    FailPrimary,
}

#[derive(Debug, Default)]
struct Counting {
    primary: AtomicUsize,
    nested: AtomicUsize,
    first: First,
}

impl Counting {
    fn calls(&self) -> (usize, usize) {
        (
            self.primary.load(Ordering::Relaxed),
            self.nested.load(Ordering::Relaxed),
        )
    }

    fn tokens(text: &str) -> Result<Vec<AnalyzedToken>, Error> {
        let noun = |range: std::ops::Range<usize>| {
            Ok(
                AnalyzedToken::new(&text[range.clone()], Utf8Span::new(text, range)?)
                    .with_pos(vec!["名詞".into()]),
            )
        };
        if text == "国際連合" {
            return Compound.analyze(text);
        }
        text.char_indices()
            .map(|(i, c)| noun(i..i + c.len_utf8()))
            .collect()
    }
}

impl ContextAnalyzer for Counting {
    fn analyze(&self, text: &str) -> Result<Vec<AnalyzedToken>, Error> {
        if self.primary.fetch_add(1, Ordering::Relaxed) == 0
            && matches!(self.first, First::FailPrimary)
        {
            return Err(Error::ContextAnalysis("offline".into()));
        }
        Self::tokens(text)
    }

    fn analyze_with_units(&self, text: &str) -> Result<ContextAnalysis, Error> {
        let mut output = if text == "国際連合" {
            Compound.analyze_with_units(text)?
        } else {
            ContextAnalysis::new(Self::tokens(text)?)
        };
        if self.nested.fetch_add(1, Ordering::Relaxed) == 0 {
            match &self.first {
                First::Success | First::FailPrimary => {}
                First::Fail => return Err(Error::ContextAnalysis("offline".into())),
                First::Cancel(cancel) => cancel.cancel(),
                First::Malformed => output.tokens[0].surface = "犬".into(),
                First::Inconsistent => output.tokens[0].lemma = "犬".into(),
            }
        }
        Ok(output)
    }
}

fn same_selection(left: &Resolution<'_>, right: &Resolution<'_>) {
    assert_eq!(left.highlight(), right.highlight());
    assert_eq!(left.token(), right.token());
    assert_eq!(left.context_status(), right.context_status());
    assert_eq!(left.context_ranking(), right.context_ranking());
    assert_eq!(left.limits_reached(), right.limits_reached());
    assert_eq!(left.words().len(), right.words().len());
    for (a, b) in left.words().iter().zip(right.words()) {
        assert_eq!(
            (a.term(), a.reading(), a.span()),
            (b.term(), b.reading(), b.span())
        );
        assert!(
            a.entries()
                .iter()
                .map(|e| e.entry())
                .eq(b.entries().iter().map(|e| e.entry()))
        );
    }
}

#[test]
fn every_scalar_matches_direct_taps_in_both_units_with_and_without_analyzer() {
    let (_dir, engine) = fixture();
    let text = "🍡生かなAか\u{3099}生\u{e0100}。";
    let start = text.rfind('生').unwrap();
    let ruby = [Ruby::new(
        Utf8Span::new(text, start..start + 3).unwrap(),
        "せい",
    )];
    for engine in [
        engine.clone(),
        engine.with_context_analyzer(Arc::new(Counting::default())),
    ] {
        let session = engine.session().unwrap();
        let doc = session.prepare(text).unwrap();
        for (byte, _) in text.char_indices() {
            let unit = text[..byte].encode_utf16().count();
            let direct = session
                .at_utf8(text, byte)
                .with_ruby(&ruby)
                .resolve()
                .unwrap();
            let direct16 = session
                .at_utf16(text, unit)
                .with_ruby(&ruby)
                .resolve()
                .unwrap();
            same_selection(&direct, &direct16);
            for query in [
                doc.at_utf8(byte),
                doc.at_utf16(unit),
                doc.at(Utf8Offset::new(text, byte).unwrap()),
                doc.at(Utf16Offset::new(text, unit).unwrap()),
            ] {
                same_selection(&direct, &query.with_ruby(&ruby).resolve().unwrap());
            }
        }
    }
}

#[test]
fn ruby_caps_and_disabled_context_are_local_to_one_tap() {
    let (_dir, engine) = fixture();
    let analyzer = Arc::new(Counting::default());
    let session = engine
        .with_context_analyzer(analyzer.clone())
        .session()
        .unwrap();
    let text = "生🍡生";
    let doc = session.prepare(text).unwrap();
    let span = Utf8Span::new(text, 7..10).unwrap();
    for reading in ["せい", "なま"] {
        let tap = || {
            doc.at_utf16(3)
                .with_ruby(&[Ruby::new(span, reading)])
                .max_words(1)
        };
        assert_eq!(tap().candidates().unwrap().hits().len(), 2);
        let result = tap().resolve().unwrap();
        assert_eq!(result.first().unwrap().reading(), reading);
        assert_eq!(result.highlight(), Some(span));
        assert!(result.is_truncated());
        assert_eq!(tap().load_cards().unwrap().cards().len(), 1);
    }
    let disabled = doc
        .at_utf8(0)
        .context(ContextMode::Disabled)
        .resolve()
        .unwrap();
    assert_eq!(disabled.context_status(), ContextStatus::Disabled);
    assert!(disabled.token().is_none());
    assert_eq!(disabled.words().len(), 2);
    assert_eq!(disabled.highlight().unwrap().range(), 0..3);
    assert_eq!(analyzer.calls(), (0, 1));
}

#[test]
fn interleaved_documents_keep_primary_tokens_and_nested_units_local() {
    let (_dir, engine) = fixture();
    let analyzer = Arc::new(Counting::default());
    let session = engine
        .with_context_analyzer(analyzer.clone())
        .session()
        .unwrap();
    let a = session.prepare("国際連合").unwrap();
    let b = session.prepare("生").unwrap();
    a.at_utf8(0)
        .context(ContextMode::Disabled)
        .resolve()
        .unwrap();
    assert_eq!(analyzer.calls(), (0, 0));
    let primary = a.tokens().unwrap();
    assert_eq!(primary[0].surface, "国際連合");
    assert_eq!(analyzer.calls(), (1, 0));
    for _ in 0..3 {
        b.at_utf8(0).candidates().unwrap();
        assert_eq!(b.tokens().unwrap()[0].surface, "生");
        let result = a.at_utf16(2).resolve().unwrap();
        assert_eq!(result.first().unwrap().term(), "連合");
        assert!(std::ptr::eq(primary, a.tokens().unwrap()));
    }
    assert_eq!(analyzer.calls(), (1, 2));
    drop(b);
    session
        .prepare("生")
        .unwrap()
        .at_utf8(0)
        .load_cards()
        .unwrap();
    assert_eq!(analyzer.calls(), (1, 3));
}

#[test]
fn failed_cancelled_and_malformed_analysis_are_retryable() {
    let (_dir, engine) = fixture();
    for first in [
        First::Fail,
        First::Malformed,
        First::Cancel(CancellationToken::default()),
    ] {
        let cancel = match &first {
            First::Cancel(cancel) => cancel.clone(),
            _ => CancellationToken::default(),
        };
        let analyzer = Arc::new(Counting {
            first,
            ..Default::default()
        });
        let session = engine
            .clone()
            .with_context_analyzer(analyzer.clone())
            .session()
            .unwrap();
        let doc = session.prepare("生").unwrap();
        let first = doc.at_utf8(0).cancellation(&cancel).resolve();
        match analyzer.first {
            First::Fail => {
                let result = first.unwrap();
                assert_eq!(result.context_status(), ContextStatus::Failed);
                assert!(result.token().is_none());
            }
            First::Malformed => assert_matches!(first, Err(Error::InvalidLookupOptions(_))),
            First::Cancel(_) => assert_matches!(first, Err(Error::Cancelled)),
            First::Success | First::Inconsistent | First::FailPrimary => unreachable!(),
        }
        let retry = doc
            .at_utf16(0)
            .context(ContextMode::Required)
            .resolve()
            .unwrap();
        assert_eq!(retry.context_status(), ContextStatus::Applied);
        assert_eq!(retry.token().unwrap().surface, "生");
        assert_eq!(
            doc.tokens().unwrap(),
            std::slice::from_ref(retry.token().unwrap())
        );
        assert_eq!(analyzer.calls(), (0, 2));
    }
}

#[test]
fn failed_unit_upgrade_preserves_primary_and_retries() {
    let (_dir, engine) = fixture();
    let analyzer = Arc::new(Counting {
        first: First::Fail,
        ..Default::default()
    });
    let session = engine
        .with_context_analyzer(analyzer.clone())
        .session()
        .unwrap();
    let doc = session.prepare("国際連合").unwrap();
    let tokens = doc.tokens().unwrap();
    let required = || doc.at_utf8(0).context(ContextMode::Required).resolve();
    assert_matches!(required(), Err(Error::ContextAnalysis(_)));
    assert!(std::ptr::eq(tokens, doc.tokens().unwrap()));
    assert_eq!(required().unwrap().first().unwrap().term(), "国際");
    assert_eq!(analyzer.calls(), (1, 2));
}

#[test]
fn invalid_input_and_pre_cancelled_taps_skip_analysis() {
    let (_dir, engine) = fixture();
    let analyzer = Arc::new(Counting::default());
    let session = engine
        .with_context_analyzer(analyzer.clone())
        .session()
        .unwrap();
    let oversized = "a".repeat(tachibana::MAX_LOOKUP_TEXT_BYTES as usize + 1);
    assert_matches!(
        session.prepare(&oversized),
        Err(Error::LimitExceeded { .. })
    );
    let text = "🍡生";
    let doc = session.prepare(text).unwrap();
    for byte in [1, text.len(), usize::MAX] {
        assert_matches!(doc.at_utf8(byte).resolve(), Err(Error::InvalidPosition {offset}) if offset == byte);
    }
    for unit in [1, 3, usize::MAX] {
        assert_matches!(doc.at_utf16(unit).resolve(), Err(Error::InvalidUtf16Position {offset}) if offset == unit);
    }
    assert_matches!(
        doc.at(Utf16Offset::new("ab", 1).unwrap()).resolve(),
        Err(Error::InvalidUtf16Position { offset: 1 })
    );
    assert_matches!(
        doc.at(Utf8Offset::new("ab", 1).unwrap()).resolve(),
        Err(Error::InvalidPosition { offset: 1 })
    );
    let bad = Ruby::new(Utf8Span::new("a", 0..1).unwrap(), "なま");
    assert!(doc.at_utf8(4).with_ruby(&[bad]).candidates().is_err());
    assert_matches!(
        doc.at_utf8(4).max_words(0).resolve(),
        Err(Error::InvalidLimit)
    );
    let cancel = CancellationToken::default();
    cancel.cancel();
    assert_matches!(
        doc.at_utf8(4).cancellation(&cancel).load_cards(),
        Err(Error::Cancelled)
    );
    assert_eq!(analyzer.calls(), (0, 0));
}

#[test]
fn a_split_cannot_replace_published_primary_tokens() {
    let (_dir, engine) = fixture();
    let analyzer = Arc::new(Counting {
        first: First::Inconsistent,
        ..Default::default()
    });
    let session = engine
        .with_context_analyzer(analyzer.clone())
        .session()
        .unwrap();
    let doc = session.prepare("国際連合").unwrap();
    let primary = doc.tokens().unwrap();
    assert_matches!(
        doc.at_utf8(0).resolve(),
        Err(Error::InvalidLookupOptions(_))
    );
    assert!(std::ptr::eq(primary, doc.tokens().unwrap()));
    assert_eq!(doc.at_utf8(0).resolve().unwrap().token(), primary.first());
    assert_eq!(analyzer.calls(), (1, 2));
}

#[test]
fn explicit_token_access_retries_failures_and_caches_an_empty_success() {
    let (_dir, engine) = fixture();
    let analyzer = Arc::new(Counting {
        first: First::FailPrimary,
        ..Default::default()
    });
    let session = engine
        .with_context_analyzer(analyzer.clone())
        .session()
        .unwrap();
    let doc = session.prepare("").unwrap();
    assert_matches!(doc.tokens(), Err(Error::ContextAnalysis(_)));
    assert!(doc.tokens().unwrap().is_empty());
    assert!(doc.tokens().unwrap().is_empty());
    assert_matches!(
        doc.at_utf16(0).resolve(),
        Err(Error::InvalidUtf16Position { offset: 0 })
    );
    assert_eq!(analyzer.calls(), (2, 0));
}
