use jp_dictionary::{
    Engine, Error, FormOfOptions, FormOfOutcome, ImportOptions, Importer, Inflection,
    InflectionClass, JapaneseLookupLimit, JapaneseLookupOptions, JapaneseLookupResults,
    JapaneseRanking, LookupAtOptions, LookupSession, MatchKind, NormalizationOptions,
    NormalizationRule, Utf8Offset,
};
use serde_json::{Value, json};
use std::{fs::File, io::Write, path::Path};
use zip::{ZipWriter, write::SimpleFileOptions};

fn row(term: &str, reading: &str, rules: &str) -> Value {
    json!([
        term,
        reading,
        null,
        rules,
        0,
        [format!("meaning: {term}")],
        1,
        ""
    ])
}
fn rows() -> Value {
    json!([
        row("食べる", "たべる", "v1"),
        row("書く", "かく", "v5"),
        row("泳ぐ", "およぐ", "v5"),
        row("話す", "はなす", "v5"),
        row("待つ", "まつ", "v5"),
        row("死ぬ", "しぬ", "v5"),
        row("遊ぶ", "あそぶ", "v5"),
        row("読む", "よむ", "v5"),
        row("帰る", "かえる", "v5"),
        row("買う", "かう", "v5"),
        row("行く", "いく", "v5"),
        row("する", "する", "vs"),
        row("来る", "くる", "vk"),
        row("勉強", "べんきょう", "vs"),
        row("高い", "たかい", "adj-i"),
        row("ある", "ある", "v5"),
        row("いい", "いい", "adj-i"),
        row("よい", "よい", "adj-i"),
        row("問う", "とう", "v5"),
        row("猫", "ねこ", ""),
        row("かわいい", "", "adj-i")
    ])
}
fn install(
    root: &Path,
    rows: Value,
    replace: Option<jp_dictionary::DictionaryId>,
) -> jp_dictionary::DictionaryInfo {
    let source = root.parent().unwrap().join("source.zip");
    let mut zip = ZipWriter::new(File::create(&source).unwrap());
    for (name, value) in [
        (
            "index.json",
            json!({"title":"synthetic", "revision":"1", "format":3}),
        ),
        ("term_bank_1.json", rows),
    ] {
        zip.start_file(name, SimpleFileOptions::default()).unwrap();
        zip.write_all(&serde_json::to_vec(&value).unwrap()).unwrap();
    }
    zip.finish().unwrap();
    Importer::new(root)
        .unwrap()
        .import_yomitan(
            source,
            &ImportOptions {
                dictionary_id: replace,
                ..Default::default()
            },
        )
        .unwrap()
}
fn lookup(session: &mut LookupSession, query: &str) -> JapaneseLookupResults {
    session
        .lookup_japanese(query, &JapaneseLookupOptions::default())
        .unwrap()
}

#[test]
fn kana_counterparts_find_katakana_only_entries_without_changing_exact_lookup_or_source_spans() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    install(
        &root,
        json!([
            row("キーンコーンカーンコーン", "キーンコーンカーンコーン", ""),
            row("コーヒー", "コーヒー", ""),
            row("ガー", "ガー", ""),
        ]),
        None,
    );
    let mut session = Engine::open(&root).unwrap().session().unwrap();
    let mut options = JapaneseLookupOptions::default();
    options.normalization = Some(NormalizationOptions::default());
    for (surface, term) in [
        ("きーんこーんかーんこーん", "キーンコーンカーンコーン"),
        ("こーひー", "コーヒー"),
        ("か\u{3099}ー", "ガー"),
    ] {
        assert!(session.lookup_exact(surface, 20).unwrap().hits.is_empty());
        let text = format!("🍡{surface}。");
        for (relative, _) in surface.char_indices().filter(|(_, c)| *c != '\u{3099}') {
            let result = session
                .lookup_japanese_at(
                    &text,
                    Utf8Offset::new(&text, 4 + relative).unwrap(),
                    &options,
                )
                .unwrap();
            let hit = result
                .hits
                .iter()
                .find(|h| h.hit.term == term && h.span.range() == (4..4 + surface.len()))
                .unwrap();
            assert!(
                hit.normalizations
                    .iter()
                    .any(|s| s.rule == NormalizationRule::HiraganaToKatakana)
            );
            assert_eq!(hit.normalizations.first().unwrap().from, surface);
            for pair in hit.normalizations.windows(2) {
                assert_eq!(pair[0].to, pair[1].from);
            }
        }
        options.normalization.as_mut().unwrap().hiragana_to_katakana = false;
        assert!(
            session
                .lookup_japanese(surface, &options)
                .unwrap()
                .hits
                .is_empty()
        );
        options.normalization.as_mut().unwrap().hiragana_to_katakana = true;
    }
    assert!(
        session
            .lookup_japanese("こーひー", &JapaneseLookupOptions::default())
            .unwrap()
            .hits
            .is_empty()
    );
    assert!(
        session
            .lookup_japanese("珈琲こーひー", &options)
            .unwrap()
            .hits
            .is_empty()
    );
}

#[test]
fn span_diversification_retains_short_ranges_before_truncation_and_preserves_the_first_hit() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    let mut entries: Vec<_> = (0..12)
        .map(|i| row(&format!("長語{i}"), "あねこ", ""))
        .collect();
    entries.push(row("猫", "ねこ", ""));
    install(&root, json!(entries), None);
    let mut session = Engine::open(&root).unwrap().session().unwrap();
    let text = "🍡あねこ。";
    let position = Utf8Offset::new(text, 7).unwrap();
    let mut options = JapaneseLookupOptions::default();
    options.limit = 3;
    let original = session
        .lookup_japanese_at(text, position, &options)
        .unwrap();
    assert!(original.hits.iter().all(|h| h.hit.term != "猫"));
    options.diversify_spans = true;
    let diverse = session
        .lookup_japanese_at(text, position, &options)
        .unwrap();
    assert_eq!(diverse.hits.len(), 3);
    assert_eq!(diverse.hits[0].hit.entry, original.hits[0].hit.entry);
    assert_eq!(diverse.hits[2].hit.term, "猫");
    assert_eq!(diverse.hits[2].span.range(), 7..13);
    assert_eq!(diverse.hits[1].hit.entry, original.hits[1].hit.entry);
    assert!(
        diverse
            .limits_reached
            .contains(&JapaneseLookupLimit::Results)
    );
    let first_order: Vec<_> = diverse
        .hits
        .iter()
        .map(|h| (h.hit.entry.clone(), h.span))
        .collect();
    for _ in 0..3 {
        let result = session
            .lookup_japanese_at(text, position, &options)
            .unwrap();
        assert_eq!(
            result
                .hits
                .iter()
                .map(|h| (h.hit.entry.clone(), h.span))
                .collect::<Vec<_>>(),
            first_order
        );
    }
    options.limit = 1;
    assert_eq!(
        session
            .lookup_japanese_at(text, position, &options)
            .unwrap()
            .hits[0]
            .hit
            .entry,
        original.hits[0].hit.entry
    );
    options.limit = 100;
    let all = session
        .lookup_japanese_at(text, position, &options)
        .unwrap();
    options.diversify_spans = false;
    let standard = session
        .lookup_japanese_at(text, position, &options)
        .unwrap();
    let keys = |result: JapaneseLookupResults| {
        result
            .hits
            .into_iter()
            .map(|h| (h.hit.entry.id().get(), h.span))
            .collect::<std::collections::HashSet<_>>()
    };
    assert_eq!(keys(all), keys(standard));
    options.diversify_spans = true;
    options.ranking = JapaneseRanking::SourceOrder;
    assert!(matches!(
        session.lookup_japanese_at(text, position, &options),
        Err(Error::InvalidLookupOptions(_))
    ));
}

#[test]
fn reverse_kana_is_a_fallback_to_existing_reading_and_inflection_and_does_not_join_mixed_scripts() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    install(
        &root,
        json!([
            scored_row("シャベル", "シャベル", "", "9999"),
            row("喋る", "しゃべる", "v5"),
            scored_row("ナレ", "ナレ", "", "9999"),
            row("成る", "なる", "v5"),
            row("デカンタ", "デカンタ", ""),
        ]),
        None,
    );
    let mut session = Engine::open(&root).unwrap().session().unwrap();
    let mut options = JapaneseLookupOptions::default();
    options.normalization = Some(NormalizationOptions::default());
    for ranking in [JapaneseRanking::Lexical, JapaneseRanking::SourceOrder] {
        options.ranking = ranking;
        for (query, expected) in [("しゃべる", "喋る"), ("なれ", "成る")] {
            let result = session.lookup_japanese(query, &options).unwrap();
            assert_eq!(result.hits[0].hit.term, expected);
            assert!(result.hits.iter().any(|h| {
                h.normalizations
                    .iter()
                    .any(|s| s.rule == NormalizationRule::HiraganaToKatakana)
            }));
        }
    }
    assert!(
        session
            .lookup_japanese("でカンタ", &options)
            .unwrap()
            .hits
            .is_empty()
    );
    assert_eq!(
        session.lookup_japanese("でかんた", &options).unwrap().hits[0]
            .hit
            .term,
        "デカンタ"
    );
}

