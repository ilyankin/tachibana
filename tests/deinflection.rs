use jp_dictionary::CancellationToken;
use jp_dictionary::{
    Engine, Error, FormOfOptions, FormOfOutcome, ImportOptions, Importer, Inflection,
    InflectionClass, JapaneseLookupLimit, JapaneseLookupOptions, JapaneseLookupResults,
    JapaneseRanking, LookupAtOptions, LookupSession, MatchKind, NormalizationOptions,
    TransformationRanking, Utf8Offset,
};
use serde_json::{Value, json};
use std::assert_matches;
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
fn lookup(session: &LookupSession, query: &str) -> JapaneseLookupResults {
    session
        .lookup_japanese(
            query,
            &JapaneseLookupOptions::default(),
            &CancellationToken::default(),
        )
        .unwrap()
}

// The spellings themselves are in tests/cases/spelling.md; these check taps, byte spans and option flags.

#[test]
fn variation_selectors_preserve_whole_words_inflections_and_original_spans() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    install(
        &root,
        json!([
            row("食", "しょく", ""),
            row("食べる", "たべる", "v1"),
            row("葛飾", "かつしか", ""),
        ]),
        None,
    );
    let session = Engine::open(&root).unwrap().session().unwrap();
    let mut options = JapaneseLookupOptions::default();
    options.normalization = Some(NormalizationOptions::default());
    for selector in ['\u{fe00}', '\u{fe0f}', '\u{e0100}', '\u{e01ef}'] {
        for (surface, plain, term, inflections) in [
            (format!("食{selector}べる"), "食べる", "食べる", vec![]),
            (
                format!("食{selector}べました{selector}"),
                "食べました",
                "食べる",
                vec![Inflection::PolitePast],
            ),
            (format!("葛{selector}飾"), "葛飾", "葛飾", vec![]),
        ] {
            let text = format!("🍡{surface}。");
            for (relative, _) in surface.char_indices() {
                let found = session
                    .lookup_japanese_at(
                        &text,
                        Utf8Offset::new(&text, 4 + relative).unwrap(),
                        &options,
                        &CancellationToken::default(),
                    )
                    .unwrap();
                let hit = found.hits.first().expect("the whole word must be found");
                assert_eq!(hit.hit.term, term, "{surface:?}, tap={relative}");
                assert_eq!(hit.span.range(), 4..4 + surface.len());
                assert_eq!(hit.normalizations[0].from, surface);
                assert_eq!(hit.normalizations[0].to, plain);
                assert_eq!(hit.normalizations[0].rule.as_str(), "VariationSelector");
                assert_eq!(
                    hit.transformations
                        .iter()
                        .map(|step| step.inflection)
                        .collect::<Vec<_>>(),
                    inflections,
                );
            }
            options.normalization.as_mut().unwrap().variation_selectors = false;
            assert!(
                session
                    .lookup_japanese(&surface, &options, &CancellationToken::default())
                    .unwrap()
                    .hits
                    .is_empty()
            );
            options.normalization.as_mut().unwrap().variation_selectors = true;
        }
    }
}

#[test]
fn literal_variation_sequences_are_preferred_and_never_split_at_the_selector() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    let source = "食\u{e0100}";
    install(
        &root,
        json!([row("食", "しょく", ""), row(source, "しょく", "")]),
        None,
    );
    let session = Engine::open(&root).unwrap().session().unwrap();
    for normalization in [None, Some(NormalizationOptions::default())] {
        let mut options = JapaneseLookupOptions::default();
        options.normalization = normalization;
        for (byte, _) in source.char_indices() {
            let found = session
                .lookup_japanese_at(
                    source,
                    Utf8Offset::new(source, byte).unwrap(),
                    &options,
                    &CancellationToken::default(),
                )
                .unwrap();
            assert_eq!(found.hits[0].hit.term, source);
            assert!(found.hits[0].normalizations.is_empty());
            assert!(
                found
                    .hits
                    .iter()
                    .all(|hit| hit.span.range() == (0..source.len())),
                "{found:?}"
            );
        }
    }
}

