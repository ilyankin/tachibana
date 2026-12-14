//! Reader cards: the tags of the dictionaries as Yomitan shows them, the hit limit shared by the dictionaries of
//! one word, and what the analyzer adds: its tags on the cards of the word and its word under the tap.

use crate::common;

use serde_json::{Value, json};
use std::{path::Path, sync::Arc};
use tachibana::{
    AnalysisMode, AnalyzedToken, AnalyzedUnit, ContextAnalysis, ContextAnalyzer, Engine, Error,
    JapaneseLookupOptions, Utf8Span,
    contract::{
        AnalyzeTextRequest, ContractErrorCode, CoordinateUnit, HostEngine, HostInstaller,
        HostSession, ImportJob, JapaneseLookupAtRequest, MAX_LOOKUP_TEXT_BYTES, ReaderCard,
        ReaderCardsResponse, ReaderLookupOptions, ReaderLookupProfile, ReaderLookupRequest, Ruby,
        Span, Tag,
    },
};

/// The readings of the tokens `analyze_text` returns for `text`, in order.
fn readings(session: &HostSession, text: &str) -> Vec<String> {
    session
        .analyze_text(&AnalyzeTextRequest::new(1, text.to_owned()))
        .unwrap()
        .tokens
        .into_iter()
        .map(|token| token.reading)
        .collect()
}

/// Installs one dictionary per `(title, term rows, tag bank)`, in this order.
pub(super) fn install(root: &Path, dictionaries: &[(&str, Value, Value)]) {
    let installer = HostInstaller::open(root).unwrap();
    for (title, rows, tags) in dictionaries {
        let zip = root.with_file_name(format!("{title}.zip"));
        common::write_zip(
            &zip,
            common::index(title),
            &[
                ("term_bank_1.json", serde_json::to_vec(rows).unwrap()),
                ("tag_bank_1.json", serde_json::to_vec(tags).unwrap()),
            ],
        );
        installer
            .import(
                std::fs::File::open(&zip).unwrap(),
                &tachibana::contract::ImportRequest::default(),
                &ImportJob::new(),
                |_| {},
            )
            .unwrap();
    }
}

pub(super) fn tap(text: &str, position: u32) -> ReaderLookupRequest {
    ReaderLookupRequest::new(1, text, position, CoordinateUnit::Utf8Bytes)
}

/// Tokens as `(surface, lemma, normalized, reading, first level of the part of speech)`.
#[derive(Debug)]
struct Tokens(
    Vec<(
        &'static str,
        &'static str,
        &'static str,
        &'static str,
        &'static str,
    )>,
);

impl ContextAnalyzer for Tokens {
    fn analyze(&self, text: &str) -> Result<Vec<AnalyzedToken>, Error> {
        let mut start = 0;
        let mut tokens = Vec::new();
        for &(surface, lemma, normalized, reading, pos) in &self.0 {
            tokens.push(
                AnalyzedToken::new(surface, Utf8Span::new(text, start..start + surface.len())?)
                    .with_lemma(lemma)
                    .with_normalized(normalized)
                    .with_pos([pos, "*", "*", "*", "*", "*"].map(str::to_owned).to_vec())
                    .with_reading(reading),
            );
            start += surface.len();
        }
        assert_eq!(start, text.len(), "the tokens must cover the text");
        Ok(tokens)
    }
}

fn analyzed(root: &Path, tokens: Tokens) -> HostSession {
    let engine = Engine::open(root)
        .unwrap()
        .with_context_analyzer(Arc::new(tokens));
    HostEngine::from(engine).session().unwrap()
}

fn tags(card: &ReaderCard) -> Vec<(&str, &str, i64, i64)> {
    card.term_tags
        .iter()
        .map(|tag| {
            (
                tag.name.as_str(),
                tag.category.as_str(),
                tag.order,
                tag.score,
            )
        })
        .collect()
}

fn terms(response: &ReaderCardsResponse) -> Vec<(&str, &str)> {
    response
        .cards
        .iter()
        .map(|card| (card.word.term.as_str(), card.word.reading.as_str()))
        .collect()
}

#[test]
fn variation_selectors_stay_in_reader_highlights_in_both_coordinate_units() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    install(
        &root,
        &[(
            "A",
            json!([
                ["食", "しょく", null, "", 0, ["food"], 1, ""],
                ["食べる", "たべる", null, "v1", 0, ["eat"], 2, ""],
            ]),
            json!([]),
        )],
    );
    let session = HostEngine::open(&root, &tachibana::contract::HostEngineOptions::default())
        .unwrap()
        .session()
        .unwrap();
    for selector in ['\u{fe00}', '\u{fe0f}', '\u{e0100}', '\u{e01ef}'] {
        let surface = format!("食{selector}べる");
        let text = format!("🍡{surface}。");
        for (relative, _) in surface.char_indices() {
            let byte = 4 + relative;
            for (unit, position) in [
                (CoordinateUnit::Utf8Bytes, byte),
                (
                    CoordinateUnit::Utf16CodeUnits,
                    text[..byte].encode_utf16().count(),
                ),
            ] {
                let request =
                    ReaderLookupRequest::new(11, text.clone(), position.try_into().unwrap(), unit);
                let response = session.lookup_reader_cards(&request).unwrap();
                let word = &response.cards[0].word;
                assert_eq!(word.term, "食べる", "{selector:?}, {unit:?}, {position}");
                assert_eq!(
                    word.span.utf8,
                    Span::new(4, (4 + surface.len()).try_into().unwrap())
                );
                assert_eq!(
                    word.span.utf16,
                    Span::new(2, (2 + surface.encode_utf16().count()).try_into().unwrap())
                );
                assert_eq!(response.highlight, Some(word.span));
            }
        }
    }
}

#[test]
fn empty_ruby_bases_are_ignored_without_stalling_the_reader() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    install(
        &root,
        &[(
            "A",
            json!([["猫", "ねこ", null, "", 0, ["cat"], 1, ""]]),
            json!([]),
        )],
    );
    let session = HostEngine::open(&root, &tachibana::contract::HostEngineOptions::default())
        .unwrap()
        .session()
        .unwrap();
    let (send, receive) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for (unit, cat_start, cat_end, end) in [
            (CoordinateUnit::Utf8Bytes, 4, 7, 13),
            (CoordinateUnit::Utf16CodeUnits, 2, 3, 5),
        ] {
            let mut request =
                ReaderLookupRequest::new(10, "🍡猫です", cat_start, unit).with_ruby(vec![Ruby {
                    base: Span::new(cat_start, cat_end),
                    reading: "ねこ".into(),
                }]);
            let expected = session.lookup_reader_cards(&request).unwrap();
            // An empty base before a later nonempty base used to keep `at` fixed forever.
            for at in [0, cat_start, cat_end, end] {
                request.ruby.insert(
                    0,
                    Ruby {
                        base: Span::new(at, at),
                        reading: "ignored".into(),
                    },
                );
            }
            assert_eq!(session.lookup_reader_cards(&request).unwrap(), expected);
            request.ruby.retain(|ruby| ruby.base.is_empty());
            let empty_only = session.lookup_reader_cards(&request).unwrap();
            request.ruby.clear();
            assert_eq!(empty_only, session.lookup_reader_cards(&request).unwrap());
        }
        send.send(()).unwrap();
    });
    receive
        .recv_timeout(std::time::Duration::from_secs(5))
        .expect("reader lookup with empty ruby bases must finish");
}