#[test]
fn extended_morphology_recovers_conjectural_and_conjugated_apparent_desire() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    install(&root, rows(), None);
    let mut session = Engine::open(&root).unwrap().session().unwrap();
    for (query, lemma, reason) in [
        ("食べたがる", "食べる", Inflection::ApparentDesire),
        ("食べたがった", "食べる", Inflection::ApparentDesire),
        ("食べたがらない", "食べる", Inflection::ApparentDesire),
        ("食べたがらなかった", "食べる", Inflection::ApparentDesire),
        ("買いたがる", "買う", Inflection::ApparentDesire),
        ("したがる", "する", Inflection::ApparentDesire),
        ("来たがる", "来る", Inflection::ApparentDesire),
        ("食べるだろう", "食べる", Inflection::Conjectural),
        ("食べただろう", "食べる", Inflection::Conjectural),
        ("食べないだろう", "食べる", Inflection::Conjectural),
        ("食べなかったでしょう", "食べる", Inflection::Conjectural),
        ("書いただろう", "書く", Inflection::Conjectural),
        ("高かったでしょう", "高い", Inflection::Conjectural),
        ("高くないだろう", "高い", Inflection::Conjectural),
    ] {
        let found = lookup(&mut session, query);
        let hit = found
            .hits
            .iter()
            .find(|h| h.hit.term == lemma)
            .unwrap_or_else(|| panic!("{query} -> {lemma}: {found:?}"));
        assert_eq!(hit.span.range(), 0..query.len());
        assert!(hit.transformations.iter().any(|s| s.inflection == reason));
        let mut legacy = JapaneseLookupOptions::default();
        legacy.extended_morphology = false;
        assert!(
            !session
                .lookup_japanese(query, &legacy)
                .unwrap()
                .hits
                .iter()
                .any(|h| h.hit.term == lemma),
            "legacy unexpectedly accepts {query}"
        );
    }
    for query in [
        "食べますだろう",
        "食べてだろう",
        "高くてだろう",
        "食べるだろうだろう",
    ] {
        assert!(
            lookup(&mut session, query).hits.is_empty(),
            "accepted {query}"
        );
    }
    let text = "🍡食べたがった。";
    let found = session
        .lookup_japanese_at(
            text,
            Utf8Offset::new(text, 7).unwrap(),
            &JapaneseLookupOptions::default(),
        )
        .unwrap();
    let hit = found.hits.iter().find(|h| h.hit.term == "食べる").unwrap();
    assert_eq!(&text[hit.span.range()], "食べたがった");
}

#[test]
fn stem_morphology_recovers_stems_adverbs_and_the_short_causative() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    install(&root, rows(), None);
    let mut session = Engine::open(&root).unwrap().session().unwrap();
    let mut legacy = JapaneseLookupOptions::default();
    legacy.stem_morphology = false;
    for (query, lemma, reason) in [
        ("食べ", "食べる", Inflection::Continuative),
        ("書き", "書く", Inflection::Continuative),
        ("話し", "話す", Inflection::Continuative),
        ("勉強し", "勉強", Inflection::Continuative),
        ("来", "来る", Inflection::Continuative),
        ("書かれ", "書く", Inflection::Continuative),
        ("食べられ", "食べる", Inflection::Continuative),
        ("高く", "高い", Inflection::Adverbial),
        ("食べたく", "食べる", Inflection::Adverbial),
        ("食べなく", "食べる", Inflection::Adverbial),
        ("食べず", "食べる", Inflection::NegativeContinuative),
        ("書かず", "書く", Inflection::NegativeContinuative),
        ("せず", "する", Inflection::NegativeContinuative),
        ("勉強せず", "勉強", Inflection::NegativeContinuative),
        ("書かれず", "書く", Inflection::NegativeContinuative),
        ("高き", "高い", Inflection::Attributive),
        ("よき", "よい", Inflection::Attributive),
        ("食べそう", "食べる", Inflection::Appearance),
        ("書きそう", "書く", Inflection::Appearance),
        ("高そう", "高い", Inflection::Appearance),
        ("よさそう", "よい", Inflection::Appearance),
        ("食べなさそう", "食べる", Inflection::Appearance),
        ("買わす", "買う", Inflection::ShortCausative),
        ("死なす", "死ぬ", Inflection::ShortCausative),
        ("食べさす", "食べる", Inflection::ShortCausative),
        ("買わした", "買う", Inflection::ShortCausative),
    ] {
        let found = lookup(&mut session, query);
        let hit = found
            .hits
            .iter()
            .find(|h| h.hit.term == lemma)
            .unwrap_or_else(|| panic!("{query} -> {lemma}: {found:?}"));
        assert_eq!(hit.span.range(), 0..query.len());
        assert!(
            hit.transformations.iter().any(|s| s.inflection == reason),
            "{query}: {:?}",
            hit.transformations
        );
        assert!(
            !session
                .lookup_japanese(query, &legacy)
                .unwrap()
                .hits
                .iter()
                .any(|h| h.hit.term == lemma),
            "legacy unexpectedly accepts {query}"
        );
    }
    for query in ["猫し", "書きず", "高かず", "高す", "食べそうそう"] {
        let found = lookup(&mut session, query);
        assert!(found.hits.is_empty(), "accepted {query}: {found:?}");
    }
    // -てい is not read as a -ている stem, and -て stays a te-form only.
    for query in ["食べてい", "食べて"] {
        assert!(
            lookup(&mut session, query).hits.iter().all(|h| !h
                .transformations
                .iter()
                .any(|s| s.inflection == Inflection::Continuative)),
            "{query}"
        );
    }
}

#[test]
fn connective_morphology_recovers_conditionals_listing_and_excess() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    install(&root, rows(), None);
    let mut session = Engine::open(&root).unwrap().session().unwrap();
    let mut legacy = JapaneseLookupOptions::default();
    legacy.connective_morphology = false;
    for (query, lemma, reason) in [
        ("書けば", "書く", Inflection::Conditional),
        ("行けば", "行く", Inflection::Conditional),
        ("食べれば", "食べる", Inflection::Conditional),
        ("すれば", "する", Inflection::Conditional),
        ("勉強すれば", "勉強", Inflection::Conditional),
        ("来れば", "来る", Inflection::Conditional),
        ("高ければ", "高い", Inflection::Conditional),
        ("食べなければ", "食べる", Inflection::Conditional),
        ("食べたら", "食べる", Inflection::PastConditional),
        ("書いたら", "書く", Inflection::PastConditional),
        ("読んだら", "読む", Inflection::PastConditional),
        ("行ったら", "行く", Inflection::PastConditional),
        ("したら", "する", Inflection::PastConditional),
        ("高かったら", "高い", Inflection::PastConditional),
        ("食べたり", "食べる", Inflection::Representative),
        ("遊んだり", "遊ぶ", Inflection::Representative),
        ("高かったり", "高い", Inflection::Representative),
        ("食べちゃ", "食べる", Inflection::ContractedTeWa),
        ("読んじゃ", "読む", Inflection::ContractedTeWa),
        ("書いちゃ", "書く", Inflection::ContractedTeWa),
        ("食べながら", "食べる", Inflection::Simultaneous),
        ("書きながら", "書く", Inflection::Simultaneous),
        ("しながら", "する", Inflection::Simultaneous),
        ("食べすぎる", "食べる", Inflection::Excessive),
        ("食べすぎた", "食べる", Inflection::Excessive),
        ("食べ過ぎる", "食べる", Inflection::Excessive),
        ("書きすぎ", "書く", Inflection::Excessive),
        ("高すぎる", "高い", Inflection::Excessive),
        ("よさすぎる", "よい", Inflection::Excessive),
    ] {
        let found = lookup(&mut session, query);
        let hit = found
            .hits
            .iter()
            .find(|h| h.hit.term == lemma)
            .unwrap_or_else(|| panic!("{query} -> {lemma}: {found:?}"));
        assert_eq!(hit.span.range(), 0..query.len());
        assert!(
            hit.transformations.iter().any(|s| s.inflection == reason),
            "{query}: {:?}",
            hit.transformations
        );
        assert!(
            !session
                .lookup_japanese(query, &legacy)
                .unwrap()
                .hits
                .iter()
                .any(|h| h.hit.term == lemma),
            "legacy unexpectedly accepts {query}"
        );
    }
    for query in ["猫すれば", "高けば", "猫じゃ", "書けばば", "食べればだろう"]
    {
        let found = lookup(&mut session, query);
        assert!(found.hits.is_empty(), "accepted {query}: {found:?}");
    }
}