#[test]
fn a_kana_counterpart_is_found_from_every_tapped_character_and_only_with_its_flag() {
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
    let session = Engine::open(&root).unwrap().session().unwrap();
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
                    &CancellationToken::default(),
                )
                .unwrap();
            let hit = result
                .hits
                .iter()
                .find(|h| h.hit.term == term && h.span.range() == (4..4 + surface.len()))
                .unwrap();
            assert_eq!(hit.normalizations.first().unwrap().from, surface);
            for pair in hit.normalizations.windows(2) {
                assert_eq!(pair[0].to, pair[1].from);
            }
        }
        options.normalization.as_mut().unwrap().hiragana_to_katakana = false;
        assert!(
            session
                .lookup_japanese(surface, &options, &CancellationToken::default())
                .unwrap()
                .hits
                .is_empty()
        );
        options.normalization.as_mut().unwrap().hiragana_to_katakana = true;
    }
}
#[test]
fn a_minimum_length_keeps_short_hiragana_from_becoming_katakana_words() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    install(
        &root,
        json!([
            row("タイプ", "タイプ", ""),
            row("バランス", "バランス", ""),
            row("ナイン", "ナイン", ""),
        ]),
        None,
    );
    let session = Engine::open(&root).unwrap().session().unwrap();
    let mut options = JapaneseLookupOptions::default();
    options.normalization = Some(NormalizationOptions::default());
    let found = |session: &jp_dictionary::LookupSession,
                 options: &JapaneseLookupOptions,
                 surface: &str,
                 term: &str| {
        session
            .lookup_japanese(surface, options, &CancellationToken::default())
            .unwrap()
            .hits
            .iter()
            .any(|hit| hit.hit.term == term)
    };
    // Without a minimum every fragment is also searched as katakana.
    for (surface, term) in [
        ("たいぷ", "タイプ"),
        ("ばらんす", "バランス"),
        ("ないん", "ナイン"),
    ] {
        assert!(found(&session, &options, surface, term), "{surface}");
    }
    // At four characters the three-character fragments stay as written; the longer one is still found.
    options
        .normalization
        .as_mut()
        .unwrap()
        .hiragana_to_katakana_min_chars = 4;
    assert!(!found(&session, &options, "たいぷ", "タイプ"));
    assert!(!found(&session, &options, "ないん", "ナイン"));
    assert!(found(&session, &options, "ばらんす", "バランス"));
    // The default leaves the behaviour unchanged.
    assert_eq!(
        NormalizationOptions::default().hiragana_to_katakana_min_chars,
        0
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
    let session = Engine::open(&root).unwrap().session().unwrap();
    let text = "🍡あねこ。";
    let position = Utf8Offset::new(text, 7).unwrap();
    let mut options = JapaneseLookupOptions::default();
    options.limit = 3;
    let original = session
        .lookup_japanese_at(text, position, &options, &CancellationToken::default())
        .unwrap();
    assert!(original.hits.iter().all(|h| h.hit.term != "猫"));
    options.diversify_spans = true;
    let diverse = session
        .lookup_japanese_at(text, position, &options, &CancellationToken::default())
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
            .lookup_japanese_at(text, position, &options, &CancellationToken::default())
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
            .lookup_japanese_at(text, position, &options, &CancellationToken::default())
            .unwrap()
            .hits[0]
            .hit
            .entry,
        original.hits[0].hit.entry
    );
    options.limit = 100;
    let all = session
        .lookup_japanese_at(text, position, &options, &CancellationToken::default())
        .unwrap();
    options.diversify_spans = false;
    let standard = session
        .lookup_japanese_at(text, position, &options, &CancellationToken::default())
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
    assert_matches!(
        session.lookup_japanese_at(text, position, &options, &CancellationToken::default()),
        Err(Error::InvalidLookupOptions(_))
    );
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
    let session = Engine::open(&root).unwrap().session().unwrap();
    let query = "食べたがらなかっただろう";
    let mut shallow = JapaneseLookupOptions::default();
    shallow.max_depth = 4;
    let bounded = session
        .lookup_japanese(query, &shallow, &CancellationToken::default())
        .unwrap();
    assert!(bounded.hits.is_empty());
    assert!(bounded.limits_reached.contains(&JapaneseLookupLimit::Depth));
    // The default depth of six explains the five steps.
    assert!(
        lookup(&session, query)
            .hits
            .iter()
            .any(|h| h.hit.term == "食べる")
    );
    let mut options = JapaneseLookupOptions::default();
    options.max_depth = 8;
    assert!(
        session
            .lookup_japanese(query, &options, &CancellationToken::default())
            .unwrap()
            .hits
            .iter()
            .any(|h| h.hit.term == "食べる")
    );
    assert!(lookup(&session, "猫だろう").hits.is_empty());
}

#[test]
fn the_past_of_a_te_iru_form_is_not_read_as_the_contracted_te_ku() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    install(&root, json!([row("深める", "ふかめる", "v1")]), None);
    let session = Engine::open(&root).unwrap().session().unwrap();
    for query in ["深めていた", "深めていて"] {
        let hits = lookup(&session, query).hits;
        assert!(hits.iter().any(|h| h.hit.term == "深める"), "{query}");
        // 深めていた is the past of 深めている; the i-onbin past of a く-verb would make it 深めてく.
        assert!(
            hits.iter().all(|h| h
                .transformations
                .iter()
                .all(|step| step.inflection != Inflection::DirectionalAway)),
            "{query}"
        );
    }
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
    let session = Engine::open(&root).unwrap().session().unwrap();
    let mut options = JapaneseLookupOptions::default();
    options.limit = 1;
    let ranked = session
        .lookup_japanese("でんしゃ", &options, &CancellationToken::default())
        .unwrap();
    assert_eq!(ranked.hits[0].hit.term, "電車");
    assert_eq!(ranked.limits_reached, [JapaneseLookupLimit::Results]);
    options.max_candidates = 1;
    let bounded = session
        .lookup_japanese("でんしゃ", &options, &CancellationToken::default())
        .unwrap();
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
        session
            .lookup_japanese("でんしゃ", &options, &CancellationToken::default())
            .unwrap()
            .hits[0]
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
    let session = Engine::open(&root).unwrap().session().unwrap();
    let mut options = JapaneseLookupOptions::default();
    options.limit = 1;
    assert_eq!(
        session
            .lookup_japanese("せい", &options, &CancellationToken::default())
            .unwrap()
            .hits[0]
            .hit
            .term,
        "新"
    );
    let exact = session
        .lookup_japanese("ため", &options, &CancellationToken::default())
        .unwrap();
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
    let session = Engine::open(&root).unwrap().session().unwrap();
    let text = "🍡出来た。";
    let mut options = JapaneseLookupOptions::default();
    options.limit = 1;
    let found = session
        .lookup_japanese_at(
            text,
            Utf8Offset::new(text, 7).unwrap(),
            &options,
            &CancellationToken::default(),
        )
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
            .lookup_japanese_at(
                text,
                Utf8Offset::new(text, 7).unwrap(),
                &options,
                &CancellationToken::default()
            )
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
    let session = Engine::open(&root).unwrap().session().unwrap();
    let mut options = JapaneseLookupOptions::default();
    // Without the script boundary, いｼｬ still reaches 医者 as a lower alternative.
    options.normalization = Some(jp_dictionary::eval::presets::context_retrieval_v3());
    let text = "白いｼｬﾂを着る。";
    let found = session
        .lookup_japanese_at(
            text,
            Utf8Offset::new(text, 6).unwrap(),
            &options,
            &CancellationToken::default(),
        )
        .unwrap();
    assert_eq!(found.hits[0].hit.term, "シャツ");
    assert_eq!(found.hits[0].span.range(), 6..15);
    assert!(found.hits.iter().any(|hit| hit.hit.term == "医者"));
}

