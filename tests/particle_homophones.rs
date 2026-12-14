//! `drop_particle_homophones`: a reader tap on a particle or an auxiliary that no dictionary lists shows none of its
//! homophones, while a dictionary that has the particle, a run of particles and a promoted expression keep their cards.

use crate::common;
use serde_json::{Value, json};
use std::sync::Arc;
use tachibana::{
    AnalyzedToken, CancellationToken, Catalog, ContextAnalyzer, ContextMode, Engine, Error,
    ImportOptions, Utf8Span,
    contract::{CoordinateUnit, HostEngine, HostSession, LookupWordsResponse, ResolveRequest},
};

/// Fixed analyses: each text is cut into the given (surface, lemma, first two POS levels).
#[derive(Debug)]
pub(crate) struct Fixed;

fn pieces(text: &str) -> &'static [(&'static str, &'static str, [&'static str; 2])] {
    match text {
        "食べました" => &[
            ("食べ", "食べる", ["動詞", "一般"]),
            ("まし", "ます", ["助動詞", "*"]),
            ("た", "た", ["助動詞", "*"]),
        ],
        "じゃない" => &[
            ("じゃ", "だ", ["助動詞", "*"]),
            ("ない", "ない", ["形容詞", "非自立可能"]),
        ],
        "じゃなかった" => &[
            ("じゃ", "だ", ["助動詞", "*"]),
            ("なかっ", "ない", ["形容詞", "非自立可能"]),
            ("た", "た", ["助動詞", "*"]),
        ],
        "ね～" => &[
            ("ね", "ね", ["助詞", "終助詞"]),
            ("～", "～", ["補助記号", "一般"]),
        ],
        "なかった" => &[
            ("なかっ", "ない", ["助動詞", "*"]),
            ("た", "た", ["助動詞", "*"]),
        ],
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
        "来ました" => &[
            ("来", "来る", ["動詞", "非自立可能"]),
            ("まし", "ます", ["助動詞", "*"]),
            ("た", "た", ["助動詞", "*"]),
        ],
        "本でした" => &[
            ("本", "本", ["名詞", "普通名詞"]),
            ("でし", "です", ["助動詞", "*"]),
            ("た", "た", ["助動詞", "*"]),
        ],
        "トムはいつも" => &[
            ("トム", "トム", ["名詞", "固有名詞"]),
            ("は", "は", ["助詞", "係助詞"]),
            ("いつ", "いつ", ["代名詞", "*"]),
            ("も", "も", ["助詞", "係助詞"]),
        ],
        "いーんじゃない" => &[
            ("いー", "いー", ["形容詞", "非自立可能"]),
            ("ん", "の", ["助詞", "準体助詞"]),
            ("じゃ", "だ", ["助動詞", "*"]),
            ("ない", "ない", ["形容詞", "非自立可能"]),
        ],
        "本です" => &[
            ("本", "本", ["名詞", "普通名詞"]),
            ("です", "です", ["助動詞", "*"]),
        ],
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
                let form = if matches!(surface, "まし" | "でし" | "じゃ") {
                    "連用形-一般"
                } else {
                    "*"
                };
                Ok(AnalyzedToken::new(surface, span)
                    .with_lemma(lemma)
                    .with_normalized(lemma)
                    .with_pos([pos0, pos1, "*", "*", "*", form].map(String::from).to_vec()))
            })
            .collect()
    }
}

fn session(terms: &[(&str, &str)]) -> (tempfile::TempDir, HostSession) {
    let rows: Vec<_> = terms
        .iter()
        .map(|&(term, reading)| (term, reading, ""))
        .collect();
    session_with_rules(&rows)
}

fn session_with_rules(terms: &[(&str, &str, &str)]) -> (tempfile::TempDir, HostSession) {
    let rows: Vec<Value> = terms
        .iter()
        .map(|(term, reading, rules)| json!([term, reading, "", rules, 0, [*term], 1, ""]))
        .collect();
    tagged_session(json!(rows), json!([]))
}

