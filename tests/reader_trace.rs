//! Verify that explanations observe the native decision made in the same execution.
use crate::reader_words::install;
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};
use tachibana::{
    AnalyzedToken, ContextAnalyzer, ContextStatus, Engine, Error, LimitReason, LoadedResolution,
    MatchMode, MatchOrigin, OwnedResolution, Ruby, Utf8Span,
    diagnostics::{Explanation, Reason, Stage},
    search::{ContextFallback, JapaneseLookupLimit},
};

fn fixture(dictionaries: &[(&str, Value, Value)]) -> (tempfile::TempDir, Engine) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("store");
    install(&root, dictionaries);
    (dir, Engine::open(&root).unwrap())
}

fn compare_selections(ordinary: &OwnedResolution, explained: &OwnedResolution) {
    assert_eq!(ordinary.context_status(), explained.context_status());
    assert_eq!(ordinary.context_ranking(), explained.context_ranking());
    assert_eq!(ordinary.token(), explained.token());
    assert_eq!(ordinary.highlight(), explained.highlight());
    assert_eq!(ordinary.limits_reached(), explained.limits_reached());
    assert_eq!(ordinary.words().len(), explained.words().len());
    for (a, b) in ordinary.words().iter().zip(explained.words()) {
        assert_eq!(
            (a.term(), a.reading(), a.span()),
            (b.term(), b.reading(), b.span())
        );
        assert_eq!(a.uses_token_tags(), b.uses_token_tags());
        assert_eq!(a.entries().len(), b.entries().len());
        for (a, b) in a.entries().iter().zip(b.entries()) {
            assert_eq!(a.entry(), b.entry());
            assert_eq!(a.evidence().len(), b.evidence().len());
            for (a, b) in a.evidence().iter().zip(b.evidence()) {
                assert_eq!(a.origin(), b.origin());
                assert_eq!(a.rank(), b.rank());
                assert_eq!(a.span(), b.span());
                let a = a.hit();
                let b = b.hit();
                assert_eq!(a.hit.term, b.hit.term);
                assert_eq!(a.hit.reading, b.hit.reading);
                assert_eq!(a.hit.source, b.hit.source);
                assert_eq!(a.hit.matched_as, b.hit.matched_as);
                assert_eq!(a.normalizations, b.normalizations);
                assert_eq!(a.transformations, b.transformations);
                assert_eq!(a.form_of.len(), b.form_of.len());
            }
        }
    }
}

fn compare_words(ordinary: &LoadedResolution, explained: &LoadedResolution) {
    assert_eq!(ordinary.highlight(), explained.highlight());
    assert_eq!(ordinary.words().len(), explained.words().len());
    for (a, b) in ordinary.words().iter().zip(explained.words()) {
        assert_eq!(a.word().term(), b.word().term());
        assert_eq!(a.word().reading(), b.word().reading());
        assert_eq!(a.word().span(), b.word().span());
        assert_eq!(a.sections().len(), b.sections().len());
        for (a, b) in a.sections().iter().zip(b.sections()) {
            assert_eq!(a.snapshot_id(), b.snapshot_id());
            assert_eq!(a.articles().len(), b.articles().len());
            for (a, b) in a.articles().iter().zip(b.articles()) {
                assert_eq!(a.entry(), b.entry());
                assert_eq!(a.body().meanings().unwrap(), b.body().meanings().unwrap());
            }
        }
    }
}

fn check_lineage(explanation: &Explanation) {
    let mut seen = HashSet::new();
    for event in explanation.events() {
        assert!(
            event.parents.iter().all(|parent| seen.contains(parent)),
            "{event:?}"
        );
        assert!(!event.reason.as_str().is_empty());
        seen.extend(event.candidate);
    }
    assert!(
        explanation
            .pre_filter_groups()
            .iter()
            .all(|group| seen.contains(&group.id()))
    );
}

#[derive(Debug)]
struct Grammar;

impl ContextAnalyzer for Grammar {
    fn analyze(&self, text: &str) -> Result<Vec<AnalyzedToken>, Error> {
        let parts: &[(&str, &str, &str)] = match text {
            "日本語" => &[
                ("日", "日", "名詞"),
                ("本", "本", "名詞"),
                ("語", "語", "名詞"),
            ],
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
            _ => panic!("unexpected analysis: {text}"),
        };
        let mut start = 0;
        parts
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
                    .with_oov(surface == "本")
                    .with_lemma(lemma)
                    .with_pos([pos, "*", "*", "*", "*", form].map(String::from).to_vec()))
            })
            .collect()
    }
}

