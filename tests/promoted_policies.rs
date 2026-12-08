//! Decisions 0039, 0041 and 0044: the policies that passed acceptance are part of the reader profiles.
//! `contextual` includes the katakana-name filter, nested A/B/C units, the reading tier and particle pairs, `reader` includes WeightedTieBreak,
//! `extended`, `recall` and the baseline keep the previous behaviour, and a client can still turn a policy off.

use crate::common;
use serde_json::json;
use std::sync::Arc;
use tachibana::{
    AnalyzedToken, ContextAnalyzer, Engine, Error, ImportOptions, Importer,
    JapaneseLookupOptions as Options, TransformationRanking, Utf8Span,
    contract::{
        ContractErrorCode, CoordinateUnit, HostEngine, HostSession, ReaderLookupOptions,
        ReaderLookupProfile, ReaderLookupRequest,
    },
};

#[derive(Debug)]
struct OneToken;

impl ContextAnalyzer for OneToken {
    fn analyze(&self, text: &str) -> Result<Vec<AnalyzedToken>, Error> {
        Ok(vec![
            AnalyzedToken::new(text.to_owned(), Utf8Span::new(text, 0..text.len())?)
                .with_pos(vec!["名詞".to_owned()]),
        ])
    }
}

fn session(with_analyzer: bool) -> (tempfile::TempDir, HostSession) {
    let directory = tempfile::tempdir().unwrap();
    let archive = directory.path().join("promoted.zip");
    common::write_zip(
        &archive,
        common::index("promoted"),
        &[(
            "term_bank_1.json",
            serde_json::to_vec(&json!([["猫", "ねこ", "", "", 0, ["cat"], 1, ""]])).unwrap(),
        )],
    );
    let root = directory.path().join("store");
    Importer::open(&root)
        .unwrap()
        .import_file(archive, &ImportOptions::default())
        .unwrap();
    let mut engine = Engine::open(&root).unwrap();
    if with_analyzer {
        engine = engine.with_context_analyzer(Arc::new(OneToken));
    }
    (directory, HostEngine::from(engine).session().unwrap())
}

#[test]
fn the_contextual_profile_includes_the_name_filter_and_nested_units() {
    let contextual = Options::contextual();
    assert!(contextual.context.filter_katakana_names && contextual.context.nested_units);
    let extended = Options::extended();
    assert!(!extended.context.filter_katakana_names && !extended.context.nested_units);
}

#[test]
fn the_contextual_profile_carries_particle_pairs_and_the_others_do_not() {
    // Decision 0044: a tap on の of ので or のだ asks for the expression. The policy needs the analyzer, so the profiles
    // without one, the baseline and recall keep it off.
    assert!(Options::contextual().context.particle_pairs);
    for frequency in [false, true] {
        assert!(
            tachibana::eval::presets::reader(true, frequency)
                .context
                .particle_pairs
        );
        assert!(
            !tachibana::eval::presets::reader(false, frequency)
                .context
                .particle_pairs
        );
        assert!(
            !tachibana::eval::presets::reader_baseline(true, frequency)
                .context
                .particle_pairs
        );
        assert!(
            !tachibana::eval::presets::reader_baseline(false, frequency)
                .context
                .particle_pairs
        );
    }
    assert!(!Options::extended().context.particle_pairs);
    assert!(!Options::recall().context.particle_pairs);
}

#[test]
fn the_contextual_profile_carries_kana_expressions_and_the_others_do_not() {
    // A tap on いつ of いつも asks for 何時も; measured on kana-expression-v1. The policy needs the analyzer.
    assert!(Options::contextual().context.kana_expressions);
    for frequency in [false, true] {
        assert!(
            tachibana::eval::presets::reader(true, frequency)
                .context
                .kana_expressions
        );
        assert!(
            !tachibana::eval::presets::reader(false, frequency)
                .context
                .kana_expressions
        );
        assert!(
            !tachibana::eval::presets::reader_baseline(true, frequency)
                .context
                .kana_expressions
        );
    }
    assert!(!Options::extended().context.kana_expressions);
    assert!(!Options::recall().context.kana_expressions);
}

