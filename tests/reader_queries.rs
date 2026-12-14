//! Public query builders, retrieval profiles and presentation limits.
use crate::reader_cards::install;
use serde_json::{Value, json};
use std::{assert_matches, sync::Arc};
use tachibana::{
    AnalyzedToken, CancellationToken, ContextAnalyzer, ContextMode, ContextStatus, Engine, Error,
    LimitReason, MatchMode, Ruby, Utf8Span,
    search::{JapaneseLookupLimit, JapaneseLookupOptions},
};

fn fixture(dictionaries: &[(&str, Value, Value)]) -> (tempfile::TempDir, Engine) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("store");
    install(&root, dictionaries);
    (dir, Engine::open(&root).unwrap())
}

fn readings() -> (tempfile::TempDir, Engine) {
    fixture(&[
        (
            "A",
            json!([
                ["生", "なま", null, "", 0, ["raw"], 1, ""],
                ["生", "せい", null, "", 0, ["life"], 2, ""],
                ["生", "しょう", null, "", 0, ["birth"], 3, ""]
            ]),
            json!([]),
        ),
        (
            "B",
            json!([
                ["生", "なま", null, "", 0, ["fresh"], 1, ""],
                ["生", "せい", null, "", 0, ["student"], 2, ""],
                ["生", "しょう", null, "", 0, ["nature"], 3, ""]
            ]),
            json!([]),
        ),
    ])
}

#[test]
fn display_limits_do_not_limit_entries_or_raw_candidates() {
    let (_dir, engine) = readings();
    let session = engine.session().unwrap();
    for tap in [true, false] {
        let resolve = |cap| {
            if tap {
                session.at_utf8("生", 0).max_words(cap).resolve().unwrap()
            } else {
                session.search("生").max_words(cap).resolve().unwrap()
            }
        };
        let candidates = |cap| {
            if tap {
                session
                    .at_utf8("生", 0)
                    .max_words(cap)
                    .candidates()
                    .unwrap()
            } else {
                session.search("生").max_words(cap).candidates().unwrap()
            }
        };
        let full = if tap {
            session.at_utf8("生", 0).resolve().unwrap()
        } else {
            session.search("生").resolve().unwrap()
        };
        assert_eq!(full.words().len(), 3);
        assert!(!full.is_truncated());
        let pool = candidates(u32::MAX);
        assert_eq!(pool.hits().len(), 6);
        assert!(!pool.is_truncated());
        for cap in [1, 2, 3, u32::MAX] {
            let raw = candidates(cap);
            assert_eq!(raw.limits_reached(), pool.limits_reached());
            assert!(
                raw.hits()
                    .iter()
                    .map(|h| &h.hit.entry)
                    .eq(pool.hits().iter().map(|h| &h.hit.entry))
            );
            let result = resolve(cap);
            assert_eq!(result.words().len(), (cap as usize).min(3));
            assert_eq!(result.highlight(), full.highlight());
            assert_eq!(result.is_truncated(), cap < 3);
            assert_eq!(
                result.limits_reached().contains(&LimitReason::MaxWords),
                cap < 3
            );
            let cards = result.load_cards().unwrap();
            assert_eq!(cards.limits_reached(), result.limits_reached());
            assert_eq!(cards.cards().len(), result.words().len());
            for ((word, expected), card) in
                result.words().iter().zip(full.words()).zip(cards.cards())
            {
                assert_eq!(word.reading(), expected.reading());
                assert_eq!(word.entries().len(), 2);
                assert!(
                    word.entries()
                        .iter()
                        .map(|e| e.entry())
                        .eq(expected.entries().iter().map(|e| e.entry()))
                );
                assert_eq!(card.sections().len(), 2);
                assert_eq!(card.word_id(), word.id());
            }
        }
    }
}

#[derive(Debug)]
struct OnlyRecovery;

impl ContextAnalyzer for OnlyRecovery {
    fn analyze(&self, text: &str) -> Result<Vec<AnalyzedToken>, Error> {
        assert_eq!(text, "甲乙丙", "unexpected analyzer call");
        Ok(vec![
            AnalyzedToken::new(text, Utf8Span::new(text, 0..text.len())?)
                .with_lemma("猫")
                .with_pos(vec!["名詞".into()]),
        ])
    }
}

