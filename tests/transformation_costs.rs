use crate::common;
use serde_json::{Value, json};
use tachibana::CancellationToken;
use tachibana::{
    Catalog, Engine, ImportOptions, Utf8Offset,
    search::{
        Inflection, JapaneseLookupLimit, JapaneseLookupOptions, JapaneseRanking, MatchKind,
        NormalizationOptions, TransformationRanking,
    },
};

fn setup(rows: Value) -> (tempfile::TempDir, tachibana::LookupSession) {
    let directory = tempfile::tempdir().unwrap();
    let archive = directory.path().join("costs.zip");
    common::write_zip(
        &archive,
        common::index("costs"),
        &[("term_bank_1.json", serde_json::to_vec(&rows).unwrap())],
    );
    let root = directory.path().join("store");
    Catalog::open(&root)
        .unwrap()
        .import_file(archive, &ImportOptions::default())
        .unwrap();
    (directory, Engine::open(root).unwrap().session().unwrap())
}

fn options(ranking: TransformationRanking) -> JapaneseLookupOptions {
    let mut options = JapaneseLookupOptions::default();
    options.normalization = Some(NormalizationOptions::default());
    options.transformation_ranking = ranking;
    options
}

#[test]
fn late_cost_retains_score_priority_over_literal_spelling() {
    let (_dir, session) = setup(json!([
        ["すごーい", "すごーい", "", "", 0, ["literal"], 1, ""],
        ["すごい", "すごい", "", "adj-i", 9999, ["normalized"], 2, ""]
    ]));
    for ranking in [
        TransformationRanking::PathLength,
        TransformationRanking::WeightedTieBreak,
    ] {
        assert_eq!(
            session
                .lookup_japanese("すごーい", &options(ranking), &CancellationToken::default())
                .unwrap()
                .hits[0]
                .hit
                .term,
            "すごい"
        );
    }
    let hits = session
        .lookup_japanese(
            "すごーい",
            &options(TransformationRanking::WeightedTieBreak),
            &CancellationToken::default(),
        )
        .unwrap()
        .hits;
    assert!(
        hits.iter()
            .any(|hit| hit.hit.term == "すごーい" && hit.transformation_cost() == 0)
    );
    assert!(
        hits.iter()
            .any(|hit| hit.hit.term == "すごい" && hit.transformation_cost() == 15)
    );
}

#[test]
fn ambiguous_paths_do_not_spend_result_slots_or_report_false_truncation() {
    let (_dir, session) = setup(json!([["食べる", "たべる", "", "v1", 0, ["eat"], 1, ""]]));
    for ranking in [
        TransformationRanking::PathLength,
        TransformationRanking::WeightedTieBreak,
    ] {
        let mut opts = options(ranking);
        opts.limit = 1;
        for (source, inflections) in [
            ("食べられる", vec![Inflection::Passive]),
            (
                "食べられました",
                vec![Inflection::PolitePast, Inflection::Passive],
            ),
            (
                "食べさせられる",
                vec![Inflection::Passive, Inflection::Causative],
            ),
        ] {
            let found = session
                .lookup_japanese(source, &opts, &CancellationToken::default())
                .unwrap();
            assert_eq!(found.hits.len(), 1, "{ranking:?}, {source}: {found:?}");
            assert!(
                found.limits_reached.is_empty(),
                "{ranking:?}, {source}: {found:?}"
            );
            assert_eq!(found.hits[0].hit.term, "食べる");
            assert_eq!(
                found.hits[0]
                    .transformations
                    .iter()
                    .map(|step| step.inflection)
                    .collect::<Vec<_>>(),
                inflections,
            );
        }
    }
}

#[test]
fn top_three_contains_distinct_articles_before_applying_the_result_limit() {
    let (_dir, session) = setup(json!([
        ["食べる", "たべる", "", "v1", 100, ["first article"], 1, ""],
        ["食べる", "たべる", "", "v1", 90, ["second article"], 2, ""],
        ["食べる", "たべる", "", "v1", 80, ["third article"], 3, ""],
        ["食べられる", "たべられる", "", "v1", 0, ["literal"], 4, ""]
    ]));
    for ranking in [
        TransformationRanking::PathLength,
        TransformationRanking::WeightedTieBreak,
    ] {
        for limit in [3, 4] {
            let mut opts = options(ranking);
            opts.limit = limit;
            let found = session
                .lookup_japanese("食べられる", &opts, &CancellationToken::default())
                .unwrap();
            assert_eq!(
                found
                    .hits
                    .iter()
                    .map(|hit| hit.hit.source.row)
                    .collect::<Vec<_>>(),
                (1..=limit as u64).collect::<Vec<_>>(),
                "{ranking:?}, limit={limit}",
            );
            assert_eq!(
                found.limits_reached,
                if limit == 3 {
                    vec![JapaneseLookupLimit::Results]
                } else {
                    vec![]
                },
            );
        }
    }
}

