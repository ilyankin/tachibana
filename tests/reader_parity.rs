//! V2 reader parity against captured v1 expectations across direct retrieval, pre-filter groups,
//! selected words, and loaded words. Approved v1->v2 differences (deduplicated words/articles,
//! reported `LemmaHits`, token-scoped cancellation, and aligned Automatic fallback) are asserted
//! explicitly alongside unchanged direct-stage SHA-256 digests from `fixtures/reader-parity/v1-sha256.txt`.

use crate::{
    common,
    particle_homophones::Fixed,
    reader_words::{Compound, FailingAnalyzer, install, tap},
};
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};
use tachibana::{
    AnalyzedToken, CancellationToken, ContextAnalysis, ContextAnalyzer, ContextMode, ContextStatus,
    Engine, Error, LimitReason, LookupOutcome, Utf8Span,
    contract::{
        ContractErrorCode, CoordinateUnit, DictionaryInfo, DualSpan, GlossaryItem, HostCatalog,
        HostEngine, HostSession, ImportJob, JapaneseLookupAtRequest, JapaneseLookupAtResponse,
        JapaneseLookupHit, LoadSelectedRequest, LookupWordsResponse, ResolveRequest,
        ResolveResponse, Ruby, Span, Tag, TokenInfo,
    },
    eval::parity::canonicalize,
};

fn store(dictionaries: &[(&str, Value, Value)]) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("store");
    install(&root, dictionaries);
    (dir, root)
}

fn one_dictionary(rows: Value) -> (tempfile::TempDir, PathBuf) {
    store(&[("test", rows, json!([]))])
}

fn analyzed(root: &Path, analyzer: impl ContextAnalyzer + 'static) -> HostSession {
    HostEngine::from(
        Engine::open(root)
            .unwrap()
            .with_context_analyzer(Arc::new(analyzer)),
    )
    .session()
    .unwrap()
}

fn span((start8, end8): (u32, u32), (start16, end16): (u32, u32)) -> DualSpan {
    DualSpan {
        utf8: Span::new(start8, end8),
        utf16: Span::new(start16, end16),
    }
}

fn hit_spans(hits: &[JapaneseLookupHit]) -> Vec<DualSpan> {
    hits.iter().map(|hit| hit.span).collect()
}

fn assert_token(token: Option<&TokenInfo>, lemma: &str, expected_span: DualSpan) {
    let token = token.expect("a token under the tap");
    assert_eq!(token.lemma, lemma);
    assert_eq!(token.span, expected_span);
}

fn assert_v1_direct_golden(name: &str, response: &impl Serialize, dictionaries: &[DictionaryInfo]) {
    let canonical = canonicalize(serde_json::to_value(response).unwrap(), dictionaries).unwrap();
    let digest = common::sha256_hex(serde_json::to_vec(&canonical).unwrap());
    let expected = include_str!("fixtures/reader-parity/v1-sha256.txt")
        .lines()
        .filter(|line| !line.starts_with('#'))
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            Some((fields.next()?, fields.next()?, fields.next()?))
        })
        .find(|&(case, step, _)| case == name && step == "direct")
        .map(|(_, _, hash)| hash);
    assert_eq!(
        digest,
        expected.unwrap_or_else(|| panic!("missing v1 direct digest for {name}")),
        "{name}/direct"
    );
}

struct Stages {
    dictionaries: Vec<DictionaryInfo>,
    direct: JapaneseLookupAtResponse,
    resolved: ResolveResponse,
    words: LookupWordsResponse,
}