#[test]
fn a_tap_keeps_the_normalized_characters_inside_the_span_and_stops_at_a_script_boundary() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    install(
        &root,
        json!([
            row("株式会社", "かぶしきがいしゃ", ""),
            row("すごい", "すごい", "adj-i"),
            row("急ぐ", "いそぐ", "v5"),
            row("タクシー", "タクシー", ""),
        ]),
        None,
    );
    let session = Engine::open(&root).unwrap().session().unwrap();
    let mut options = JapaneseLookupOptions::default();
    options.normalization = Some(NormalizationOptions::default());

    // Tap lookup keeps 〜 and ㍿ inside the source span once they normalize to word text.
    for (text, term) in [("すご〜いね", "すごい"), ("㍿の", "株式会社")] {
        let found = session
            .lookup_japanese_at(
                text,
                Utf8Offset::new(text, 0).unwrap(),
                &options,
                &CancellationToken::default(),
            )
            .unwrap();
        assert_eq!(found.hits[0].hit.term, term, "{text}: {found:?}");
    }

    // 急いで|ﾀｸｼｰ: the katakana word is not read as hiragana after the te-form.
    let text = "急いでﾀｸｼｰ";
    let at = |options: &JapaneseLookupOptions, session: &jp_dictionary::LookupSession| {
        session
            .lookup_japanese_at(
                text,
                Utf8Offset::new(text, 0).unwrap(),
                options,
                &CancellationToken::default(),
            )
            .unwrap()
            .hits
            .iter()
            .filter(|h| h.span.end().get() > "急いで".len())
            .count()
    };
    assert_eq!(at(&options, &session), 0);
    let mut legacy = options.clone();
    legacy.normalization = Some(jp_dictionary::eval::presets::context_retrieval_v3());
    assert!(
        at(&legacy, &session) > 0,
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
    let session = Engine::open(&root).unwrap().session().unwrap();
    let mut options = JapaneseLookupOptions::default();
    let found = session
        .lookup_japanese("ねこ", &options, &CancellationToken::default())
        .unwrap();
    assert_eq!(found.hits[0].hit.term, "旧");
    assert!(!found.truncated());
    options.max_candidates = 1;
    let bounded = session
        .lookup_japanese("ねこ", &options, &CancellationToken::default())
        .unwrap();
    assert_eq!(bounded.hits[0].hit.term, "旧");
    assert_eq!(
        bounded.limits_reached,
        [JapaneseLookupLimit::RankingCandidates]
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
    let session = Engine::open(&root).unwrap().session().unwrap();
    let mut options = JapaneseLookupOptions::default();
    options.limit = 1;
    let found = session
        .lookup_japanese("食べました", &options, &CancellationToken::default())
        .unwrap();
    assert_eq!(found.hits.len(), 1);
    assert!(!found.truncated());
    assert_eq!(found.hits[0].hit.source.row, 33);
    assert_eq!(found.hits[0].hit.entry.snapshot(), &info.snapshot_id);
    assert_eq!(session.lookup_exact("食べる", 100).unwrap().hits.len(), 33);
    // The same POS filter applies to effective readings, not just written terms.
    assert_eq!(
        session
            .lookup_japanese("たべました", &options, &CancellationToken::default())
            .unwrap()
            .hits[0]
            .hit
            .source
            .row,
        33
    );
}

#[test]
fn preserves_original_spans_at_every_character_after_emoji_including_auxiliary_endings() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    install(&root, rows(), None);
    let session = Engine::open(&root).unwrap().session().unwrap();
    let surface = "食べなかったです";
    let text = format!("🧑‍💻{surface}。");
    let start = "🧑‍💻".len();
    for (relative, _) in surface.char_indices() {
        let found = session
            .lookup_japanese_at(
                &text,
                Utf8Offset::new(&text, start + relative).unwrap(),
                &JapaneseLookupOptions::default(),
                &CancellationToken::default(),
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
                &JapaneseLookupOptions::default(),
                &CancellationToken::default()
            )
            .unwrap()
            .hits
            .is_empty()
    );
    let stale_offset = Utf8Offset::new("ascii", 1).unwrap();
    assert_matches!(
        session.lookup_japanese_at(
            "猫",
            stale_offset,
            &JapaneseLookupOptions::default(),
            &CancellationToken::default()
        ),
        Err(Error::InvalidPosition { .. })
    );
    assert_matches!(
        session.lookup_japanese_at(
            "猫",
            Utf8Offset::new("猫", 3).unwrap(),
            &JapaneseLookupOptions::default(),
            &CancellationToken::default()
        ),
        Err(Error::InvalidPosition { .. })
    );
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
    let session = Engine::open(&root).unwrap().session().unwrap();
    let direct = lookup(&session, "食べました");
    assert!(direct.hits[0].transformations.is_empty());
    assert_eq!(direct.hits[0].hit.term, "食べました");
    let query = "かえった";
    let found = lookup(&session, query);
    assert!(found.hits.iter().any(|hit| hit.hit.term == "かえる"));
    assert!(found.hits.iter().filter(|hit|hit.hit.term=="かえる").all(|hit|hit.transformations.last().unwrap().required_class==InflectionClass::Godan));
    for _ in 0..5 {
        let again = lookup(&session, query);
        assert_eq!(format!("{:?}", found), format!("{:?}", again));
    }
    let text = "あああ";
    let extra = temporary.path().join("repeated");
    install(
        &extra,
        json!([row("ああ", "", ""), row("あ", "", "")]),
        None,
    );
    let repeated = Engine::open(extra).unwrap().session().unwrap();
    let hits = repeated
        .lookup_japanese_at(
            text,
            Utf8Offset::new(text, 3).unwrap(),
            &JapaneseLookupOptions::default(),
            &CancellationToken::default(),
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
    let session = Engine::open(&root).unwrap().session().unwrap();
    let mut options = JapaneseLookupOptions::default();
    options.max_depth = 0;
    let stopped = session
        .lookup_japanese("食べました", &options, &CancellationToken::default())
        .unwrap();
    assert!(stopped.hits.is_empty());
    assert_eq!(stopped.limits_reached, [JapaneseLookupLimit::Depth]);
    options.max_depth = 1;
    assert!(
        session
            .lookup_japanese("食べました", &options, &CancellationToken::default())
            .unwrap()
            .hits
            .iter()
            .any(|hit| hit.hit.term == "食べる")
    );
    let stopped = session
        .lookup_japanese("食べなかった", &options, &CancellationToken::default())
        .unwrap();
    assert!(stopped.hits.iter().all(|hit| hit.hit.term != "食べる"));
    assert!(stopped.limits_reached.contains(&JapaneseLookupLimit::Depth));
    options.max_depth = 3;
    options.max_candidates = 1;
    let stopped = session
        .lookup_japanese("食べました", &options, &CancellationToken::default())
        .unwrap();
    assert_eq!(stopped.stats.candidates_generated, 1);
    assert_eq!(stopped.limits_reached, [JapaneseLookupLimit::Candidates]);
    options.max_candidates = 4096;
    let complete = session
        .lookup_japanese("食べました", &options, &CancellationToken::default())
        .unwrap();
    options.max_candidates = complete.stats.candidates_generated;
    assert!(
        !session
            .lookup_japanese("食べました", &options, &CancellationToken::default())
            .unwrap()
            .truncated()
    );
    options.max_candidates = 4096;
    options.max_source_candidates = 1;
    let text = "未知猫";
    let stopped = session
        .lookup_japanese_at(
            text,
            Utf8Offset::new(text, 6).unwrap(),
            &options,
            &CancellationToken::default(),
        )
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
            .lookup_japanese("食べました", &options, &CancellationToken::default())
            .unwrap()
            .limits_reached,
        [JapaneseLookupLimit::WordLength]
    );
    options.max_word_chars = 32;
    options.limit = 1;
    let found = session
        .lookup_japanese("食べました", &options, &CancellationToken::default())
        .unwrap();
    assert_eq!(found.hits.len(), 1);
    assert!(!found.truncated());
    install(&root, json!([row("食べる", "", "v1")]), None);
    let multiple = Engine::open(&root).unwrap().session().unwrap();
    assert_eq!(
        multiple
            .lookup_japanese("食べました", &options, &CancellationToken::default())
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
    let session = Engine::open(&root).unwrap().session().unwrap();
    let mut options = JapaneseLookupOptions::default();
    for limit in [0, u32::MAX] {
        options.limit = limit;
        assert_matches!(
            session.lookup_japanese("食べました", &options, &CancellationToken::default()),
            Err(Error::InvalidLimit)
        );
    }
    options.limit = 20;
    for invalid in [0, 65537, u32::MAX] {
        options.max_candidates = invalid;
        assert_matches!(
            session.lookup_japanese("食べました", &options, &CancellationToken::default()),
            Err(Error::InvalidLookupOptions(_))
        );
    }
    options.max_candidates = 4096;
    for invalid in [0, 65537, u32::MAX] {
        options.max_source_candidates = invalid;
        assert_matches!(
            session.lookup_japanese("食べました", &options, &CancellationToken::default()),
            Err(Error::InvalidLookupOptions(_))
        );
    }
    options.max_source_candidates = 1024;
    for invalid in [0, 257, u32::MAX] {
        options.max_word_chars = invalid;
        assert_matches!(
            session.lookup_japanese("食べました", &options, &CancellationToken::default()),
            Err(Error::InvalidLookupOptions(_))
        );
    }
    options.max_word_chars = 32;
    options.max_depth = 9;
    assert!(
        session
            .lookup_japanese("食べました", &options, &CancellationToken::default())
            .is_err()
    );
    options.max_depth = 3;
    let cancelled = CancellationToken::default();
    cancelled.cancel();
    assert_matches!(
        session.lookup_japanese("食べました", &options, &cancelled),
        Err(Error::Cancelled)
    );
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
                &LookupAtOptions::default(),
                &CancellationToken::default()
            )
            .unwrap()
            .hits
            .is_empty()
    );
    assert!(lookup(&session, "").hits.is_empty());
    let text = "未".repeat(1_000_000);
    let bounded = session
        .lookup_japanese_at(
            &text,
            Utf8Offset::new(&text, 1_500_000).unwrap(),
            &JapaneseLookupOptions::default(),
            &CancellationToken::default(),
        )
        .unwrap();
    assert_eq!(bounded.stats.source_candidates, 528);
    // Each all-kanji span is also tried as an Ichidan stem.
    assert_eq!(bounded.stats.candidates_generated, 1056);
    assert_eq!(bounded.limits_reached, [JapaneseLookupLimit::WordLength]);
}