#[derive(Debug)]
pub(super) struct FailingAnalyzer(pub(super) Arc<std::sync::atomic::AtomicUsize>);

impl ContextAnalyzer for FailingAnalyzer {
    fn analyze(&self, _: &str) -> Result<Vec<AnalyzedToken>, Error> {
        self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Err(Error::ContextAnalysis(
            std::io::Error::other("analysis failed").into(),
        ))
    }
}

#[test]
fn sentence_analysis_failure_preserves_dictionary_cards_in_every_profile() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    install(
        &root,
        &[(
            "A",
            json!([["猫", "ねこ", null, "", 0, ["cat"], 1, ""]]),
            json!([]),
        )],
    );
    let plain = HostEngine::open(&root, &tachibana::contract::HostEngineOptions::default())
        .unwrap()
        .session()
        .unwrap();
    let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let engine = Engine::open(&root)
        .unwrap()
        .with_context_analyzer(Arc::new(FailingAnalyzer(calls.clone())));
    let failing = HostEngine::from(engine).session().unwrap();
    let request = tap("猫です", 0);
    for profile in [
        ReaderLookupProfile::Extended,
        ReaderLookupProfile::Recall,
        ReaderLookupProfile::Automatic,
        ReaderLookupProfile::Contextual,
    ] {
        let config = {
            let mut config = ReaderLookupOptions::default();
            config.profile = profile;
            config
        };
        let expected = plain
            .lookup_reader_cards(&request.clone().with_options({
                let mut config = ReaderLookupOptions::default();
                config.profile = if profile == ReaderLookupProfile::Contextual {
                    ReaderLookupProfile::Extended
                } else {
                    profile
                };
                config
            }))
            .unwrap();
        assert!(!expected.cards.is_empty());
        assert_eq!(
            failing
                .lookup_reader_cards(&request.clone().with_options(config.clone()))
                .unwrap(),
            expected
        );
    }
    // `Extended` and `Recall` keep the dictionaries' cards and never call the analyzer; the other two ask once each,
    // and a failure is not cached.
    assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 2);
}

/// Counts the analyses and returns one token for the whole text.
#[derive(Debug)]
struct CountingAnalyzer(Arc<std::sync::atomic::AtomicUsize>);

impl ContextAnalyzer for CountingAnalyzer {
    fn analyze(&self, text: &str) -> Result<Vec<AnalyzedToken>, Error> {
        self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Ok(vec![
            AnalyzedToken::new(text, Utf8Span::new(text, 0..text.len())?).with_pos(
                ["名詞", "*", "*", "*", "*", "*"]
                    .map(str::to_owned)
                    .to_vec(),
            ),
        ])
    }
}

#[test]
fn analyze_text_is_empty_without_an_analyzer_and_an_error_when_the_analyzer_fails() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    install(
        &root,
        &[(
            "A",
            json!([["猫", "ねこ", null, "", 0, ["cat"], 1, ""]]),
            json!([]),
        )],
    );
    let request = AnalyzeTextRequest::new(9, "猫です".to_owned());
    let plain = HostEngine::open(&root, &tachibana::contract::HostEngineOptions::default())
        .unwrap()
        .session()
        .unwrap();
    assert!(plain.analyze_text(&request).unwrap().tokens.is_empty());
    let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let failing = HostEngine::from(
        Engine::open(&root)
            .unwrap()
            .with_context_analyzer(Arc::new(FailingAnalyzer(calls))),
    )
    .session()
    .unwrap();
    let error = failing.analyze_text(&request).unwrap_err();
    assert_eq!(error.code, ContractErrorCode::ContextAnalysis);
    assert_eq!(error.request_id, Some(9));
    let long = AnalyzeTextRequest::new(9, "あ".repeat(MAX_LOOKUP_TEXT_BYTES as usize / 3 + 1));
    assert_eq!(
        plain.analyze_text(&long).unwrap_err().code,
        ContractErrorCode::LimitExceeded
    );
}

#[test]
fn a_tap_and_the_tokens_of_the_same_text_analyze_it_once() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    install(
        &root,
        &[(
            "A",
            json!([["猫", "ねこ", null, "", 0, ["cat"], 1, ""]]),
            json!([]),
        )],
    );
    let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let session = HostEngine::from(
        Engine::open(&root)
            .unwrap()
            .with_context_analyzer(Arc::new(CountingAnalyzer(calls.clone()))),
    )
    .session()
    .unwrap();
    let contextual = {
        let mut config = ReaderLookupOptions::default();
        config.profile = ReaderLookupProfile::Contextual;
        config
    };
    let tapped = session
        .lookup_reader_cards(&tap("猫", 0).clone().with_options(contextual.clone()))
        .unwrap();
    assert!(tapped.token.is_some());
    let tokens = session
        .analyze_text(&AnalyzeTextRequest::new(2, "猫".to_owned()))
        .unwrap()
        .tokens;
    assert_eq!(tokens.len(), 1);
    assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 1);
}

#[test]
fn analyze_text_gives_sentence_readings_whatever_the_profile_and_missing_readings_stay_empty() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    install(
        &root,
        &[(
            "A",
            json!([["猫", "ねこ", null, "", 0, ["cat"], 1, ""]]),
            json!([]),
        )],
    );
    let session = analyzed(
        &root,
        Tokens(vec![
            ("猫", "猫", "猫", "", "名詞"),
            ("です", "です", "です", "デス", "助動詞"),
        ]),
    );
    for profile in [
        ReaderLookupProfile::Extended,
        ReaderLookupProfile::Recall,
        ReaderLookupProfile::Contextual,
    ] {
        let response = session
            .lookup_reader_cards(&tap("猫です", 0).clone().with_options({
                let mut config = ReaderLookupOptions::default();
                config.profile = profile;
                config
            }))
            .unwrap();
        assert_eq!(
            response.token.as_ref().map(|token| token.reading.as_str()),
            (profile == ReaderLookupProfile::Contextual).then_some("")
        );
        assert_eq!(terms(&response), [("猫", "ねこ")]);
    }
    // The tokens are a call of their own, whatever profile the taps use.
    assert_eq!(readings(&session, "猫です"), ["", "です"]);
}