#[test]
fn auxiliary_and_kansai_morphology_recover_auxiliaries_suffixes_and_dialect() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    install(&root, rows(), None);
    let mut session = Engine::open(&root).unwrap().session().unwrap();
    let mut all = JapaneseLookupOptions::default();
    assert!(!all.kansai_morphology, "Kansai forms are opt-in");
    all.kansai_morphology = true;
    let mut legacy = JapaneseLookupOptions::default();
    legacy.auxiliary_morphology = false;
    for (query, lemma, reason) in [
        ("食べちまう", "食べる", Inflection::Completion),
        ("読んじまった", "読む", Inflection::Completion),
        ("食べなさい", "食べる", Inflection::PoliteImperative),
        ("書きなさい", "書く", Inflection::PoliteImperative),
        ("しなさい", "する", Inflection::PoliteImperative),
        ("書かぬ", "書く", Inflection::ClassicalNegative),
        ("食べぬ", "食べる", Inflection::ClassicalNegative),
        ("せぬ", "する", Inflection::ClassicalNegative),
        ("書かざる", "書く", Inflection::ClassicalNegative),
        ("書かねば", "書く", Inflection::Conditional),
        ("食べねば", "食べる", Inflection::Conditional),
        ("せねば", "する", Inflection::Conditional),
        ("書かん", "書く", Inflection::Negative),
        ("食べん", "食べる", Inflection::Negative),
        ("勉強せん", "勉強", Inflection::Negative),
        ("行くまい", "行く", Inflection::NegativeVolitional),
        ("食べまい", "食べる", Inflection::NegativeVolitional),
        ("食べるまい", "食べる", Inflection::NegativeVolitional),
        ("すまい", "する", Inflection::NegativeVolitional),
        ("高さ", "高い", Inflection::Nominalized),
        ("よさ", "よい", Inflection::Nominalized),
        ("かわいげ", "かわいい", Inflection::Seeming),
        ("食べやがる", "食べる", Inflection::Contemptuous),
        ("書きやがった", "書く", Inflection::Contemptuous),
        ("食べてください", "食べる", Inflection::PoliteRequest),
        ("読んでください", "読む", Inflection::PoliteRequest),
        ("書いて下さい", "書く", Inflection::PoliteRequest),
        ("食べてみる", "食べる", Inflection::Attempt),
        ("書いてみた", "書く", Inflection::Attempt),
        ("読んで見る", "読む", Inflection::Attempt),
        ("食べていく", "食べる", Inflection::DirectionalAway),
        ("買っていった", "買う", Inflection::DirectionalAway),
        ("食べてくる", "食べる", Inflection::DirectionalToward),
        ("買ってきた", "買う", Inflection::DirectionalToward),
        ("食べて来た", "食べる", Inflection::DirectionalToward),
        ("食べてあげる", "食べる", Inflection::Benefactive),
        ("書いてあげた", "書く", Inflection::Benefactive),
        ("食べへん", "食べる", Inflection::KansaiNegative),
        ("書かへん", "書く", Inflection::KansaiNegative),
        ("書けへん", "書く", Inflection::KansaiNegative),
        ("せえへん", "する", Inflection::KansaiNegative),
        ("けえへん", "来る", Inflection::KansaiNegative),
        ("買うて", "買う", Inflection::Te),
        ("買うた", "買う", Inflection::Past),
        ("買うたら", "買う", Inflection::PastConditional),
    ] {
        let found = session.lookup_japanese(query, &all).unwrap();
        let hit = found
            .hits
            .iter()
            .find(|h| h.hit.term == lemma)
            .unwrap_or_else(|| panic!("{query} -> {lemma}: {found:?}"));
        assert_eq!(hit.span.range(), 0..query.len());
        assert!(
            hit.transformations.iter().any(|s| s.inflection == reason),
            "{query}: {:?}",
            hit.transformations
        );
        assert!(
            !session
                .lookup_japanese(query, &legacy)
                .unwrap()
                .hits
                .iter()
                .any(|h| h.hit.term == lemma),
            "legacy unexpectedly accepts {query}"
        );
    }
    for query in [
        "猫さ",
        "食べてく",
        "書きまい",
        "猫へん",
        "書くへん",
        "高ぬ",
        "書いてみるみる",
    ] {
        let found = session.lookup_japanese(query, &all).unwrap();
        assert!(found.hits.is_empty(), "accepted {query}: {found:?}");
    }
}

#[test]
fn extended_morphology_obeys_depth_and_dictionary_class_constraints() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    install(
        &root,
        json!([row("食べる", "たべる", "v1"), row("猫", "ねこ", "")]),
        None,
    );
    let mut session = Engine::open(&root).unwrap().session().unwrap();
    let query = "食べたがらなかっただろう";
    let mut shallow = JapaneseLookupOptions::default();
    shallow.max_depth = 4;
    let bounded = session.lookup_japanese(query, &shallow).unwrap();
    assert!(bounded.hits.is_empty());
    assert!(bounded.limits_reached.contains(&JapaneseLookupLimit::Depth));
    // The default depth of six explains the five steps.
    assert!(
        lookup(&mut session, query)
            .hits
            .iter()
            .any(|h| h.hit.term == "食べる")
    );
    let mut options = JapaneseLookupOptions::default();
    options.max_depth = 8;
    assert!(
        session
            .lookup_japanese(query, &options)
            .unwrap()
            .hits
            .iter()
            .any(|h| h.hit.term == "食べる")
    );
    assert!(lookup(&mut session, "猫だろう").hits.is_empty());
}

fn scored_row(term: &str, reading: &str, rules: &str, score: &str) -> Value {
    let mut entry = row(term, reading, rules);
    entry[4] = serde_json::from_str(score).unwrap();
    entry
}

#[test]
fn lexical_ranking_finds_late_high_scores_before_the_result_limit() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    let mut entries: Vec<_> = (0..100)
        .map(|i| scored_row(&format!("旧語{i}"), "でんしゃ", "", "99"))
        .collect();
    entries.push(scored_row("電車", "でんしゃ", "", "200"));
    install(&root, json!(entries), None);
    let mut session = Engine::open(&root).unwrap().session().unwrap();
    let mut options = JapaneseLookupOptions::default();
    options.limit = 1;
    let ranked = session.lookup_japanese("でんしゃ", &options).unwrap();
    assert_eq!(ranked.hits[0].hit.term, "電車");
    assert_eq!(ranked.limits_reached, [JapaneseLookupLimit::Results]);
    options.max_candidates = 1;
    let bounded = session.lookup_japanese("でんしゃ", &options).unwrap();
    assert_eq!(bounded.hits[0].hit.term, "電車");
    assert_eq!(
        bounded.limits_reached,
        [JapaneseLookupLimit::RankingCandidates]
    );
    options.max_candidates = 4096;
    assert_eq!(
        session.lookup_exact("でんしゃ", 1).unwrap().hits[0].term,
        "旧語0"
    );
    options.ranking = JapaneseRanking::SourceOrder;
    assert_eq!(
        session.lookup_japanese("でんしゃ", &options).unwrap().hits[0]
            .hit
            .term,
        "旧語0"
    );
}

#[test]
fn lexical_sql_order_preserves_integer_precision_and_prefers_exact_spelling() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    install(
        &root,
        json!([
            scored_row("旧", "せい", "", "9007199254740992"),
            scored_row("新", "せい", "", "9007199254740993"),
            scored_row("為", "ため", "", "200"),
            scored_row("ため", "ため", "", "-0.5"),
        ]),
        None,
    );
    let mut session = Engine::open(&root).unwrap().session().unwrap();
    let mut options = JapaneseLookupOptions::default();
    options.limit = 1;
    assert_eq!(
        session.lookup_japanese("せい", &options).unwrap().hits[0]
            .hit
            .term,
        "新"
    );
    let exact = session.lookup_japanese("ため", &options).unwrap();
    assert_eq!(exact.hits[0].hit.term, "ため");
    assert_eq!(exact.hits[0].hit.matched_as, MatchKind::Both);
}

#[test]
fn lexical_ranking_compares_direct_and_derived_articles_on_the_same_source_span() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    install(
        &root,
        json!([
            scored_row("出来た", "できた", "", "0"),
            scored_row("出来る", "できる", "v1", "200"),
        ]),
        None,
    );
    let mut session = Engine::open(&root).unwrap().session().unwrap();
    let text = "🍡出来た。";
    let mut options = JapaneseLookupOptions::default();
    options.limit = 1;
    let found = session
        .lookup_japanese_at(text, Utf8Offset::new(text, 7).unwrap(), &options)
        .unwrap();
    assert_eq!(found.hits[0].hit.term, "出来る");
    assert_eq!(found.hits[0].span.range(), 4..13);
    assert_eq!(
        found.hits[0].transformations[0].inflection,
        Inflection::Past
    );
    options.ranking = JapaneseRanking::SourceOrder;
    assert_eq!(
        session
            .lookup_japanese_at(text, Utf8Offset::new(text, 7).unwrap(), &options)
            .unwrap()
            .hits[0]
            .hit
            .term,
        "出来た"
    );
}

