//! `drop_particle_homophones`: a reader tap on a particle or an auxiliary that no dictionary lists shows none of its
//! homophones, while a dictionary that has the particle, a run of particles and a promoted expression keep their words.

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
        "やってみてーな" => &[
            ("やっ", "やる", ["動詞", "非自立可能"]),
            ("て", "て", ["助詞", "接続助詞"]),
            ("み", "みる", ["動詞", "非自立可能"]),
            ("てー", "て", ["助詞", "接続助詞"]),
            ("な", "な", ["助詞", "終助詞"]),
        ],
        "立って見る" => &[
            ("立っ", "立つ", ["動詞", "一般"]),
            ("て", "て", ["助詞", "接続助詞"]),
            ("見る", "見る", ["動詞", "非自立可能"]),
        ],
        "映画をみてーな" => &[
            ("映画", "映画", ["名詞", "普通名詞"]),
            ("を", "を", ["助詞", "格助詞"]),
            ("み", "みる", ["動詞", "非自立可能"]),
            ("てー", "て", ["助詞", "接続助詞"]),
            ("な", "な", ["助詞", "終助詞"]),
        ],
        "ギリースーツ" => &[
            ("ギリー", "ギリー", ["名詞", "普通名詞"]),
            ("スーツ", "スーツ", ["名詞", "普通名詞"]),
        ],
        "ダミーサークル" => &[
            ("ダミー", "ダミー", ["名詞", "普通名詞"]),
            ("サークル", "サークル", ["名詞", "普通名詞"]),
        ],
        "ヒットで" => &[
            ("ヒット", "ヒット", ["名詞", "普通名詞"]),
            ("で", "だ", ["助動詞", "*"]),
        ],
        "25時間" => &[
            ("25", "25", ["名詞", "数詞"]),
            ("時間", "時間", ["名詞", "普通名詞"]),
        ],
        "美味しかった~" => &[
            ("美味しかっ", "美味しい", ["形容詞", "一般"]),
            ("た", "た", ["助動詞", "*"]),
            ("~", "~", ["補助記号", "一般"]),
        ],
        "動いた" => &[
            ("動い", "動く", ["動詞", "一般"]),
            ("た", "た", ["助動詞", "*"]),
        ],
        "進んだ" => &[
            ("進ん", "進む", ["動詞", "一般"]),
            ("だ", "だ", ["助動詞", "*"]),
        ],
        "泳いた" => &[
            ("泳い", "泳ぐ", ["動詞", "一般"]),
            ("た", "た", ["助動詞", "*"]),
        ],
        "書いだ" => &[
            ("書い", "書く", ["動詞", "一般"]),
            ("だ", "だ", ["助動詞", "*"]),
        ],
        "動いだ" => &[
            ("動い", "動く", ["動詞", "一般"]),
            ("だ", "だ", ["助動詞", "*"]),
        ],
        "座って" => &[
            ("座っ", "座る", ["動詞", "一般"]),
            ("て", "て", ["助詞", "接続助詞"]),
        ],
        "違った" => &[
            ("違っ", "違う", ["動詞", "一般"]),
            ("た", "た", ["助動詞", "*"]),
        ],
        "違って" => &[
            ("違っ", "違う", ["動詞", "一般"]),
            ("て", "て", ["助詞", "接続助詞"]),
        ],
        "追っかけて" => &[
            ("追っかけ", "追っかける", ["動詞", "一般"]),
            ("て", "て", ["助詞", "接続助詞"]),
        ],
        "動きます" => &[
            ("動き", "動く", ["動詞", "一般"]),
            ("ます", "ます", ["助動詞", "*"]),
        ],
        "大教会" => &[
            ("大教", "大教", ["名詞", "普通名詞"]),
            ("会", "会", ["名詞", "普通名詞"]),
        ],
        "なれ" => &[("なれ", "なれ", ["代名詞", "*"])],
        "やれ" => &[("やれ", "やれ", ["感動詞", "一般"])],
        "やれ、困った" => &[
            ("やれ", "やれ", ["感動詞", "一般"]),
            ("、", "、", ["補助記号", "*"]),
            ("困っ", "困る", ["動詞", "一般"]),
            ("た", "た", ["助動詞", "*"]),
        ],
        "なれは" => &[
            ("なれ", "なれ", ["代名詞", "*"]),
            ("は", "は", ["助詞", "係助詞"]),
        ],
        "海へいこー" => &[
            ("海", "海", ["名詞", "普通名詞"]),
            ("へい", "へい", ["感動詞", "一般"]),
            ("こー", "こう", ["副詞", "*"]),
        ],
        "たゝかう" => &[
            ("た", "た", ["助動詞", "*"]),
            ("ゝ", "ゝ", ["記号", "*"]),
            ("かう", "買う", ["動詞", "一般"]),
        ],
        "たのしーい" => &[
            ("た", "た", ["助動詞", "*"]),
            ("の", "の", ["助詞", "*"]),
            ("しーい", "しーい", ["名詞", "*"]),
        ],
        "たかーい" => &[
            ("た", "た", ["助動詞", "*"]),
            ("かー", "かー", ["助詞", "終助詞"]),
            ("い", "い", ["助詞", "終助詞"]),
        ],
        "はやーい" => &[
            ("は", "は", ["助詞", "係助詞"]),
            ("やーい", "やーい", ["感動詞", "*"]),
        ],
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
                let stem = match surface {
                    "座っ" => Some(("座る", "スワッ", "五段-ラ行")),
                    "違っ" => Some(("違う", "チガッ", "五段-ワア行")),
                    "追っかけ" => Some(("追い掛ける", "オッカケ", "下一段-カ行")),
                    "泳い" => Some(("泳ぐ", "オヨイ", "五段-ガ行")),
                    "書い" => Some(("書く", "カイ", "五段-カ行")),
                    "動い" => Some(("動く", "ウゴイ", "五段-カ行")),
                    "進ん" => Some(("進む", "ススン", "五段-マ行")),
                    "動き" => Some(("動く", "ウゴキ", "五段-カ行")),
                    _ => None,
                };
                if let Some((normalized, reading, class)) = stem {
                    return Ok(AnalyzedToken::new(surface, span)
                        .with_lemma(lemma)
                        .with_normalized(normalized)
                        .with_reading(reading)
                        .with_pos(
                            [pos0, pos1, "*", "*", class, "連用形-一般"]
                                .map(String::from)
                                .to_vec(),
                        ));
                }
                if matches!(text, "違った" | "動いた" | "進んだ" | "泳いた" | "書いだ")
                {
                    return Ok(AnalyzedToken::new(surface, span)
                        .with_lemma(lemma)
                        .with_normalized("た")
                        .with_pos(
                            [pos0, pos1, "*", "*", "助動詞-タ", "終止形-一般"]
                                .map(String::from)
                                .to_vec(),
                        ));
                }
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
        .map(|word| word.term.as_str())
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
fn a_dictionary_entry_for_the_particle_keeps_every_word() {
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
    let word = &response.words[0];
    assert_eq!(word.hits.len(), 1);
    assert_eq!(word.sections[0].articles.len(), 1);
    assert_eq!(word.sections[0].articles[0].definition_tags, ["aux-v"]);
    assert_eq!(word.sections[0].tags.len(), 1);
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

#[test]
fn bare_imperatives_remain_alternatives_to_closed_class_readings() {
    let (_dir, session) = session_with_rules(&[
        ("慣れ", "なれ", ""),
        ("成る", "なる", "v5"),
        ("やれ", "やれ", ""),
        ("やる", "やる", "v5"),
    ]);
    for (text, literal, verb, contextual) in [
        ("なれ", "慣れ", "成る", "なれは"),
        ("やれ", "やれ", "やる", "やれ、困った"),
    ] {
        let bare = tap(&session, text, 0, true);
        assert_eq!(terms(&bare), [literal, verb]);
        assert_eq!(terms(&tap(&session, contextual, 0, true)), [literal]);
    }
}

#[test]
fn a_volitional_can_start_inside_a_misplaced_interjection() {
    for rows in [
        vec![("平行", "へいこう", ""), ("行く", "いく", "v5")],
        vec![("行く", "いく", "v5")],
    ] {
        let (_dir, session) = session_with_rules(&rows);
        let result = tap(&session, "海へいこー", 2, true);
        let word = result
            .words
            .iter()
            .find(|word| word.term == "行く")
            .unwrap();
        assert_eq!((word.span.utf16.start, word.span.utf16.end), (2, 5));
    }
}

#[test]
fn a_short_grammatical_token_does_not_split_a_normalized_word() {
    let (_dir, session) = session(&[
        ("た", "た"),
        ("は", "は"),
        ("戦う", "たたかう"),
        ("楽しい", "たのしい"),
        ("早い", "はやい"),
        ("はやーい", "はやーい"),
        ("高い", "たかい"),
        ("たかーい", "たかーい"),
    ]);
    for (text, expected) in [("たゝかう", "戦う"), ("たのしーい", "楽しい")] {
        let result = tap(&session, text, 0, true);
        assert_eq!(terms(&result)[0], expected, "{text}");
    }
    for (text, normalized) in [("はやーい", "早い"), ("たかーい", "高い")] {
        let result = tap(&session, text, 0, true);
        assert!(
            terms(&result).starts_with(&[text, normalized]),
            "{:?}",
            terms(&result)
        );
    }
}

#[test]
fn a_te_auxiliary_leads_its_section_without_losing_the_lexical_sense() {
    for tag in ["aux-v", "всп.гл."] {
        let (_dir, session) = tagged_session(
            json!([
                ["みる", "みる", "v1", "v1", 0, ["see"], 1, ""],
                ["みる", "みる", tag, "v1", 0, ["try"], 2, ""],
                ["見る", "みる", "v1", "v1", 0, ["see"], 3, ""],
                ["見る", "みる", tag, "v1", 0, ["try"], 4, ""],
            ]),
            json!([
                ["v1", "partOfSpeech", 0, "", 0],
                [tag, "partOfSpeech", 0, "", 0]
            ]),
        );
        for (text, context, first) in [
            ("立って見る", true, "v1"),
            ("映画をみてーな", true, "v1"),
            ("やってみてーな", false, "v1"),
            ("やってみてーな", true, tag),
        ] {
            let response = tap(&session, text, 3, context);
            let articles = &response.words[0].sections[0].articles;
            assert_eq!(articles.len(), 2);
            assert_eq!(articles[0].definition_tags, [first], "{text}");
        }
    }
}

#[test]
fn a_literal_compound_can_cross_a_noun_boundary_but_fragments_stay_hidden() {
    let (_dir, session) = session(&[("教会", "きょうかい"), ("教", "きょう")]);
    assert_eq!(terms(&tap(&session, "大教会", 1, true)), ["教会"]);
}

#[test]
fn an_emphatic_rewrite_must_not_absorb_a_separate_auxiliary() {
    let (_dir, session) = session(&[("ヒット", "ヒット"), ("ひとで", "ひとで")]);
    for at in 0..3 {
        assert_eq!(terms(&tap(&session, "ヒットで", at, true))[0], "ヒット");
    }
}

#[test]
fn a_width_folded_hour_cannot_split_the_duration_unit() {
    let (_dir, session) = session(&[("２５時", "にじゅうごじ"), ("時間", "じかん")]);
    assert_eq!(terms(&tap(&session, "25時間", 2, true))[0], "時間");
}

#[test]
fn a_separate_trailing_tilde_stays_outside_the_past_form() {
    let (_dir, session) = session_with_rules(&[("美味しい", "おいしい", "adj-i")]);
    let response = tap(&session, "美味しかった~", 0, true);
    assert_eq!(response.decision.highlight.unwrap().utf8.end, 18);
}

#[test]
fn recovered_past_requires_a_past_auxiliary() {
    let (_dir, session) = session(&[
        ("動く", "うごく"),
        ("進む", "すすむ"),
        ("書く", "かく"),
        ("泳ぐ", "およぐ"),
    ]);
    for (text, term, end) in [
        ("動いた", "動く", 9),
        ("進んだ", "進む", 9),
        ("動いだ", "動く", 6),
        ("書いだ", "書く", 6),
        ("泳いた", "泳ぐ", 6),
    ] {
        let response = tap(&session, text, 0, true);
        assert_eq!(response.words[0].term, term);
        assert_eq!(response.words[0].span.utf8.end, end);
        assert_eq!(response.decision.token.unwrap().span.utf8.end, 6);
    }
}

#[test]
fn recovered_stems_include_the_attached_te_or_polite_ending() {
    let (_dir, session) = session(&[
        ("座る", "すわる"),
        ("動く", "うごく"),
        ("追い掛ける", "おいかける"),
    ]);
    for (text, term) in [
        ("座って", "座る"),
        ("動きます", "動く"),
        ("追っかけて", "追い掛ける"),
    ] {
        let response = tap(&session, text, 0, true);
        assert_eq!(response.words[0].term, term);
        assert_eq!(response.words[0].span.utf8.end as usize, text.len());
        assert!(response.decision.token.unwrap().span.utf8.end < text.len() as u32);
    }
}

#[test]
fn a_rule_for_another_reading_does_not_block_the_matching_godan_lemma() {
    let (_dir, session) = session_with_rules(&[("違う", "たがう", "v5"), ("違う", "ちがう", "")]);
    for text in ["違って", "違った"] {
        let response = tap(&session, text, 0, true);
        assert_eq!(
            response
                .words
                .iter()
                .map(|w| w.reading.as_str())
                .collect::<Vec<_>>(),
            ["ちがう", "たがう"]
        );
        assert_eq!(response.words[0].span.utf8.end, 9);
        assert_eq!(tap(&session, text, 0, false).words[0].reading, "たがう");
    }
}

#[test]
fn a_shortened_crossing_reading_cannot_veto_the_literal_katakana_noun() {
    let (_dir, session) = session(&[
        ("りす", "りす"),
        ("スーツ", "スーツ"),
        ("見放く", "みさく"),
        ("サークル", "サークル"),
    ]);
    for (text, word, other) in [
        ("ギリースーツ", "スーツ", "りす"),
        ("ダミーサークル", "サークル", "見放く"),
    ] {
        for at in 3..text.chars().count() as u32 {
            let response = tap(&session, text, at, true);
            assert_eq!(terms(&response)[0], word, "{text} at {at}");
            if at == 3 {
                assert!(terms(&response).contains(&other));
            }
        }
    }
}
