//! Reader cards: the tags of the dictionaries as Yomitan shows them, the hit limit shared by the dictionaries of
//! one word, and what the analyzer adds: its tags on the cards of the word and its word under the tap.

use crate::common;

use jp_dictionary::{
    AnalysisMode, AnalyzedToken, AnalyzedUnit, ContextAnalysis, ContextAnalyzer, Engine, Error,
    Utf8Span,
    contract::{
        ContractReaderCard, ContractTag, CoordinateUnit, HostEngine, HostInstaller, HostSession,
        ImportJob, ReaderCardsResponse, ReaderLookupConfig, ReaderLookupRequest,
    },
};
use serde_json::{Value, json};
use std::{path::Path, sync::Arc};

/// Installs one dictionary per `(title, term rows, tag bank)`, in this order.
fn install(root: &Path, dictionaries: &[(&str, Value, Value)]) {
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
        installer.import(&zip, &ImportJob::new()).unwrap();
    }
}

fn tap(text: &str, position: u32) -> ReaderLookupRequest {
    ReaderLookupRequest {
        request_id: 1,
        text: text.into(),
        position,
        unit: CoordinateUnit::Utf8Bytes,
        ruby: Vec::new(),
    }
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
            tokens.push(AnalyzedToken {
                surface: surface.into(),
                lemma: lemma.into(),
                normalized: normalized.into(),
                reading: reading.into(),
                pos: [pos, "*", "*", "*", "*", "*"].map(str::to_owned).to_vec(),
                span: Utf8Span::new(text, start..start + surface.len())?,
                oov: false,
            });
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
    HostEngine::from_engine(engine).session().unwrap()
}

fn tags(card: &ContractReaderCard) -> Vec<(&str, &str, i64, i64)> {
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
    let response = HostEngine::open(&root)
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
    let config = ReaderLookupConfig {
        limit: 2,
        ..ReaderLookupConfig::default()
    };
    let response = HostEngine::open(&root)
        .unwrap()
        .session()
        .unwrap()
        .lookup_reader_cards_with(&tap("はし", 0), &config)
        .unwrap();
    // The limit chose the bridge and the chopsticks of A; the bridge of B joins the bridge it belongs to.
    assert_eq!(terms(&response), [("橋", "はし"), ("箸", "はし")]);
    let titles: Vec<&str> = response.cards[0]
        .sections
        .iter()
        .map(|section| section.title.as_str())
        .collect();
    assert_eq!(titles, ["A", "B"]);
}

fn token_tags(tags: &[ContractTag]) -> Vec<(&str, &str, i64)> {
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
    let response = HostEngine::open(&root)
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
        Ok(vec![AnalyzedToken {
            surface: "買わ".into(),
            lemma: "買う".into(),
            normalized: "買う".into(),
            reading: "カワ".into(),
            pos: ["動詞", "一般", "*", "*", "五段-ワア行", "未然形-一般"]
                .map(str::to_owned)
                .to_vec(),
            span: Utf8Span::new(text, 0..6)?,
            oov: false,
        }])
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
    let response = HostEngine::from_engine(engine)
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
struct Compound;

impl Compound {
    fn token(text: &str, surface: &str, start: usize, pos: &str) -> AnalyzedToken {
        AnalyzedToken {
            surface: surface.into(),
            lemma: surface.into(),
            normalized: surface.into(),
            reading: String::new(),
            pos: [pos, "*", "*", "*", "*", "*"].map(str::to_owned).to_vec(),
            span: Utf8Span::new(text, start..start + surface.len()).unwrap(),
            oov: false,
        }
    }
}

impl ContextAnalyzer for Compound {
    fn analyze(&self, text: &str) -> Result<Vec<AnalyzedToken>, Error> {
        Ok(vec![Self::token(text, "国際連合", 0, "名詞")])
    }

    fn analyze_with_units(&self, text: &str) -> Result<ContextAnalysis, Error> {
        let tokens = self.analyze(text)?;
        Ok(ContextAnalysis {
            units: vec![AnalyzedUnit {
                parent: tokens[0].span,
                mode: AnalysisMode::A,
                tokens: vec![
                    Self::token(text, "国際", 0, "名詞"),
                    Self::token(text, "連合", 6, "名詞"),
                ],
            }],
            tokens,
        })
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
    let session = HostEngine::from_engine(engine).session().unwrap();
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