#[test]
fn tags_keep_their_names_and_take_everything_else_from_the_bank() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    install(
        &root,
        &[
            (
                "A",
                json!([["猫", "ねこ", null, "", 0, ["cat"], 1, "ichi P zzz"]]),
                json!([
                    ["P", "popular", -10, "popular term", 10],
                    ["ichi", "frequent", -5, "", 0]
                ]),
            ),
            (
                "B",
                json!([["猫", "ねこ", null, "", 0, ["кошка"], 1, "P"]]),
                json!([["P", "popular", -3, "", 8]]),
            ),
        ],
    );
    let response = HostEngine::open(&root, &tachibana::contract::HostEngineOptions::default())
        .unwrap()
        .session()
        .unwrap()
        .lookup_reader_cards(&tap("猫", 0))
        .unwrap();
    // P is one tag with the lowest order and the highest score of the two banks; a name no bank has stays as it is.
    assert_eq!(
        tags(&response.cards[0]),
        [
            ("P", "popular", -10, 10),
            ("ichi", "frequent", -5, 0),
            ("zzz", "", 0, 0)
        ]
    );
    assert_eq!(response.cards[0].term_tags[0].notes, "popular term");
}

#[test]
fn a_section_defines_each_definition_tag_of_its_articles_once_from_its_own_bank() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    install(
        &root,
        &[
            (
                "A",
                json!([
                    ["猫", "ねこ", "n uk", "", 0, ["cat"], 1, ""],
                    ["猫", "ねこ", "n zzz", "", 0, ["feline"], 2, ""]
                ]),
                json!([
                    ["n", "partOfSpeech", 0, "noun", 0],
                    ["uk", "", 1, "usually kana", 0]
                ]),
            ),
            (
                "B",
                json!([["猫", "ねこ", "n", "", 0, ["кошка"], 1, ""]]),
                json!([["n", "partOfSpeech", 0, "существительное", 0]]),
            ),
        ],
    );
    let response = HostEngine::open(&root, &tachibana::contract::HostEngineOptions::default())
        .unwrap()
        .session()
        .unwrap()
        .lookup_reader_cards(&tap("猫", 0))
        .unwrap();
    let sections = &response.cards[0].sections;
    assert_eq!(sections.len(), 2);
    // Each name once, in the order of first use; a name the bank lacks keeps empty fields; the bank of the section
    // gives the notes, not the bank of another dictionary.
    let defined = |section: &tachibana::contract::ReaderSection| -> Vec<(String, String)> {
        section
            .tags
            .iter()
            .map(|tag| (tag.name.clone(), tag.notes.clone()))
            .collect()
    };
    assert_eq!(
        defined(&sections[0]),
        [
            ("n".to_owned(), "noun".to_owned()),
            ("uk".to_owned(), "usually kana".to_owned()),
            ("zzz".to_owned(), String::new())
        ]
    );
    assert_eq!(
        defined(&sections[1]),
        [("n".to_owned(), "существительное".to_owned())]
    );
}

#[test]
fn a_word_keeps_the_entries_of_every_dictionary_when_the_hit_limit_is_spent() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    install(
        &root,
        &[
            (
                "A",
                json!([
                    ["橋", "はし", null, "", 10, ["мост"], 1, ""],
                    ["箸", "はし", null, "", 0, ["палочки"], 2, ""]
                ]),
                json!([]),
            ),
            (
                "B",
                json!([["橋", "はし", null, "", 0, ["bridge"], 1, ""]]),
                json!([]),
            ),
        ],
    );
    let config = {
        let mut config = ReaderLookupOptions::default();
        config.limit = 2;
        config
    };
    let response = HostEngine::open(&root, &tachibana::contract::HostEngineOptions::default())
        .unwrap()
        .session()
        .unwrap()
        .lookup_reader_cards(&tap("はし", 0).clone().with_options(config.clone()))
        .unwrap();
    // The limit chose the bridge and the chopsticks of A; the bridge of B joins the bridge it belongs to.
    assert_eq!(terms(&response), [("橋", "はし"), ("箸", "はし")]);
    // The bridge of B fits the budget of its word, so nothing was left out of it.
    assert!(
        !response
            .limits_reached
            .contains(&tachibana::JapaneseLookupLimit::WordHits)
    );
    let titles: Vec<&str> = response.cards[0]
        .sections
        .iter()
        .map(|section| section.title.as_str())
        .collect();
    assert_eq!(titles, ["A", "B"]);
}

fn token_tags(tags: &[Tag]) -> Vec<(&str, &str, i64)> {
    tags.iter()
        .map(|tag| (tag.name.as_str(), tag.category.as_str(), tag.order))
        .collect()
}

#[test]
fn a_token_no_dictionary_has_gets_no_card_but_the_word_of_the_analyzer() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    install(
        &root,
        &[(
            "A",
            json!([["猫", "ねこ", null, "", 0, ["cat"], 1, ""]]),
            json!([]),
        )],
    );
    let session = analyzed(
        &root,
        Tokens(vec![
            ("犬", "犬", "犬", "イヌ", "名詞"),
            ("が", "が", "が", "ガ", "助詞"),
        ]),
    );
    let response = session.lookup_reader_cards(&tap("犬が", 0)).unwrap();
    assert!(response.cards.is_empty());
    let token = response.token.unwrap();
    assert_eq!(token.lemma, "犬");
    assert!(!token.oov);
    assert_eq!(token.span.utf8.end, 3);
    assert_eq!(token_tags(&token.tags), [("名詞", "partOfSpeech", 0)]);
    // With no card, the word of the analyzer is what to highlight.
    assert_eq!(response.highlight, Some(token.span));
}

#[test]
fn without_an_analyzer_the_response_has_no_token_and_the_cards_have_the_tags_of_the_dictionary() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    install(
        &root,
        &[(
            "A",
            json!([["猫", "ねこ", null, "", 0, ["cat"], 1, "P"]]),
            json!([]),
        )],
    );
    let response = HostEngine::open(&root, &tachibana::contract::HostEngineOptions::default())
        .unwrap()
        .session()
        .unwrap()
        .lookup_reader_cards(&tap("猫です", 0))
        .unwrap();
    assert_eq!(response.token, None);
    assert_eq!(terms(&response), [("猫", "ねこ")]);
    assert_eq!(tags(&response.cards[0]), [("P", "", 0, 0)]);
}

/// 買わ of 買わなかった: a verb in the imperfective form, with 買う in the dictionary.
#[derive(Debug)]
struct Negative;

