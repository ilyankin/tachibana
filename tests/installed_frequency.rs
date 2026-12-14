use crate::common;

use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use tachibana::CancellationToken;
use tachibana::{
    Engine, FrequencyDictionary, FrequencyMode, ImportOptions, Importer,
    contract::{HostEngine, HostInstaller},
    search::{JapaneseLookupOptions, JapaneseRanking},
};

fn install(
    root: &Path,
    name: &str,
    mode: Option<&str>,
    rows: Value,
) -> (tachibana::DictionaryInfo, PathBuf) {
    let zip = root.parent().unwrap().join(format!("{name}.zip"));
    let mut index = common::index(name);
    if let Some(mode) = mode {
        index["frequencyMode"] = json!(mode);
    }
    common::write_zip(
        &zip,
        index,
        &[("term_meta_bank_1.json", serde_json::to_vec(&rows).unwrap())],
    );
    let info = Importer::open(root)
        .unwrap()
        .import_file(&zip, &ImportOptions::default())
        .unwrap();
    (info, zip)
}

#[test]
fn installed_priors_match_archive_keys_for_readings_duplicates_and_both_directions_without_the_zip()
{
    for (source_mode, mode) in [
        (Some("rank-based"), None),
        (Some("occurrence-based"), None),
        (None, Some(FrequencyMode::Rank)),
        (None, Some(FrequencyMode::Occurrence)),
        (Some("rank-based"), Some(FrequencyMode::Occurrence)),
        (Some("occurrence-based"), Some(FrequencyMode::Rank)),
    ] {
        let temporary = tempfile::tempdir().unwrap();
        let root = temporary.path().join("store");
        let (info, zip) = install(
            &root,
            "frequency",
            source_mode,
            json!([
                ["生", "freq", {"reading":"せい", "frequency":{"value":100,"displayValue":"100㋕"}}],
                ["生", "freq", {"reading":"セイ", "frequency":"5"}],
                ["生", "freq", {"reading":"しょう", "frequency":90}],
                ["見る", "freq", 12],
                ["見る", "freq", {"reading":"みる", "frequency":8}]
            ]),
        );
        assert_eq!(
            info.frequency_mode,
            source_mode.and_then(|mode| serde_json::from_value(serde_json::json!(mode)).ok())
        );
        let archive = FrequencyDictionary::open(&zip, mode).unwrap().unwrap();
        std::fs::remove_file(zip).unwrap();
        let engine = Engine::open(&root).unwrap();
        let engine = match mode {
            Some(mode) => engine.with_frequency(tachibana::FrequencySource::Installed {
                preferred: Some(info.dictionary_id.clone()),
                mode: Some(mode),
            }),
            None => engine.with_frequency(tachibana::FrequencySource::Installed {
                preferred: None,
                mode: None,
            }),
        };
        let session = engine.session().unwrap();
        let installed = session.frequency_dictionary().unwrap();
        for (term, reading) in [
            ("生", "せい"),
            ("生", "セイ"),
            ("生", "しょう"),
            ("生", "なま"),
            ("見る", "みる"),
            ("見る", "unknown"),
            ("猫", "ねこ"),
        ] {
            assert_eq!(
                installed.order_key(term, reading),
                archive.order_key(term, reading),
                "{source_mode:?}, {mode:?}: {term} {reading}"
            );
        }
        assert_eq!(installed.info(), archive.info());
    }
}