#[test]
fn text_profiles_match_existing_lookup_and_own_the_source_evidence() {
    let (_dir, engine) = fixture(&[(
        "A",
        json!([
            ["食べる", "たべる", null, "v1", 0, ["eat"], 1, ""],
            ["ネコ", "ねこ", null, "", 0, ["cat"], 2, ""]
        ]),
        json!([]),
    )]);
    let session = engine
        .with_context_analyzer(Arc::new(OnlyRecovery))
        .session()
        .unwrap();
    for (mode, options) in [
        (MatchMode::Inflected, JapaneseLookupOptions::default()),
        (MatchMode::Extended, JapaneseLookupOptions::extended()),
    ] {
        for text in ["食べました", "ﾈｺ"] {
            let expected = session
                .lookup_japanese(text, &options, &CancellationToken::default())
                .unwrap();
            let pool = session.search(text).matching(mode).candidates().unwrap();
            assert_eq!(pool.context_status(), ContextStatus::Disabled);
            assert!(
                pool.hits()
                    .iter()
                    .map(|h| (&h.hit.entry, h.span, &h.transformations, &h.normalizations))
                    .eq(expected.hits.iter().map(|h| (
                        &h.hit.entry,
                        h.span,
                        &h.transformations,
                        &h.normalizations
                    )))
            );
        }
    }
    let result = {
        let text = String::from("食べました");
        session
            .search(&text)
            .matching(MatchMode::Inflected)
            .resolve()
            .unwrap()
    };
    let word = result.first().unwrap();
    assert_eq!(word.term(), "食べる");
    assert_eq!(result.highlight().unwrap().range(), 0.."食べました".len());
    assert!(!word.primary_evidence().hit().transformations.is_empty());
    assert!(result.token().is_none());
    assert_eq!(result.context_status(), ContextStatus::Disabled);
    assert_eq!(word.load_card().unwrap().sections().len(), 1);
    assert!(
        session
            .search("ﾈｺ")
            .matching(MatchMode::Inflected)
            .resolve()
            .unwrap()
            .words()
            .is_empty()
    );
    let extended = session.search("ﾈｺ").resolve().unwrap();
    assert_eq!(extended.first().unwrap().term(), "ネコ");
    assert!(
        !extended
            .first()
            .unwrap()
            .primary_evidence()
            .hit()
            .normalizations
            .is_empty()
    );
    assert_eq!(
        session.search("ﾈｺ").load_cards().unwrap().highlight(),
        extended.highlight()
    );
}

#[test]
fn exact_accepts_readings_and_skips_inflection_and_normalization() {
    let (_dir, engine) = readings();
    let session = engine.session().unwrap();
    for text in ["生", "なま", "ナマ", "生でした", ""] {
        let exact = session
            .lookup_exact(text, JapaneseLookupOptions::default().limit)
            .unwrap();
        let raw = session
            .search(text)
            .matching(MatchMode::Exact)
            .candidates()
            .unwrap();
        assert!(
            raw.hits()
                .iter()
                .map(|h| &h.hit.entry)
                .eq(exact.hits.iter().map(|h| &h.entry))
        );
        let result = session.search(text).exact().resolve().unwrap();
        assert_eq!(result.words().is_empty(), exact.hits.is_empty());
        for word in result.words() {
            assert_eq!(word.span().range(), 0..text.len());
            let hit = word.primary_evidence().hit();
            assert!(hit.transformations.is_empty() && hit.normalizations.is_empty());
        }
    }
    let cards = session.search("なま").exact().load_cards().unwrap();
    assert_eq!(cards.highlight().unwrap().range(), 0.."なま".len());
    assert_eq!(cards.cards().len(), 1);
    assert_eq!(cards.first().unwrap().sections().len(), 2);
}

#[test]
fn ruby_affects_selection_before_the_cap_and_leaves_candidates_alone() {
    let (_dir, engine) = readings();
    let session = engine.session().unwrap();
    let text = "🍡生";
    let raw = session.at_utf16(text, 2).candidates().unwrap();
    let last = raw.hits().last().unwrap().hit.reading.clone();
    assert_ne!(raw.hits()[0].hit.reading, last);
    let query = || {
        session
            .at_utf16(text, 2)
            .max_words(1)
            .with_ruby(&[Ruby::new(Utf8Span::new(text, 4..7).unwrap(), &last)])
    };
    let annotated = query().candidates().unwrap();
    assert!(
        raw.hits()
            .iter()
            .map(|h| &h.hit.entry)
            .eq(annotated.hits().iter().map(|h| &h.hit.entry))
    );
    let result = query().resolve().unwrap();
    assert_eq!(result.first().unwrap().reading(), last);
    assert_eq!(result.first().unwrap().entries().len(), 2);
    assert_eq!(result.highlight().unwrap().range(), 4..7);
    assert_eq!(
        query().load_cards().unwrap().limits_reached(),
        &[LimitReason::MaxWords]
    );
    let bad = Ruby::new(Utf8Span::new("a", 0..1).unwrap(), "なま");
    assert!(
        session
            .at_utf8(text, 4)
            .with_ruby(&[bad])
            .candidates()
            .is_err()
    );
}