impl ContextAnalyzer for Negative {
    fn analyze(&self, text: &str) -> Result<Vec<AnalyzedToken>, Error> {
        Ok(vec![
            AnalyzedToken::new("買わ", Utf8Span::new(text, 0..6)?)
                .with_lemma("買う")
                .with_normalized("買う")
                .with_pos(
                    ["動詞", "一般", "*", "*", "五段-ワア行", "未然形-一般"]
                        .map(str::to_owned)
                        .to_vec(),
                )
                .with_reading("カワ"),
        ])
    }
}

#[test]
fn the_categories_the_dictionary_fills_stay_its_own_and_the_form_is_left_to_the_chain_of_forms() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    install(
        &root,
        &[(
            "A",
            json!([["買う", "かう", null, "v5", 0, ["buy"], 1, "v5 P"]]),
            json!([["v5", "partOfSpeech", -3, "godan verb", 0]]),
        )],
    );
    let engine = Engine::open(&root)
        .unwrap()
        .with_context_analyzer(Arc::new(Negative));
    let response = HostEngine::from(engine)
        .session()
        .unwrap()
        .lookup_reader_cards(&tap("買わなかった", 0))
        .unwrap();
    assert_eq!(terms(&response), [("買う", "かう")]);
    // The dictionary has a part of speech (v5), so 動詞 and 五段 do not join it, and the form 未然形 is the business of
    // the hit's chain of forms.
    assert_eq!(
        tags(&response.cards[0]),
        [("v5", "partOfSpeech", -3, 0), ("P", "", 0, 0)]
    );
    assert!(!response.cards[0].word.hits[0].transformations.is_empty());
    // The token has them all.
    let token = response.token.unwrap();
    assert_eq!(token.lemma, "買う");
    assert_eq!(
        token_tags(&token.tags),
        [
            ("動詞", "partOfSpeech", 0),
            ("五段", "partOfSpeech", 1),
            ("未然形", "rule", 2)
        ]
    );
}

#[test]
fn homophones_of_the_normalized_form_do_not_hide_its_headword() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    // Seventy entries of A have the reading 猫, more than the lookup of the normalized form reads; the headword 猫
    // is in B.
    let flood: Vec<Value> = (0..70)
        .map(|index| {
            json!([
                format!("家{index}"),
                "猫",
                null,
                "",
                0,
                ["house"],
                index + 1,
                ""
            ])
        })
        .collect();
    install(
        &root,
        &[
            ("A", Value::Array(flood), json!([])),
            (
                "B",
                json!([["猫", "ねこ", null, "", 0, ["cat"], 1, ""]]),
                json!([]),
            ),
        ],
    );
    let session = analyzed(
        &root,
        Tokens(vec![("ニャンコ", "ニャンコ", "猫", "ネコ", "名詞")]),
    );
    let response = session.lookup_reader_cards(&tap("ニャンコ", 0)).unwrap();
    assert_eq!(terms(&response), [("猫", "ねこ")]);
}

#[test]
fn the_extended_and_recall_profiles_keep_the_cards_of_the_dictionaries_and_give_no_token() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    install(
        &root,
        &[(
            "A",
            json!([["子", "こ", null, "", 0, ["child"], 1, ""]]),
            json!([]),
        )],
    );
    let session = analyzed(
        &root,
        Tokens(vec![
            ("これ", "これ", "これ", "コレ", "代名詞"),
            ("は", "は", "は", "ワ", "助詞"),
        ]),
    );
    // The default profile drops 子, the first character of これ, and has the token (see the test above).
    for profile in [ReaderLookupProfile::Extended, ReaderLookupProfile::Recall] {
        let config = {
            let mut config = ReaderLookupOptions::default();
            config.profile = profile;
            config
        };
        let response = session
            .lookup_reader_cards(&tap("これは", 0).clone().with_options(config.clone()))
            .unwrap();
        assert_eq!(terms(&response), [("子", "こ")], "{profile:?}");
        assert_eq!(response.token, None, "{profile:?}");
    }
}

#[test]
fn a_dictionary_with_many_entries_of_a_word_does_not_use_the_extra_hits_of_the_others() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    let many: Vec<Value> = (1..=20)
        .map(|index| {
            json!([
                "一日",
                "いちにち",
                null,
                "",
                0,
                [format!("b{index}")],
                index,
                ""
            ])
        })
        .collect();
    install(
        &root,
        &[
            (
                "A",
                json!([["一日", "いちにち", null, "", 9, ["a"], 1, ""]]),
                json!([]),
            ),
            ("B", Value::Array(many), json!([])),
            (
                "C",
                json!([
                    ["一日", "いちにち", null, "", 0, ["c1"], 1, ""],
                    ["一日", "いちにち", null, "", 0, ["c2"], 2, ""],
                    ["一日", "いちにち", null, "", 0, ["c3"], 3, ""]
                ]),
                json!([]),
            ),
        ],
    );
    let config = {
        let mut config = ReaderLookupOptions::default();
        config.limit = 1;
        config
    };
    let lookup = |config: &ReaderLookupOptions| {
        HostEngine::open(&root, &tachibana::contract::HostEngineOptions::default())
            .unwrap()
            .session()
            .unwrap()
            .lookup_reader_cards(&tap("一日", 0).clone().with_options(config.clone()))
            .unwrap()
    };
    // The limit chose the entry of A. The budget of the word (16 hits) leaves 15 for B and C, which have 23 between
    // them. The hits go by rank within their dictionary, so C keeps all its three entries and B the first twelve, in
    // the order of the search.
    let response = lookup(&config);
    // B and C have 23 hits for 15 places: the response says that some were left out.
    assert!(!response.limits_reached.is_empty());
    assert!(
        response
            .limits_reached
            .contains(&tachibana::JapaneseLookupLimit::WordHits)
    );
    let glosses = |response: &ReaderCardsResponse| -> Vec<(String, Vec<String>)> {
        response.cards[0]
            .sections
            .iter()
            .map(|section| {
                let texts = section
                    .articles
                    .iter()
                    .map(|article| match &article.glossary[0] {
                        tachibana::contract::GlossaryItem::Text { text } => text.clone(),
                        other => panic!("{other:?}"),
                    })
                    .collect();
                (section.title.clone(), texts)
            })
            .collect()
    };
    let expected_b: Vec<String> = (1..=12).map(|index| format!("b{index}")).collect();
    assert_eq!(
        glosses(&response),
        [
            ("A".to_owned(), vec!["a".to_owned()]),
            ("B".to_owned(), expected_b),
            (
                "C".to_owned(),
                vec!["c1".to_owned(), "c2".to_owned(), "c3".to_owned()]
            ),
        ]
    );
    // A host that wants only the hits of the limit turns the extra hits off.
    let config = {
        let mut config = ReaderLookupOptions::default();
        config.limit = 1;
        config.word_hits = Some(0);
        config
    };
    let response = lookup(&config);
    assert_eq!(glosses(&response), [("A".to_owned(), vec!["a".to_owned()])]);
    assert!(
        !response
            .limits_reached
            .contains(&tachibana::JapaneseLookupLimit::WordHits)
    );
}