#[test]
fn lexical_preferences_do_not_promote_a_different_normalized_span() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    install(
        &root,
        json!([
            scored_row("シャツ", "シャツ", "", "1"),
            scored_row("医者", "いしゃ", "", "1000"),
        ]),
        None,
    );
    let mut session = Engine::open(&root).unwrap().session().unwrap();
    let mut options = JapaneseLookupOptions::default();
    // Without the script boundary, いｼｬ still reaches 医者 as a lower alternative.
    options.normalization = Some(NormalizationOptions::context_retrieval_v3());
    let text = "白いｼｬﾂを着る。";
    let found = session
        .lookup_japanese_at(text, Utf8Offset::new(text, 6).unwrap(), &options)
        .unwrap();
    assert_eq!(found.hits[0].hit.term, "シャツ");
    assert_eq!(found.hits[0].span.range(), 6..15);
    assert!(found.hits.iter().any(|hit| hit.hit.term == "医者"));
}

#[test]
fn orthographic_normalization_folds_variants_width_and_emphasis_but_keeps_script_boundaries() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    install(
        &root,
        json!([
            row("国", "くに", ""),
            row("株式会社", "かぶしきがいしゃ", ""),
            row("Tシャツ", "ティーシャツ", ""),
            row("月", "つき", ""),
            row("すごい", "すごい", "adj-i"),
            row("急ぐ", "いそぐ", "v5"),
            row("タクシー", "タクシー", ""),
            row("やった", "やった", "")
        ]),
        None,
    );
    let mut session = Engine::open(&root).unwrap().session().unwrap();
    let mut options = JapaneseLookupOptions::default();
    options.normalization = Some(NormalizationOptions::default());
    for (query, term, rule) in [
        ("國", "国", NormalizationRule::KanjiVariant),
        ("㍿", "株式会社", NormalizationRule::Nfkc),
        ("Ｔシャツ", "Tシャツ", NormalizationRule::Nfkc),
        ("⽉", "月", NormalizationRule::Nfkc),
        ("やっっった", "やった", NormalizationRule::EmphaticSequence),
        ("すご〜い", "すごい", NormalizationRule::EmphaticSequence),
    ] {
        let found = session.lookup_japanese(query, &options).unwrap();
        let hit = found
            .hits
            .iter()
            .find(|h| h.hit.term == term)
            .unwrap_or_else(|| panic!("{query} -> {term}: {found:?}"));
        assert!(
            hit.normalizations.iter().any(|step| step.rule == rule),
            "{query}: {:?}",
            hit.normalizations
        );
        let mut legacy = options.clone();
        legacy.normalization = Some(NormalizationOptions::context_retrieval_v3());
        assert!(
            !session
                .lookup_japanese(query, &legacy)
                .unwrap()
                .hits
                .iter()
                .any(|h| h.hit.term == term),
            "legacy unexpectedly accepts {query}"
        );
    }

    // Tap lookup keeps 〜 and ㍿ inside the source span once they normalize to word text.
    for (text, term) in [("すご〜いね", "すごい"), ("㍿の", "株式会社")] {
        let found = session
            .lookup_japanese_at(text, Utf8Offset::new(text, 0).unwrap(), &options)
            .unwrap();
        assert_eq!(found.hits[0].hit.term, term, "{text}: {found:?}");
    }

    // 急いで|ﾀｸｼｰ: the katakana word is not read as hiragana after the te-form.
    let text = "急いでﾀｸｼｰ";
    let at = |options: &JapaneseLookupOptions, session: &mut jp_dictionary::LookupSession| {
        session
            .lookup_japanese_at(text, Utf8Offset::new(text, 0).unwrap(), options)
            .unwrap()
            .hits
            .iter()
            .filter(|h| h.span.end().get() > "急いで".len())
            .count()
    };
    assert_eq!(at(&options, &mut session), 0);
    let mut legacy = options.clone();
    legacy.normalization = Some(NormalizationOptions::context_retrieval_v3());
    assert!(
        at(&legacy, &mut session) > 0,
        "the v3 profile crossed the boundary"
    );
}

#[test]
fn lexical_pool_exhaustion_is_explicit_and_dictionary_scores_do_not_cross_installations() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    install(&root, json!([scored_row("旧", "ねこ", "", "0")]), None);
    install(
        &root,
        json!([scored_row("ねこ", "ねこ", "", "1000000")]),
        None,
    );
    let mut session = Engine::open(&root).unwrap().session().unwrap();
    let mut options = JapaneseLookupOptions::default();
    let found = session.lookup_japanese("ねこ", &options).unwrap();
    assert_eq!(found.hits[0].hit.term, "旧");
    assert!(!found.truncated());
    options.max_candidates = 1;
    let bounded = session.lookup_japanese("ねこ", &options).unwrap();
    assert_eq!(bounded.hits[0].hit.term, "旧");
    assert_eq!(
        bounded.limits_reached,
        [JapaneseLookupLimit::RankingCandidates]
    );
}

#[test]
fn finds_a_fixed_set_of_basic_conjugations_and_keeps_explainable_traces() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    install(&root, rows(), None);
    let mut session = Engine::open(&root).unwrap().session().unwrap();
    let cases = [
        ("食べます", "食べる"),
        ("食べました", "食べる"),
        ("食べません", "食べる"),
        ("食べませんでした", "食べる"),
        ("食べた", "食べる"),
        ("食べて", "食べる"),
        ("食べない", "食べる"),
        ("食べなかった", "食べる"),
        ("書きました", "書く"),
        ("泳ぎました", "泳ぐ"),
        ("話しました", "話す"),
        ("待ちました", "待つ"),
        ("死にました", "死ぬ"),
        ("遊びました", "遊ぶ"),
        ("読みました", "読む"),
        ("帰りました", "帰る"),
        ("買いました", "買う"),
        ("書いた", "書く"),
        ("泳いだ", "泳ぐ"),
        ("話した", "話す"),
        ("待った", "待つ"),
        ("死んだ", "死ぬ"),
        ("遊んだ", "遊ぶ"),
        ("読んだ", "読む"),
        ("帰った", "帰る"),
        ("買った", "買う"),
        ("行った", "行く"),
        ("書いて", "書く"),
        ("泳いで", "泳ぐ"),
        ("話して", "話す"),
        ("待って", "待つ"),
        ("死んで", "死ぬ"),
        ("遊んで", "遊ぶ"),
        ("読んで", "読む"),
        ("帰って", "帰る"),
        ("買って", "買う"),
        ("行って", "行く"),
        ("書かない", "書く"),
        ("泳がない", "泳ぐ"),
        ("話さない", "話す"),
        ("待たない", "待つ"),
        ("死なない", "死ぬ"),
        ("遊ばない", "遊ぶ"),
        ("読まない", "読む"),
        ("帰らない", "帰る"),
        ("買わない", "買う"),
        ("しました", "する"),
        ("した", "する"),
        ("して", "する"),
        ("しない", "する"),
        ("しなかった", "する"),
        ("来ました", "来る"),
        ("来た", "来る"),
        ("来て", "来る"),
        ("来ない", "来る"),
        ("来なかった", "来る"),
        ("きました", "来る"),
        ("こない", "来る"),
        ("勉強しました", "勉強"),
        ("勉強しなかった", "勉強"),
        ("高かった", "高い"),
        ("高くない", "高い"),
        ("高くなかった", "高い"),
        ("高くて", "高い"),
        ("高いです", "高い"),
        ("高くなかったです", "高い"),
        ("よかった", "よい"),
        ("問うた", "問う"),
        ("問うて", "問う"),
        ("いいです", "いい"),
        ("かわいかった", "かわいい"),
        ("食べられる", "食べる"),
        ("食べれる", "食べる"),
        ("食べられた", "食べる"),
        ("食べさせる", "食べる"),
        ("食べさせられた", "食べる"),
        ("食べさせられなかった", "食べる"),
        ("食べたい", "食べる"),
        ("食べたかった", "食べる"),
        ("食べたくなかった", "食べる"),
        ("食べよう", "食べる"),
        ("食べろ", "食べる"),
        ("食べている", "食べる"),
        ("食べてる", "食べる"),
        ("食べていなかった", "食べる"),
        ("食べちゃった", "食べる"),
        ("食べちゃわなかった", "食べる"),
        ("食べといた", "食べる"),
        ("書ける", "書く"),
        ("書けなかった", "書く"),
        ("書かれる", "書く"),
        ("書かせる", "書く"),
        ("書かせられた", "書く"),
        ("書かされた", "書く"),
        ("書きたい", "書く"),
        ("書こう", "書く"),
        ("書け", "書く"),
        ("書いている", "書く"),
        ("書いてる", "書く"),
        ("読んじゃった", "読む"),
        ("読んでおいた", "読む"),
        ("行っている", "行く"),
        ("行っちゃう", "行く"),
        ("勉強できる", "勉強"),
        ("勉強される", "勉強"),
        ("勉強させる", "勉強"),
        ("勉強したい", "勉強"),
        ("勉強しよう", "勉強"),
        ("勉強しろ", "勉強"),
        ("勉強せよ", "勉強"),
        ("来られる", "来る"),
        ("来れる", "来る"),
        ("こられる", "来る"),
        ("来させる", "来る"),
        ("来たい", "来る"),
        ("来よう", "来る"),
        ("来い", "来る"),
        ("こい", "来る"),
    ];
    for (surface, lemma) in cases {
        let found = lookup(&mut session, surface);
        assert!(!found.truncated(), "{surface}: {:?}", found.limits_reached);
        let hit = found
            .hits
            .iter()
            .find(|hit| hit.hit.term == lemma)
            .unwrap_or_else(|| panic!("{surface} → {lemma}: {found:?}"));
        assert_eq!(hit.span.range(), 0..surface.len());
        assert_eq!(hit.transformations.first().unwrap().from, surface);
        for pair in hit.transformations.windows(2) {
            assert_eq!(pair[0].to, pair[1].from);
        }
        let key = &hit.transformations.last().unwrap().to;
        assert!(key == &hit.hit.term || key == &hit.hit.reading);
        assert!(
            !session
                .load_article(&hit.hit.entry)
                .unwrap()
                .meanings()
                .is_empty()
        );
    }
    let negative_past = lookup(&mut session, "食べなかった");
    let hit = negative_past
        .hits
        .iter()
        .find(|hit| hit.hit.term == "食べる")
        .unwrap();
    assert_eq!(
        hit.transformations
            .iter()
            .map(|step| step.inflection)
            .collect::<Vec<_>>(),
        [Inflection::Past, Inflection::Negative]
    );
    assert_eq!(
        hit.transformations.last().unwrap().required_class,
        InflectionClass::Ichidan
    );
    let reading = lookup(&mut session, "たべました");
    assert_eq!(reading.hits[0].hit.matched_as, MatchKind::Reading);
    let causative_passive = lookup(&mut session, "食べさせられた");
    let cp_hit = causative_passive
        .hits
        .iter()
        .find(|hit| hit.hit.term == "食べる" && hit.transformations.len() == 3)
        .unwrap();
    assert_eq!(
        cp_hit
            .transformations
            .iter()
            .map(|step| step.inflection)
            .collect::<Vec<_>>(),
        [Inflection::Past, Inflection::Passive, Inflection::Causative]
    );
}