#[test]
fn spelling_and_reading_paths_to_the_same_article_keep_the_preferred_trace() {
    let (_dir, session) = setup(json!([["ガー", "がー", "", "", 0, ["sound"], 1, ""]]));
    for ranking in [
        TransformationRanking::PathLength,
        TransformationRanking::WeightedTieBreak,
    ] {
        for (source, matched_as) in [("ガー", MatchKind::Term), ("がー", MatchKind::Reading)] {
            let mut opts = options(ranking);
            opts.limit = 1;
            let found = session
                .lookup_japanese(source, &opts, &CancellationToken::default())
                .unwrap();
            assert_eq!(found.hits.len(), 1);
            assert!(
                found.limits_reached.is_empty(),
                "{ranking:?}, {source}: {found:?}"
            );
            assert_eq!(found.hits[0].hit.matched_as, matched_as);
            assert!(found.hits[0].normalizations.is_empty());
        }
    }
}

#[test]
fn ranked_paths_preserve_orthography_inflections_and_original_coordinates() {
    let (_dir, session) = setup(json!([
        ["国", "くに", "", "", 0, ["country"], 1, ""],
        [
            "株式会社",
            "かぶしきがいしゃ",
            "",
            "",
            0,
            ["company"],
            2,
            ""
        ],
        ["Tシャツ", "ティーシャツ", "", "", 0, ["shirt"], 3, ""],
        ["泳ぐ", "およぐ", "", "v5", 0, ["swim"], 4, ""],
        ["食べる", "たべる", "", "v1", 0, ["eat"], 5, ""]
    ]));
    for ranking in [
        TransformationRanking::PathLength,
        TransformationRanking::WeightedTieBreak,
    ] {
        for (source, term, cost) in [
            ("國", "国", 5),
            ("㍿", "株式会社", 1),
            ("Ｔシャツ", "Tシャツ", 1),
            ("およぎました", "泳ぐ", 2),
            ("ｵﾖｷﾞﾏｼﾀ", "泳ぐ", 27),
            ("食\u{e0100}べる", "食べる", 1),
            ("食\u{e0100}べました", "食べる", 2),
            ("食べさせられる", "食べる", 2),
        ] {
            let found = session
                .lookup_japanese(source, &options(ranking), &CancellationToken::default())
                .unwrap();
            let paths: Vec<_> = found
                .hits
                .iter()
                .filter(|hit| hit.hit.term == term)
                .collect();
            assert_eq!(paths.len(), 1, "{source}: {paths:?}");
            assert_eq!(paths[0].transformation_cost(), cost, "{source}");
            let text = format!("😀{source}。");
            let tapped = session
                .lookup_japanese_at(
                    &text,
                    Utf8Offset::new(&text, 4).unwrap(),
                    &options(ranking),
                    &CancellationToken::default(),
                )
                .unwrap();
            assert!(
                tapped
                    .hits
                    .iter()
                    .any(|hit| hit.hit.term == term && hit.span.range() == (4..4 + source.len()))
            );
        }
    }
}

#[test]
fn source_order_rejects_experimental_cost_and_budget_limits_remain_visible() {
    let (_dir, session) = setup(json!([["食べる", "たべる", "", "v1", 0, ["eat"], 1, ""]]));
    let mut opts = options(TransformationRanking::WeightedTieBreak);
    opts.ranking = JapaneseRanking::SourceOrder;
    assert!(
        session
            .lookup_japanese("食べた", &opts, &CancellationToken::default())
            .is_err()
    );
    opts.ranking = JapaneseRanking::Lexical;
    opts.max_candidates = 1;
    let found = session
        .lookup_japanese("食べた", &opts, &CancellationToken::default())
        .unwrap();
    assert!(found.is_truncated());
    assert_eq!(found.stats.candidates_generated, 1);
}

#[test]
fn path_length_is_the_default_and_the_legacy_name_is_gone() {
    assert_eq!(
        TransformationRanking::default(),
        TransformationRanking::PathLength
    );
    assert_eq!(
        serde_json::to_string(&TransformationRanking::PathLength).unwrap(),
        "\"PathLength\""
    );
    assert!(serde_json::from_str::<TransformationRanking>("\"Legacy\"").is_err());
}