impl Stages {
    fn capture(name: Option<&str>, session: &HostSession, request: &ResolveRequest) -> Self {
        let cancel = CancellationToken::default();
        let options = tachibana::eval::presets::reader(
            session.has_context_analyzer() && request.context != Some(ContextMode::Disabled),
            session.has_frequency_dictionary(),
        );
        let direct = session
            .lookup_japanese_at(
                &JapaneseLookupAtRequest::new(
                    request.request_id,
                    &request.text,
                    request.position,
                    request.unit,
                )
                .with_options(options),
            )
            .unwrap();
        let resolved = session.resolve(request, &cancel).unwrap();
        let words = session.lookup_words(request, &cancel).unwrap();
        let all_ids = resolved.words.iter().map(|w| w.id.clone()).collect();
        let loaded = session
            .load_selected(
                &LoadSelectedRequest::new(
                    request.request_id,
                    resolved.resolution_id.clone(),
                    all_ids,
                ),
                &cancel,
            )
            .unwrap();
        session.release_resolution(&resolved.resolution_id).unwrap();

        assert_eq!(direct.request_id, request.request_id);
        assert_eq!(resolved.request_id, request.request_id);
        assert_eq!(words.request_id, request.request_id);
        assert_eq!(
            direct.resolved_position,
            resolved.decision.resolved_position
        );
        assert_eq!(resolved.decision, words.decision);
        assert_eq!(loaded.decision, words.decision);
        assert!(
            loaded
                .words
                .iter()
                .map(|c| &c.details)
                .eq(words.words.iter())
        );

        let dictionaries = session.dictionaries();
        let hits = direct
            .hits
            .iter()
            .chain(resolved.words.iter().flat_map(|word| word.hits.iter()))
            .chain(words.words.iter().flat_map(|word| word.hits.iter()));
        for hit in hits {
            assert!(
                dictionaries
                    .iter()
                    .any(|info| info.snapshot_id == hit.hit.entry.snapshot_id)
            );
        }
        for word in &words.words {
            for section in &word.sections {
                let info = dictionaries
                    .iter()
                    .find(|info| info.dictionary_id == section.dictionary_id)
                    .unwrap();
                assert_eq!(info.snapshot_id, section.snapshot_id);
                assert_eq!(info.title, section.title);
                for article in &section.articles {
                    assert_eq!(article.entry.snapshot_id, section.snapshot_id);
                    assert!(word.hits.iter().any(|hit| {
                        hit.hit.entry == article.entry && hit.hit.source == article.source
                    }));
                }
            }
        }

        if let Some(name) = name {
            assert_v1_direct_golden(name, &direct, &dictionaries);
        }
        Self {
            dictionaries,
            direct,
            resolved,
            words,
        }
    }

    fn rows<'a>(
        &'a self,
        hits: impl IntoIterator<Item = &'a JapaneseLookupHit>,
    ) -> Vec<(&'a str, u64, u64)> {
        hits.into_iter()
            .map(|hit| {
                let info = self
                    .dictionaries
                    .iter()
                    .find(|info| info.snapshot_id == hit.hit.entry.snapshot_id)
                    .unwrap();
                (info.title.as_str(), hit.hit.source.bank, hit.hit.source.row)
            })
            .collect()
    }
}

