//! 連濁 (rendaku): the second element of a compound is voiced, so 蟹 (かに) is written ガニ in 越前ガニ.
//! The policy is off by default; with it a tap on a voiced kana that follows another element of the same
//! word also searches the unvoiced spelling, after every untransformed hit of the same span.

use crate::common;
use jp_dictionary::CancellationToken;
use jp_dictionary::{
    Engine, ImportOptions, Importer, JapaneseLookupOptions, LookupSession, NormalizationOptions,
    NormalizationRule, Utf8Offset,
};
use serde_json::{Value, json};

fn setup(rows: Value) -> (tempfile::TempDir, LookupSession) {
    let directory = tempfile::tempdir().unwrap();
    let archive = directory.path().join("rendaku.zip");
    common::write_zip(
        &archive,
        common::index("rendaku"),
        &[("term_bank_1.json", serde_json::to_vec(&rows).unwrap())],
    );
    let root = directory.path().join("store");
    Importer::new(&root)
        .unwrap()
        .import_yomitan(archive, &ImportOptions::default())
        .unwrap();
    (directory, Engine::open(root).unwrap().session().unwrap())
}

fn options(rendaku: bool) -> JapaneseLookupOptions {
    let mut options = JapaneseLookupOptions::default();
    options.normalization = Some(NormalizationOptions::default());
    options.experimental.rendaku = rendaku;
    options
}

fn tap(
    session: &LookupSession,
    text: &str,
    at: &str,
    rendaku: bool,
) -> Vec<(String, String, bool)> {
    let position = Utf8Offset::new(text, text.find(at).unwrap()).unwrap();
    session
        .lookup_japanese_at(
            text,
            position,
            &options(rendaku),
            &CancellationToken::default(),
        )
        .unwrap()
        .hits
        .iter()
        .map(|hit| {
            (
                text[hit.span.range()].to_owned(),
                hit.hit.term.clone(),
                hit.normalizations
                    .iter()
                    .any(|step| step.rule == NormalizationRule::Rendaku),
            )
        })
        .collect()
}

fn crab_and_particle() -> Value {
    json!([
        ["蟹", "かに", "", "", 0, ["crab"], 1, ""],
        ["が", "が", "", "", 0, ["subject particle"], 2, ""],
        ["か", "か", "", "", 0, ["question particle"], 3, ""]
    ])
}

#[test]
fn a_voiced_katakana_tail_of_a_compound_finds_the_unvoiced_entry() {
    let (_dir, session) = setup(crab_and_particle());
    let hits = tap(&session, "越前ガニのシーズン", "ガニ", true);
    assert_eq!(
        hits[0],
        ("ガニ".to_owned(), "蟹".to_owned(), true),
        "{hits:?}"
    );
}

#[test]
fn a_voiced_hiragana_tail_of_a_compound_finds_the_unvoiced_entry() {
    let (_dir, session) = setup(crab_and_particle());
    let hits = tap(&session, "越前がにのシーズン", "がに", true);
    assert_eq!(
        hits[0],
        ("がに".to_owned(), "蟹".to_owned(), true),
        "{hits:?}"
    );
}

#[test]
fn rendaku_is_off_by_default() {
    let (_dir, session) = setup(crab_and_particle());
    let hits = tap(&session, "越前ガニのシーズン", "ガニ", false);
    assert!(hits.iter().all(|(_, _, rendaku)| !rendaku), "{hits:?}");
    assert!(hits.iter().all(|(_, term, _)| term != "蟹"), "{hits:?}");
}

#[test]
fn nothing_is_voiced_back_after_hiragana() {
    // の before ガニ is a particle, not the first element of a compound.
    let (_dir, session) = setup(crab_and_particle());
    let hits = tap(&session, "これはのガニです", "ガニ", true);
    assert!(hits.iter().all(|(_, term, _)| term != "蟹"), "{hits:?}");
}

#[test]
fn a_single_character_is_never_voiced_back() {
    // 本が: the particle が must not become か.
    let (_dir, session) = setup(crab_and_particle());
    let hits = tap(&session, "本がある", "が", true);
    assert!(hits.iter().all(|(_, _, rendaku)| !rendaku), "{hits:?}");
}