#[test]
fn remains_header_only_and_uses_the_sessions_old_rules_after_replacement() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    let info = install(&root, rows(), None);
    // A session keeps its snapshot locked against writers, so the damage goes in before it opens.
    rusqlite::Connection::open(
        root.join("snapshots")
            .join(info.snapshot_id.as_str())
            .join("dictionary.sqlite3"),
    )
    .unwrap()
    .execute("UPDATE bodies SET json='broken-json'", [])
    .unwrap();
    let old = Engine::open(&root).unwrap().session().unwrap();
    let found = lookup(&old, "食べました");
    assert_eq!(found.hits[0].hit.term, "食べる");
    assert!(old.load_article(&found.hits[0].hit.entry).is_err());
    install(
        &root,
        json!([row("食べる", "たべる", "")]),
        Some(info.dictionary_id),
    );
    assert_eq!(
        lookup(&old, "食べました").hits[0].hit.entry.snapshot(),
        &info.snapshot_id
    );
    let new = Engine::open(&root).unwrap().session().unwrap();
    assert!(lookup(&new, "食べました").hits.is_empty());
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
    let session = Engine::open(&root).unwrap().session().unwrap();
    let found = lookup(&session, "喰べました");
    assert!(found.hits[0].form_of.is_empty());
    assert_eq!(found.stats.form_of_links_read, 0);
    assert_eq!(found.stats.form_of_targets_followed, 0);
    let hit = &found.hits[0];
    let resolved = session
        .resolve_form_of(
            &hit.hit.entry,
            &FormOfOptions::default(),
            &CancellationToken::default(),
        )
        .unwrap();
    assert_matches!(resolved.paths[0].outcome, FormOfOutcome::Terminal);
    assert_eq!(resolved.paths[0].steps[0].target.term, "食べる");
    assert_eq!(hit.span.range(), 0.."喰べました".len());
    assert_eq!(hit.transformations[0].from, "喰べました");

    let mut options = JapaneseLookupOptions::default();
    options.form_of = Some(FormOfOptions::default());
    let inline = session
        .lookup_japanese("喰べました", &options, &CancellationToken::default())
        .unwrap();
    assert!(!inline.truncated());
    assert_eq!(inline.stats.form_of_links_read, 2);
    assert_eq!(inline.stats.form_of_targets_followed, 2);
    assert_eq!(inline.hits[0].span.range(), 0.."喰べました".len());
    assert_eq!(inline.hits[0].form_of[0].steps[0].target.term, "食べる");
    assert_matches!(inline.hits[0].form_of[0].outcome, FormOfOutcome::Terminal);

    // The FormOf budget is shared across all hits of the request, not reset per hit.
    let mut link_limited = FormOfOptions::default();
    link_limited.max_links = 1;
    options.form_of = Some(link_limited);
    let truncated_links = session
        .lookup_japanese("喰べました", &options, &CancellationToken::default())
        .unwrap();
    assert!(truncated_links.truncated());
    assert_eq!(
        truncated_links.limits_reached,
        [JapaneseLookupLimit::FormOfLinks]
    );
    assert_eq!(truncated_links.stats.form_of_links_read, 1);
    assert_matches!(
        truncated_links.hits[1].form_of[0].outcome,
        FormOfOutcome::LinkLimit(_)
    );

    let mut depth_limited = FormOfOptions::default();
    depth_limited.max_depth = 0;
    options.form_of = Some(depth_limited);
    let truncated_depth = session
        .lookup_japanese("喰べました", &options, &CancellationToken::default())
        .unwrap();
    assert_eq!(
        truncated_depth.limits_reached,
        [JapaneseLookupLimit::FormOfDepth]
    );

    let mut invalid_form_of = FormOfOptions::default();
    invalid_form_of.max_links = 0;
    options.form_of = Some(invalid_form_of);
    assert_matches!(
        session.lookup_japanese("喰べました", &options, &CancellationToken::default()),
        Err(Error::InvalidLookupOptions(_))
    );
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
fn long_vowel_alternatives_keep_original_tap_spans_and_obey_the_option() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    install(
        &root,
        json!([
            row("綺麗", "きれい", ""),
            row("大きい", "おおきい", "adj-i"),
            row("大道具", "おおどうぐ", ""),
        ]),
        None,
    );
    let session = Engine::open(&root).unwrap().session().unwrap();
    for ranking in [
        TransformationRanking::PathLength,
        TransformationRanking::WeightedTieBreak,
    ] {
        let mut options = JapaneseLookupOptions::default();
        options.normalization = Some(NormalizationOptions::default());
        options.transformation_ranking = ranking;
        for (source, term) in [
            ("きれー", "綺麗"),
            ("きれーー", "綺麗"),
            ("おーきい", "大きい"),
            ("おーきかった", "大きい"),
            ("おーどーぐ", "大道具"),
        ] {
            let text = format!("🍡{source}。");
            for (relative, _) in source.char_indices() {
                let found = session
                    .lookup_japanese_at(
                        &text,
                        Utf8Offset::new(&text, 4 + relative).unwrap(),
                        &options,
                        &CancellationToken::default(),
                    )
                    .unwrap();
                let hit = found.hits.first().unwrap();
                assert_eq!(hit.hit.term, term, "{ranking:?}, {source}, tap={relative}");
                assert_eq!(hit.span.range(), 4..4 + source.len());
                assert_eq!(hit.normalizations[0].from, source);
                assert!(
                    hit.normalizations
                        .iter()
                        .any(|step| step.rule.as_str() == "ProlongedSound")
                );
                assert!(
                    hit.normalizations
                        .windows(2)
                        .all(|pair| pair[0].to == pair[1].from)
                );
            }
            options.normalization.as_mut().unwrap().prolonged_sound = false;
            assert!(
                session
                    .lookup_japanese(source, &options, &CancellationToken::default())
                    .unwrap()
                    .hits
                    .is_empty()
            );
            options.normalization.as_mut().unwrap().prolonged_sound = true;
        }
    }
}

