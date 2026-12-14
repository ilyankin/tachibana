//! Public reader API, detached selections and pinned dictionary installations.
use crate::{common, reader_cards::install};
use serde_json::json;
use std::{assert_matches, sync::Arc};
use tachibana::{
    CancellationToken, ContextMode, ContextStatus, Engine, Error, FrequencyDictionary,
    FrequencyMode, FrequencySource, ImportOptions, Importer, LookupOutcome, Utf8Offset,
    Utf16Offset,
};

fn fixture() -> (tempfile::TempDir, Engine) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("store");
    install(
        &root,
        &[(
            "A",
            json!([
                ["生", "なま", null, "", 0, ["raw"], 1, ""],
                ["生", "せい", null, "", 0, ["life"], 2, ""],
                ["生", "しょう", null, "", 0, ["birth"], 3, ""],
                ["生", "き", null, "", 0, ["pure"], 4, ""]
            ]),
            json!([]),
        )],
    );
    (dir, Engine::open(&root).unwrap())
}

#[test]
fn selected_words_keep_rank_ids_and_highlight_across_detachment() {
    let (_dir, engine) = fixture();
    let session = engine.session().unwrap();
    let result = {
        let text = String::from("🍡生");
        session
            .at(&text, Utf16Offset::new(&text, 2).unwrap())
            .resolve()
            .unwrap()
    };
    let LookupOutcome::Found(found) = result.outcome() else {
        panic!("expected readings")
    };
    assert_eq!(found.alternatives().len(), 3);
    assert_eq!(found.first().term(), "生");
    assert_eq!(result.context_status(), ContextStatus::Unavailable);
    let ids = result
        .words()
        .iter()
        .map(|word| word.id())
        .collect::<Vec<_>>();
    let requested = [ids[3], ids[1], ids[1]];
    let selected = result.load_selected(&requested).unwrap();
    assert_eq!(
        selected
            .cards()
            .iter()
            .map(|card| card.word_id())
            .collect::<Vec<_>>(),
        [ids[1], ids[3]]
    );
    assert_eq!(selected.highlight(), result.highlight());
    assert_eq!(selected.highlight().unwrap().range(), 4..7);
    let empty = result.load_selected(&[]).unwrap();
    assert!(empty.cards().is_empty());
    assert_eq!(empty.highlight(), result.highlight());
    let other = session
        .at("生", Utf8Offset::new("生", 0).unwrap())
        .resolve()
        .unwrap();
    assert_matches!(other.load_selected(&[ids[1]]), Err(Error::InvalidWordId));
    let empty = session.at_utf8("犬", 0).resolve().unwrap().into_owned();
    assert_matches!(
        session.load_selected(&empty, &[ids[3]]),
        Err(Error::InvalidWordId)
    );
    let owned = result.into_owned();
    drop(session);
    let reopened = engine.session().unwrap();
    let loaded = reopened.load_selected(&owned, &requested).unwrap();
    assert_eq!(loaded.cards()[0].word_id(), ids[1]);
    assert_eq!(loaded.cards()[1].word_id(), ids[3]);
    assert_eq!(loaded.highlight(), owned.highlight());
}

#[test]
fn pinned_words_survive_replacement_while_detached_results_reject_new_snapshots() {
    let (dir, engine) = fixture();
    let session = engine.session().unwrap();
    let result = session.at_utf8("生", 0).resolve().unwrap();
    let first = result.first().unwrap();
    let id = first.id();
    let original = first.entries()[0].entry().clone();
    let installer = Importer::open(dir.path().join("store")).unwrap();
    let source = dir.path().join("new.zip");
    common::write_zip(
        &source,
        common::index("A"),
        &[(
            "term_bank_1.json",
            serde_json::to_vec(&json!([[
                "生",
                "なま",
                null,
                "",
                0,
                ["replacement"],
                1,
                ""
            ]]))
            .unwrap(),
        )],
    );
    let mut options = ImportOptions::default();
    options.replace = Some(session.dictionaries().next().unwrap().dictionary_id.clone());
    installer.import_file(&source, &options).unwrap();
    installer.collect_garbage().unwrap();
    let card = first.load_card().unwrap();
    assert_eq!(card.sections()[0].articles()[0].entry(), &original);
    assert_ne!(
        card.sections()[0].articles()[0].body().meanings().unwrap(),
        ["replacement"]
    );
    let fresh = engine.session().unwrap();
    let new = fresh.at_utf8("生", 0).resolve().unwrap();
    assert_ne!(new.first().unwrap().entries()[0].entry(), &original);
    assert_matches!(new.load_selected(&[id]), Err(Error::InvalidWordId));
    let owned = result.into_owned();
    assert_matches!(
        fresh.load_selected(&owned, &[id]),
        Err(Error::StaleResolution)
    );
    assert_eq!(
        session
            .load_selected(&owned, &[id])
            .unwrap()
            .first()
            .unwrap()
            .word_id(),
        id
    );
}