#[test]
fn the_contextual_profile_carries_particle_capture_and_the_others_do_not() {
    // A tap on いつ of 彼はいつ keeps いつ instead of ハイツ (は + いつ); measured on Tatoeba and UD Japanese GSD.
    assert!(Options::contextual().context.particle_capture);
    for frequency in [false, true] {
        assert!(
            tachibana::eval::presets::reader(true, frequency)
                .context
                .particle_capture
        );
        assert!(
            !tachibana::eval::presets::reader(false, frequency)
                .context
                .particle_capture
        );
        assert!(
            !tachibana::eval::presets::reader_baseline(true, frequency)
                .context
                .particle_capture
        );
    }
    assert!(!Options::extended().context.particle_capture);
    assert!(!Options::recall().context.particle_capture);
}

#[test]
fn the_contextual_profile_drops_particle_homophones_and_the_others_do_not() {
    // A tap on が in NYARS, which has no entry for the particle, shows no 蛾; measured on held-out Tatoeba.
    assert!(Options::contextual().context.drop_particle_homophones);
    for frequency in [false, true] {
        assert!(
            tachibana::eval::presets::reader(true, frequency)
                .context
                .drop_particle_homophones
        );
        assert!(
            !tachibana::eval::presets::reader(false, frequency)
                .context
                .drop_particle_homophones
        );
        assert!(
            !tachibana::eval::presets::reader_baseline(true, frequency)
                .context
                .drop_particle_homophones
        );
    }
    assert!(!Options::extended().context.drop_particle_homophones);
    assert!(!Options::recall().context.drop_particle_homophones);
}

#[test]
fn the_reader_profiles_use_weighted_tie_break_and_the_building_blocks_do_not() {
    for context in [false, true] {
        for frequency in [false, true] {
            assert_eq!(
                tachibana::eval::presets::reader(context, frequency).transformation_ranking,
                TransformationRanking::WeightedTieBreak
            );
        }
    }
    assert_eq!(
        Options::extended().transformation_ranking,
        TransformationRanking::PathLength
    );
    assert_eq!(
        Options::contextual().transformation_ranking,
        TransformationRanking::PathLength
    );
}

#[test]
fn recall_keeps_the_previous_behaviour() {
    let recall = Options::recall();
    assert!(!recall.context.filter_katakana_names && !recall.context.nested_units);
    assert_eq!(
        recall.transformation_ranking,
        TransformationRanking::PathLength
    );
}

#[test]
fn the_baseline_is_the_reader_profile_without_the_promoted_policies() {
    for (context, frequency) in [(false, false), (false, true), (true, false), (true, true)] {
        let baseline = tachibana::eval::presets::reader_baseline(context, frequency);
        assert!(!baseline.context.filter_katakana_names && !baseline.context.nested_units);
        assert!(!baseline.context.reading_ranking);
        assert!(!baseline.context.particle_pairs);
        assert!(!baseline.context.final_particle_pairs);
        assert!(!baseline.context.kana_expressions);
        assert!(!baseline.context.particle_capture);
        assert!(!baseline.context.drop_particle_homophones);
        assert_eq!(
            baseline.transformation_ranking,
            TransformationRanking::PathLength
        );
        let mut promoted = tachibana::eval::presets::reader(context, frequency);
        promoted.context.filter_katakana_names = false;
        promoted.context.nested_units = false;
        promoted.context.reading_ranking = false;
        promoted.context.particle_pairs = false;
        promoted.context.final_particle_pairs = false;
        promoted.context.kana_expressions = false;
        promoted.context.particle_capture = false;
        promoted.context.drop_particle_homophones = false;
        promoted.transformation_ranking = TransformationRanking::PathLength;
        assert_eq!(baseline, promoted);
    }
}

#[test]
fn the_default_config_follows_the_profile() {
    let (_dir, session) = session(true);
    assert!(session.has_context_analyzer());
    let options = session.reader_options(&Default::default());
    assert!(
        options.context.filter_katakana_names
            && options.context.nested_units
            && options.context.reading_ranking
    );
    assert!(options.context.particle_pairs);
    assert_eq!(
        options.transformation_ranking,
        TransformationRanking::WeightedTieBreak
    );
    let (_dir, plain) = session_without_analyzer();
    assert!(!plain.has_context_analyzer());
    let options = plain.reader_options(&Default::default());
    assert!(
        !options.context.filter_katakana_names
            && !options.context.nested_units
            && !options.context.reading_ranking
    );
    assert!(!options.context.particle_pairs);
    assert_eq!(
        options.transformation_ranking,
        TransformationRanking::WeightedTieBreak
    );
}