#[test]
fn long_vowel_alternatives_share_the_candidate_budget_and_report_truncation() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    install(&root, json!([row("大きい", "おおきい", "adj-i")]), None);
    let session = Engine::open(&root).unwrap().session().unwrap();
    let mut options = JapaneseLookupOptions::default();
    options.normalization = Some(NormalizationOptions::default());
    options.max_depth = 0;
    let complete = session
        .lookup_japanese("おーきい", &options, &CancellationToken::default())
        .unwrap();
    assert!(complete.hits.iter().any(|hit| hit.hit.term == "大きい"));
    options.max_candidates = complete.stats.candidates_generated;
    let exact = session
        .lookup_japanese("おーきい", &options, &CancellationToken::default())
        .unwrap();
    assert!(
        !exact
            .limits_reached
            .contains(&JapaneseLookupLimit::Candidates)
    );
    options.max_candidates -= 1;
    let short = session
        .lookup_japanese("おーきい", &options, &CancellationToken::default())
        .unwrap();
    assert!(
        short
            .limits_reached
            .contains(&JapaneseLookupLimit::Candidates)
    );

    options.max_word_chars = 256;
    options.max_candidates = 8;
    let many = session
        .lookup_japanese(&"おー".repeat(128), &options, &CancellationToken::default())
        .unwrap();
    assert_eq!(many.stats.candidates_generated, 8);
    assert!(
        many.limits_reached
            .contains(&JapaneseLookupLimit::Candidates)
    );
}