#[test]
fn rejected_context_proposal_restores_the_same_candidate_and_rank() {
    let (_dir, engine) = fixture(&[(
        "A",
        json!([
            ["日本", "にほん", null, "", 0, ["Japan"], 1, ""],
            ["本", "ほん", null, "", 0, ["book"], 2, ""]
        ]),
        json!([]),
    )]);
    let session = engine
        .with_context_analyzer(Arc::new(Grammar))
        .session()
        .unwrap();
    let tap = || session.at_utf8("日本語", "日".len());
    let explanation = tap().explain().unwrap();
    check_lineage(&explanation);
    compare_selections(
        &tap().resolve().unwrap().into_owned(),
        explanation.resolution(),
    );
    let first = &explanation.direct_hits()[0].hit;
    assert_eq!(first.term, "日本");
    let mut changes = explanation.events().iter().filter(|event| {
        event.stage == Stage::Ranking
            && event.entries.first() == Some(&first.entry)
            && event.old_rank != event.new_rank
            && event.old_rank.is_some()
    });
    let proposal = changes.next().unwrap();
    let restored = changes.next().unwrap();
    assert_eq!(proposal.reason, Reason::ContextProposal);
    assert_eq!((proposal.old_rank, proposal.new_rank), (Some(0), Some(1)));
    assert_eq!(
        restored.reason,
        Reason::ContextFallback(ContextFallback::AnalyzerOov)
    );
    assert_eq!((restored.old_rank, restored.new_rank), (Some(1), Some(0)));
    assert!(proposal.candidate.is_some());
    assert_eq!(proposal.candidate, restored.candidate);
    assert!(changes.next().is_none());
}

#[test]
fn tap_explains_recovery_filter_and_auxiliary_promotion_with_their_evidence() {
    let (_dir, engine) = fixture(&[(
        "A",
        json!([
            ["食べる", "たべる", null, "v1", 0, ["eat"], 1, ""],
            ["増し", "まし", null, "", 0, ["increase"], 2, ""],
            ["ます", "ます", "n", "v5", 0, ["fish"], 3, ""],
            ["ます", "ます", "", "v5", 0, ["polite"], 4, "aux-v"]
        ]),
        json!([
            ["n", "partOfSpeech", 0, "", 0],
            ["aux-v", "partOfSpeech", 0, "", 0]
        ]),
    )]);
    let session = engine
        .with_context_analyzer(Arc::new(Grammar))
        .session()
        .unwrap();
    let text = "食べました";
    let ruby = [Ruby::new(Utf8Span::new(text, 6..12).unwrap(), "まし")];
    let tap = || session.at_utf8(text, 6).ruby(&ruby);
    let explanation = tap().explain().unwrap();
    let selected = explanation.resolution();
    let ordinary = tap().resolve().unwrap();
    compare_selections(&ordinary.into_owned(), selected);
    let ids = selected
        .words()
        .iter()
        .map(|word| word.id())
        .collect::<Vec<_>>();
    compare_words(
        &tap().load().unwrap(),
        &session.load_selected(selected, &ids).unwrap(),
    );
    check_lineage(&explanation);

    let first = &selected.words()[0];
    assert_eq!(first.term(), "ます");
    assert_eq!(
        first.primary_evidence().origin(),
        MatchOrigin::AuxiliaryLemma
    );
    assert_eq!(first.entries().len(), 1);
    assert_ne!(explanation.pre_filter_groups()[0].term(), first.term());

    let events = explanation.events();
    let probe = events
        .iter()
        .find(|e| e.reason == Reason::RecoveryProbe(MatchOrigin::AuxiliaryLemma))
        .unwrap();
    assert_eq!(probe.parents.len(), 1);
    let rejected = events
        .iter()
        .find(|rejected| {
            rejected.reason == Reason::RejectedAuxiliaryPartOfSpeech
                && events.iter().any(|recovered| {
                    recovered.reason == Reason::RecoveredHit(MatchOrigin::AuxiliaryLemma)
                        && recovered.parents.contains(&probe.candidate.unwrap())
                        && recovered.candidate == rejected.candidate
                })
        })
        .unwrap();
    assert_ne!(
        rejected.entries.as_slice(),
        &[first.entries()[0].entry().clone()]
    );
    assert!(events.iter().any(|e| {
        e.stage == Stage::Recovery
            && e.reason == Reason::PreferredAuxiliary
            && e.new_rank == Some(0)
            && e.term.as_deref() == Some("ます")
    }));
    assert_eq!(tap().explain().unwrap().events(), events);
}

