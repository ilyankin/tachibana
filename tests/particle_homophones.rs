//! `drop_particle_homophones`: a reader tap on a particle or an auxiliary that no dictionary lists shows none of its
//! homophones, while a dictionary that has the particle, a run of particles and a promoted expression keep their cards.

use crate::common;
use serde_json::{Value, json};
use std::sync::Arc;
use tachibana::{
    AnalyzedToken, ContextAnalyzer, Engine, Error, ImportOptions, Importer, Utf8Span,
    contract::{
        CoordinateUnit, HostEngine, HostSession, ReaderCardsResponse, ReaderLookupOptions,
        ReaderLookupProfile, ReaderLookupRequest,
    },
};

/// Fixed analyses: each text is cut into the given (surface, lemma, first two POS levels).
#[derive(Debug)]
struct Fixed;

fn pieces(text: &str) -> &'static [(&'static str, &'static str, [&'static str; 2])] {
    match text {
        "時間がある" => &[
            ("時間", "時間", ["名詞", "普通名詞"]),
            ("が", "が", ["助詞", "格助詞"]),
            ("ある", "ある", ["動詞", "非自立可能"]),
        ],
        "私はしない" => &[
            ("私", "私", ["代名詞", "*"]),
            ("は", "は", ["助詞", "係助詞"]),
            ("し", "する", ["動詞", "非自立可能"]),
            ("ない", "ない", ["助動詞", "*"]),
        ],
        "本などを" => &[
            ("本", "本", ["名詞", "普通名詞"]),
            ("など", "など", ["助詞", "副助詞"]),
            ("を", "を", ["助詞", "格助詞"]),
        ],
        "時間がと" => &[
            ("時間", "時間", ["名詞", "普通名詞"]),
            ("が", "が", ["助詞", "格助詞"]),
            ("と", "と", ["助詞", "格助詞"]),
        ],
        "彼にして" => &[
            ("彼", "彼", ["代名詞", "*"]),
            ("に", "に", ["助詞", "格助詞"]),
            ("し", "する", ["動詞", "非自立可能"]),
            ("て", "て", ["助詞", "接続助詞"]),
        ],
        "ために" => &[
            ("ため", "ため", ["名詞", "普通名詞"]),
            ("に", "に", ["助詞", "格助詞"]),
        ],
        "どうか" => &[
            ("どう", "どう", ["副詞", "*"]),
            ("か", "か", ["助詞", "副助詞"]),
        ],
        "じゃぁ" => &[("じゃぁ", "じゃぁ", ["助動詞", "*"])],
        "彼には" => &[
            ("彼", "彼", ["代名詞", "*"]),
            ("に", "に", ["助詞", "格助詞"]),
            ("は", "は", ["助詞", "係助詞"]),
        ],
        _ => &[],
    }
}

impl ContextAnalyzer for Fixed {
    fn analyze(&self, text: &str) -> Result<Vec<AnalyzedToken>, Error> {
        let mut start = 0;
        pieces(text)
            .iter()
            .map(|&(surface, lemma, [pos0, pos1])| {
                let span = Utf8Span::new(text, start..start + surface.len())?;
                start += surface.len();
                Ok(AnalyzedToken::new(surface, span)
                    .with_lemma(lemma)
                    .with_normalized(lemma)
                    .with_pos([pos0, pos1, "*", "*", "*", "*"].map(String::from).to_vec()))
            })
            .collect()
    }
}

fn session(terms: &[(&str, &str)]) -> (tempfile::TempDir, HostSession) {
    let directory = tempfile::tempdir().unwrap();
    let archive = directory.path().join("particles.zip");
    let rows: Vec<Value> = terms
        .iter()
        .map(|(term, reading)| json!([term, reading, "", "", 0, [*term], 1, ""]))
        .collect();
    common::write_zip(
        &archive,
        common::index("particles"),
        &[("term_bank_1.json", serde_json::to_vec(&rows).unwrap())],
    );
    let root = directory.path().join("store");
    Importer::open(&root)
        .unwrap()
        .import_file(archive, &ImportOptions::default())
        .unwrap();
    let engine = Engine::open(&root)
        .unwrap()
        .with_context_analyzer(Arc::new(Fixed));
    (directory, HostEngine::from(engine).session().unwrap())
}