fn tagged_session(rows: Value, tags: Value) -> (tempfile::TempDir, HostSession) {
    let directory = tempfile::tempdir().unwrap();
    let archive = directory.path().join("particles.zip");
    common::write_zip(
        &archive,
        common::index("particles"),
        &[
            ("term_bank_1.json", serde_json::to_vec(&rows).unwrap()),
            ("tag_bank_1.json", serde_json::to_vec(&tags).unwrap()),
        ],
    );
    let root = directory.path().join("store");
    Catalog::open(&root)
        .unwrap()
        .import_file(archive, &ImportOptions::default())
        .unwrap();
    let engine = Engine::open(&root)
        .unwrap()
        .with_context_analyzer(Arc::new(Fixed));
    (directory, HostEngine::from(engine).session().unwrap())
}

fn tap(session: &HostSession, text: &str, utf16: u32, drop: bool) -> LookupWordsResponse {
    let mut request = ResolveRequest::new(1, text, utf16, CoordinateUnit::Utf16CodeUnits);
    request.context = Some(if drop {
        ContextMode::Required
    } else {
        ContextMode::Disabled
    });
    session
        .lookup_words(&request, &CancellationToken::default())
        .unwrap()
}

fn terms(response: &LookupWordsResponse) -> Vec<&str> {
    response
        .words
        .iter()
        .map(|card| card.term.as_str())
        .collect()
}

#[test]
fn a_particle_without_an_entry_shows_no_homophones() {
    let (_dir, session) = session(&[("蛾", "が"), ("芽", "が"), ("があ", "があ")]);
    let kept = tap(&session, "時間がある", 2, false);
    assert!(terms(&kept).contains(&"蛾"), "{:?}", terms(&kept));
    let dropped = tap(&session, "時間がある", 2, true);
    assert!(dropped.words.is_empty(), "{:?}", terms(&dropped));
    let token = dropped
        .decision
        .token
        .expect("the analyzer token names the particle");
    assert_eq!(token.lemma, "が");
    let highlight = dropped
        .decision
        .highlight
        .expect("the token is highlighted");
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
    assert!(!tap(&session, "私はしない", 1, false).words.is_empty());
    assert!(tap(&session, "私はしない", 1, true).words.is_empty());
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
    assert!(!tap(&session, "時間がと", 2, false).words.is_empty());
    assert!(tap(&session, "時間がと", 2, true).words.is_empty());
}

#[test]
fn a_word_from_before_the_tap_stays_only_when_it_reads_the_text() {
    let (_dir, session) = session(&[("仕手", "して"), ("手", "て")]);
    assert!(!tap(&session, "彼にして", 3, false).words.is_empty());
    assert!(tap(&session, "彼にして", 3, true).words.is_empty());

    let (_noun_dir, noun) = self::session(&[("為に", "ために"), ("荷", "に")]);
    assert_eq!(terms(&tap(&noun, "ために", 2, true)), ["為に"]);
}

#[test]
fn a_kanji_word_from_before_the_tap_that_does_not_write_the_particle_is_dropped() {
    let (_dir, session) = session(&[("銅貨", "どうか"), ("蚊", "か")]);
    assert!(!tap(&session, "どうか", 2, false).words.is_empty());
    assert!(tap(&session, "どうか", 2, true).words.is_empty());
}

#[test]
fn a_small_vowel_spelling_still_names_the_entry() {
    let (_dir, session) = session(&[("じゃあ", "じゃあ"), ("蛇", "じゃ")]);
    assert_eq!(
        terms(&tap(&session, "じゃぁ", 0, true)),
        terms(&tap(&session, "じゃぁ", 0, false))
    );
}

#[test]
fn a_homophone_above_the_entry_moves_below_it() {
    // The まし of ました is ます. The verb 増す, read from ました by the lemma, goes below the entry まし.
    let (_dir, session) = session_with_rules(&[("増す", "ます", "v5"), ("まし", "まし", "")]);
    assert_eq!(
        terms(&tap(&session, "来ました", 1, false)),
        ["増す", "まし"]
    );
    assert_eq!(terms(&tap(&session, "来ました", 1, true)), ["まし", "増す"]);
}

#[test]
fn a_katakana_word_does_not_name_the_entry() {
    let (_dir, session) = session(&[("デス", "デス"), ("出州", "です")]);
    assert!(!tap(&session, "本です", 1, false).words.is_empty());
    assert!(
        tap(&session, "本です", 1, true).words.is_empty(),
        "{:?}",
        terms(&tap(&session, "本です", 1, true))
    );
}