/// The stem 高 of 高さ, an adjective in the form 語幹.
#[derive(Debug)]
struct Stem;

impl ContextAnalyzer for Stem {
    fn analyze(&self, text: &str) -> Result<Vec<AnalyzedToken>, Error> {
        Ok(vec![
            AnalyzedToken::new("高", Utf8Span::new(text, 0..3)?)
                .with_lemma("高い")
                .with_normalized("高い")
                .with_pos(
                    ["形容詞", "一般", "*", "*", "形容詞", "語幹-一般"]
                        .map(str::to_owned)
                        .to_vec(),
                ),
        ])
    }
}

#[test]
fn any_inflected_form_of_the_analyzer_is_a_tag_of_the_token() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    install(
        &root,
        &[(
            "A",
            json!([["猫", "ねこ", null, "", 0, ["cat"], 1, ""]]),
            json!([]),
        )],
    );
    let engine = Engine::open(&root)
        .unwrap()
        .with_context_analyzer(Arc::new(Stem));
    let response = HostEngine::from(engine)
        .session()
        .unwrap()
        .lookup_reader_cards(&tap("高さ", 0))
        .unwrap();
    // The form is the analyzer's own name for it, whichever it is; no list of forms limits it.
    assert_eq!(
        token_tags(&response.token.unwrap().tags),
        [("形容詞", "partOfSpeech", 0), ("語幹", "rule", 2)]
    );
}

#[test]
fn reading_ranking_without_context_ranking_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    install(
        &root,
        &[(
            "A",
            json!([["猫", "ねこ", null, "", 0, ["cat"], 1, ""]]),
            json!([]),
        )],
    );
    let config = {
        let mut config = ReaderLookupOptions::default();
        config.profile = ReaderLookupProfile::Extended;
        config.reading_ranking = Some(true);
        config
    };
    let error = HostEngine::open(&root, &tachibana::contract::HostEngineOptions::default())
        .unwrap()
        .session()
        .unwrap()
        .lookup_reader_cards(&tap("猫", 0).clone().with_options(config.clone()))
        .unwrap_err();
    assert_eq!(error.code.as_str(), "InvalidLookupOptions");
}

#[test]
fn particle_pairs_without_context_ranking_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    install(
        &root,
        &[(
            "A",
            json!([["猫", "ねこ", null, "", 0, ["cat"], 1, ""]]),
            json!([]),
        )],
    );
    let config = {
        let mut config = ReaderLookupOptions::default();
        config.profile = ReaderLookupProfile::Extended;
        config.particle_pairs = Some(true);
        config
    };
    let error = HostEngine::open(&root, &tachibana::contract::HostEngineOptions::default())
        .unwrap()
        .session()
        .unwrap()
        .lookup_reader_cards(&tap("猫", 0).clone().with_options(config.clone()))
        .unwrap_err();
    assert_eq!(error.code.as_str(), "InvalidLookupOptions");
}

/// 食べる in the attributive form, spelled as its dictionary form (食べる人).
#[derive(Debug)]
struct Attributive;

impl ContextAnalyzer for Attributive {
    fn analyze(&self, text: &str) -> Result<Vec<AnalyzedToken>, Error> {
        Ok(vec![
            AnalyzedToken::new("食べる", Utf8Span::new(text, 0..9)?)
                .with_pos(
                    ["動詞", "一般", "*", "*", "下一段-バ行", "連体形-一般"]
                        .map(str::to_owned)
                        .to_vec(),
                )
                .with_reading("タベル"),
        ])
    }
}

#[test]
fn a_word_in_the_attributive_form_is_not_given_a_conjugation_form() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    install(
        &root,
        &[(
            "A",
            json!([["猫", "ねこ", null, "", 0, ["cat"], 1, ""]]),
            json!([]),
        )],
    );
    let engine = Engine::open(&root)
        .unwrap()
        .with_context_analyzer(Arc::new(Attributive));
    let response = HostEngine::from(engine)
        .session()
        .unwrap()
        .lookup_reader_cards(&tap("食べる人", 0))
        .unwrap();
    // 連体形 is spelled as the dictionary form, so only the part of speech and the class are tags.
    assert_eq!(
        token_tags(&response.token.unwrap().tags),
        [("動詞", "partOfSpeech", 0), ("一段", "partOfSpeech", 1)]
    );
}

#[test]
fn cards_that_cover_the_token_stay_and_take_its_part_of_speech() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    install(
        &root,
        &[(
            "A",
            json!([["猫", "ねこ", null, "", 0, ["cat"], 1, "P"]]),
            json!([]),
        )],
    );
    let session = analyzed(
        &root,
        Tokens(vec![
            ("猫", "猫", "猫", "ネコ", "名詞"),
            ("です", "です", "です", "デス", "助動詞"),
        ]),
    );
    let response = session.lookup_reader_cards(&tap("猫です", 0)).unwrap();
    assert_eq!(terms(&response), [("猫", "ねこ")]);
    // Every token carries its own reading for a sentence furigana.
    assert_eq!(readings(&session, "猫です"), ["ねこ", "です"]);
    assert_eq!(response.cards[0].sections[0].title, "A");
    assert_eq!(
        tags(&response.cards[0]),
        [("P", "", 0, 0), ("名詞", "partOfSpeech", 0, 0)]
    );
}

#[test]
fn cards_for_a_part_of_the_token_go_and_the_word_of_the_analyzer_is_what_is_left() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    install(
        &root,
        &[(
            "A",
            json!([["子", "こ", null, "", 0, ["child"], 1, ""]]),
            json!([]),
        )],
    );
    let session = analyzed(
        &root,
        Tokens(vec![
            ("これ", "これ", "これ", "コレ", "代名詞"),
            ("は", "は", "は", "ワ", "助詞"),
        ]),
    );
    let response = session.lookup_reader_cards(&tap("これは", 0)).unwrap();
    // 子 is only the first character of これ.
    assert!(response.cards.is_empty());
    let token = response.token.unwrap();
    assert_eq!(token.lemma, "これ");
    assert_eq!(token_tags(&token.tags), [("代名詞", "partOfSpeech", 0)]);
    assert_eq!(response.highlight, Some(token.span));
    assert_eq!(token.span.utf8.end, 6);
}

