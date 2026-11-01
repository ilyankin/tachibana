//! Reader cards: the tags of the dictionaries as Yomitan shows them, the hit limit shared by the dictionaries of
//! one word, and the card of the analyzer for a token the dictionaries do not cover.

use crate::common;

use jp_dictionary::{
    AnalysisMode, AnalyzedToken, AnalyzedUnit, ContextAnalysis, ContextAnalyzer, Engine, Error,
    Utf8Span,
    contract::{
        ContractReaderCard, CoordinateUnit, HostEngine, HostInstaller, HostSession, ImportJob,
        ReaderCardsResponse, ReaderLookupConfig, ReaderLookupRequest,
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

#[test]
fn a_token_no_dictionary_has_gets_the_card_of_the_analyzer() {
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
    assert_eq!(terms(&response), [("犬", "いぬ")]);
    let card = &response.cards[0];
    assert_eq!(response.highlight, Some(card.word.span));
    assert_eq!(card.word.span.utf8.end, 3);
    assert_eq!(card.sections[0].snapshot_id, "morphology");
    assert_eq!(card.sections[0].dictionary_id, "sudachi");
    assert_eq!(tags(card), [("名詞", "partOfSpeech", 0, 0)]);
    // The synthetic snapshot has no tags, resources or articles of its own to load.
    assert!(session.tags(2, "morphology").unwrap().is_empty());
    assert_eq!(
        session
            .metadata(&jp_dictionary::contract::MetadataRequest {
                request_id: 3,
                snapshot_id: "morphology".into(),
            })
            .unwrap()
            .metadata
            .attribution,
        "Sudachi"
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
fn cards_for_a_part_of_the_token_give_way_to_the_card_of_the_analyzer() {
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
    assert_eq!(terms(&response), [("これ", "これ")]);
    assert_eq!(response.cards[0].sections[0].snapshot_id, "morphology");
    assert_eq!(response.highlight.unwrap().utf8.end, 6);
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
fn a_fragment_that_is_a_unit_of_the_token_follows_the_card_of_the_analyzer() {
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
    // 国際 is a unit of 国際連合 and follows the card of the analyzer; 国 is only the first character of the token and
    // goes. The analyzer gave no reading, so the card takes the surface.
    assert_eq!(
        terms(&response),
        [("国際連合", "国際連合"), ("国際", "こくさい")]
    );
    assert_eq!(response.cards[0].sections[0].snapshot_id, "morphology");
    assert_eq!(response.highlight, Some(response.cards[0].word.span));
    // The tags of the token belong to its own card, not to the fragment.
    assert!(response.cards[1].term_tags.is_empty());
}