#[test]
fn automatic_and_preferred_selection_follow_enabled_order_and_pin_the_old_session() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    let (first, _) = install(
        &root,
        "first",
        Some("rank-based"),
        json!([["見る", "freq", 10]]),
    );
    let (second, _) = install(
        &root,
        "second",
        Some("rank-based"),
        json!([["見る", "freq", 20]]),
    );
    let installer = HostInstaller::open(&root).unwrap();
    let engine =
        Engine::open(&root)
            .unwrap()
            .with_frequency(tachibana::FrequencySource::Installed {
                preferred: None,
                mode: None,
            });
    let old = engine.session().unwrap();
    let key = |session: &tachibana::LookupSession| {
        session
            .frequency_dictionary()
            .and_then(|f| f.order_key("見る", "みる"))
    };
    assert_eq!(key(&old), Some(10));
    installer
        .set_order(&[
            second.dictionary_id.to_string(),
            first.dictionary_id.to_string(),
        ])
        .unwrap();
    assert_eq!(key(&engine.session().unwrap()), Some(20));
    assert_eq!(key(&old), Some(10));
    let preferred =
        Engine::open(&root)
            .unwrap()
            .with_frequency(tachibana::FrequencySource::Installed {
                preferred: Some(first.dictionary_id.clone()),
                mode: None,
            });
    let pinned = preferred.session().unwrap();
    assert_eq!(key(&pinned), Some(10));
    installer
        .set_enabled(&first.dictionary_id.to_string(), false)
        .unwrap();
    assert_eq!(key(&preferred.session().unwrap()), Some(20));
    assert_eq!(key(&pinned), Some(10));
    installer.delete(&first.dictionary_id.to_string()).unwrap();
    assert_eq!(key(&preferred.session().unwrap()), Some(20));
    assert_eq!(key(&pinned), Some(10));
    installer
        .set_enabled(&second.dictionary_id.to_string(), false)
        .unwrap();
    assert_eq!(key(&engine.session().unwrap()), None);
}

#[test]
fn unknown_modes_display_only_values_and_invalid_ranks_do_not_block_the_next_usable_prior() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    let (unknown, _) = install(
        &root,
        "unknown",
        Some("unknown"),
        json!([["見る", "freq", 1]]),
    );
    install(
        &root,
        "display",
        Some("rank-based"),
        json!([["見る", "freq", "top 10%"], ["見る", "freq", 0]]),
    );
    let (numeric, _) = install(
        &root,
        "numeric",
        Some("occurrence-based"),
        json!([["見る", "freq", 0], ["猫", "freq", 100]]),
    );
    let session = Engine::open(&root)
        .unwrap()
        .with_frequency(tachibana::FrequencySource::Installed {
            preferred: Some(unknown.dictionary_id),
            mode: None,
        })
        .session()
        .unwrap();
    let prior = session.frequency_dictionary().unwrap();
    assert_eq!(prior.info().source_sha256, numeric.source_sha256);
    assert_eq!(prior.order_key("見る", "みる"), Some(0));
    assert_eq!(prior.order_key("猫", "ねこ"), Some(-100));
}

#[test]
fn installed_frequency_without_a_mode_is_skipped_for_the_next_usable_prior() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    let (legacy, _) = install(&root, "legacy", None, json!([["見る", "freq", 10]]));
    let engine =
        Engine::open(&root)
            .unwrap()
            .with_frequency(tachibana::FrequencySource::Installed {
                preferred: None,
                mode: None,
            });
    assert!(engine.session().unwrap().frequency_dictionary().is_none());
    let host = HostEngine::open(&root, &{
        let mut config = tachibana::contract::HostEngineOptions::default();
        config.frequency = tachibana::contract::HostFrequency::Installed {
            preferred: None,
            mode: None,
        };
        config
    })
    .unwrap()
    .session()
    .unwrap();
    assert!(!host.has_frequency_dictionary());
    let (ranked, _) = install(
        &root,
        "ranked",
        Some("rank-based"),
        json!([["見る", "freq", 20]]),
    );
    for preferred in [None, Some(legacy.dictionary_id.clone())] {
        let session = Engine::open(&root)
            .unwrap()
            .with_frequency(tachibana::FrequencySource::Installed {
                preferred,
                mode: None,
            })
            .session()
            .unwrap();
        let prior = session.frequency_dictionary().unwrap();
        assert_eq!(prior.info().source_sha256, ranked.source_sha256);
        assert_eq!(prior.order_key("見る", "みる"), Some(20));
    }
}