#[test]
fn the_normalized_form_of_a_token_gets_a_card_for_each_reading() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    install(
        &root,
        &[(
            "A",
            json!([
                ["猫", "みょう", null, "", 0, ["кошка (уст.)"], 1, ""],
                ["猫", "ねこ", null, "", 0, ["cat"], 2, ""]
            ]),
            json!([]),
        )],
    );
    // ニャンコ is nowhere in the dictionary; the analyzer normalizes it to 猫 and reads it ネコ.
    let session = analyzed(
        &root,
        Tokens(vec![("ニャンコ", "ニャンコ", "猫", "ネコ", "名詞")]),
    );
    let response = session.lookup_reader_cards(&tap("ニャンコ", 0)).unwrap();
    // The reading of the analyzer goes first; the other reading of the headword has its own card, with its own hits.
    assert_eq!(terms(&response), [("猫", "ねこ"), ("猫", "みょう")]);
    assert!(response.cards.iter().all(|card| card.word.hits.len() == 1));
    assert_eq!(response.highlight, Some(response.cards[0].word.span));
    assert_eq!(response.cards[0].word.span.utf8.end, 12);
    assert_eq!(tags(&response.cards[1]), [("名詞", "partOfSpeech", 0, 0)]);
}

/// 国際連合 as one token, split by the analyzer into the units 国際 and 連合.
#[derive(Debug)]
pub(super) struct Compound;

impl Compound {
    fn token(text: &str, surface: &str, start: usize, pos: &str) -> AnalyzedToken {
        AnalyzedToken::new(
            surface,
            Utf8Span::new(text, start..start + surface.len()).unwrap(),
        )
        .with_pos([pos, "*", "*", "*", "*", "*"].map(str::to_owned).to_vec())
    }
}

impl ContextAnalyzer for Compound {
    fn analyze(&self, text: &str) -> Result<Vec<AnalyzedToken>, Error> {
        Ok(vec![Self::token(text, "国際連合", 0, "名詞")])
    }

    fn analyze_with_units(&self, text: &str) -> Result<ContextAnalysis, Error> {
        let tokens = self.analyze(text)?;
        {
            let units = vec![AnalyzedUnit::new(
                tokens[0].span,
                AnalysisMode::A,
                vec![
                    Self::token(text, "国際", 0, "名詞"),
                    Self::token(text, "連合", 6, "名詞"),
                ],
            )];
            Ok(ContextAnalysis::new(tokens).with_units(units))
        }
    }
}

#[test]
fn a_fragment_that_is_a_unit_of_the_token_stays_and_has_no_tags_of_the_token() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    install(
        &root,
        &[(
            "A",
            json!([
                ["国", "くに", null, "", 0, ["country"], 1, ""],
                ["国際", "こくさい", null, "", 0, ["international"], 2, ""]
            ]),
            json!([]),
        )],
    );
    let engine = Engine::open(&root)
        .unwrap()
        .with_context_analyzer(Arc::new(Compound));
    let session = HostEngine::from(engine).session().unwrap();
    let response = session.lookup_reader_cards(&tap("国際連合", 0)).unwrap();
    // 国際 is a unit of 国際連合 and stays; 国 is only the first character of the token and goes.
    assert_eq!(terms(&response), [("国際", "こくさい")]);
    assert_eq!(response.highlight, Some(response.cards[0].word.span));
    // The tags of the token are the tags of the whole token, not of a fragment; they are in the token.
    assert!(response.cards[0].term_tags.is_empty());
    let token = response.token.unwrap();
    assert_eq!(token.lemma, "国際連合");
    assert_eq!(token.span.utf8.end, 12);
    assert_eq!(token_tags(&token.tags), [("名詞", "partOfSpeech", 0)]);
}

#[test]
fn many_ruby_bases_preserve_reader_results_in_both_coordinate_units() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    install(
        &root,
        &[(
            "ruby",
            json!([["猫", "ねこ", "", "", 0, ["cat"], 1, ""]]),
            json!([]),
        )],
    );
    let session = HostEngine::open(&root, &tachibana::contract::HostEngineOptions::default())
        .unwrap()
        .session()
        .unwrap();
    let text = format!("🍡{}", "猫".repeat(60_000));
    for (unit, offset, width) in [
        (CoordinateUnit::Utf8Bytes, 4, 3),
        (CoordinateUnit::Utf16CodeUnits, 2, 1),
    ] {
        let mut request =
            ReaderLookupRequest::new(82, text.clone(), offset, unit).with_ruby(vec![Ruby {
                base: Span::new(offset, offset + width),
                reading: "ねこ".into(),
            }]);
        let expected = session.lookup_reader(&request).unwrap();
        request.ruby = (0..16_000)
            .map(|i| Ruby {
                base: Span::new(offset + i * width, offset + (i + 1) * width),
                reading: "ねこ".into(),
            })
            .collect();
        let actual = session.lookup_reader(&request).unwrap();
        assert_eq!(actual, expected);
        assert_eq!(actual.words[0].term, "猫");
    }
}

#[test]
fn extended_promotes_full_katakana_word_and_preserves_remaining_order() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    install(
        &root,
        &[(
            "katakana",
            json!([
                ["蘭画", "らんが", "", "", 0, ["Dutch painting"], 1, ""],
                ["ラン", "ラン", "", "", 0, ["run"], 2, ""],
                ["蘭", "らん", "", "", 0, ["orchid"], 3, ""],
                ["プラン", "プラン", "", "", 0, ["plan"], 4, ""],
                ["ラ", "ラ", "", "", 0, ["la"], 5, ""]
            ]),
            json!([]),
        )],
    );
    let session = HostEngine::open(&root, &tachibana::contract::HostEngineOptions::default())
        .unwrap()
        .session()
        .unwrap();

    let mut extended = ReaderLookupOptions::default();
    extended.profile = ReaderLookupProfile::Extended;
    let request = tap("プランが", "プ".len() as u32).with_options(extended);

    let reader = session.lookup_reader(&request).unwrap();
    let cards = session.lookup_reader_cards(&request).unwrap();

    let word_terms: Vec<_> = reader
        .words
        .iter()
        .map(|word| (word.term.as_str(), word.reading.as_str()))
        .collect();
    assert_eq!(
        word_terms,
        [
            ("プラン", "プラン"),
            ("蘭画", "らんが"),
            ("ラン", "ラン"),
            ("蘭", "らん"),
            ("ラ", "ラ"),
        ]
    );
    assert_eq!(terms(&cards), word_terms);
    assert_eq!(reader.highlight, Some(reader.words[0].span));
    assert_eq!(cards.highlight, reader.highlight);
    let highlight = reader.highlight.unwrap();
    assert_eq!(
        (highlight.utf8.start, highlight.utf8.end),
        (0, "プラン".len() as u32)
    );
    assert_eq!((highlight.utf16.start, highlight.utf16.end), (0, 3));

    let mut recall = ReaderLookupOptions::default();
    recall.profile = ReaderLookupProfile::Recall;
    let recall_response = session
        .lookup_reader(&tap("プランが", "プ".len() as u32).with_options(recall))
        .unwrap();
    assert_eq!(recall_response.words[0].term, "プラン");
}