#[test]
fn title_metadata_order_and_frequency_are_part_of_the_selection() {
    let (dir, engine) = fixture();
    let installer = Importer::open(dir.path().join("store")).unwrap();
    let session = engine.session().unwrap();
    let dictionary = session.dictionaries().next().unwrap().dictionary_id.clone();
    let original = session.at_utf8("生", 0).resolve().unwrap().into_owned();
    let id = original.words()[0].id();
    installer.rename(&dictionary, Some("renamed")).unwrap();
    assert_matches!(
        engine.session().unwrap().load_selected(&original, &[id]),
        Err(Error::StaleResolution)
    );
    installer.rename(&dictionary, None).unwrap();
    let source = dir.path().join("meta.zip");
    common::term_meta_zip(&source, "freq", json!([["生", "freq", 42]]));
    let meta = installer
        .import_file(&source, &ImportOptions::default())
        .unwrap();
    let current = engine.session().unwrap();
    assert_matches!(
        current.load_selected(&original, &[id]),
        Err(Error::StaleResolution)
    );
    assert!(
        session
            .load_selected(&original, &[id])
            .unwrap()
            .first()
            .unwrap()
            .meta()
            .frequencies
            .is_empty()
    );
    let saved = current.at_utf8("生", 0).resolve().unwrap().into_owned();
    let id = saved.words()[0].id();
    let archive = |mode| {
        engine
            .clone()
            .with_frequency(FrequencySource::Archive(Arc::new(
                FrequencyDictionary::open(&source, Some(mode))
                    .unwrap()
                    .unwrap(),
            )))
            .session()
            .unwrap()
    };
    let ranked = archive(FrequencyMode::Rank);
    assert_matches!(
        ranked.load_selected(&saved, &[id]),
        Err(Error::StaleResolution)
    );
    let prior = ranked.at_utf8("生", 0).resolve().unwrap().into_owned();
    let prior_id = prior.words()[0].id();
    assert!(
        archive(FrequencyMode::Rank)
            .load_selected(&prior, &[prior_id])
            .is_ok()
    );
    assert_matches!(
        archive(FrequencyMode::Occurrence).load_selected(&prior, &[prior_id]),
        Err(Error::StaleResolution)
    );
    installer
        .set_order(&[meta.dictionary_id, dictionary])
        .unwrap();
    assert_matches!(
        engine.session().unwrap().load_selected(&saved, &[id]),
        Err(Error::StaleResolution)
    );
}

#[test]
fn late_loading_uses_an_independent_cancel_token() {
    let (_dir, engine) = fixture();
    let session = engine.session().unwrap();
    let token = CancellationToken::default();
    let result = session
        .at_utf16("生", 0)
        .cancellation(&token)
        .context(ContextMode::Disabled)
        .resolve()
        .unwrap();
    token.cancel();
    assert_matches!(
        session.at_utf8("生", 0).cancellation(&token).resolve(),
        Err(Error::Cancelled)
    );
    assert_matches!(
        result.load_cards_with_cancellation(&token),
        Err(Error::Cancelled)
    );
    assert_matches!(
        result.first().unwrap().load_card_with_cancellation(&token),
        Err(Error::Cancelled)
    );
    assert_eq!(result.load_cards().unwrap().cards().len(), 4);
    let owned = result.into_owned();
    let id = owned.words()[0].id();
    assert_matches!(
        session.load_selected_with_cancellation(&owned, &[id], &token),
        Err(Error::Cancelled)
    );
    assert_eq!(
        session.load_selected(&owned, &[id]).unwrap().cards().len(),
        1
    );
    assert_matches!(
        session.at_utf8("🐈", 1).resolve(),
        Err(Error::InvalidPosition { .. })
    );
    assert_matches!(
        session.at_utf16("🐈", 1).resolve(),
        Err(Error::InvalidUtf16Position { .. })
    );
    assert_matches!(
        session.at_utf8("犬", 0).resolve().unwrap().outcome(),
        LookupOutcome::NoMatch
    );
}

#[test]
fn invalid_positions_take_precedence_over_cancellation() {
    let (_dir, engine) = fixture();
    let session = engine.session().unwrap();
    let token = CancellationToken::default();
    token.cancel();
    assert_matches!(
        session.at_utf8("猫", 3).cancellation(&token).resolve(),
        Err(Error::InvalidPosition { offset: 3 })
    );
    assert_matches!(
        session.at_utf16("🐈", 1).cancellation(&token).resolve(),
        Err(Error::InvalidUtf16Position { offset: 1 })
    );
}
