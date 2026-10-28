use crate::common;

use jp_dictionary::{
    Engine, FrequencyDictionary, ImportOptions, Importer, contract::HostInstaller,
};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

fn install(
    root: &Path,
    name: &str,
    mode: Option<&str>,
    rows: Value,
) -> (jp_dictionary::DictionaryInfo, PathBuf) {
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
    let info = Importer::new(root)
        .unwrap()
        .import_yomitan(&zip, &ImportOptions::default())
        .unwrap();
    (info, zip)
}

#[test]
fn installed_priors_match_archive_keys_for_readings_duplicates_and_both_directions_without_the_zip()
{
    for mode in ["rank-based", "occurrence-based"] {
        let temporary = tempfile::tempdir().unwrap();
        let root = temporary.path().join("store");
        let (_, zip) = install(
            &root,
            "frequency",
            Some(mode),
            json!([
                ["生", "freq", {"reading":"せい", "frequency":{"value":100,"displayValue":"100㋕"}}],
                ["生", "freq", {"reading":"セイ", "frequency":"5"}],
                ["生", "freq", {"reading":"しょう", "frequency":90}],
                ["見る", "freq", 12],
                ["見る", "freq", {"reading":"みる", "frequency":8}]
            ]),
        );
        let archive = FrequencyDictionary::open_yomitan(&zip).unwrap();
        std::fs::remove_file(zip).unwrap();
        let session = Engine::open(&root)
            .unwrap()
            .with_installed_frequency_dictionary(None)
            .session()
            .unwrap();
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
                "{mode} {term} {reading}"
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
    let engine = Engine::open(&root)
        .unwrap()
        .with_installed_frequency_dictionary(None);
    let old = engine.session().unwrap();
    let key = |session: &jp_dictionary::LookupSession| {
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
    let preferred = Engine::open(&root)
        .unwrap()
        .with_installed_frequency_dictionary(Some(first.dictionary_id.clone()));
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
    let (unknown, _) = install(&root, "unknown", None, json!([["見る", "freq", 1]]));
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
        .with_installed_frequency_dictionary(Some(unknown.dictionary_id))
        .session()
        .unwrap();
    let prior = session.frequency_dictionary().unwrap();
    assert_eq!(prior.info().source_sha256, numeric.source_sha256);
    assert_eq!(prior.order_key("見る", "みる"), Some(0));
    assert_eq!(prior.order_key("猫", "ねこ"), Some(-100));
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
        .with_installed_frequency_dictionary(Some(
            "11111111-1111-4111-8111-111111111111".parse().unwrap(),
        ))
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
    Importer::new(&root).unwrap();
    let engine = Engine::open(&root)
        .unwrap()
        .with_installed_frequency_dictionary(None);
    assert!(engine.session().unwrap().frequency_dictionary().is_none());
    install(
        &root,
        "display",
        Some("rank-based"),
        json!([["見る", "freq", "common"]]),
    );
    assert!(engine.session().unwrap().frequency_dictionary().is_none());
}