#[test]
fn extended_promotes_literal_word_over_particle_capturing_folded_hit() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    install(
        &root,
        &[(
            "hiragana",
            json!([
                ["アルト", "アルト", "", "", 0, ["alto"], 1, ""],
                ["ある", "ある", "", "", 0, ["to exist"], 2, ""]
            ]),
            json!([]),
        )],
    );
    let session = HostEngine::open(&root, &tachibana::contract::HostEngineOptions::default())
        .unwrap()
        .session()
        .unwrap();

    let mut extended = ReaderLookupOptions::default();
    extended.profile = ReaderLookupProfile::Extended;
    let request = tap("あると", 0).with_options(extended);

    let reader = session.lookup_reader(&request).unwrap();
    let cards = session.lookup_reader_cards(&request).unwrap();

    assert_eq!(reader.words[0].term, "ある");
    assert_eq!(terms(&cards), [("ある", "ある"), ("アルト", "アルト")]);
    assert_eq!(reader.highlight, Some(reader.words[0].span));
    assert_eq!(cards.highlight, reader.highlight);
    let highlight = reader.highlight.unwrap();
    assert_eq!(
        (highlight.utf8.start, highlight.utf8.end),
        (0, "ある".len() as u32)
    );
    assert_eq!((highlight.utf16.start, highlight.utf16.end), (0, 2));

    let mut recall = ReaderLookupOptions::default();
    recall.profile = ReaderLookupProfile::Recall;
    let recall_response = session
        .lookup_reader(&tap("あると", 0).with_options(recall))
        .unwrap();
    assert_eq!(recall_response.words[0].term, "アルト");

    // Direct lookup_japanese_at with Extended options applies the same promotion.
    let mut at_request =
        JapaneseLookupAtRequest::new(2, "あると".to_owned(), 0, CoordinateUnit::Utf8Bytes);
    at_request.options = JapaneseLookupOptions::extended();
    let at_response = session.lookup_japanese_at(&at_request).unwrap();
    assert_eq!(at_response.hits[0].hit.term, "ある");
}

#[test]
fn extended_promotes_full_katakana_word_without_short_fragment_entry() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    install(
        &root,
        &[(
            "katakana",
            json!([
                ["プラン", "プラン", "", "", 0, ["plan"], 1, ""],
                ["蘭画", "らんが", "", "", 0, ["Dutch painting"], 2, ""]
            ]),
            json!([]),
        )],
    );
    let session = HostEngine::open(&root, &tachibana::contract::HostEngineOptions::default())
        .unwrap()
        .session()
        .unwrap();

    let mut extended = ReaderLookupOptions::default();
    extended.profile = ReaderLookupProfile::Extended;
    let request = tap("プランが", "プ".len() as u32).with_options(extended);
    let reader = session.lookup_reader(&request).unwrap();
    assert_eq!(reader.words[0].term, "プラン");
    assert_eq!(reader.words[1].term, "蘭画");

    let mut at_request = JapaneseLookupAtRequest::new(
        2,
        "プランが".to_owned(),
        "プ".len() as u32,
        CoordinateUnit::Utf8Bytes,
    );
    at_request.options = JapaneseLookupOptions::extended();
    let at_response = session.lookup_japanese_at(&at_request).unwrap();
    assert_eq!(at_response.hits[0].hit.term, "プラン");
}

#[test]
fn extended_promotes_nested_compound_verb_and_skips_ordinary_inflections() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    install(
        &root,
        &[(
            "compound",
            json!([
                ["出る", "でる", "v1", "v1", 100, ["to leave"], 1, ""],
                [
                    "出て来る",
                    "でてくる",
                    "vk",
                    "vk",
                    10,
                    ["to come out"],
                    2,
                    ""
                ],
                ["来る", "くる", "vk", "vk", 100, ["to come"], 3, ""],
                [
                    "気安い",
                    "きやすい",
                    "adj-i",
                    "adj-i",
                    10,
                    ["friendly"],
                    4,
                    ""
                ],
                ["笑う", "わらう", "v5", "v5", 100, ["to laugh"], 5, ""],
                [
                    "笑わせる",
                    "わらわせる",
                    "v1",
                    "v1",
                    10,
                    ["to make laugh"],
                    6,
                    ""
                ],
                ["する", "する", "vs", "vs", 100, ["to do"], 7, ""],
                ["出来る", "できる", "v1", "v1", 10, ["to be able to"], 8, ""],
                ["話す", "はなす", "v5", "v5", 100, ["to speak"], 9, ""],
                [
                    "話せる",
                    "はなせる",
                    "v1",
                    "v1",
                    10,
                    ["to be able to speak"],
                    10,
                    ""
                ]
            ]),
            json!([]),
        )],
    );
    let session = HostEngine::open(&root, &tachibana::contract::HostEngineOptions::default())
        .unwrap()
        .session()
        .unwrap();

    let mut extended = ReaderLookupOptions::default();
    extended.profile = ReaderLookupProfile::Extended;

    // Nested DirectionalToward compound expression wins over the deeper base-verb chain.
    let compound_req = tap("出て来ていた", 0).with_options(extended.clone());
    let reader = session.lookup_reader(&compound_req).unwrap();
    let cards = session.lookup_reader_cards(&compound_req).unwrap();
    assert_eq!(reader.words[0].term, "出て来る");
    assert_eq!(reader.words[1].term, "出る");
    assert_eq!(cards.cards[0].word.term, "出て来る");
    assert_eq!(reader.highlight, Some(reader.words[0].span));
    assert_eq!(cards.highlight, reader.highlight);

    // Literal kanji homophone must not override a deinflected verb on a kana-only surface.
    let homophone_req = tap("きやすい", 0).with_options(extended.clone());
    let homophone = session.lookup_reader(&homophone_req).unwrap();
    assert_eq!(homophone.words[0].term, "来る");

    // Ordinary Causative inflection keeps the base verb first.
    let causative_req = tap("笑わせよう", 0).with_options(extended.clone());
    let causative = session.lookup_reader(&causative_req).unwrap();
    assert_eq!(causative.words[0].term, "笑う");

    // Suppletive potential できる -> する promotes 出来る (both inflected and literal), while regular
    // potential forms (話せる -> 話す) keep the base verb first.
    let dekiru_inflected = session
        .lookup_reader(&tap("できなかった", 0).with_options(extended.clone()))
        .unwrap();
    assert_eq!(dekiru_inflected.words[0].term, "出来る");
    assert_eq!(dekiru_inflected.words[1].term, "する");

    let dekiru_literal = session
        .lookup_reader(&tap("できる", 0).with_options(extended.clone()))
        .unwrap();
    assert_eq!(dekiru_literal.words[0].term, "出来る");

    let regular_potential = session
        .lookup_reader(&tap("話せない", 0).with_options(extended))
        .unwrap();
    assert_eq!(regular_potential.words[0].term, "話す");

    // Recall uses source order (shorter deinflection path first) without extended promotion.
    let mut recall = ReaderLookupOptions::default();
    recall.profile = ReaderLookupProfile::Recall;
    let recall_response = session
        .lookup_reader(&tap("出て来ていた", 0).with_options(recall))
        .unwrap();
    assert_eq!(recall_response.words[0].term, "出て来る");

    // Direct lookup_japanese_at with Extended options applies the same nested compound promotion.
    let mut at_request =
        JapaneseLookupAtRequest::new(2, "出て来ていた".to_owned(), 0, CoordinateUnit::Utf8Bytes);
    at_request.options = JapaneseLookupOptions::extended();
    let at_response = session.lookup_japanese_at(&at_request).unwrap();
    assert_eq!(at_response.hits[0].hit.term, "出て来る");
}

