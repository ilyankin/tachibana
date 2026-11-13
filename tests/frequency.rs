use jp_dictionary::{
    Engine, Error, FrequencyDictionary, FrequencyMode, ImportOptions, Importer,
    JapaneseLookupLimit, JapaneseLookupOptions, JapaneseRanking,
    contract::{ContractJapaneseLookupOptions, HostEngine, JapaneseQueryLookupRequest},
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::Write,
    path::{Path, PathBuf},
    sync::Arc,
};
use zip::{ZipWriter, write::SimpleFileOptions};

fn archive(root: &Path, name: &str, bank: &str, index: Value, rows: Value) -> PathBuf {
    let path = root.join(name);
    let mut writer = ZipWriter::new(File::create(&path).unwrap());
    for (name, data) in [("index.json", index), (bank, rows)] {
        writer
            .start_file(name, SimpleFileOptions::default())
            .unwrap();
        writer
            .write_all(&serde_json::to_vec(&data).unwrap())
            .unwrap();
    }
    writer.finish().unwrap();
    path
}

fn profile(root: &Path, name: &str, mode: &str, rows: Value) -> PathBuf {
    archive(
        root,
        name,
        "term_meta_bank_1.json",
        json!({
            "title":"Frequency Fixture", "revision":"1", "format":3,
            "frequencyMode":mode, "attribution":"Fixture Author"
        }),
        rows,
    )
}

#[test]
fn frequencies_keep_readings_separate_and_respect_the_declared_direction() {
    let temporary = tempfile::tempdir().unwrap();
    for (mode, expected) in [("rank-based", 5), ("occurrence-based", -100)] {
        let path = profile(
            temporary.path(),
            "frequency.zip",
            mode,
            json!([
                ["生", "freq", {"reading":"せい", "frequency":{"value":100,"displayValue":"100㋕"}}],
                ["生", "freq", {"reading":"セイ", "frequency":"5"}],
                ["生", "freq", {"reading":"しょう", "frequency":90}],
                ["見る", "freq", 12],
                ["見る", "freq", {"reading":"みる", "frequency":8}],
                ["猫", "pitch", []]
            ]),
        );
        let dictionary = FrequencyDictionary::open_yomitan(&path).unwrap();
        assert_eq!(dictionary.order_key("生", "せい"), Some(expected));
        assert_eq!(dictionary.order_key("生", "セイ"), Some(expected));
        assert_eq!(
            dictionary.order_key("生", "しょう"),
            Some(if expected > 0 { 90 } else { -90 })
        );
        assert_eq!(dictionary.order_key("生", "なま"), None);
        assert_eq!(
            dictionary.order_key("見る", "みる"),
            Some(if expected > 0 { 8 } else { -8 })
        );
        assert_eq!(
            dictionary.order_key("見る", "unknown"),
            Some(if expected > 0 { 12 } else { -12 })
        );
        assert_eq!(dictionary.order_key("猫", "ねこ"), None);
        assert_eq!(dictionary.info().entries, 4);
        assert_eq!(dictionary.info().rows, 6);
        assert_eq!(dictionary.info().index["attribution"], "Fixture Author");
        assert_eq!(
            dictionary.info().source_sha256,
            format!("{:x}", Sha256::digest(std::fs::read(path).unwrap()))
        );
    }
}

#[test]
fn frequency_loader_requires_an_explicit_direction_and_rejects_ambiguous_numbers() {
    let temporary = tempfile::tempdir().unwrap();
    let path = archive(
        temporary.path(),
        "legacy.zip",
        "term_meta_bank_1.json",
        json!({"title":"Legacy", "revision":"1", "format":3}),
        json!([["猫", "freq", 3]]),
    );
    assert!(matches!(
        FrequencyDictionary::open_yomitan(&path),
        Err(Error::InvalidArchive(_))
    ));
    let loaded = FrequencyDictionary::open_yomitan_with_options(
        &path,
        Some(FrequencyMode::Occurrence),
        &ImportOptions::default(),
    )
    .unwrap();
    assert_eq!(loaded.order_key("猫", ""), Some(-3));
    for value in [
        json!(0),
        json!(-1),
        json!(1.5),
        json!("10㋕"),
        json!(true),
        json!({"reading":"","frequency":1}),
    ] {
        let path = profile(
            temporary.path(),
            "invalid.zip",
            "rank-based",
            json!([["猫", "freq", value]]),
        );
        assert!(
            FrequencyDictionary::open_yomitan(path).is_err(),
            "accepted {value}"
        );
    }
    let path = profile(
        temporary.path(),
        "count.zip",
        "occurrence-based",
        json!([["猫", "freq", 0]]),
    );
    assert_eq!(
        FrequencyDictionary::open_yomitan(path)
            .unwrap()
            .order_key("猫", ""),
        Some(0)
    );
}

