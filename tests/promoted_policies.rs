//! Decisions 0039, 0041 and 0044: the policies that passed acceptance are part of the reader profiles.
//! `contextual` includes the katakana-name filter, nested A/B/C units, the reading tier and particle pairs, `reader` includes WeightedTieBreak,
//! `extended`, `recall` and the baseline keep the previous behaviour, and a client can still turn a policy off.

use crate::common;
use serde_json::json;
use std::sync::Arc;
use tachibana::{
    AnalyzedToken, CancellationToken, ContextAnalyzer, ContextMode, Engine, Error, ImportOptions,
    Importer, Utf8Span,
    contract::{ContractErrorCode, CoordinateUnit, HostEngine, HostSession, ResolveRequest},
    search::{JapaneseLookupOptions as Options, TransformationRanking},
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
fn reader_presets_match_attached_analyzer_and_frequency() {
    let (_dir, session) = session(true);
    assert!(session.has_context_analyzer());
    let options = tachibana::eval::presets::reader(true, false);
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
    let options = tachibana::eval::presets::reader(false, false);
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
fn automatic_reader_cards_work_without_an_analyzer_and_required_context_fails() {
    let (_dir, plain) = session_without_analyzer();
    let cancel = CancellationToken::default();
    let mut request = ResolveRequest::new(1, "猫", 0, CoordinateUnit::Utf16CodeUnits);

    let cards = plain.lookup_cards(&request, &cancel).unwrap();
    assert_eq!(cards.cards[0].word.term, "猫");
    assert!(cards.decision.token.is_none());
    assert_eq!(cards.decision.context_status, "Unavailable");

    request.context = Some(ContextMode::Required);
    let error = plain.lookup_cards(&request, &cancel).unwrap_err();
    assert_eq!(error.code, ContractErrorCode::ContextAnalysis);
}

#[test]
fn low_level_search_options_can_toggle_promoted_policies_and_word_hits() {
    let mut options = tachibana::eval::presets::reader(true, false);
    options.context.filter_katakana_names = false;
    options.context.nested_units = false;
    options.context.reading_ranking = false;
    options.context.particle_pairs = false;
    options.transformation_ranking = TransformationRanking::PathLength;
    assert!(
        !options.context.filter_katakana_names
            && !options.context.nested_units
            && !options.context.reading_ranking
            && !options.context.particle_pairs
    );
    assert_eq!(
        options.transformation_ranking,
        TransformationRanking::PathLength
    );

    let mut recall = Options::recall();
    assert_eq!(recall.word_hits, 0);
    recall.word_hits = 5;
    assert_eq!(recall.word_hits, 5);
}