#[test]
fn polite_stem_and_auxiliary_across_two_dictionaries() {
    let (_dir, root) = store(&[
        (
            "A",
            json!([
                ["食べる", "たべる", "usage", "v1", 0, ["eat"], 17, "common"],
                ["増し", "まし", null, "", 0, ["increase"], 18, ""],
                ["ます", "ます", null, "v5", 0, ["polite auxiliary"], 19, ""],
            ]),
            json!([
                ["usage", "misc", 0, "primary gloss", 0],
                ["common", "frequency", 0, "common use", 0],
            ]),
        ),
        (
            "B",
            json!([["食べる", "たべる", "usage", "v1", 0, ["consume"], 17, ""]]),
            json!([["usage", "misc", 1, "secondary gloss", 0]]),
        ),
    ]);
    let session = analyzed(&root, Fixed);
    let stem = Stages::capture(Some("polite-stem"), &session, &tap("食べました", 0));
    let auxiliary = Stages::capture(Some("polite-auxiliary"), &session, &tap("食べました", 6));

    let whole_verb = span((0, 15), (0, 5));
    let stem_span = span((0, 6), (0, 2));
    let whole_auxiliary = span((6, 15), (2, 5));
    let auxiliary_span = span((6, 12), (2, 4));
    let [stem_word] = stem.resolved.words.as_slice() else {
        panic!("expected the two dictionaries to share one word");
    };
    let [stem_details] = stem.words.words.as_slice() else {
        panic!("expected the two dictionaries to share one word");
    };
    assert_eq!(
        (
            &stem_details.term,
            &stem_details.reading,
            stem_details.span,
            &stem_details.hits,
        ),
        (
            &stem_word.term,
            &stem_word.reading,
            stem_word.span,
            &stem_word.hits,
        )
    );
    assert_eq!(
        (stem_word.term.as_str(), stem_word.span),
        ("食べる", whole_verb)
    );
    let stem_rows = [("A", 1, 1), ("B", 1, 1), ("A", 1, 1), ("B", 1, 1)];
    assert_eq!(stem.rows(&stem.direct.hits), stem_rows);
    assert_eq!(stem.rows(&stem_word.hits), stem_rows);
    assert_eq!(
        hit_spans(&stem.direct.hits),
        [whole_verb, whole_verb, stem_span, stem_span]
    );
    assert_eq!(stem.words.decision.highlight, Some(whole_verb));
    // Approved v1->v2 change: each dictionary section deduplicates repeated rows while keeping all evidence.
    for (section, (title, definition)) in stem_details
        .sections
        .iter()
        .zip([("A", "eat"), ("B", "consume")])
    {
        assert_eq!(section.title, title);
        assert_eq!(section.articles.len(), 1);
        assert_eq!(
            section.articles[0].glossary,
            [GlossaryItem::Text {
                text: definition.into()
            }]
        );
    }
    assert_eq!(stem_details.sections.len(), 2);
    assert_token(stem.words.decision.token.as_ref(), "食べる", stem_span);

    let native = Engine::open(&root)
        .unwrap()
        .with_context_analyzer(Arc::new(Fixed))
        .session()
        .unwrap();
    let words = native.at_utf8("食べました", 0).load().unwrap();
    let word = words.first().unwrap();
    assert_eq!(word.sections().len(), 2);
    assert_eq!(
        word.term_tags()
            .iter()
            .cloned()
            .map(Tag::from)
            .collect::<Vec<_>>(),
        stem_details.term_tags
    );
    for (section, original) in word.sections().iter().zip(&stem_details.sections) {
        assert_eq!(section.title(), original.title);
        assert_eq!(
            section
                .tags()
                .iter()
                .cloned()
                .map(Tag::from)
                .collect::<Vec<_>>(),
            original.tags
        );
        let [article] = section.articles() else {
            panic!("duplicate paths must share a row")
        };
        assert_eq!(
            tachibana::contract::EntryRef::from(article.entry()),
            original.articles[0].entry
        );
    }

    assert_eq!(
        auxiliary.rows(&auxiliary.direct.hits),
        [
            ("A", 1, 3),
            ("A", 1, 3),
            ("A", 1, 2),
            ("A", 1, 1),
            ("B", 1, 1)
        ]
    );
    assert_eq!(
        hit_spans(&auxiliary.direct.hits),
        [
            whole_auxiliary,
            auxiliary_span,
            auxiliary_span,
            whole_verb,
            whole_verb
        ]
    );
    // Approved v1->v2 change: recovered polite auxiliary consolidates with the direct ます word into one word.
    let words: Vec<_> = auxiliary
        .words
        .words
        .iter()
        .map(|word| (word.term.as_str(), word.span))
        .collect();
    assert_eq!(
        words,
        [
            ("ます", auxiliary_span),
            ("増し", auxiliary_span),
            ("食べる", whole_verb)
        ]
    );
    assert_eq!(auxiliary.words.words[0].sections[0].articles.len(), 1);
    assert_eq!(auxiliary.words.decision.highlight, Some(auxiliary_span));
    assert_token(
        auxiliary.words.decision.token.as_ref(),
        "ます",
        auxiliary_span,
    );
}

#[test]
fn particle_without_a_dictionary_entry() {
    let (_dir, root) = one_dictionary(json!([
        ["蛾", "が", null, "", 0, ["moth"], 1, ""],
        ["芽", "が", null, "", 0, ["bud"], 2, ""],
    ]));
    let session = analyzed(&root, Fixed);
    let stages = Stages::capture(Some("empty-particle"), &session, &tap("時間がある", 6));
    assert_eq!(
        stages.rows(&stages.direct.hits),
        [("test", 1, 1), ("test", 1, 2)]
    );
    let expected_span = span((6, 9), (2, 3));
    assert_eq!(hit_spans(&stages.direct.hits), [expected_span; 2]);
    assert!(stages.words.words.is_empty());
    assert_eq!(stages.words.decision.outcome, "TokenOnly");
    assert_token(stages.words.decision.token.as_ref(), "が", expected_span);

    let native = Engine::open(&root)
        .unwrap()
        .with_context_analyzer(Arc::new(Fixed))
        .session()
        .unwrap();
    let trace = native.at_utf8("時間がある", 6).explain().unwrap();
    assert_eq!(trace.pre_filter_groups().len(), 2);
    let result = native.at_utf8("時間がある", 6).resolve().unwrap();
    let LookupOutcome::TokenOnly(token) = result.outcome() else {
        panic!("expected a token without a word")
    };
    assert_eq!(token.lemma, "が");
    let words = result.load().unwrap();
    assert!(words.words().is_empty());
    assert_eq!(words.highlight().unwrap().range(), 6..9);
    assert_eq!(stages.words.decision.highlight, Some(expected_span));
}