#[test]
fn rejects_wrong_missing_and_prefix_only_rule_tags_before_applying_the_result_limit() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    let mut entries: Vec<_> = (0..30)
        .map(|_| row("食べる", "たべる", "noun v10 v1-like"))
        .collect();
    entries.push(row("食べる", "たべる", "v5"));
    entries.push(row("食べる", "たべる", ""));
    entries.push(row("食べる", "たべる", " v5\tv1\nextra\r\u{000b}\u{000c}"));
    let info = install(&root, json!(entries), None);
    let mut session = Engine::open(&root).unwrap().session().unwrap();
    let mut options = JapaneseLookupOptions::default();
    options.limit = 1;
    let found = session.lookup_japanese("食べました", &options).unwrap();
    assert_eq!(found.hits.len(), 1);
    assert!(!found.truncated());
    assert_eq!(found.hits[0].hit.source.row, 33);
    assert_eq!(found.hits[0].hit.entry.snapshot(), &info.snapshot_id);
    assert_eq!(session.lookup_exact("食べる", 100).unwrap().hits.len(), 33);
    // The same POS filter applies to effective readings, not just written terms.
    assert_eq!(
        session
            .lookup_japanese("たべました", &options)
            .unwrap()
            .hits[0]
            .hit
            .source
            .row,
        33
    );
}

#[test]
fn negative_examples_do_not_guess_unlisted_exceptions_or_reapply_incompatible_rules() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    install(&root, rows(), None);
    let mut session = Engine::open(&root).unwrap().session().unwrap();
    for query in [
        "猫ました",
        "あらない",
        "有らない",
        "行いた",
        "行いて",
        "行いている",
        "行いちゃう",
        "問った",
        "問って",
        "問っている",
        "いかった",
        "いくない",
        "食べましたです",
        "食べるました",
        "食べられさせる",
        "話さされる",
        "ｶｷﾏｼﾀ",
        "unknown",
    ] {
        assert!(lookup(&mut session, query).hits.is_empty(), "{query}");
    }
}

#[test]
fn preserves_original_spans_at_every_character_after_emoji_including_auxiliary_endings() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    install(&root, rows(), None);
    let mut session = Engine::open(&root).unwrap().session().unwrap();
    let surface = "食べなかったです";
    let text = format!("🧑‍💻{surface}。");
    let start = "🧑‍💻".len();
    for (relative, _) in surface.char_indices() {
        let found = session
            .lookup_japanese_at(
                &text,
                Utf8Offset::new(&text, start + relative).unwrap(),
                &JapaneseLookupOptions::default(),
            )
            .unwrap();
        assert_eq!(found.hits[0].hit.term, "食べる");
        let hit = found
            .hits
            .iter()
            .find(|hit| {
                hit.hit.term == "食べる" && hit.span.range() == (start..start + surface.len())
            })
            .unwrap_or_else(|| panic!("tap {relative}: {found:?}"));
        assert_eq!(&text[hit.span.range()], surface);
        assert_eq!(hit.transformations.len(), 3);
    }
    assert!(
        session
            .lookup_japanese_at(
                &text,
                Utf8Offset::new(&text, 0).unwrap(),
                &JapaneseLookupOptions::default()
            )
            .unwrap()
            .hits
            .is_empty()
    );
    let stale_offset = Utf8Offset::new("ascii", 1).unwrap();
    assert!(matches!(
        session.lookup_japanese_at("猫", stale_offset, &JapaneseLookupOptions::default()),
        Err(Error::InvalidPosition { .. })
    ));
    assert!(matches!(
        session.lookup_japanese_at(
            "猫",
            Utf8Offset::new("猫", 3).unwrap(),
            &JapaneseLookupOptions::default()
        ),
        Err(Error::InvalidPosition { .. })
    ));
}

#[test]
fn prefers_direct_hits_and_keeps_distinct_ranges_in_a_reproducible_order() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    let mut entries = rows();
    entries
        .as_array_mut()
        .unwrap()
        .push(row("食べました", "", ""));
    // A multi-class dictionary row still receives the applicable Godan analysis.
    entries
        .as_array_mut()
        .unwrap()
        .push(row("かえる", "", "v1 v5"));
    install(&root, entries, None);
    let mut session = Engine::open(&root).unwrap().session().unwrap();
    let direct = lookup(&mut session, "食べました");
    assert!(direct.hits[0].transformations.is_empty());
    assert_eq!(direct.hits[0].hit.term, "食べました");
    let query = "かえった";
    let found = lookup(&mut session, query);
    assert!(found.hits.iter().any(|hit| hit.hit.term == "かえる"));
    assert!(found.hits.iter().filter(|hit|hit.hit.term=="かえる").all(|hit|hit.transformations.last().unwrap().required_class==InflectionClass::Godan));
    for _ in 0..5 {
        let again = lookup(&mut session, query);
        assert_eq!(format!("{:?}", found), format!("{:?}", again));
    }
    let text = "あああ";
    let extra = temporary.path().join("repeated");
    install(
        &extra,
        json!([row("ああ", "", ""), row("あ", "", "")]),
        None,
    );
    let mut repeated = Engine::open(extra).unwrap().session().unwrap();
    let hits = repeated
        .lookup_japanese_at(
            text,
            Utf8Offset::new(text, 3).unwrap(),
            &JapaneseLookupOptions::default(),
        )
        .unwrap();
    assert_eq!(
        hits.hits
            .iter()
            .map(|hit| hit.span.range())
            .collect::<Vec<_>>(),
        [0..6, 3..9, 3..6]
    );
    assert_eq!(hits.hits[0].hit.entry, hits.hits[1].hit.entry);
}