#[test]
fn an_explicit_direction_applies_to_the_preferred_dictionary_only() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    let (preferred, _) = install(
        &root,
        "preferred",
        Some("rank-based"),
        json!([["見る", "freq", 10]]),
    );
    let (fallback, _) = install(
        &root,
        "fallback",
        Some("rank-based"),
        json!([["見る", "freq", 20]]),
    );
    let engine =
        Engine::open(&root)
            .unwrap()
            .with_frequency(tachibana::FrequencySource::Installed {
                preferred: Some(preferred.dictionary_id.clone()),
                mode: Some(FrequencyMode::Occurrence),
            });
    let session = engine.session().unwrap();
    let prior = session.frequency_dictionary().unwrap();
    assert_eq!(prior.info().mode, FrequencyMode::Occurrence);
    assert_eq!(prior.order_key("見る", "みる"), Some(-10));
    HostInstaller::open(&root)
        .unwrap()
        .set_enabled(&preferred.dictionary_id.to_string(), false)
        .unwrap();
    let session = engine.session().unwrap();
    let prior = session.frequency_dictionary().unwrap();
    assert_eq!(prior.info().source_sha256, fallback.source_sha256);
    assert_eq!(prior.info().mode, FrequencyMode::Rank);
    assert_eq!(prior.order_key("見る", "みる"), Some(20));
}

#[test]
fn sessions_over_the_same_snapshot_share_a_rebuilt_prior() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    let (legacy, _) = install(&root, "legacy", None, json!([["見る", "freq", 10]]));
    let engine =
        Engine::open(&root)
            .unwrap()
            .with_frequency(tachibana::FrequencySource::Installed {
                preferred: Some(legacy.dictionary_id.clone()),
                mode: Some(FrequencyMode::Rank),
            });
    let first = engine.session().unwrap();
    let second = engine.clone().session().unwrap();
    assert!(std::ptr::eq(
        first.frequency_dictionary().unwrap(),
        second.frequency_dictionary().unwrap()
    ));
    let occurrence = engine
        .clone()
        .with_frequency(tachibana::FrequencySource::Installed {
            preferred: Some(legacy.dictionary_id.clone()),
            mode: Some(FrequencyMode::Occurrence),
        })
        .session()
        .unwrap();
    assert_eq!(
        occurrence
            .frequency_dictionary()
            .unwrap()
            .order_key("見る", "みる"),
        Some(-10)
    );
    assert_eq!(
        first
            .frequency_dictionary()
            .unwrap()
            .order_key("見る", "みる"),
        Some(10)
    );
}