#[test]
fn a_halfwidth_form_at_a_tap_keeps_its_original_bytes_and_a_flag_switches_its_rule_off() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    let mut custom_rows = rows();
    custom_rows
        .as_array_mut()
        .unwrap()
        .push(row("すごい", "すごい", "adj-i"));
    install(&root, custom_rows, None);
    let session = Engine::open(&root).unwrap().session().unwrap();
    let mut with_norm = JapaneseLookupOptions::default();
    with_norm.normalization = Some(NormalizationOptions::default());

    // "ｵﾖｷﾞﾏｼﾀ。" has 7 halfwidth chars before '。' (21 UTF-8 bytes) collapsing into 6 kana chars.
    let hw_text = "🍡ｵﾖｷﾞﾏｼﾀ。";
    let hw_found = session
        .lookup_japanese_at(
            hw_text,
            Utf8Offset::new(hw_text, 4).unwrap(),
            &with_norm,
            &CancellationToken::default(),
        )
        .unwrap();
    assert!(!hw_found.truncated());
    let oyogu = hw_found
        .hits
        .iter()
        .find(|hit| hit.hit.term == "泳ぐ")
        .unwrap();
    assert_eq!(&hw_text[oyogu.span.range()], "ｵﾖｷﾞﾏｼﾀ");
    assert_eq!(oyogu.normalizations[0].from, "ｵﾖｷﾞﾏｼﾀ");

    // Disabling a specific normalization flag prevents that transformation.
    let mut no_prolonged = JapaneseLookupOptions::default();
    let mut norm_opts = NormalizationOptions::default();
    norm_opts.prolonged_sound = false;
    no_prolonged.normalization = Some(norm_opts);
    assert!(
        session
            .lookup_japanese("すごーい", &no_prolonged, &CancellationToken::default())
            .unwrap()
            .hits
            .is_empty()
    );
}
#[test]
fn ambiguous_paths_preserve_distinct_entries_snapshots_and_source_spans() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    let first = install(
        &root,
        json!([row("食べる", "たべる", "v1"), row("食べる", "たべる", "v1")]),
        None,
    );
    let second = install(&root, json!([row("食べる", "たべる", "v1")]), None);
    let session = Engine::open(&root).unwrap().session().unwrap();
    let text = "🍡食べられる。";
    for ranking in [
        TransformationRanking::PathLength,
        TransformationRanking::WeightedTieBreak,
    ] {
        let mut options = JapaneseLookupOptions::default();
        options.transformation_ranking = ranking;
        let found = session
            .lookup_japanese_at(
                text,
                Utf8Offset::new(text, 4).unwrap(),
                &options,
                &CancellationToken::default(),
            )
            .unwrap();
        assert!(!found.truncated(), "{ranking:?}: {found:?}");
        for span in [4..4 + "食べられる".len(), 4..4 + "食べ".len()] {
            let hits: Vec<_> = found
                .hits
                .iter()
                .filter(|hit| hit.span.range() == span)
                .collect();
            assert_eq!(hits.len(), 3, "{ranking:?}, {span:?}: {found:?}");
            assert_eq!(hits[0].hit.entry.snapshot(), &first.snapshot_id);
            assert_eq!(hits[0].hit.source.row, 1);
            assert_eq!(hits[1].hit.entry.snapshot(), &first.snapshot_id);
            assert_eq!(hits[1].hit.source.row, 2);
            assert_eq!(hits[2].hit.entry.snapshot(), &second.snapshot_id);
        }
        let mut identities = std::collections::HashSet::new();
        for hit in &found.hits {
            assert!(
                identities.insert((hit.hit.entry.snapshot(), hit.hit.entry.id(), hit.span)),
                "{ranking:?}: duplicate {hit:?}",
            );
        }
    }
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
    let session = Engine::open(&root).unwrap().session().unwrap();
    let text = "食べました食べました";
    let tap = Utf8Offset::new(text, "食べました".len()).unwrap();
    let full = session
        .lookup_japanese_at(
            text,
            tap,
            &JapaneseLookupOptions::default(),
            &CancellationToken::default(),
        )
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
    let limited = session
        .lookup_japanese_at(text, tap, &options, &CancellationToken::default())
        .unwrap();
    assert_eq!(limited.hits.len(), 1);
    assert_eq!(limited.hits[0].hit.entry.snapshot(), &first.snapshot_id);
    assert_eq!(limited.limits_reached, [JapaneseLookupLimit::Results]);
    assert!(limited.stats.candidates_searched < full.stats.candidates_searched);
}

// The forms themselves are in tests/cases/forms.md (tests/forms.rs); these check what a table cannot show.

#[test]
fn a_trace_names_the_conjugation_class_and_a_kana_form_matches_the_reading() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    install(&root, rows(), None);
    let session = Engine::open(&root).unwrap().session().unwrap();
    let found = lookup(&session, "食べなかった");
    let hit = found
        .hits
        .iter()
        .find(|hit| hit.hit.term == "食べる")
        .unwrap();
    assert_eq!(
        hit.transformations.last().unwrap().required_class,
        InflectionClass::Ichidan
    );
    assert!(
        !session
            .load_article(&hit.hit.entry)
            .unwrap()
            .meanings()
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        lookup(&session, "たべました").hits[0].hit.matched_as,
        MatchKind::Reading
    );
}

#[test]
fn kansai_forms_are_opt_in_and_a_te_form_is_not_a_continuative_stem() {
    assert!(!JapaneseLookupOptions::default().morphology.kansai);
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    install(&root, rows(), None);
    let session = Engine::open(&root).unwrap().session().unwrap();
    // -てい is not read as a -ている stem, and -て stays a te-form only.
    for query in ["食べてい", "食べて"] {
        assert!(
            lookup(&session, query).hits.iter().all(|h| !h
                .transformations
                .iter()
                .any(|s| s.inflection == Inflection::Continuative)),
            "{query}"
        );
    }
}

#[test]
fn a_form_at_a_tap_after_an_emoji_keeps_its_span() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    install(&root, rows(), None);
    let session = Engine::open(&root).unwrap().session().unwrap();
    let text = "🍡食べたがった。";
    let found = session
        .lookup_japanese_at(
            text,
            Utf8Offset::new(text, 7).unwrap(),
            &JapaneseLookupOptions::default(),
            &CancellationToken::default(),
        )
        .unwrap();
    let hit = found.hits.iter().find(|h| h.hit.term == "食べる").unwrap();
    assert_eq!(&text[hit.span.range()], "食べたがった");
}

#[test]
fn every_class_is_found_again_by_its_dictionary_rule() {
    use jp_dictionary::InflectionClass;
    for class in InflectionClass::ALL {
        assert_eq!(
            InflectionClass::from_dictionary_rule(class.dictionary_rule()),
            Some(class)
        );
    }
    // JMdict tags the deinflection does not use name no class.
    for tag in ["", "v5r", "vs-i", "n", "adj-na"] {
        assert_eq!(InflectionClass::from_dictionary_rule(tag), None);
    }
}