#[test]
fn rejected_homophones_keep_token_only_highlight() {
    let (_dir, engine) = fixture(&[(
        "A",
        json!([
            ["蛾", "が", null, "", 0, ["moth"], 1, ""],
            ["芽", "が", null, "", 0, ["bud"], 2, ""]
        ]),
        json!([]),
    )]);
    let session = engine
        .with_context_analyzer(Arc::new(Grammar))
        .session()
        .unwrap();
    let explanation = session.at_utf8("時間がある", 6).explain().unwrap();
    assert_eq!(explanation.pre_filter_groups().len(), 2);
    assert!(explanation.resolution().words().is_empty());
    assert_eq!(explanation.resolution().token().unwrap().surface, "が");
    assert_eq!(explanation.resolution().highlight().unwrap().range(), 6..9);
    check_lineage(&explanation);
    let events = explanation.events();
    for group in explanation.pre_filter_groups() {
        assert!(events.iter().any(|e| {
            e.reason == Reason::RejectedParticleHomophone
                && e.candidate == Some(group.id())
                && e.old_rank.is_some()
                && e.new_rank.is_none()
                && e.entries.len() == 1
        }));
    }
    let highlight = events.last().unwrap();
    assert_eq!(highlight.reason, Reason::HighlightToken);
    assert_eq!(highlight.new_span, explanation.resolution().highlight());
}

#[test]
fn repeated_entry_evidence_keeps_both_source_paths() {
    let (_dir, engine) = fixture(&[(
        "A",
        json!([["みる", "みる", null, "v1", 0, ["try"], 1, ""]]),
        json!([]),
    )]);
    let session = engine.session().unwrap();
    let tap = || session.at_utf8("やってみてーな。", 9);
    let explanation = tap().explain().unwrap();
    let ordinary = tap().resolve().unwrap().into_owned();
    compare_selections(&ordinary, explanation.resolution());
    check_lineage(&explanation);

    let entry = &explanation.resolution().words()[0].entries()[0];
    assert!(entry.evidence().len() >= 2);
    let duplicate = explanation
        .events()
        .iter()
        .find(|e| e.reason == Reason::RepeatedEntryEvidence)
        .unwrap();
    assert_eq!(duplicate.entries.as_slice(), &[entry.entry().clone()]);
    assert_eq!(duplicate.parents.len(), 2);
    assert!(duplicate.new_rank.is_some_and(|rank| rank > 0));
    assert_ne!(duplicate.new_span, Some(entry.evidence()[0].span()));
}

#[test]
fn ruby_order_and_highlight_keep_original_evidence_span() {
    let (_dir, engine) = fixture(&[(
        "A",
        json!([
            ["皆", "みな", null, "", 0, ["all"], 1, ""],
            ["皆", "みんな", null, "", 0, ["everyone"], 2, ""]
        ]),
        json!([]),
    )]);
    let session = engine.session().unwrap();
    let text = "🍡皆な";
    let ruby = [Ruby::new(Utf8Span::new(text, 4..7).unwrap(), "みん")];
    let explanation = session.at_utf8(text, 4).ruby(&ruby).explain().unwrap();
    assert_eq!(explanation.pre_filter_groups()[0].reading(), "みんな");
    let word = &explanation.resolution().words()[0];
    assert_eq!(word.primary_evidence().span().range(), 4..7);
    assert_eq!(word.span().range(), 4..10);
    let events = explanation.events();
    let selected = events
        .iter()
        .find(|e| e.reason == Reason::SelectedWord)
        .unwrap();
    assert_eq!(selected.old_span, Some(word.primary_evidence().span()));
    assert_eq!(selected.new_span, Some(word.span()));
    assert_eq!(selected.parents.len(), 2);
    assert_eq!(selected.parents[0], explanation.pre_filter_groups()[0].id());
    assert!(events.iter().any(|e| e.reason == Reason::RubyContradicted));
    assert!(events.iter().any(|e| e.reason == Reason::RubyConfirmed
        && e.old_span == Some(word.primary_evidence().span())
        && e.new_span == Some(word.span())));
    assert!(
        events
            .iter()
            .any(|e| e.reason == Reason::RubyReordered && e.new_rank == Some(0))
    );
    let doc = session.prepare(text).unwrap();
    assert_eq!(
        doc.at_utf16(2).ruby(&ruby).explain().unwrap().events(),
        events
    );
}