#[test]
fn rendaku_hits_follow_the_untransformed_hits_of_the_same_span() {
    let (_dir, session) = setup(json!([
        ["ガニ", "がに", "", "", 0, ["literal"], 1, ""],
        ["蟹", "かに", "", "", 9999, ["voiced back"], 2, ""]
    ]));
    let hits = tap(&session, "越前ガニのシーズン", "ガニ", true);
    let literal = hits.iter().position(|(_, term, _)| term == "ガニ").unwrap();
    let voiced = hits.iter().position(|(_, term, _)| term == "蟹").unwrap();
    assert!(literal < voiced, "{hits:?}");
}

#[test]
fn rendaku_hits_of_a_longer_span_follow_a_word_that_already_matched() {
    // 広告ビラに: ビラ is a word as written. ビラに voiced back is ひらに, which must not outrank ビラ.
    let (_dir, session) = setup(json!([
        ["ビラ", "びら", "", "", 0, ["flyer"], 1, ""],
        ["平に", "ひらに", "", "", 0, ["humbly"], 2, ""]
    ]));
    let hits = tap(&session, "広告ビラにも", "ビラ", true);
    assert_eq!(hits[0].1, "ビラ", "{hits:?}");
    let humbly = hits.iter().position(|(_, term, _)| term == "平に");
    assert!(humbly.is_none_or(|index| index > 0), "{hits:?}");
}

#[test]
fn a_demoted_rendaku_word_is_still_returned() {
    // 支援室だより: だよ matched as written, but 便り is the word. It stays in the list, after だよ.
    let (_dir, session) = setup(json!([
        ["だよ", "だよ", "", "", 0, ["it is"], 1, ""],
        ["便り", "たより", "", "", 0, ["news"], 2, ""]
    ]));
    let hits = tap(&session, "支援室だより", "だより", true);
    let plain = hits.iter().position(|(_, term, _)| term == "だよ").unwrap();
    let voiced = hits
        .iter()
        .position(|(_, term, _)| term == "便り")
        .expect("kept");
    assert!(plain < voiced, "{hits:?}");
}

#[test]
fn rendaku_may_extend_past_a_single_matched_character() {
    // ガ alone is the particle; ガニ voiced back is the only longer word.
    let (_dir, session) = setup(crab_and_particle());
    let hits = tap(&session, "越前ガニのシーズン", "ガニ", true);
    assert_eq!(hits[0].1, "蟹", "{hits:?}");
}

#[test]
fn rendaku_hits_never_precede_a_hit_as_written_at_the_same_start() {
    // 年ごとに: 毎に matches as written; ことに voiced back gives 殊に and 異に. The shorter 毎 (ごと) is still a
    // hit as written and goes before both of them.
    let (_dir, session) = setup(json!([
        ["毎に", "ごとに", "", "", 0, ["each time"], 1, ""],
        ["毎", "ごと", "", "", 0, ["every"], 2, ""],
        ["殊に", "ことに", "", "", 0, ["especially"], 3, ""],
        ["異に", "ことに", "", "", 0, ["differently"], 4, ""]
    ]));
    let hits = tap(&session, "1年ごとに", "ごと", true);
    let every = hits.iter().position(|(_, term, _)| term == "毎").unwrap();
    for voiced in ["殊に", "異に"] {
        let at = hits
            .iter()
            .position(|(_, term, _)| term == voiced)
            .expect("kept");
        assert!(every < at, "{hits:?}");
    }
}

#[test]
fn rendaku_of_a_span_that_starts_before_the_tap_follows_a_word_as_written() {
    // コールドビール tapped on ビ: ドビール voiced back is トビール, which reads as 飛び入る.
    let (_dir, session) = setup(json!([
        ["ビール", "びーる", "", "", 0, ["beer"], 1, ""],
        ["飛び入る", "とびいる", "", "", 0, ["jump in"], 2, ""]
    ]));
    let hits = tap(&session, "コールドビールと", "ビール", true);
    assert_eq!(hits[0].1, "ビール", "{hits:?}");
}