#[test]
fn an_undirected_zip_loads_without_a_prior_and_an_explicit_direction_replaces_the_declared_one() {
    let temporary = tempfile::tempdir().unwrap();
    let legacy = archive(
        temporary.path(),
        "legacy.zip",
        "term_meta_bank_1.json",
        json!({"title":"Legacy", "revision":"1", "format":3}),
        json!([["猫", "freq", 3]]),
    );
    assert!(
        FrequencyDictionary::open_yomitan_with_mode(&legacy, None)
            .unwrap()
            .is_none()
    );
    // The archive is still validated before the missing direction is reported.
    let broken = archive(
        temporary.path(),
        "broken.zip",
        "term_meta_bank_1.json",
        json!({"title":"Broken", "revision":"1", "format":2}),
        json!([]),
    );
    assert!(FrequencyDictionary::open_yomitan_with_mode(&broken, None).is_err());
    let counts = profile(
        temporary.path(),
        "counts.zip",
        "occurrence-based",
        json!([["猫", "freq", 0], ["犬", "freq", 7]]),
    );
    let ranked = FrequencyDictionary::open_yomitan_with_mode(&counts, Some(FrequencyMode::Rank))
        .unwrap()
        .unwrap();
    assert_eq!(ranked.order_key("猫", ""), None);
    assert_eq!(ranked.order_key("犬", ""), Some(7));
    let invalid = profile(
        temporary.path(),
        "invalid-mode.zip",
        "unknown",
        json!([["猫", "freq", 3]]),
    );
    assert!(FrequencyDictionary::open_yomitan_with_mode(&invalid, None).is_err());
    assert_eq!(
        FrequencyDictionary::open_yomitan_with_mode(&invalid, Some(FrequencyMode::Occurrence))
            .unwrap()
            .unwrap()
            .order_key("猫", ""),
        Some(-3)
    );
}

#[test]
fn frequency_loading_obeys_cancellation_and_resource_budgets() {
    let temporary = tempfile::tempdir().unwrap();
    let path = profile(
        temporary.path(),
        "frequency.zip",
        "rank-based",
        json!([["猫", "freq", 1], ["犬", "freq", 2]]),
    );
    let options = ImportOptions::default();
    options.cancellation.cancel();
    assert!(matches!(
        FrequencyDictionary::open_yomitan_with_options(&path, None, &options),
        Err(Error::Cancelled)
    ));
    for budget in 0..5 {
        let mut options = ImportOptions::default();
        match budget {
            0 => options.limits.max_entries = 1,
            1 => options.limits.max_row_bytes = 1,
            2 => options.limits.max_files = 1,
            3 => options.limits.max_file_bytes = 1,
            _ => options.limits.max_total_bytes = 1,
        }
        assert!(
            matches!(
                FrequencyDictionary::open_yomitan_with_options(&path, None, &options),
                Err(Error::LimitExceeded { .. })
            ),
            "budget {budget}"
        );
    }
    let path = archive(
        temporary.path(),
        "bad-path.zip",
        "../term_meta_bank_1.json",
        json!({}),
        json!([]),
    );
    assert!(matches!(
        FrequencyDictionary::open_yomitan(path),
        Err(Error::InvalidArchive(_))
    ));
}