#[test]
fn an_explicit_frequency_direction_changes_the_ranked_result_without_reimporting() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    let (info, archive) = install(
        &root,
        "legacy",
        None,
        json!([
            ["生", "freq", {"reading":"せい", "frequency":100}],
            ["生", "freq", {"reading":"しょう", "frequency":5}],
        ]),
    );
    let terms = temporary.path().join("terms.zip");
    common::write_zip(
        &terms,
        common::index("terms"),
        &[(
            "term_bank_1.json",
            serde_json::to_vec(&json!([
                ["生", "せい", null, "", 0, ["life"], 1, ""],
                ["生", "しょう", null, "", 0, ["life"], 2, ""],
            ]))
            .unwrap(),
        )],
    );
    Importer::open(&root)
        .unwrap()
        .import_file(&terms, &ImportOptions::default())
        .unwrap();
    // This is the existing v3 layout for a source without frequencyMode: values were stored, the index was not.
    let snapshot = root
        .join("snapshots")
        .join(info.snapshot_id.as_str())
        .join("dictionary.sqlite3");
    let connection = rusqlite::Connection::open(snapshot).unwrap();
    assert_eq!(
        connection
            .query_row("SELECT length(freq_index) FROM codec", [], |row| row
                .get::<_, i64>(0))
            .unwrap(),
        0
    );
    drop(connection);
    let engine = Engine::open(&root).unwrap();
    let pinned_rank = engine
        .clone()
        .with_frequency(tachibana::FrequencySource::Installed {
            preferred: Some(info.dictionary_id.clone()),
            mode: Some(FrequencyMode::Rank),
        })
        .session()
        .unwrap();
    for (mode, expected) in [
        (FrequencyMode::Rank, "しょう"),
        (FrequencyMode::Occurrence, "せい"),
    ] {
        let session = engine
            .clone()
            .with_frequency(tachibana::FrequencySource::Installed {
                preferred: Some(info.dictionary_id.clone()),
                mode: Some(mode),
            })
            .session()
            .unwrap();
        assert_eq!(session.frequency_dictionary().unwrap().info().mode, mode);
        assert!(
            session
                .frequency_dictionary()
                .unwrap()
                .info()
                .index
                .get("frequencyMode")
                .is_none()
        );
        for ranking in [
            JapaneseRanking::Frequency,
            JapaneseRanking::FrequencyGuarded,
        ] {
            let mut options = JapaneseLookupOptions::default();
            options.ranking = ranking;
            options.limit = 1;
            let found = session
                .lookup_japanese("生", &options, &CancellationToken::default())
                .unwrap();
            assert_eq!(found.hits[0].hit.reading, expected, "{mode:?}, {ranking:?}");
        }
        let host = HostEngine::open(&root, &{
            let mut config = tachibana::contract::HostEngineOptions::default();
            config.frequency = tachibana::contract::HostFrequency::Installed {
                preferred: Some(info.dictionary_id.to_string()),
                mode: Some(mode),
            };
            config
        })
        .unwrap()
        .session()
        .unwrap();
        assert!(host.has_frequency_dictionary());
        let request = tachibana::contract::JapaneseLookupRequest::new(1, "生").with_options({
            let mut options = tachibana::search::JapaneseLookupOptions::default();
            options.ranking = JapaneseRanking::Frequency;
            options
        });
        assert_eq!(
            host.lookup_japanese(&request).unwrap().hits[0].hit.reading,
            expected
        );
        let prior = engine
            .open_frequency_archive(&archive, Some(mode))
            .unwrap()
            .unwrap();
        let archive_host = HostEngine::from(
            engine
                .clone()
                .with_frequency(tachibana::FrequencySource::Archive(prior)),
        )
        .session()
        .unwrap();
        assert_eq!(
            archive_host.lookup_japanese(&request).unwrap().hits[0]
                .hit
                .reading,
            expected
        );
    }
    let mut options = JapaneseLookupOptions::default();
    options.ranking = JapaneseRanking::Frequency;
    assert_eq!(
        pinned_rank
            .lookup_japanese("生", &options, &CancellationToken::default())
            .unwrap()
            .hits[0]
            .hit
            .reading,
        "しょう"
    );
    // A ZIP without a direction is valid but cannot rank, so no prior is attached.
    assert!(
        engine
            .open_frequency_archive(&archive, None)
            .unwrap()
            .is_none()
    );
    let undirected = HostEngine::from(engine.clone()).session().unwrap();
    assert!(!undirected.has_frequency_dictionary());
    let cards = undirected
        .lookup_cards(
            &tachibana::contract::ResolveRequest::new(
                1,
                "生",
                0,
                tachibana::contract::CoordinateUnit::Utf8Bytes,
            ),
            &tachibana::CancellationToken::default(),
        )
        .unwrap();
    assert_eq!(cards.cards[0].word.reading, "せい");
}

#[test]
fn a_missing_preference_falls_back_and_frequency_remains_opt_in_for_generic_sdk_clients() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    install(
        &root,
        "frequency",
        Some("rank-based"),
        json!([["見る", "freq", 10]]),
    );
    assert!(
        Engine::open(&root)
            .unwrap()
            .session()
            .unwrap()
            .frequency_dictionary()
            .is_none()
    );
    let session = Engine::open(&root)
        .unwrap()
        .with_frequency(tachibana::FrequencySource::Installed {
            preferred: Some("11111111-1111-4111-8111-111111111111".parse().unwrap()),
            mode: None,
        })
        .session()
        .unwrap();
    assert_eq!(
        session
            .frequency_dictionary()
            .unwrap()
            .order_key("見る", "みる"),
        Some(10)
    );
}

#[test]
fn empty_installation_and_unusable_frequency_metadata_leave_the_prior_absent() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    Importer::open(&root).unwrap();
    let engine =
        Engine::open(&root)
            .unwrap()
            .with_frequency(tachibana::FrequencySource::Installed {
                preferred: None,
                mode: None,
            });
    assert!(engine.session().unwrap().frequency_dictionary().is_none());
    install(
        &root,
        "display",
        Some("rank-based"),
        json!([["見る", "freq", "common"]]),
    );
    assert!(engine.session().unwrap().frequency_dictionary().is_none());
}