#[test]
fn word_hits_and_display_limits_observe_different_decisions() {
    let rows = Value::Array(
        (0..20)
            .map(|i| json!(["生", "なま", null, "", 0, ["raw"], i, ""]))
            .collect(),
    );
    let (_dir, engine) = fixture(&[
        ("A", rows, json!([])),
        (
            "B",
            json!([["生", "なま", null, "", 0, ["fresh"], 1, ""]]),
            json!([]),
        ),
    ]);
    let session = engine.session().unwrap();
    let explanation = session.at_utf8("生", 0).explain().unwrap();
    assert_eq!(explanation.direct_hits().len(), 16);
    let reason = Reason::Limit(LimitReason::Lookup(JapaneseLookupLimit::Results));
    let events = explanation.events();
    assert!(
        events
            .iter()
            .any(|e| e.reason == reason && e.candidate.is_some() && !e.entries.is_empty())
    );

    let rows = Value::Array(
        (0..15)
            .map(|i| json!(["生", "なま", null, "", 0, ["raw"], i, ""]))
            .collect(),
    );
    let (_dir, engine) = fixture(&[
        ("A", rows, json!([])),
        (
            "B",
            json!([
                ["生", "せい", null, "", 0, ["life"], 1, ""],
                ["生", "なま", null, "", 0, ["fresh"], 2, ""]
            ]),
            json!([]),
        ),
    ]);
    let session = engine.session().unwrap();
    let limited = session.at_utf8("生", 0).max_words(1).explain().unwrap();
    check_lineage(&limited);
    assert_eq!(limited.pre_filter_groups().len(), 2);
    assert_eq!(limited.resolution().words().len(), 1);
    assert_eq!(limited.direct_hits().len(), 17);
    assert!(
        limited
            .events()
            .iter()
            .any(|e| e.reason == Reason::Limit(LimitReason::MaxWords) && e.old_rank == Some(1))
    );
    assert!(
        limited
            .events()
            .iter()
            .any(|e| e.reason == Reason::WordHitExpansion
                && e.parents.len() == 1
                && e.new_rank == Some(16))
    );

    for mode in [MatchMode::Exact, MatchMode::Inflected, MatchMode::Extended] {
        let query = || session.search("生").matching(mode).max_words(1);
        let ordinary = query().resolve().unwrap().into_owned();
        let explained = query().explain().unwrap();
        compare_selections(&ordinary, explained.resolution());
        check_lineage(&explained);
        assert!(!explained.direct_hits().is_empty());
        assert_eq!(
            explained.events().last().unwrap().reason,
            Reason::HighlightWord
        );
    }
}

#[derive(Debug, Default)]
struct FailOnce(AtomicUsize);

impl ContextAnalyzer for FailOnce {
    fn analyze(&self, text: &str) -> Result<Vec<AnalyzedToken>, Error> {
        if self.0.fetch_add(1, Ordering::Relaxed) == 0 {
            Err(Error::ContextAnalysis(
                "test analyzer is temporarily unavailable".into(),
            ))
        } else {
            Ok(vec![
                AnalyzedToken::new(text, Utf8Span::new(text, 0..text.len())?)
                    .with_pos(vec!["名詞".into()]),
            ])
        }
    }
}

#[test]
fn explain_observes_failure_and_retry_as_separate_runs() {
    let (_dir, engine) = fixture(&[(
        "A",
        json!([["猫", "ねこ", null, "", 0, ["cat"], 1, ""]]),
        json!([]),
    )]);
    let analyzer = Arc::new(FailOnce::default());
    let session = engine
        .with_context_analyzer(analyzer.clone())
        .session()
        .unwrap();
    let document = session.prepare("猫").unwrap();
    let first = document.at_utf8(0).explain().unwrap();
    assert_eq!(first.resolution().context_status(), ContextStatus::Failed);
    assert!(first.resolution().token().is_none());
    assert_eq!(
        first.events()[0].reason,
        Reason::PrimaryAnalysis(ContextStatus::Failed)
    );
    assert_eq!(analyzer.0.load(Ordering::Relaxed), 1);
    let second = document.at_utf8(0).explain().unwrap();
    assert_eq!(second.resolution().context_status(), ContextStatus::Applied);
    assert_eq!(second.resolution().token().unwrap().surface, "猫");
    assert_eq!(
        second.events()[0].reason,
        Reason::PrimaryAnalysis(ContextStatus::Applied)
    );
    assert_eq!(analyzer.0.load(Ordering::Relaxed), 2);
    assert_eq!(
        first.resolution().words()[0].term(),
        second.resolution().words()[0].term()
    );
}