#[test]
fn retrieval_limits_survive_grouping_even_when_the_display_fits() {
    let rows = (1..=65)
        .map(|id| json!(["猫", "ねこ", null, "", 0, ["cat"], id, ""]))
        .collect();
    let (_dir, engine) = fixture(&[("A", Value::Array(rows), json!([]))]);
    let session = engine
        .with_context_analyzer(Arc::new(OnlyRecovery))
        .session()
        .unwrap();
    let query = || {
        session
            .at_utf8("甲乙丙", 0)
            .context(ContextMode::Required)
            .max_words(1)
    };
    let raw = query().candidates().unwrap();
    assert!(raw.hits().is_empty());
    assert!(!raw.is_truncated());
    assert_eq!(raw.context_status(), ContextStatus::Applied);
    let result = query().resolve().unwrap();
    assert_eq!(result.first().unwrap().entries().len(), 64);
    assert_eq!(result.limits_reached(), &[LimitReason::LemmaHits]);
    let cards = result.load_cards().unwrap();
    assert_eq!(cards.limits_reached(), result.limits_reached());
    assert_eq!(cards.first().unwrap().sections()[0].articles().len(), 64);
    let direct = || session.search("猫").exact().max_words(1);
    assert_eq!(
        direct().candidates().unwrap().limits_reached(),
        &[LimitReason::Lookup(JapaneseLookupLimit::Results)]
    );
    let one = direct().resolve().unwrap();
    assert_eq!(one.words().len(), 1);
    assert_eq!(
        one.limits_reached(),
        direct().candidates().unwrap().limits_reached()
    );
    let long = "猫".repeat(257);
    let empty = session.search(&long).max_words(1).resolve().unwrap();
    assert!(empty.words().is_empty());
    assert_eq!(
        empty.limits_reached(),
        &[LimitReason::Lookup(JapaneseLookupLimit::WordLength)]
    );
}

#[test]
fn zero_and_cancellation_fail_before_analysis_or_loading() {
    let (_dir, engine) = readings();
    let session = engine
        .with_context_analyzer(Arc::new(OnlyRecovery))
        .session()
        .unwrap();
    let token = CancellationToken::default();
    token.cancel();
    assert_matches!(
        session.at_utf8("生", 0).max_words(0).candidates(),
        Err(Error::InvalidLimit)
    );
    assert_matches!(
        session.at_utf8("生", 0).max_words(0).load_cards(),
        Err(Error::InvalidLimit)
    );
    assert_matches!(
        session.search("生").max_words(0).resolve(),
        Err(Error::InvalidLimit)
    );
    assert_matches!(
        session.search("生").max_words(0).exact().candidates(),
        Err(Error::InvalidLimit)
    );
    assert_matches!(
        session.at_utf8("生", 0).cancellation(&token).candidates(),
        Err(Error::Cancelled)
    );
    for mode in [MatchMode::Exact, MatchMode::Inflected, MatchMode::Extended] {
        let query = || session.search("生").matching(mode).cancellation(&token);
        assert_matches!(query().candidates(), Err(Error::Cancelled));
        assert_matches!(query().load_cards(), Err(Error::Cancelled));
    }
}

#[test]
fn native_queries_bound_work_before_analysis_and_allow_replacing_invalid_ruby() {
    use tachibana::{MAX_LOOKUP_RUBY_COUNT, MAX_LOOKUP_RUBY_READING_BYTES, MAX_LOOKUP_TEXT_BYTES};
    let (_dir, engine) = readings();
    let session = engine
        .with_context_analyzer(Arc::new(OnlyRecovery))
        .session()
        .unwrap();
    let text = "x".repeat(MAX_LOOKUP_TEXT_BYTES as usize + 1);
    assert_matches!(
        session.search(&text).exact().candidates(),
        Err(Error::LimitExceeded { .. })
    );
    assert_matches!(
        session.search(&text).resolve(),
        Err(Error::LimitExceeded { .. })
    );
    assert_matches!(
        session.at_utf16(&text, 0).resolve(),
        Err(Error::LimitExceeded { .. })
    );
    let base = Utf8Span::new("生", 0..3).unwrap();
    let valid = Ruby::new(base, "なま");
    let too_many = vec![valid.clone(); MAX_LOOKUP_RUBY_COUNT as usize + 1];
    let long = Ruby::new(base, "x".repeat(MAX_LOOKUP_RUBY_READING_BYTES as usize + 1));
    for ruby in [&too_many[..], &[long][..]] {
        let query = || session.at_utf8("生", 0).with_ruby(ruby);
        assert_matches!(query().candidates(), Err(Error::LimitExceeded { .. }));
        let replaced = query()
            .with_ruby(std::slice::from_ref(&valid))
            .context(ContextMode::Disabled);
        assert_eq!(
            replaced.resolve().unwrap().first().unwrap().reading(),
            "なま"
        );
    }
}

#[test]
fn a_display_cut_preserves_the_retrieval_warning() {
    let limit = JapaneseLookupOptions::default().limit;
    let rows = (0..=limit)
        .map(|id| {
            json!([
                "生",
                format!("reading-{id}"),
                null,
                "",
                0,
                ["sense"],
                id,
                ""
            ])
        })
        .collect();
    let (_dir, engine) = fixture(&[("A", Value::Array(rows), json!([]))]);
    let session = engine.session().unwrap();
    let search = || session.search("生").exact().max_words(1);
    let hits = search().candidates().unwrap();
    assert_eq!(hits.hits().len(), limit as usize);
    let retrieval = LimitReason::Lookup(JapaneseLookupLimit::Results);
    assert_eq!(hits.limits_reached(), &[retrieval]);
    let cards = search().load_cards().unwrap();
    assert_eq!(cards.cards().len(), 1);
    assert_eq!(cards.limits_reached(), &[retrieval, LimitReason::MaxWords]);
}