#[test]
fn distinguishes_depth_generation_source_length_and_result_limits() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    install(&root, rows(), None);
    let mut session = Engine::open(&root).unwrap().session().unwrap();
    let mut options = JapaneseLookupOptions::default();
    options.max_depth = 0;
    let stopped = session.lookup_japanese("食べました", &options).unwrap();
    assert!(stopped.hits.is_empty());
    assert_eq!(stopped.limits_reached, [JapaneseLookupLimit::Depth]);
    options.max_depth = 1;
    assert!(
        session
            .lookup_japanese("食べました", &options)
            .unwrap()
            .hits
            .iter()
            .any(|hit| hit.hit.term == "食べる")
    );
    let stopped = session.lookup_japanese("食べなかった", &options).unwrap();
    assert!(stopped.hits.iter().all(|hit| hit.hit.term != "食べる"));
    assert!(stopped.limits_reached.contains(&JapaneseLookupLimit::Depth));
    options.max_depth = 3;
    options.max_candidates = 1;
    let stopped = session.lookup_japanese("食べました", &options).unwrap();
    assert_eq!(stopped.candidates_generated, 1);
    assert_eq!(stopped.limits_reached, [JapaneseLookupLimit::Candidates]);
    options.max_candidates = 4096;
    let complete = session.lookup_japanese("食べました", &options).unwrap();
    options.max_candidates = complete.candidates_generated;
    assert!(
        !session
            .lookup_japanese("食べました", &options)
            .unwrap()
            .truncated()
    );
    options.max_candidates = 4096;
    options.max_source_candidates = 1;
    let text = "未知猫";
    let stopped = session
        .lookup_japanese_at(text, Utf8Offset::new(text, 6).unwrap(), &options)
        .unwrap();
    assert!(stopped.hits.is_empty());
    assert!(
        stopped
            .limits_reached
            .contains(&JapaneseLookupLimit::SourceCandidates)
    );
    options.max_word_chars = 2;
    assert_eq!(
        session
            .lookup_japanese("食べました", &options)
            .unwrap()
            .limits_reached,
        [JapaneseLookupLimit::WordLength]
    );
    options.max_word_chars = 32;
    options.limit = 1;
    let found = session.lookup_japanese("食べました", &options).unwrap();
    assert_eq!(found.hits.len(), 1);
    assert!(!found.truncated());
    install(&root, json!([row("食べる", "", "v1")]), None);
    let mut multiple = Engine::open(&root).unwrap().session().unwrap();
    assert_eq!(
        multiple
            .lookup_japanese("食べました", &options)
            .unwrap()
            .limits_reached,
        [JapaneseLookupLimit::Results]
    );
}

#[test]
fn validates_options_and_cancellation_without_changing_exact_search_behavior() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    install(&root, rows(), None);
    let mut session = Engine::open(&root).unwrap().session().unwrap();
    let mut options = JapaneseLookupOptions::default();
    for limit in [0, usize::MAX] {
        options.limit = limit;
        assert!(matches!(
            session.lookup_japanese("食べました", &options),
            Err(Error::InvalidLimit)
        ));
    }
    options.limit = 20;
    for invalid in [0, 65537, usize::MAX] {
        options.max_candidates = invalid;
        assert!(matches!(
            session.lookup_japanese("食べました", &options),
            Err(Error::InvalidLookupOptions(_))
        ));
    }
    options.max_candidates = 4096;
    for invalid in [0, 65537, usize::MAX] {
        options.max_source_candidates = invalid;
        assert!(matches!(
            session.lookup_japanese("食べました", &options),
            Err(Error::InvalidLookupOptions(_))
        ));
    }
    options.max_source_candidates = 1024;
    for invalid in [0, 257, usize::MAX] {
        options.max_word_chars = invalid;
        assert!(matches!(
            session.lookup_japanese("食べました", &options),
            Err(Error::InvalidLookupOptions(_))
        ));
    }
    options.max_word_chars = 32;
    options.max_depth = 9;
    assert!(session.lookup_japanese("食べました", &options).is_err());
    options.max_depth = 3;
    options.cancellation.cancel();
    assert!(matches!(
        session.lookup_japanese("食べました", &options),
        Err(Error::Cancelled)
    ));
    assert!(
        session
            .lookup_exact("食べました", 20)
            .unwrap()
            .hits
            .is_empty()
    );
    assert!(
        session
            .lookup_at(
                "食べました",
                Utf8Offset::new("食べました", 0).unwrap(),
                &LookupAtOptions::default()
            )
            .unwrap()
            .hits
            .is_empty()
    );
    assert!(lookup(&mut session, "").hits.is_empty());
    let text = "未".repeat(1_000_000);
    let bounded = session
        .lookup_japanese_at(
            &text,
            Utf8Offset::new(&text, 1_500_000).unwrap(),
            &JapaneseLookupOptions::default(),
        )
        .unwrap();
    assert_eq!(bounded.source_candidates, 528);
    // Each all-kanji span is also tried as an Ichidan stem.
    assert_eq!(bounded.candidates_generated, 1056);
    assert_eq!(bounded.limits_reached, [JapaneseLookupLimit::WordLength]);
}

#[test]
fn remains_header_only_and_uses_the_sessions_old_rules_after_replacement() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    let info = install(&root, rows(), None);
    let mut old = Engine::open(&root).unwrap().session().unwrap();
    let connection = rusqlite::Connection::open(
        root.join("snapshots")
            .join(info.snapshot_id.as_str())
            .join("dictionary.sqlite3"),
    )
    .unwrap();
    connection
        .execute("UPDATE bodies SET json='broken-json'", [])
        .unwrap();
    let found = lookup(&mut old, "食べました");
    assert_eq!(found.hits[0].hit.term, "食べる");
    assert!(old.load_article(&found.hits[0].hit.entry).is_err());
    install(
        &root,
        json!([row("食べる", "たべる", "")]),
        Some(info.dictionary_id),
    );
    assert_eq!(
        lookup(&mut old, "食べました").hits[0].hit.entry.snapshot(),
        &info.snapshot_id
    );
    let mut new = Engine::open(&root).unwrap().session().unwrap();
    assert!(lookup(&mut new, "食べました").hits.is_empty());
    assert_eq!(new.lookup_exact("食べる", 20).unwrap().hits.len(), 1);
}

#[test]
fn can_explicitly_or_inline_resolve_a_deinflected_entry_with_shared_budgets() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    let alias = json!([
        "喰べる",
        "",
        null,
        "v1",
        0,
        [["食べる", ["variant"]]],
        1,
        ""
    ]);
    let second_alias = json!([
        "喰べる",
        "くべる",
        null,
        "v1",
        0,
        [["食べる", ["second-variant"]]],
        2,
        ""
    ]);
    install(
        &root,
        json!([alias, second_alias, row("食べる", "たべる", "v1")]),
        None,
    );
    let mut session = Engine::open(&root).unwrap().session().unwrap();
    let found = lookup(&mut session, "喰べました");
    assert!(found.hits[0].form_of.is_empty());
    assert_eq!(found.form_of_links_read, 0);
    assert_eq!(found.form_of_targets_followed, 0);
    let hit = &found.hits[0];
    let resolved = session
        .resolve_form_of(&hit.hit.entry, &FormOfOptions::default())
        .unwrap();
    assert!(matches!(resolved.paths[0].outcome, FormOfOutcome::Terminal));
    assert_eq!(resolved.paths[0].steps[0].target.term, "食べる");
    assert_eq!(hit.span.range(), 0.."喰べました".len());
    assert_eq!(hit.transformations[0].from, "喰べました");

    let mut options = JapaneseLookupOptions::default();
    options.form_of = Some(FormOfOptions::default());
    let inline = session.lookup_japanese("喰べました", &options).unwrap();
    assert!(!inline.truncated());
    assert_eq!(inline.form_of_links_read, 2);
    assert_eq!(inline.form_of_targets_followed, 2);
    assert_eq!(inline.hits[0].span.range(), 0.."喰べました".len());
    assert_eq!(inline.hits[0].form_of[0].steps[0].target.term, "食べる");
    assert!(matches!(
        inline.hits[0].form_of[0].outcome,
        FormOfOutcome::Terminal
    ));

    // The FormOf budget is shared across all hits of the request, not reset per hit.
    let mut link_limited = FormOfOptions::default();
    link_limited.max_links = 1;
    options.form_of = Some(link_limited);
    let truncated_links = session.lookup_japanese("喰べました", &options).unwrap();
    assert!(truncated_links.truncated());
    assert_eq!(
        truncated_links.limits_reached,
        [JapaneseLookupLimit::FormOfLinks]
    );
    assert_eq!(truncated_links.form_of_links_read, 1);
    assert!(matches!(
        truncated_links.hits[1].form_of[0].outcome,
        FormOfOutcome::LinkLimit(_)
    ));

    let mut depth_limited = FormOfOptions::default();
    depth_limited.max_depth = 0;
    options.form_of = Some(depth_limited);
    let truncated_depth = session.lookup_japanese("喰べました", &options).unwrap();
    assert_eq!(
        truncated_depth.limits_reached,
        [JapaneseLookupLimit::FormOfDepth]
    );

    let mut invalid_form_of = FormOfOptions::default();
    invalid_form_of.max_links = 0;
    options.form_of = Some(invalid_form_of);
    assert!(matches!(
        session.lookup_japanese("喰べました", &options),
        Err(Error::InvalidLookupOptions(_))
    ));
}

