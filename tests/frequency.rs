use jp_dictionary::{
    Engine, Error, FrequencyDictionary, FrequencyMode, ImportOptions, Importer,
    JapaneseLookupLimit, JapaneseLookupOptions, JapaneseRanking,
    contract::{
        ContractJapaneseLookupOptions, HostEngine, HostInstaller, JapaneseQueryLookupRequest,
    },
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

/// Terms and frequency rows for the archive-routing tests; the frequency ZIP is installed beside the terms.
fn routed_store(root: &Path, frequency: &Path) -> (Engine, String) {
    let source = archive(
        root,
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
    let store = root.join("store");
    let importer = Importer::new(&store).unwrap();
    importer
        .import_yomitan(source, &ImportOptions::default())
        .unwrap();
    let frequency = importer
        .import_yomitan(frequency, &ImportOptions::default())
        .unwrap();
    (
        Engine::open(&store).unwrap(),
        frequency.dictionary_id.to_string(),
    )
}

const ROUTED_PROBES: [(&str, &str); 8] = [
    ("看る", "みる"),
    ("見る", "みる"),
    ("為", "ため"),
    ("ため", "ため"),
    ("猫", "どうぶつ"),
    ("犬", "どうぶつ"),
    ("見る", "unknown"),
    ("不在", ""),
];

fn routed_rows() -> Value {
    json!([
        ["看る","freq",{"reading":"みる","frequency":1000}],
        ["見る","freq",{"reading":"みる","frequency":10}],
        ["為","freq",1], ["ため","freq",1000],
        ["猫","freq",10000], ["犬","freq",1],
        ["猫","pitch",{"reading":"ねこ","pitches":[{"position":1}]}]
    ])
}

fn assert_same_prior(left: &FrequencyDictionary, right: &FrequencyDictionary) {
    // `FrequencyInfo` has no field that may differ between the two paths: title, revision, hash, direction,
    // entry count, row count (pitch rows included) and the whole index.json are equal.
    assert_eq!(left.info(), right.info());
    for (term, reading) in ROUTED_PROBES {
        assert_eq!(
            left.order_key(term, reading),
            right.order_key(term, reading),
            "{term} {reading}"
        );
    }
}

fn hit_terms(engine: Engine, prior: Arc<FrequencyDictionary>, query: &str) -> Vec<String> {
    let mut options = JapaneseLookupOptions::default();
    options.ranking = JapaneseRanking::FrequencyGuarded;
    engine
        .with_frequency_dictionary(prior)
        .session()
        .unwrap()
        .lookup_japanese(query, &options)
        .unwrap()
        .hits
        .into_iter()
        .map(|hit| hit.hit.term)
        .collect()
}

#[test]
fn an_installed_frequency_zip_is_read_from_the_index_and_ranks_like_the_parsed_archive() {
    let temporary = tempfile::tempdir().unwrap();
    for (declared, explicit) in [
        ("rank-based", None),
        ("occurrence-based", None),
        ("rank-based", Some(FrequencyMode::Occurrence)),
        ("occurrence-based", Some(FrequencyMode::Rank)),
        ("rank-based", Some(FrequencyMode::Rank)),
    ] {
        let root = tempfile::tempdir_in(temporary.path()).unwrap();
        let path = profile(root.path(), "frequency.zip", declared, routed_rows());
        let (engine, _) = routed_store(root.path(), &path);
        let parsed = FrequencyDictionary::open_yomitan_with_mode(&path, explicit)
            .unwrap()
            .unwrap();
        let routed = engine
            .open_frequency_archive(&path, explicit)
            .unwrap()
            .unwrap();
        assert_same_prior(&routed, &parsed);
        // The installed prior is cached by the engine; a parsed archive would be a new allocation each time.
        let again = engine
            .open_frequency_archive(&path, explicit)
            .unwrap()
            .unwrap();
        assert!(
            Arc::ptr_eq(&routed, &again),
            "{declared} {explicit:?} was parsed"
        );
        for query in ["みる", "ため", "どうぶつ"] {
            assert_eq!(
                hit_terms(engine.clone(), routed.clone(), query),
                hit_terms(
                    engine.clone(),
                    Arc::new(
                        FrequencyDictionary::open_yomitan_with_mode(&path, explicit)
                            .unwrap()
                            .unwrap()
                    ),
                    query
                ),
                "{declared} {explicit:?} {query}"
            );
        }
    }
}

#[test]
fn a_frequency_zip_is_parsed_unless_the_same_archive_is_installed_with_a_usable_direction() {
    let temporary = tempfile::tempdir().unwrap();
    let path = profile(
        temporary.path(),
        "frequency.zip",
        "rank-based",
        routed_rows(),
    );
    let (engine, id) = routed_store(temporary.path(), &path);

    // A switched-off dictionary is still the same archive: the installed index is reused.
    HostInstaller::open(temporary.path().join("store"))
        .unwrap()
        .set_enabled(&id, false)
        .unwrap();
    let disabled = engine.open_frequency_archive(&path, None).unwrap().unwrap();
    assert!(Arc::ptr_eq(
        &disabled,
        &engine.open_frequency_archive(&path, None).unwrap().unwrap()
    ));
    assert_same_prior(
        &disabled,
        &FrequencyDictionary::open_yomitan_with_mode(&path, None)
            .unwrap()
            .unwrap(),
    );

    // A different archive (other revision, so another hash) takes the ZIP path and gets a fresh allocation.
    let other = archive(
        temporary.path(),
        "other.zip",
        "term_meta_bank_1.json",
        json!({"title":"Frequency Fixture", "revision":"2", "format":3, "frequencyMode":"rank-based"}),
        routed_rows(),
    );
    let first = engine
        .open_frequency_archive(&other, None)
        .unwrap()
        .unwrap();
    let second = engine
        .open_frequency_archive(&other, None)
        .unwrap()
        .unwrap();
    assert!(!Arc::ptr_eq(&first, &second));
    assert_eq!(first.info().revision, "2");
    assert_ne!(
        first.info().source_sha256,
        FrequencyDictionary::open_yomitan(&path)
            .unwrap()
            .info()
            .source_sha256
    );
    assert_same_prior(
        &first,
        &FrequencyDictionary::open_yomitan_with_mode(&other, None)
            .unwrap()
            .unwrap(),
    );

    // Without any direction nothing can rank, installed or not; with an explicit one it can.
    let undirected_path = archive(
        temporary.path(),
        "undirected.zip",
        "term_meta_bank_1.json",
        json!({"title":"Undirected", "revision":"1", "format":3}),
        json!([["猫", "freq", 3], ["犬", "freq", 1]]),
    );
    let root = temporary.path().join("undirected-store");
    Importer::new(&root)
        .unwrap()
        .import_yomitan(&undirected_path, &ImportOptions::default())
        .unwrap();
    let engine = Engine::open(&root).unwrap();
    assert!(
        engine
            .open_frequency_archive(&undirected_path, None)
            .unwrap()
            .is_none()
    );
    let explicit = engine
        .open_frequency_archive(&undirected_path, Some(FrequencyMode::Occurrence))
        .unwrap()
        .unwrap();
    assert!(Arc::ptr_eq(
        &explicit,
        &engine
            .open_frequency_archive(&undirected_path, Some(FrequencyMode::Occurrence))
            .unwrap()
            .unwrap()
    ));
    assert_eq!(explicit.order_key("猫", ""), Some(-3));

    // An unreadable declared direction is still an error, as in the ZIP loader, even when the archive is installed.
    let invalid = profile(
        temporary.path(),
        "invalid-mode.zip",
        "unknown",
        json!([["猫", "freq", 3]]),
    );
    let root = temporary.path().join("invalid-store");
    Importer::new(&root)
        .unwrap()
        .import_yomitan(&invalid, &ImportOptions::default())
        .unwrap();
    let engine = Engine::open(&root).unwrap();
    assert!(engine.open_frequency_archive(&invalid, None).is_err());
    assert_eq!(
        engine
            .open_frequency_archive(&invalid, Some(FrequencyMode::Rank))
            .unwrap()
            .unwrap()
            .order_key("猫", ""),
        Some(3)
    );
}

#[cfg(feature = "cli")]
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
    assert!(stdout.contains("2..7: 入れました → 入れる"), "{stdout}");
    assert!(stdout.find("→ 入れる").unwrap() < stdout.find("→ 入る").unwrap());
}

#[test]
fn a_null_format_falls_back_to_version_like_the_dictionary_index() {
    let temporary = tempfile::tempdir().unwrap();
    let rows = json!([["猫", "freq", 5]]);
    let accepted = archive(
        temporary.path(),
        "null-format.zip",
        "term_meta_bank_1.json",
        json!({"title":"F", "revision":"1", "format":null, "version":3, "frequencyMode":"rank-based"}),
        rows.clone(),
    );
    assert!(FrequencyDictionary::open_yomitan(&accepted).is_ok());
    let rejected = archive(
        temporary.path(),
        "null-both.zip",
        "term_meta_bank_1.json",
        json!({"title":"F", "revision":"1", "format":null, "frequencyMode":"rank-based"}),
        rows,
    );
    assert!(FrequencyDictionary::open_yomitan(&rejected).is_err());
}