fn session_without_analyzer() -> (tempfile::TempDir, HostSession) {
    session(false)
}

#[test]
fn automatic_reader_cards_ignore_analyzer_policies_without_an_analyzer() {
    let (_dir, plain) = session_without_analyzer();
    let mut options = ReaderLookupOptions::default();
    options.filter_katakana_names = Some(true);
    options.nested_units = Some(true);
    options.reading_ranking = Some(true);
    options.particle_pairs = Some(true);
    options.kana_expressions = Some(true);
    options.split_pairs = Some(true);
    options.final_particle_pairs = Some(true);
    options.particle_capture = Some(true);
    options.transformation_ranking = Some(TransformationRanking::PathLength);
    let request = ReaderLookupRequest::new(1, "猫", 0, CoordinateUnit::Utf16CodeUnits);

    let cards = plain
        .lookup_reader_cards(&request.clone().with_options(options.clone()))
        .unwrap();
    assert_eq!(cards.cards[0].word.term, "猫");
    assert!(cards.token.is_none());
    assert_eq!(
        plain.reader_options(&options).transformation_ranking,
        TransformationRanking::PathLength
    );

    options.profile = ReaderLookupProfile::Contextual;
    let error = plain
        .lookup_reader_cards(&request.with_options(options))
        .unwrap_err();
    assert_eq!(error.code, ContractErrorCode::InvalidLookupOptions);
}

#[test]
fn a_client_can_turn_each_promoted_policy_off() {
    let (_dir, session) = session(true);
    let config = {
        let mut config = ReaderLookupOptions::default();
        config.filter_katakana_names = Some(false);
        config.nested_units = Some(false);
        config.reading_ranking = Some(false);
        config.particle_pairs = Some(false);
        config.transformation_ranking = Some(TransformationRanking::PathLength);
        config
    };
    let options = session.reader_options(&config);
    assert!(
        !options.context.filter_katakana_names
            && !options.context.nested_units
            && !options.context.reading_ranking
    );
    assert!(!options.context.particle_pairs);
    assert_eq!(
        options.transformation_ranking,
        TransformationRanking::PathLength
    );
}

#[test]
fn the_recall_profile_ignores_the_policy_settings() {
    let (_dir, session) = session(true);
    let config = {
        let mut config = ReaderLookupOptions::default();
        config.profile = ReaderLookupProfile::Recall;
        config.filter_katakana_names = Some(true);
        config.nested_units = Some(true);
        config.reading_ranking = Some(true);
        config.particle_pairs = Some(true);
        config.transformation_ranking = Some(TransformationRanking::WeightedTieBreak);
        config
    };
    let options = session.reader_options(&config);
    assert!(
        !options.context.filter_katakana_names
            && !options.context.nested_units
            && !options.context.reading_ranking
    );
    assert!(!options.context.particle_pairs);
    assert_eq!(
        options.transformation_ranking,
        TransformationRanking::PathLength
    );
}

#[test]
fn the_recall_profile_takes_the_word_hits_setting() {
    let (_dir, session) = session(true);
    let recall = |word_hits| {
        session.reader_options(&{
            let mut config = ReaderLookupOptions::default();
            config.profile = ReaderLookupProfile::Recall;
            config.word_hits = word_hits;
            config
        })
    };
    // The size of the response is not a policy: Recall adds nothing by default and obeys an explicit setting.
    assert_eq!(recall(None).word_hits, 0);
    assert_eq!(recall(Some(5)).word_hits, 5);
}

#[test]
fn existing_json_configs_still_parse() {
    let on: ReaderLookupOptions =
        serde_json::from_value(json!({"filter_katakana_names": true})).unwrap();
    assert_eq!(on.filter_katakana_names, Some(true));
    let empty: ReaderLookupOptions = serde_json::from_value(json!({})).unwrap();
    assert_eq!(empty.filter_katakana_names, None);
    assert_eq!(empty.nested_units, None);
    assert_eq!(empty.reading_ranking, None);
    assert_eq!(empty.particle_pairs, None);
    assert_eq!(empty.transformation_ranking, None);
}