#[test]
fn ruby_groups_without_an_analyzer() {
    let (_dir, root) = one_dictionary(json!([
        ["皆", "みな", null, "", 0, ["everyone"], 1, ""],
        ["皆", "みんな", null, "", 0, ["everyone, colloquial"], 2, ""],
    ]));
    let session = HostEngine::from(Engine::open(&root).unwrap())
        .session()
        .unwrap();
    let mut request = ResolveRequest::new(19, "🍡皆な", 2, CoordinateUnit::Utf16CodeUnits);
    request.ruby = vec![Ruby {
        base: Span::new(2, 3),
        reading: "みん".into(),
    }];
    let stages = Stages::capture(Some("ruby-no-analyzer"), &session, &request);
    let words = Engine::open(&root)
        .unwrap()
        .session()
        .unwrap()
        .at_utf16(&request.text, 2)
        .ruby(&[tachibana::Ruby::new(
            Utf8Span::new(&request.text, 4..7).unwrap(),
            "みん",
        )])
        .load()
        .unwrap();
    assert_eq!(words.highlight().unwrap().range(), 4..10);
    assert_eq!(words.words().len(), stages.words.words.len());
    for (native, wire) in words.words().iter().zip(&stages.words.words) {
        assert_eq!(native.word().reading(), wire.reading);
        assert_eq!(native.word().primary_evidence().span().range(), 4..7);
        assert_eq!(
            tachibana::contract::EntryRef::from(native.sections()[0].articles()[0].entry()),
            wire.sections[0].articles[0].entry
        );
    }
    assert_eq!(
        stages.rows(&stages.direct.hits),
        [("test", 1, 1), ("test", 1, 2)]
    );
    assert_eq!(stages.direct.hits[0].span, span((4, 7), (2, 3)));
    assert_eq!(
        stages
            .resolved
            .words
            .iter()
            .map(|word| word.reading.as_str())
            .collect::<Vec<_>>(),
        ["みんな", "みな"]
    );
    let expected_span = span((4, 10), (2, 4));
    assert_eq!(stages.resolved.decision.highlight, Some(expected_span));
    assert_eq!(
        stages.rows(stages.resolved.words.iter().flat_map(|word| &word.hits)),
        [("test", 1, 2), ("test", 1, 1)]
    );
    assert_eq!(stages.resolved.words[0].hits[0].span, span((4, 7), (2, 3)));
    assert_eq!(
        (
            &stages.words.words[0].term,
            &stages.words.words[0].reading,
            stages.words.words[0].span,
            &stages.words.words[0].hits,
        ),
        (
            &stages.resolved.words[0].term,
            &stages.resolved.words[0].reading,
            stages.resolved.words[0].span,
            &stages.resolved.words[0].hits,
        )
    );
    assert_eq!(stages.words.decision.highlight, Some(expected_span));
    assert!(stages.words.decision.token.is_none());
}

#[derive(Debug)]
struct CompoundLemma;

impl ContextAnalyzer for CompoundLemma {
    fn analyze(&self, text: &str) -> Result<Vec<AnalyzedToken>, Error> {
        Ok(Compound
            .analyze(text)?
            .into_iter()
            .map(|token| token.with_lemma("国際"))
            .collect())
    }
    fn analyze_with_units(&self, text: &str) -> Result<ContextAnalysis, Error> {
        let mut analysis = Compound.analyze_with_units(text)?;
        analysis.tokens = self.analyze(text)?;
        Ok(analysis)
    }
}