#[test]
fn zuru_forms_keep_the_dictionary_class_and_original_tap_spans() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    install(
        &root,
        json!([
            row("論ずる", "ろんずる", "vz"),
            row("論じる", "ろんじる", "v1"),
            row("論", "ろん", "vz"),
        ]),
        None,
    );
    let session = Engine::open(&root).unwrap().session().unwrap();
    for ranking in [
        TransformationRanking::PathLength,
        TransformationRanking::WeightedTieBreak,
    ] {
        let mut options = JapaneseLookupOptions::default();
        options.transformation_ranking = ranking;
        for surface in [
            "論じました",
            "ろんじた",
            "論ぜず",
            "論ぜられた",
            "論じさせられなかった",
        ] {
            let whole = session
                .lookup_japanese(surface, &options, &CancellationToken::default())
                .unwrap();
            assert!(!whole.truncated(), "{surface}: {:?}", whole.limits_reached);
            assert!(whole.hits.iter().all(|hit| hit.hit.term != "論"));
            let text = format!("🍡{surface}。");
            for (byte, _) in surface.char_indices() {
                let found = session
                    .lookup_japanese_at(
                        &text,
                        Utf8Offset::new(&text, 4 + byte).unwrap(),
                        &options,
                        &CancellationToken::default(),
                    )
                    .unwrap();
                let hit = found
                    .hits
                    .iter()
                    .find(|hit| {
                        hit.hit.term == "論ずる" && hit.span.range() == (4..4 + surface.len())
                    })
                    .unwrap_or_else(|| panic!("{ranking:?}, {surface}, tap={byte}: {found:?}"));
                assert_eq!(
                    hit.transformations.last().unwrap().required_class,
                    InflectionClass::Zuru
                );
                assert_eq!(
                    hit.span.to_utf16(&text).unwrap().range(),
                    2..2 + surface.encode_utf16().count()
                );
                assert_eq!(hit.transformations.first().unwrap().from, surface);
                assert!(
                    hit.transformations
                        .windows(2)
                        .all(|pair| pair[0].to == pair[1].from)
                );
            }
        }
        let shared = session
            .lookup_japanese("論じた", &options, &CancellationToken::default())
            .unwrap();
        for (term, class) in [
            ("論じる", InflectionClass::Ichidan),
            ("論ずる", InflectionClass::Zuru),
        ] {
            assert!(shared.hits.iter().any(|hit| hit.hit.term == term
                && hit.span.range() == (0.."論じた".len())
                && hit.transformations.last().unwrap().required_class == class));
        }
    }
}

#[test]
fn zuru_tag_filter_precedes_limit() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    let mut entries: Vec<_> = ["", "v1", "vs", "vz-like", "avz", "vzz", "n\u{a0}vz"]
        .into_iter()
        .map(|tag| scored_row("論ずる", "ろんずる", tag, "1000000"))
        .collect();
    let mut alias = row("論ずる", "ろんずる", "n");
    alias[5] = json!([["猫", ["variant"]]]);
    entries.push(alias);
    entries.push(row("論ずる", "ろんずる", " n\tvz\nextra\r\u{b}\u{c}"));
    let count = entries.len();
    let info = install(&root, json!(entries), None);
    let file = root
        .join("snapshots")
        .join(info.snapshot_id.as_str())
        .join("dictionary.sqlite3");
    let connection = rusqlite::Connection::open(&file).unwrap();
    let masks: Vec<i64> = connection
        .prepare("SELECT rules_mask FROM entries ORDER BY id")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(masks[count - 2], 1 << 5, "FormOf keeps its reserved bit");
    assert_eq!(masks[count - 1], 1 << 6, "vz has a separate bit");
    drop(connection);
    let session = Engine::open(&root).unwrap().session().unwrap();
    for ranking in [JapaneseRanking::SourceOrder, JapaneseRanking::Lexical] {
        for transformation_ranking in [
            TransformationRanking::PathLength,
            TransformationRanking::WeightedTieBreak,
        ] {
            if ranking == JapaneseRanking::SourceOrder
                && transformation_ranking == TransformationRanking::WeightedTieBreak
            {
                continue;
            }
            let mut options = JapaneseLookupOptions::default();
            options.limit = 1;
            options.ranking = ranking;
            options.transformation_ranking = transformation_ranking;
            for form in ["論じました", "ろんじました"] {
                let found = session
                    .lookup_japanese(form, &options, &CancellationToken::default())
                    .unwrap();
                assert!(
                    !found.truncated(),
                    "{ranking:?}, {form}: {:?}",
                    found.limits_reached
                );
                assert_eq!(found.hits.len(), 1, "{ranking:?}, {form}");
                let hit = &found.hits[0];
                assert_eq!(hit.hit.source.row, count);
                assert_eq!(
                    hit.transformations.last().unwrap().required_class,
                    InflectionClass::Zuru
                );
                assert_eq!(hit.span.range(), 0..form.len());
            }
        }
    }
    assert_eq!(
        session.lookup_exact("論ずる", 100).unwrap().hits.len(),
        count
    );
}