#[test]
fn frequency_ranking_precedes_sql_limits_and_is_explicit_and_session_local() {
    let temporary = tempfile::tempdir().unwrap();
    let path = profile(
        temporary.path(),
        "frequency.zip",
        "rank-based",
        json!([
            ["看る","freq",{"reading":"みる","frequency":1000}],
            ["見る","freq",{"reading":"みる","frequency":10}],
            ["為","freq",1], ["ため","freq",1000],
            ["猫","freq",10000], ["犬","freq",1]
        ]),
    );
    let frequency = Arc::new(FrequencyDictionary::open_yomitan(&path).unwrap());
    let source = archive(
        temporary.path(),
        "terms.zip",
        "term_bank_1.json",
        json!({"title":"Terms", "revision":"1", "format":3}),
        json!([
            ["看る", "みる", null, "v1", 200, ["nurse"], 1, ""],
            ["見る", "みる", null, "v1", 200, ["see"], 2, ""],
            ["為", "ため", null, "", 0, ["for"], 3, ""],
            ["ため", "ため", null, "", 0, ["for"], 4, ""],
            ["猫", "どうぶつ", null, "", 200, ["cat"], 5, ""],
            ["犬", "どうぶつ", null, "", 0, ["dog"], 6, ""]
        ]),
    );
    let store = temporary.path().join("store");
    Importer::new(&store)
        .unwrap()
        .import_yomitan(source, &ImportOptions::default())
        .unwrap();
    let engine = Engine::open(&store).unwrap();
    let mut unconfigured = engine.session().unwrap();
    let mut configured = engine
        .with_frequency_dictionary(frequency.clone())
        .session()
        .unwrap();
    let mut options = JapaneseLookupOptions::default();
    options.limit = 1;
    assert_eq!(
        configured.lookup_japanese("みる", &options).unwrap().hits[0]
            .hit
            .term,
        "看る"
    );
    for ranking in [
        JapaneseRanking::Frequency,
        JapaneseRanking::FrequencyGuarded,
    ] {
        options.ranking = ranking;
        options.max_candidates = 1;
        let result = configured.lookup_japanese("みる", &options).unwrap();
        assert_eq!(result.hits[0].hit.term, "見る");
        assert!(
            result
                .limits_reached
                .contains(&JapaneseLookupLimit::RankingCandidates)
        );
        assert!(matches!(
            unconfigured.lookup_japanese("みる", &options),
            Err(Error::InvalidLookupOptions(_))
        ));
    }
    assert_eq!(
        configured.lookup_japanese("ため", &options).unwrap().hits[0]
            .hit
            .term,
        "ため"
    );
    assert_eq!(
        configured
            .lookup_japanese("どうぶつ", &options)
            .unwrap()
            .hits[0]
            .hit
            .term,
        "猫"
    );
    let opposite = profile(
        temporary.path(),
        "opposite.zip",
        "rank-based",
        json!([["看る", "freq", 1], ["見る", "freq", 100]]),
    );
    let mut other = Engine::open(&store)
        .unwrap()
        .with_frequency_dictionary(Arc::new(
            FrequencyDictionary::open_yomitan(opposite).unwrap(),
        ))
        .session()
        .unwrap();
    assert_eq!(
        other.lookup_japanese("みる", &options).unwrap().hits[0]
            .hit
            .term,
        "看る"
    );
    assert_eq!(
        configured.lookup_japanese("みる", &options).unwrap().hits[0]
            .hit
            .term,
        "見る"
    );
    assert_eq!(
        configured.lookup_exact("みる", 1).unwrap().hits[0].term,
        "看る"
    );
    let host = HostEngine::from_engine(
        Engine::open(&store)
            .unwrap()
            .with_frequency_dictionary(frequency),
    );
    let mut options = ContractJapaneseLookupOptions::extended();
    options.ranking = JapaneseRanking::FrequencyGuarded;
    let response = host
        .session()
        .unwrap()
        .lookup_japanese(&JapaneseQueryLookupRequest {
            request_id: 1,
            query: "みる".into(),
            options,
        })
        .unwrap();
    assert_eq!(response.hits[0].hit.term, "見る");
}

#[test]
fn the_cli_shows_the_guarded_order_with_an_attached_frequency_dictionary() {
    // The orders themselves are in tests/cases/ranking.md.
    let temporary = tempfile::tempdir().unwrap();
    let terms = [
        ("入れる", "いれる", "v1"),
        ("入る", "はいる", "v5"),
        ("点ける", "つける", "v1"),
        ("点く", "つく", "v5"),
        ("並べる", "ならべる", "v1"),
        ("並ぶ", "ならぶ", "v5"),
        ("挙げた", "あげた", ""),
        ("挙げる", "あげる", "v1"),
        ("食べる", "たべる", "v1"),
    ];
    let rows: Vec<_> = terms
        .iter()
        .enumerate()
        .map(|(i, (term, reading, rule))| json!([term, reading, null, rule, 0, ["fixture"], i, ""]))
        .collect();
    let source = archive(
        temporary.path(),
        "terms.zip",
        "term_bank_1.json",
        json!({"title":"Terms", "revision":"1", "format":3}),
        json!(rows),
    );
    let path = profile(
        temporary.path(),
        "frequency.zip",
        "rank-based",
        json!([
            ["入れる", "freq", 100],
            ["入る", "freq", 1],
            ["点ける", "freq", 100],
            ["点く", "freq", 1],
            ["並べる", "freq", 100],
            ["並ぶ", "freq", 1],
            ["挙げた", "freq", 100],
            ["挙げる", "freq", 1],
            ["食べる", "freq", 1]
        ]),
    );
    let store = temporary.path().join("store");
    Importer::new(&store)
        .unwrap()
        .import_yomitan(source, &ImportOptions::default())
        .unwrap();
    assert!(path.exists());
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_jpdict"))
        .arg("search-at")
        .arg(&store)
        .arg("--frequency")
        .arg(temporary.path().join("frequency.zip"))
        .args(["--utf16", "3", "🍡入れました"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(stdout.contains("4..19: 入れました → 入れる"), "{stdout}");
    assert!(stdout.find("→ 入れる").unwrap() < stdout.find("→ 入る").unwrap());
}