#[test]
fn polite_auxiliaries_recover_the_lemma_despite_covering_homophones() {
    let (_dir, session) = session_with_rules(&[
        ("増す", "ます", "v5"),
        ("まし", "まし", ""),
        ("ます", "ます", ""),
        ("弟子", "でし", ""),
        ("デシ", "デシ", ""),
        ("です", "です", ""),
    ]);
    for (text, lemma) in [("本でした", "です"), ("来ました", "ます")] {
        let response = tap(&session, text, 1, true);
        let names = terms(&response);
        assert_eq!(names.first(), Some(&lemma), "{text}");
        assert_eq!(names.iter().filter(|&&name| name == lemma).count(), 1);
        let span = response.decision.highlight.unwrap().utf16;
        assert_eq!((span.start, span.end), (1, 3));
        assert_eq!(response.words[0].sections[0].articles[0].term, lemma);
        assert!(!terms(&tap(&session, text, 1, false)).contains(&lemma));
    }
}

#[test]
fn a_literal_fragment_of_the_next_token_cannot_outrank_the_particle() {
    let (_dir, session) = session(&[("無配", "むはい"), ("はい", "はい"), ("は", "は")]);
    let response = tap(&session, "トムはいつも", 2, true);
    assert_eq!(terms(&response)[0], "は");
    assert!(terms(&response).contains(&"はい"));
    assert_eq!(response.decision.highlight.unwrap().utf16.end, 3);
}

#[test]
fn a_normalized_verb_cannot_absorb_an_adjective_and_a_particle_before_the_copula() {
    let (_dir, session) = session_with_rules(&[
        ("忌む", "いむ", "v5"),
        ("じゃ", "じゃ", ""),
        ("んじゃ", "んじゃ", ""),
    ]);
    let response = tap(&session, "いーんじゃない", 3, true);
    assert_ne!(terms(&response)[0], "忌む");
}

#[test]
fn a_particles_own_inflection_or_stretch_still_names_it() {
    let (_dir, session) = session_with_rules(&[("ね", "ね", ""), ("ない", "ない", "adj-i")]);
    for (text, expected) in [("ね～", "ね"), ("なかった", "ない")] {
        let response = tap(&session, text, 0, true);
        assert_eq!(terms(&response)[0], expected);
        assert_eq!(
            response.decision.highlight.unwrap().utf8.end as usize,
            text.len()
        );
    }
}

#[test]
fn a_dictionary_pos_takes_precedence_over_a_matching_polite_lemma() {
    for (tag, expected) in [("n", false), ("сущ.", false), ("aux-v", true)] {
        let (_dir, session) = tagged_session(
            json!([
                ["増す", "ます", "", "v5", 0, ["increase"], 1, ""],
                ["ます", "ます", tag, "", 0, ["entry"], 2, ""],
            ]),
            json!([[tag, "partOfSpeech", 0, "", 0]]),
        );
        let response = tap(&session, "来ました", 1, true);
        assert_eq!(terms(&response).contains(&"ます"), expected, "{tag}");
        assert_eq!(response.decision.token.unwrap().lemma, "ます");
    }
}

#[test]
fn a_recovered_auxiliary_keeps_only_compatible_articles_and_hits() {
    let (_dir, session) = tagged_session(
        json!([
            ["ます", "ます", "n", "", 0, ["fish"], 1, ""],
            ["ます", "ます", "aux-v", "", 0, ["polite"], 2, ""],
        ]),
        json!([
            ["n", "partOfSpeech", 0, "", 0],
            ["aux-v", "partOfSpeech", 0, "", 0]
        ]),
    );
    let response = tap(&session, "来ました", 1, true);
    let card = &response.words[0];
    assert_eq!(card.hits.len(), 1);
    assert_eq!(card.sections[0].articles.len(), 1);
    assert_eq!(card.sections[0].articles[0].definition_tags, ["aux-v"]);
    assert_eq!(card.sections[0].tags.len(), 1);
}

#[test]
fn a_negative_adjective_can_complete_a_copula() {
    let (_dir, session) =
        session_with_rules(&[("じゃ", "じゃ", ""), ("じゃない", "じゃない", "adj-i")]);
    for text in ["じゃない", "じゃなかった"] {
        let response = tap(&session, text, 0, true);
        assert_eq!(terms(&response).first(), Some(&"じゃない"));
        assert_eq!(
            response.decision.highlight.unwrap().utf8.end as usize,
            text.len()
        );
    }
}