fn tap(session: &HostSession, text: &str, utf16: u32, drop: bool) -> ReaderCardsResponse {
    let mut options = ReaderLookupOptions::default();
    options.profile = ReaderLookupProfile::Contextual;
    options.drop_particle_homophones = Some(drop);
    let request = ReaderLookupRequest::new(1, text, utf16, CoordinateUnit::Utf16CodeUnits);
    session
        .lookup_reader_cards(&request.with_options(options))
        .unwrap()
}

fn terms(response: &ReaderCardsResponse) -> Vec<&str> {
    response
        .cards
        .iter()
        .map(|card| card.word.term.as_str())
        .collect()
}

#[test]
fn a_particle_without_an_entry_shows_no_homophones() {
    let (_dir, session) = session(&[("蛾", "が"), ("芽", "が"), ("があ", "があ")]);
    let kept = tap(&session, "時間がある", 2, false);
    assert!(terms(&kept).contains(&"蛾"), "{:?}", terms(&kept));
    let dropped = tap(&session, "時間がある", 2, true);
    assert!(dropped.cards.is_empty(), "{:?}", terms(&dropped));
    let token = dropped
        .token
        .expect("the analyzer token names the particle");
    assert_eq!(token.lemma, "が");
    let highlight = dropped.highlight.expect("the token is highlighted");
    assert_eq!((highlight.utf16.start, highlight.utf16.end), (2, 3));
}

#[test]
fn a_dictionary_entry_for_the_particle_keeps_every_card() {
    let (_dir, session) = session(&[("が", "が"), ("蛾", "が")]);
    assert_eq!(
        terms(&tap(&session, "時間がある", 2, true)),
        terms(&tap(&session, "時間がある", 2, false))
    );
}

#[test]
fn a_word_over_a_verb_token_is_dropped() {
    let (_dir, session) = session(&[("歯", "は"), ("はし", "はし")]);
    assert!(!tap(&session, "私はしない", 1, false).cards.is_empty());
    assert!(tap(&session, "私はしない", 1, true).cards.is_empty());
}

#[test]
fn a_run_of_particles_stays() {
    let (_dir, session) = session(&[("には", "には"), ("荷", "に")]);
    assert_eq!(terms(&tap(&session, "彼には", 1, true)), ["には"]);
}

#[test]
fn a_kanji_spelling_of_the_particle_counts_as_its_entry() {
    let (_dir, session) = session(&[("等", "など"), ("棚", "たな")]);
    assert_eq!(terms(&tap(&session, "本などを", 1, true))[0], "等");
}

#[test]
fn a_homophone_over_a_run_of_particles_is_dropped() {
    let (_dir, session) = session(&[("賀登", "がと"), ("蛾", "が")]);
    assert!(!tap(&session, "時間がと", 2, false).cards.is_empty());
    assert!(tap(&session, "時間がと", 2, true).cards.is_empty());
}

#[test]
fn a_word_from_before_the_tap_stays_only_when_it_reads_the_text() {
    let (_dir, session) = session(&[("仕手", "して"), ("手", "て")]);
    assert!(!tap(&session, "彼にして", 3, false).cards.is_empty());
    assert!(tap(&session, "彼にして", 3, true).cards.is_empty());

    let (_noun_dir, noun) = self::session(&[("為に", "ために"), ("荷", "に")]);
    assert_eq!(terms(&tap(&noun, "ために", 2, true)), ["為に"]);
}

#[test]
fn a_kanji_word_from_before_the_tap_that_does_not_write_the_particle_is_dropped() {
    let (_dir, session) = session(&[("銅貨", "どうか"), ("蚊", "か")]);
    assert!(!tap(&session, "どうか", 2, false).cards.is_empty());
    assert!(tap(&session, "どうか", 2, true).cards.is_empty());
}

#[test]
fn a_small_vowel_spelling_still_names_the_entry() {
    let (_dir, session) = session(&[("じゃあ", "じゃあ"), ("蛇", "じゃ")]);
    assert_eq!(
        terms(&tap(&session, "じゃぁ", 0, true)),
        terms(&tap(&session, "じゃぁ", 0, false))
    );
}