#[test]
fn recovered_lemma_consolidates_the_nested_unit_rows() {
    let (_dir, root) = one_dictionary(json!([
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
    let session = analyzed(&root, CompoundLemma);
    let stages = Stages::capture(Some("recovery-duplicate"), &session, &tap("国際連合", 0));
    let rows = [("test", 1, 1), ("test", 1, 2)];
    assert_eq!(stages.rows(&stages.direct.hits), rows);
    // Approved v1->v2 change: recovered 国際 (0..12) and nested unit 国際 (0..6) share one word with both spans.
    let [word] = stages.words.words.as_slice() else {
        panic!("expected one consolidated word");
    };
    assert_eq!(word.term, "国際");
    assert_eq!(word.span, span((0, 12), (0, 4)));
    assert_eq!(stages.words.decision.highlight, Some(word.span));
    assert_eq!(word.sections[0].articles.len(), 2);
    assert_ne!(
        word.sections[0].articles[0].entry,
        word.sections[0].articles[1].entry
    );
    let tags: Vec<_> = word.term_tags.iter().map(|tag| tag.name.as_str()).collect();
    assert_eq!(tags, ["名詞"]);

    let native_words = Engine::open(&root)
        .unwrap()
        .with_context_analyzer(Arc::new(CompoundLemma))
        .session()
        .unwrap()
        .at_utf8("国際連合", 0)
        .load()
        .unwrap();
    let [native_word] = native_words.words() else {
        panic!("the recovered word and nested unit must share one word")
    };
    assert_eq!(native_word.word().span().range(), 0..12);
    assert_eq!(native_word.sections()[0].articles().len(), 2);
    assert!(
        native_word
            .word()
            .entries()
            .iter()
            .all(|row| row.evidence().len() == 2)
    );
    assert_eq!(native_word.term_tags()[0].name, "名詞");
}

#[derive(Debug)]
struct CatLemma;

impl ContextAnalyzer for CatLemma {
    fn analyze(&self, text: &str) -> Result<Vec<AnalyzedToken>, Error> {
        assert_eq!(text, "甲乙丙");
        Ok(vec![
            AnalyzedToken::new(text, Utf8Span::new(text, 0..9)?)
                .with_lemma("猫")
                .with_normalized("猫")
                .with_reading("ネコ")
                .with_pos(
                    ["名詞", "*", "*", "*", "*", "*"]
                        .map(str::to_owned)
                        .to_vec(),
                ),
        ])
    }
}

#[test]
fn recovery_reports_the_lemma_hit_limit() {
    let rows = (1..=65)
        .map(|id| json!(["猫", "ねこ", null, "", 0, [format!("sense {id}")], id, ""]))
        .collect();
    let (_dir, root) = one_dictionary(Value::Array(rows));
    let engine = Engine::open(&root)
        .unwrap()
        .with_context_analyzer(Arc::new(CatLemma));
    let raw = engine.session().unwrap().lookup_headword("猫", 64).unwrap();
    assert!(raw.truncated);
    let native_session = engine.session().unwrap();
    let native = native_session.at_utf8("甲乙丙", 0).resolve().unwrap();
    assert!(native.limits_reached().contains(&LimitReason::LemmaHits));
    let session = HostEngine::from(engine).session().unwrap();
    let stages = Stages::capture(Some("recovery-limit"), &session, &tap("甲乙丙", 0));
    assert!(stages.direct.hits.is_empty());
    let [word] = stages.words.words.as_slice() else {
        panic!("expected the recovered lemma word");
    };
    assert_eq!(word.term, "猫");
    assert_eq!(word.span, span((0, 9), (0, 3)));
    assert_eq!(stages.words.decision.highlight, Some(word.span));
    assert_eq!(
        stages.rows(&word.hits),
        (1..=64).map(|row| ("test", 1, row)).collect::<Vec<_>>()
    );
    let [section] = word.sections.as_slice() else {
        panic!("expected the only dictionary");
    };
    assert_eq!(section.articles.len(), 64);
    for (article, row) in section.articles.iter().zip(1..=64) {
        assert_eq!((article.source.bank, article.source.row), (1, row));
        assert_eq!(
            article.glossary,
            [GlossaryItem::Text {
                text: format!("sense {row}")
            }]
        );
    }
    // Approved v1->v2 change: recovery truncation is explicitly reported instead of omitted.
    assert_eq!(stages.words.decision.limits_reached, vec!["LemmaHits"]);
}

#[test]
fn cancel_of_completed_request_never_spills_into_a_second_session() {
    let (_dir, root) = one_dictionary(json!([["猫", "ねこ", null, "", 0, ["cat"], 1, ""]]));
    let engine = HostEngine::from(Engine::open(&root).unwrap());
    let (a, b) = (engine.session().unwrap(), engine.session().unwrap());
    let request = tap("猫", 0);
    let before = Stages::capture(Some("cancel-before"), &a, &request);

    let first_token = CancellationToken::default();
    let _ = a.lookup_words(&request, &first_token).unwrap();
    first_token.cancel();
    // Approved v1->v2 change: a late cancel on a completed token never affects another session reusing request_id.
    let fresh_token = CancellationToken::default();
    assert_eq!(
        b.lookup_words(&request, &fresh_token).unwrap(),
        before.words
    );
    assert_eq!(before.words.decision.highlight, Some(span((0, 3), (0, 1))));
}

#[test]
fn missing_and_failing_analyzers_select_the_same_fallback_order_while_preserving_status() {
    let (_dir, root) = one_dictionary(json!([
        ["日本語", "にほんご", null, "", 0, ["Japanese"], 1, ""],
        ["本語", "ほんご", null, "", 0, ["fragment"], 2, ""],
    ]));
    let missing = HostEngine::from(Engine::open(&root).unwrap())
        .session()
        .unwrap();
    let failing = analyzed(&root, FailingAnalyzer(Arc::default()));
    let request = tap("日本語", 3);
    let missing = Stages::capture(Some("missing-analyzer"), &missing, &request);
    // Failing analyzer now falls back to Disabled selection order instead of v1's contextual-without-token order.
    let failing = Stages::capture(None, &failing, &request);
    assert_eq!(missing.words.words[0].term, "本語");
    assert_eq!(missing.rows(&missing.words.words[0].hits), [("test", 1, 2)]);
    assert_eq!(missing.words.decision.highlight, Some(span((3, 9), (1, 3))));
    assert_eq!(missing.words.decision.context_status, "Unavailable");

    assert_eq!(failing.words.words[0].term, "本語");
    assert_eq!(failing.words.decision.highlight, Some(span((3, 9), (1, 3))));
    assert_eq!(failing.words.decision.context_status, "Failed");

    let native = Engine::open(&root)
        .unwrap()
        .with_context_analyzer(Arc::new(FailingAnalyzer(Arc::default())))
        .session()
        .unwrap();
    let result = native.at_utf8("日本語", 3).resolve().unwrap();
    assert_eq!(result.context_status(), ContextStatus::Failed);
    assert_eq!(result.first().unwrap().term(), "本語");
    let alternative = result
        .words()
        .iter()
        .find(|w| w.term() == "日本語")
        .unwrap();
    let subset = result.load_selected(&[alternative.id()]).unwrap();
    assert_eq!(subset.first().unwrap().word().span().range(), 0..9);
    assert_eq!(subset.highlight().unwrap().range(), 3..9);
}

#[test]
fn installing_frequency_metadata_keeps_existing_session_pinned() {
    let (dir, root) = one_dictionary(json!([["猫", "ねこ", null, "", 0, ["cat"], 1, ""]]));
    let engine = HostEngine::from(Engine::open(&root).unwrap());
    let original = engine.session().unwrap();
    let request = tap("猫", 0);
    let before = Stages::capture(Some("metadata-pinned"), &original, &request);
    let archive = dir.path().join("frequency.zip");
    common::term_meta_zip(&archive, "frequency", json!([["猫", "freq", 42]]));
    HostCatalog::open(&root)
        .unwrap()
        .import(
            std::fs::File::open(archive).unwrap(),
            &tachibana::contract::ImportRequest::default(),
            &ImportJob::new(),
            |_| {},
        )
        .unwrap();
    let fresh = engine.session().unwrap();
    let reopened = Stages::capture(Some("metadata-reopened"), &fresh, &request);
    assert_eq!(
        before.words,
        original
            .lookup_words(&request, &CancellationToken::default())
            .unwrap()
    );
    assert_eq!(before.dictionaries, original.dictionaries());
    assert_eq!(
        before.words.words[0].hits[0].hit.entry,
        reopened.words.words[0].hits[0].hit.entry
    );
    assert!(before.words.words[0].meta.frequencies.is_empty());
    let [frequency] = reopened.words.words[0].meta.frequencies.as_slice() else {
        panic!("expected the new frequency");
    };
    assert_eq!(frequency.value, Some(42));
    let native = Engine::open(&root)
        .unwrap()
        .session()
        .unwrap()
        .at_utf8("猫", 0)
        .load()
        .unwrap();
    let [badge] = native.first().unwrap().meta().frequencies.as_slice() else {
        panic!("expected one frequency")
    };
    assert_eq!(badge.value.value, frequency.value);
    assert_eq!(
        badge.source.snapshot_id.as_str(),
        frequency.source.snapshot_id
    );
    assert_eq!(
        frequency.source.snapshot_id,
        reopened.dictionaries[1].snapshot_id
    );
    assert_eq!(
        frequency.source.dictionary_id,
        reopened.dictionaries[1].dictionary_id
    );
}

#[test]
fn canonical_records_keep_archive_rows_and_validate_references() {
    let (_dir, root) = one_dictionary(json!([["猫", "ねこ", null, "", 0, ["cat"], 1, ""]]));
    let session = HostEngine::from(Engine::open(&root).unwrap())
        .session()
        .unwrap();
    let dictionaries = session.dictionaries();
    let snapshot = &dictionaries[0].snapshot_id;
    let record = |request, entry, linked, row| {
        json!({
            "request_id": request,
            "link": {"source": {"snapshot_id": snapshot, "entry_id": linked}},
            "hit": {"entry": {"snapshot_id": snapshot, "entry_id": entry}, "source": {"bank": 1, "row": row}}
        })
    };
    let canonical = |response| canonicalize(response, &dictionaries);
    let baseline = canonical(record(1, 2, 2, 7)).unwrap();
    assert_eq!(baseline, canonical(record(9, 3, 3, 7)).unwrap());
    assert_eq!(
        baseline["link"]["source"]["entry_id"],
        json!({"bank": 1, "row": 7})
    );
    assert_ne!(baseline, canonical(record(1, 2, 2, 8)).unwrap());
    assert!(canonical(record(1, 2, 3, 7)).is_err());
    assert!(canonical(json!([record(1, 2, 2, 7), record(1, 2, 2, 8)])).is_err());
    assert!(canonical(json!({"snapshot_id": "foreign"})).is_err());
}

#[test]
fn v2_selected_and_eager_words_share_native_order_and_dual_spans() {
    let (_dir, root) = one_dictionary(json!([
        ["生", "なま", null, "", 0, ["raw"], 1, ""],
        ["生", "せい", null, "", 0, ["life"], 2, ""]
    ]));
    let host = HostEngine::from(Engine::open(&root).unwrap());
    let session = host.session().unwrap();
    let other = host.session().unwrap();
    let cancel = Default::default();
    let req = ResolveRequest::new(7, "🍡生", 2, CoordinateUnit::Utf16CodeUnits);
    let result = session.resolve(&req, &cancel).unwrap();
    assert_eq!(result.words.len(), 2);
    assert_eq!(result.decision.resolved_position.utf8, 4);
    assert_eq!(result.decision.highlight.unwrap().utf16, Span::new(2, 3));
    let eager = session.lookup_words(&req, &cancel).unwrap();
    assert_eq!(result.decision, eager.decision);
    let ids: Vec<_> = result.words.iter().map(|w| w.id.clone()).collect();
    let mut load = LoadSelectedRequest::new(
        8,
        result.resolution_id.clone(),
        vec![ids[1].clone(), ids[1].clone()],
    );
    let subset = session.load_selected(&load, &cancel).unwrap();
    assert_eq!(subset.words.len(), 1);
    assert_eq!(subset.words[0].details, eager.words[1]);
    assert_eq!(subset.words[0].id, ids[1]);
    assert_eq!(subset.decision, eager.decision);
    load.word_ids.push(ids[0].clone());
    let all = session.load_selected(&load, &cancel).unwrap();
    assert!(all.words.iter().map(|x| &x.details).eq(eager.words.iter()));
    assert!(
        result
            .words
            .iter()
            .map(|x| (&x.term, &x.reading, x.span, &x.hits))
            .eq(eager
                .words
                .iter()
                .map(|w| (&w.term, &w.reading, w.span, &w.hits)))
    );
    assert_eq!(
        other.load_selected(&load, &cancel).unwrap_err().code,
        ContractErrorCode::ForeignResolution
    );
    assert_eq!(
        other
            .release_resolution(&load.resolution_id)
            .unwrap_err()
            .code,
        ContractErrorCode::ForeignResolution
    );
    load.word_ids.clear();
    assert!(
        session
            .load_selected(&load, &cancel)
            .unwrap()
            .words
            .is_empty()
    );
    let newer = session.resolve(&req, &cancel).unwrap();
    load.word_ids.push(newer.words[0].id.clone());
    assert_eq!(
        session.load_selected(&load, &cancel).unwrap_err().code,
        ContractErrorCode::InvalidWordId
    );
    for _ in 0..2 {
        session.release_resolution(&load.resolution_id).unwrap();
    }
    assert_eq!(
        session.load_selected(&load, &cancel).unwrap_err().code,
        ContractErrorCode::StaleResolution
    );
    assert!(session.lookup_words(&req, &cancel).is_ok());
}

#[test]
fn v2_token_only_and_ruby_projections_keep_the_original_highlight() {
    let (_dir, root) = one_dictionary(json!([
        ["生", "なま", null, "", 0, ["raw"], 1, ""],
        ["生", "せい", null, "", 0, ["life"], 2, ""]
    ]));
    let session = analyzed(&root, Compound);
    let cancel = Default::default();
    let req = ResolveRequest::new(1, "国際連合", 3, CoordinateUnit::Utf8Bytes);
    let token = session.lookup_words(&req, &cancel).unwrap();
    assert_eq!(token.decision.outcome, "TokenOnly");
    assert_eq!(
        token.decision.highlight,
        token.decision.token.map(|t| t.span)
    );
    assert!(token.words.is_empty());

    let engine = Engine::open(&root).unwrap();
    let native = engine.session().unwrap();
    let host = HostEngine::from(engine).session().unwrap();
    let mut req = ResolveRequest::new(2, "🍡生", 2, CoordinateUnit::Utf16CodeUnits);
    req.ruby = vec![Ruby {
        base: Span::new(2, 3),
        reading: "せい".into(),
    }];
    req.max_words = Some(1);
    let wire = host.lookup_words(&req, &cancel).unwrap();
    let ruby = tachibana::Ruby::new(Utf8Span::new(&req.text, 4..7).unwrap(), "せい");
    let local = native
        .at_utf8(&req.text, 4)
        .ruby(&[ruby])
        .max_words(1)
        .load()
        .unwrap();
    assert_eq!(wire.words.len(), 1);
    assert_eq!(wire.words[0].reading, "せい");
    assert_eq!(
        wire.words[0].reading,
        local.first().unwrap().word().reading()
    );
    assert_eq!(wire.decision.limits_reached, ["MaxWords"]);
    let section = &wire.words[0].sections[0];
    assert_eq!(
        section.articles[0].entry,
        tachibana::contract::EntryRef::from(
            local.first().unwrap().sections()[0].articles()[0].entry()
        )
    );
    req.ruby[0].base = Span::new(1, 3);
    assert_eq!(
        host.resolve(&req, &cancel).unwrap_err().code,
        ContractErrorCode::InvalidSpan
    );
}

#[test]
fn te_auxiliary_preference_preserves_sections_and_matches_selective_loading() {
    let (_dir, root) = store(&[
        (
            "first",
            json!([["みる", "みる", "", "v1", 0, ["see"], 1, ""]]),
            json!([]),
        ),
        (
            "second",
            json!([
                ["みる", "みる", "", "v1", 0, ["see"], 1, ""],
                ["みる", "みる", "aux-v", "v1", 0, ["try"], 2, ""],
            ]),
            json!([["aux-v", "partOfSpeech", 0, "", 0]]),
        ),
    ]);
    let session = analyzed(&root, Fixed);
    let stages = Stages::capture(None, &session, &tap("やってみてーな", 9));
    let sections = &stages.words.words[0].sections;
    assert_eq!(sections.len(), 2);
    assert_eq!(sections[0].title, "first");
    assert_eq!(sections[1].title, "second");
    assert_eq!(sections[1].articles[0].source.row, 2);
    assert_eq!(sections[1].articles[1].source.row, 1);
}