#[test]
fn cli_search_and_search_at_show_transformation_paths_without_changing_lookup() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    install(&root, rows(), None);
    let run = |args: &[&str]| {
        let mut command = std::process::Command::new(env!("CARGO_BIN_EXE_jpdict"));
        command.arg(args[0]).arg(&root).args(&args[1..]);
        command.output().unwrap()
    };
    for args in [
        vec!["search", "食べました"],
        vec!["search-at", "7", "🍡食べました。"],
    ] {
        let output = run(&args);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(stdout.contains("食べました → 食べる"), "{stdout}");
        assert!(stdout.contains("PolitePast, v1"));
        assert!(stdout.contains("meaning: 食べる"));
    }
    let norm_output = run(&["search", "ｶｷﾏｼﾀ"]);
    assert!(norm_output.status.success());
    let norm_stdout = String::from_utf8_lossy(&norm_output.stdout);
    assert!(
        norm_stdout.contains("ｶｷﾏｼﾀ → カキマシタ (HalfwidthKatakana)"),
        "{norm_stdout}"
    );
    assert!(
        norm_stdout.contains("カキマシタ → かきました (KatakanaToHiragana)"),
        "{norm_stdout}"
    );
    assert!(
        norm_stdout.contains("かきました → かく (PolitePast, v5)"),
        "{norm_stdout}"
    );
    assert!(!run(&["search-at", "1", "🍡食べました。"]).status.success());
    assert!(
        String::from_utf8_lossy(&run(&["lookup", "食べました"]).stdout)
            .contains("Ничего не найдено")
    );
}

#[test]
fn normalizes_orthographic_variants_with_explainable_steps_and_original_utf8_spans() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    let mut custom_rows = rows();
    custom_rows.as_array_mut().unwrap().extend([
        row("人人", "ひとびと", ""),
        row("時時", "ときどき", ""),
        row("すずしい", "すずしい", "adj-i"),
        row("すごい", "すごい", "adj-i"),
    ]);
    install(&root, custom_rows, None);
    let mut session = Engine::open(&root).unwrap().session().unwrap();

    // Normalization is opt-in: default options keep strict surface matching (Variant B).
    assert!(
        session
            .lookup_japanese("ｶｷﾏｼﾀ", &JapaneseLookupOptions::default())
            .unwrap()
            .hits
            .is_empty()
    );

    let mut with_norm = JapaneseLookupOptions::default();
    with_norm.normalization = Some(NormalizationOptions::default());

    // Halfwidth katakana + voiced mark + katakana-to-hiragana + deinflection.
    // "ｵﾖｷﾞﾏｼﾀ。" has 7 halfwidth chars before '。' (21 UTF-8 bytes) collapsing into 6 kana chars.
    let hw_text = "🍡ｵﾖｷﾞﾏｼﾀ。";
    let hw_found = session
        .lookup_japanese_at(hw_text, Utf8Offset::new(hw_text, 4).unwrap(), &with_norm)
        .unwrap();
    assert!(!hw_found.truncated());
    let oyogu = hw_found
        .hits
        .iter()
        .find(|hit| hit.hit.term == "泳ぐ")
        .unwrap();
    assert_eq!(oyogu.span.range(), 4..(4 + "ｵﾖｷﾞﾏｼﾀ".len()));
    assert_eq!(&hw_text[oyogu.span.range()], "ｵﾖｷﾞﾏｼﾀ");
    assert_eq!(
        oyogu
            .normalizations
            .iter()
            .map(|step| (&step.from[..], &step.to[..], step.rule))
            .collect::<Vec<_>>(),
        vec![
            (
                "ｵﾖｷﾞﾏｼﾀ",
                "オヨギマシタ",
                NormalizationRule::HalfwidthKatakana
            ),
            (
                "オヨギマシタ",
                "およぎました",
                NormalizationRule::KatakanaToHiragana
            ),
        ]
    );
    assert_eq!(oyogu.transformations.len(), 1);
    assert_eq!(oyogu.transformations[0].inflection, Inflection::PolitePast);

    // Combining dakuten (U+3099) on decomposed kana preserves original span and respects cluster boundaries.
    let decomposed = "およき\u{3099}ました";
    let decomp_found = session.lookup_japanese(decomposed, &with_norm).unwrap();
    let decomp_hit = decomp_found
        .hits
        .iter()
        .find(|hit| hit.hit.term == "泳ぐ")
        .unwrap();
    assert_eq!(decomp_hit.span.range(), 0..decomposed.len());
    assert_eq!(
        decomp_hit.normalizations[0].rule,
        NormalizationRule::CombiningVoicing
    );

    // Prefix spans that split a base character from its trailing voicing mark (U+FF9E / U+3099)
    // must not normalize: "ｶｸﾞ" is カグ, so its prefix "ｶｸ" must not normalize to "かく" (書く).
    let voiced_cluster = "ｶｸ\u{ff9e}";
    let cluster_tap = Utf8Offset::new(voiced_cluster, 0).unwrap();
    let cluster_found = session
        .lookup_japanese_at(voiced_cluster, cluster_tap, &with_norm)
        .unwrap();
    assert!(cluster_found.hits.is_empty(), "{cluster_found:#?}");

    // Iteration marks: 々, ゝ/ゞ, ヽ/ヾ.
    for (surface, expected_term, expected_rules) in [
        ("人々", "人人", vec![NormalizationRule::IterationMarks]),
        ("時々", "時時", vec![NormalizationRule::IterationMarks]),
        (
            "すゞしい",
            "すずしい",
            vec![NormalizationRule::IterationMarks],
        ),
        (
            "スヾシイ",
            "すずしい",
            vec![
                NormalizationRule::KatakanaToHiragana,
                NormalizationRule::IterationMarks,
            ],
        ),
    ] {
        let found = session.lookup_japanese(surface, &with_norm).unwrap();
        let hit = found
            .hits
            .iter()
            .find(|hit| hit.hit.term == expected_term)
            .unwrap_or_else(|| panic!("missing {expected_term} for {surface}: {found:#?}"));
        assert_eq!(hit.span.range(), 0..surface.len());
        assert_eq!(
            hit.normalizations
                .iter()
                .map(|step| step.rule)
                .collect::<Vec<_>>(),
            expected_rules
        );
    }

    // Prolonged sound mark (ー) in hiragana/colloquial forms + deinflection.
    for (surface, expected_term, expected_inflections) in [
        ("すごーい", "すごい", vec![]),
        ("たかーい", "高い", vec![]),
        ("かこー", "書く", vec![Inflection::Volitional]),
        ("たべよー", "食べる", vec![Inflection::Volitional]),
    ] {
        let found = session.lookup_japanese(surface, &with_norm).unwrap();
        let hit = found
            .hits
            .iter()
            .find(|hit| {
                hit.hit.term == expected_term
                    && hit
                        .transformations
                        .iter()
                        .map(|step| step.inflection)
                        .collect::<Vec<_>>()
                        == expected_inflections
            })
            .unwrap_or_else(|| {
                panic!(
                    "missing {expected_term} ({expected_inflections:?}) for {surface}: {found:#?}"
                )
            });
        assert_eq!(hit.span.range(), 0..surface.len());
        assert!(
            hit.normalizations
                .iter()
                .any(|step| step.rule == NormalizationRule::ProlongedSound)
        );
    }

    // Disabling a specific normalization flag prevents that transformation.
    let mut no_prolonged = JapaneseLookupOptions::default();
    let mut norm_opts = NormalizationOptions::default();
    norm_opts.prolonged_sound = false;
    no_prolonged.normalization = Some(norm_opts);
    assert!(
        session
            .lookup_japanese("すごーい", &no_prolonged)
            .unwrap()
            .hits
            .is_empty()
    );
}

#[test]
fn batched_lookup_preserves_distinct_spans_multi_dictionary_order_and_early_stop_counts() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    let first = install(
        &root,
        json!([
            row("食べる", "たべる", "noun"),
            row("食べる", "たべる", "v1"),
            row("めま", "めま", "")
        ]),
        None,
    );
    let second = install(
        &root,
        json!([
            row("食べる", "たべる", "v5"),
            row("食べる", "たべる", "v1"),
            row("ました", "ました", "")
        ]),
        None,
    );
    let mut session = Engine::open(&root).unwrap().session().unwrap();
    let text = "食べました食べました";
    let tap = Utf8Offset::new(text, "食べました".len()).unwrap();
    let full = session
        .lookup_japanese_at(text, tap, &JapaneseLookupOptions::default())
        .unwrap();
    assert!(!full.truncated());
    let taberu_hits: Vec<_> = full
        .hits
        .iter()
        .filter(|hit| hit.hit.term == "食べる" && hit.span.range() == (15..30))
        .collect();
    assert_eq!(taberu_hits.len(), 2);
    assert_eq!(taberu_hits[0].hit.entry.snapshot(), &first.snapshot_id);
    assert_eq!(taberu_hits[0].hit.source.row, 2);
    assert_eq!(taberu_hits[1].hit.entry.snapshot(), &second.snapshot_id);
    assert_eq!(taberu_hits[1].hit.source.row, 2);
    assert_eq!(taberu_hits[0].span.range(), 15..30);
    assert_eq!(taberu_hits[1].span.range(), 15..30);

    // SourceOrder can stop early; lexical ranking must inspect later paths.
    let mut options = JapaneseLookupOptions::default();
    options.ranking = JapaneseRanking::SourceOrder;
    options.limit = 1;
    let limited = session.lookup_japanese_at(text, tap, &options).unwrap();
    assert_eq!(limited.hits.len(), 1);
    assert_eq!(limited.hits[0].hit.entry.snapshot(), &first.snapshot_id);
    assert_eq!(limited.limits_reached, [JapaneseLookupLimit::Results]);
    assert!(limited.candidates_searched < full.candidates_searched);
}