#[test]
fn extended_promotes_local_particle_on_second_tap_of_final_particle_pair() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    install(
        &root,
        &[(
            "particles",
            json!([
                ["かな", "かな", "", "", 0, ["I wonder"], 1, ""],
                ["な", "な", "", "", 0, ["sentence-ending particle"], 2, ""],
                ["だよね", "だよね", "", "", 0, ["right?"], 3, ""],
                ["ね", "ね", "", "", 0, ["isn't it"], 4, ""],
                ["さかな", "さかな", "", "", 0, ["fish"], 5, ""]
            ]),
            json!([]),
        )],
    );
    let session = HostEngine::open(&root, &tachibana::contract::HostEngineOptions::default())
        .unwrap()
        .session()
        .unwrap();

    let mut extended = ReaderLookupOptions::default();
    extended.profile = ReaderLookupProfile::Extended;

    // Second tap on な in かな？ promotes local な; first tap on か keeps かな.
    let second_kana = session
        .lookup_reader(&tap("かな？", "か".len() as u32).with_options(extended.clone()))
        .unwrap();
    assert_eq!(second_kana.words[0].term, "な");
    assert_eq!(second_kana.words[1].term, "かな");

    let first_kana = session
        .lookup_reader(&tap("かな？", 0).with_options(extended.clone()))
        .unwrap();
    assert_eq!(first_kana.words[0].term, "かな");

    // Quoted かなと思っ and だよね。 also promote the local particle on the final char.
    let quoted_kana = session
        .lookup_reader(&tap("かなと思う", "か".len() as u32).with_options(extended.clone()))
        .unwrap();
    assert_eq!(quoted_kana.words[0].term, "な");

    let dayone = session
        .lookup_reader(&tap("だよね。", "だよ".len() as u32).with_options(extended.clone()))
        .unwrap();
    assert_eq!(dayone.words[0].term, "ね");

    // A lexical word ending in かな (さかな。) keeps the full word.
    let fish = session
        .lookup_reader(&tap("さかな。", "さか".len() as u32).with_options(extended))
        .unwrap();
    assert_eq!(fish.words[0].term, "さかな");

    // Recall keeps the enclosing pair without extended promotion.
    let mut recall = ReaderLookupOptions::default();
    recall.profile = ReaderLookupProfile::Recall;
    let recall_response = session
        .lookup_reader(&tap("かな？", "か".len() as u32).with_options(recall))
        .unwrap();
    assert_eq!(recall_response.words[0].term, "かな");
}

#[test]
fn extended_promotions_keep_added_word_hits_after_the_selected_hits() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    install(
        &root,
        &[
            (
                "main",
                json!([
                    ["アルト", "アルト", "", "", 0, ["alto"], 1, ""],
                    ["ある", "ある", "", "", 0, ["exist"], 2, ""]
                ]),
                json!([]),
            ),
            (
                "extra",
                json!([["ある", "ある", "", "", 0, ["exist"], 1, ""]]),
                json!([]),
            ),
        ],
    );
    let session = HostEngine::from(Engine::open(&root).unwrap())
        .session()
        .unwrap();
    let mut request =
        JapaneseLookupAtRequest::new(1, "あると".to_owned(), 0, CoordinateUnit::Utf8Bytes);
    request.options = JapaneseLookupOptions::extended();
    request.options.limit = 2;
    let selected = session.lookup_japanese_at(&request).unwrap();
    request.options.word_hits = 2;
    let supplemented = session.lookup_japanese_at(&request).unwrap();
    assert_eq!(selected.hits[0].hit.term, "ある");
    assert_eq!(supplemented.hits.len(), 3);
    for (expected, found) in selected.hits.iter().zip(&supplemented.hits) {
        assert_eq!(expected.hit.entry, found.hit.entry);
        assert_eq!(expected.span, found.span);
    }
    assert_eq!(supplemented.hits[2].hit.term, "ある");
}

#[test]
fn extended_does_not_treat_particle_homophones_as_particles() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    install(
        &root,
        &[(
            "homophones",
            json!([
                ["仮名", "かな", "", "", 0, ["kana"], 1, ""],
                ["名", "な", "", "", 0, ["name"], 2, ""],
                ["よね", "よね", "", "", 0, ["right?"], 3, ""],
                ["根", "ね", "", "", 0, ["root"], 4, ""],
                ["かな", "かな", "", "", 0, ["I wonder"], 5, ""],
                ["な", "な", "", "", 0, ["particle"], 6, ""],
                ["佳代", "かよ", "", "", 0, ["given name"], 7, ""],
                ["よ", "よ", "", "", 0, ["particle"], 8, ""]
            ]),
            json!([]),
        )],
    );
    let session = HostEngine::from(Engine::open(&root).unwrap())
        .session()
        .unwrap();
    for (text, tap, term) in [
        ("かなと漢字", "か", "かな"),
        ("よね。", "よ", "よね"),
        ("かよ。", "か", "佳代"),
    ] {
        let mut request = JapaneseLookupAtRequest::new(
            1,
            text.to_owned(),
            tap.len() as u32,
            CoordinateUnit::Utf8Bytes,
        );
        request.options = JapaneseLookupOptions::extended();
        let result = session.lookup_japanese_at(&request).unwrap();
        assert_eq!(result.hits[0].hit.term, term, "{text}");
    }
}