#[test]
fn polite_prefix_stripping_resolves_inflections_and_respects_lexicalized_words() {
    use jp_dictionary::{NormalizationOptions, NormalizationRule};
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    install(
        &root,
        json!([
            row("お", "お", ""),
            row("五", "ご", ""),
            row("御", "ご", ""),
            row("お茶", "おちゃ", ""),
            row("茶", "ちゃ", ""),
            row("家族", "かぞく", ""),
            row("財布", "さいふ", ""),
            row("忙しい", "いそがしい", "adj-i"),
            row("五百", "いお", ""),
            row("音", "おと", ""),
            row("咎", "とが", ""),
            row("起きる", "おきる", "v1"),
            row("切る", "きる", "v5"),
            row("極く", "ごく", ""),
        ]),
        None,
    );
    let session = Engine::open(&root).unwrap().session().unwrap();
    let mut options = JapaneseLookupOptions::extended();
    options.normalization = Some(NormalizationOptions::default());

    // PolitePrefix chains with deinflection: お忙しかった → 忙しかった (PolitePrefix) → 忙しい (Past).
    let adj = session
        .lookup_japanese("お忙しかった", &options, &CancellationToken::default())
        .unwrap();
    let adj_hit = adj.hits.first().expect("お忙しかった hits");
    assert_eq!(adj_hit.hit.term, "忙しい");
    assert_eq!(adj_hit.normalizations.len(), 1);
    assert_eq!(
        adj_hit.normalizations[0].rule,
        NormalizationRule::PolitePrefix
    );
    assert_eq!(adj_hit.normalizations[0].from, "お忙しかった");
    assert_eq!(adj_hit.normalizations[0].to, "忙しかった");
    assert_eq!(adj_hit.transformations.len(), 1);
    assert_eq!(adj_hit.transformations[0].inflection, Inflection::Past);

    // Lexicalized お茶 stays #1 ahead of stripped 茶.
    let tea = session
        .lookup_japanese("お茶", &options, &CancellationToken::default())
        .unwrap();
    assert_eq!(tea.hits[0].hit.term, "お茶");
    assert!(tea.hits[0].normalizations.is_empty());

    // Productive ご家族 beats single-char 五 [ご] at tap 0, while tapping 家 keeps 家族 on the base span.
    let fam_prefix = session
        .lookup_japanese_at(
            "ご家族",
            Utf8Offset::new("ご家族", 0).unwrap(),
            &options,
            &CancellationToken::default(),
        )
        .unwrap();
    assert_eq!(fam_prefix.hits[0].hit.term, "家族");
    assert_eq!(&"ご家族"[fam_prefix.hits[0].span.range()], "ご家族");
    assert_eq!(
        fam_prefix.hits[0].normalizations[0].rule,
        NormalizationRule::PolitePrefix
    );
    let fam_stem = session
        .lookup_japanese_at(
            "ご家族",
            Utf8Offset::new("ご家族", 3).unwrap(),
            &options,
            &CancellationToken::default(),
        )
        .unwrap();
    assert_eq!(fam_stem.hits[0].hit.term, "家族");
    assert_eq!(&"ご家族"[fam_stem.hits[0].span.range()], "家族");
    assert!(fam_stem.hits[0].normalizations.is_empty());

    // Preceding kana collision (いお = 五百) does not overshadow お財布 starting at the tap.
    let wallet_text = "新しいお財布";
    let wallet = session
        .lookup_japanese_at(
            wallet_text,
            Utf8Offset::new(wallet_text, "新しい".len()).unwrap(),
            &options,
            &CancellationToken::default(),
        )
        .unwrap();
    assert_eq!(wallet.hits[0].hit.term, "財布");
    assert_eq!(&wallet_text[wallet.hits[0].span.range()], "お財布");

    // Kana-only words starting with お or ご never trigger PolitePrefix.
    for (text, expected) in [("おとが", "音"), ("おきる", "起きる"), ("ごく", "極く")]
    {
        let found = session
            .lookup_japanese_at(
                text,
                Utf8Offset::new(text, 0).unwrap(),
                &options,
                &CancellationToken::default(),
            )
            .unwrap();
        assert_eq!(found.hits[0].hit.term, expected, "{text}");
        assert!(
            found.hits.iter().all(|hit| !hit
                .normalizations
                .iter()
                .any(|s| s.rule == NormalizationRule::PolitePrefix)),
            "{text} unexpectedly triggered PolitePrefix"
        );
    }

    // Disabling auxiliary disables PolitePrefix as well.
    let mut no_aux = options.clone();
    no_aux.morphology.auxiliary = false;
    let disabled = session
        .lookup_japanese("ご家族", &no_aux, &CancellationToken::default())
        .unwrap();
    assert!(disabled.hits.is_empty());
}

#[test]
fn emphatic_sokuon_and_middle_dot_never_displace_direct_or_inflected_hits() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    install(
        &root,
        json!([
            scored_row("切る", "きる", "v5", "10"),
            scored_row("北", "きた", "", "9999"),
            scored_row("買う", "かう", "v5", "10"),
            scored_row("方", "かた", "", "9999"),
            scored_row("もっと", "もっと", "", "10"),
            scored_row("元", "もと", "", "9999"),
            scored_row("アイアン・ドーム", "アイアン・ドーム", "", "10"),
            scored_row("アイアンドーム", "アイアンドーム", "", "9999"),
        ]),
        None,
    );
    let session = Engine::open(&root).unwrap().session().unwrap();
    let options = JapaneseLookupOptions::extended();

    for (query, expected) in [
        ("きった", "切る"),
        ("かった", "買う"),
        ("もっと", "もっと"),
        ("アイアン・ドーム", "アイアン・ドーム"),
    ] {
        let found = session
            .lookup_japanese(query, &options, &CancellationToken::default())
            .unwrap();
        assert_eq!(found.hits[0].hit.term, expected, "{query}");
    }
}

#[test]
fn tapped_lookup_normalizes_fullwidth_ascii_kanji_numerals_and_trailing_sokuon() {
    use jp_dictionary::NormalizationRule;
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    install(
        &root,
        json!([
            scored_row("Ｔシャツ", "ティーシャツ", "", "100"),
            scored_row("二人", "ふたり", "", "100"),
            scored_row("二十歳", "はたち", "", "100"),
            scored_row("一ヶ月", "いっかげつ", "", "100"),
            scored_row("行く", "いく", "v5", "100"),
            scored_row("打つ", "うつ", "v5", "100"),
            scored_row("這う", "はう", "v5", "999"),
        ]),
        None,
    );
    let session = Engine::open(&root).unwrap().session().unwrap();
    let options = JapaneseLookupOptions::extended();

    for (text, offset, expected_term, expected_span, expected_rule) in [
        (
            "Tシャツを着る",
            0,
            "Ｔシャツ",
            "Tシャツ",
            NormalizationRule::FullwidthAlphanumeric,
        ),
        (
            "2人で映画を見た",
            0,
            "二人",
            "2人",
            NormalizationRule::KanjiNumeral,
        ),
        (
            "20歳になった",
            0,
            "二十歳",
            "20歳",
            NormalizationRule::KanjiNumeral,
        ),
        (
            "1ヵ月前",
            0,
            "一ヶ月",
            "1ヵ月",
            NormalizationRule::KanjiNumeral,
        ),
        (
            "行くっ！",
            0,
            "行く",
            "行くっ",
            NormalizationRule::EmphaticSequence,
        ),
    ] {
        let found = session
            .lookup_japanese_at(
                text,
                Utf8Offset::new(text, offset).unwrap(),
                &options,
                &CancellationToken::default(),
            )
            .unwrap();
        assert_eq!(found.hits[0].hit.term, expected_term, "{text}");
        assert_eq!(&text[found.hits[0].span.range()], expected_span, "{text}");
        assert!(
            found.hits[0]
                .normalizations
                .iter()
                .any(|step| step.rule == expected_rule),
            "{text}: {:?}",
            found.hits[0].normalizations
        );
    }

    // Mid-word っ before て in はうっている must not trigger trailing-っ stripping for 這う.
    let sentence = "手段はうっている";
    let found = session
        .lookup_japanese_at(
            sentence,
            Utf8Offset::new(sentence, "手段は".len()).unwrap(),
            &options,
            &CancellationToken::default(),
        )
        .unwrap();
    assert_eq!(found.hits[0].hit.term, "打つ");
    assert!(
        found
            .hits
            .iter()
            .all(|hit| &sentence[hit.span.range()] != "はうっ")
    );
}