/// Looks up each query alone and checks that the whole query is explained as `lemma` by exactly these steps, outermost first.
fn assert_whole_chains(session: &mut LookupSession, cases: &[(&str, &str, &[Inflection])]) {
    for &(query, lemma, steps) in cases {
        let found = lookup(session, query);
        let hit = found
            .hits
            .iter()
            .find(|h| h.hit.term == lemma && h.span.range() == (0..query.len()))
            .unwrap_or_else(|| panic!("{query} -> {lemma}: {found:?}"));
        let shown: Vec<_> = hit.transformations.iter().map(|s| s.inflection).collect();
        assert_eq!(shown, steps, "{query}");
    }
}

#[test]
fn a_chain_of_five_and_six_steps_is_explained_to_the_dictionary_form() {
    use Inflection::*;
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    install(&root, rows(), None);
    let mut session = Engine::open(&root).unwrap().session().unwrap();
    assert_whole_chains(
        &mut session,
        &[
            (
                "食べさせられたくなかった",
                "食べる",
                &[Past, Negative, Desiderative, Passive, Causative],
            ),
            (
                "食べさせられたくなかったです",
                "食べる",
                &[
                    AdjectivePolite,
                    Past,
                    Negative,
                    Desiderative,
                    Passive,
                    Causative,
                ],
            ),
        ],
    );
}

#[test]
fn polite_volitional_and_polite_te_form_follow_the_polite_stem() {
    use Inflection::*;
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    install(&root, rows(), None);
    let mut session = Engine::open(&root).unwrap().session().unwrap();
    assert_whole_chains(
        &mut session,
        &[
            ("食べましょう", "食べる", &[PoliteVolitional]),
            ("行きましょう", "行く", &[PoliteVolitional]),
            ("書きましょう", "書く", &[PoliteVolitional]),
            ("しましょう", "する", &[PoliteVolitional]),
            ("来ましょう", "来る", &[PoliteVolitional]),
            ("食べまして", "食べる", &[PoliteTe]),
            ("読みまして", "読む", &[PoliteTe]),
            ("しまして", "する", &[PoliteTe]),
        ],
    );
}

#[test]
fn polite_negative_forms_of_an_i_adjective_use_ku_arimasen() {
    use Inflection::*;
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    install(&root, rows(), None);
    let mut session = Engine::open(&root).unwrap().session().unwrap();
    assert_whole_chains(
        &mut session,
        &[
            ("高くありません", "高い", &[PoliteNegative]),
            ("高くありませんでした", "高い", &[PoliteNegativePast]),
            ("よくありません", "よい", &[PoliteNegative]),
            (
                "食べたくありませんでした",
                "食べる",
                &[PoliteNegativePast, Desiderative],
            ),
        ],
    );
    for query in ["猫くありません", "食べくありません"] {
        assert!(
            lookup(&mut session, query)
                .hits
                .iter()
                .all(|h| h.span.range() != (0..query.len())),
            "{query} is not a predicate"
        );
    }
}

#[test]
fn honorific_verbs_take_the_i_stem_before_masu_and_in_the_imperative() {
    use Inflection::*;
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    install(
        &root,
        json!([
            row("いらっしゃる", "いらっしゃる", "v5"),
            row("なさる", "なさる", "v5"),
            row("くださる", "くださる", "v5"),
            row("下さる", "くださる", "v5"),
            row("おっしゃる", "おっしゃる", "v5"),
            row("仰る", "おっしゃる", "v5"),
            row("ござる", "ござる", "v5"),
            row("帰る", "かえる", "v5")
        ]),
        None,
    );
    let mut session = Engine::open(&root).unwrap().session().unwrap();
    assert_whole_chains(
        &mut session,
        &[
            ("いらっしゃいます", "いらっしゃる", &[Polite]),
            ("いらっしゃいました", "いらっしゃる", &[PolitePast]),
            ("いらっしゃいません", "いらっしゃる", &[PoliteNegative]),
            ("いらっしゃいませ", "いらっしゃる", &[PoliteImperative]),
            ("いらっしゃいましょう", "いらっしゃる", &[PoliteVolitional]),
            ("いらっしゃい", "いらっしゃる", &[Imperative]),
            ("なさいます", "なさる", &[Polite]),
            ("なさいませんでした", "なさる", &[PoliteNegativePast]),
            ("なさい", "なさる", &[Imperative]),
            ("くださいました", "くださる", &[PolitePast]),
            ("下さいました", "下さる", &[PolitePast]),
            ("ください", "くださる", &[Imperative]),
            ("おっしゃいます", "おっしゃる", &[Polite]),
            ("仰いました", "仰る", &[PolitePast]),
            ("ございます", "ござる", &[Polite]),
            ("ございました", "ござる", &[PolitePast]),
            ("帰ります", "帰る", &[Polite]),
        ],
    );
}

#[test]
fn the_humble_progressive_oru_is_explained_like_iru() {
    use Inflection::*;
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    install(&root, rows(), None);
    let mut session = Engine::open(&root).unwrap().session().unwrap();
    assert_whole_chains(
        &mut session,
        &[
            ("食べております", "食べる", &[Polite, Progressive]),
            ("しております", "する", &[Polite, Progressive]),
            ("買っておりました", "買う", &[PolitePast, Progressive]),
            ("読んでおります", "読む", &[Polite, Progressive]),
            ("書いておる", "書く", &[Progressive]),
        ],
    );
}

#[test]
fn a_te_compound_wraps_a_causative_or_passive_stem() {
    use Inflection::*;
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    install(&root, rows(), None);
    let mut session = Engine::open(&root).unwrap().session().unwrap();
    assert_whole_chains(
        &mut session,
        &[
            ("食べさせている", "食べる", &[Progressive, Causative]),
            ("食べさせられている", "食べる", &[Progressive, Passive, Causative]),
            ("書かされていた", "書く", &[Past, Progressive, CausativePassive]),
            ("読まされてしまった", "読む", &[Past, Completion, CausativePassive]),
            ("書かせておけば", "書く", &[Conditional, Preparation, Causative]),
            ("食べられている", "食べる", &[Progressive, Passive]),
        ],
    );
    for query in ["猫させている", "書いてみるみる"] {
        let found = lookup(&mut session, query);
        assert!(
            found.hits.iter().all(|h| h.span.range() != (0..query.len())),
            "accepted {query}: {found:?}"
        );
    }
}

#[test]
fn a_negative_request_is_one_step_from_the_dictionary_form() {
    use Inflection::*;
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    install(
        &root,
        json!([
            row("食べる", "たべる", "v1"),
            row("書く", "かく", "v5"),
            row("泳ぐ", "およぐ", "v5"),
            row("する", "する", "vs"),
            row("来る", "くる", "vk"),
            row("ある", "ある", "v5"),
            row("薙ぐ", "なぐ", "v5")
        ]),
        None,
    );
    let mut session = Engine::open(&root).unwrap().session().unwrap();
    assert_whole_chains(
        &mut session,
        &[
            ("食べないでください", "食べる", &[NegativeRequest]),
            ("食べないで下さい", "食べる", &[NegativeRequest]),
            ("書かないでください", "書く", &[NegativeRequest]),
            ("泳がないでください", "泳ぐ", &[NegativeRequest]),
            ("しないでください", "する", &[NegativeRequest]),
            ("来ないでください", "来る", &[NegativeRequest]),
            ("こないでください", "来る", &[NegativeRequest]),
            // Alone, ないでください is still the request of 薙ぐ (薙いでください); the verb in front belongs to the context.
            ("ないでください", "薙ぐ", &[PoliteRequest]),
        ],
    );
    // ある has no negative stem ら + ない.
    let found = lookup(&mut session, "あらないでください");
    assert!(
        found.hits.iter().all(|h| h.hit.term != "ある" || h.span.range() != (0.."あらないでください".len())),
        "{found:?}"
    );
}
