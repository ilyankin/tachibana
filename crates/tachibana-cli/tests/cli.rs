use serde_json::{Value, json};
use std::{
    path::Path,
    process::{Command, Output, Stdio},
};
use tachibana::contract::{CONTRACT_SCHEMA_VERSION, ExactLookupResponse, HostEngine};

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_tachibana"))
        .args(args)
        .output()
        .unwrap()
}

fn json_result(output: &Output, command: &str) -> Value {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let value: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(value["schema_version"], CONTRACT_SCHEMA_VERSION);
    assert_eq!(value["command"], command);
    value["result"].clone()
}

fn dictionary(temporary: &Path) -> (String, String) {
    let archive = temporary.join("dictionary.zip");
    let store = temporary.join("store");
    super::common::write_zip(&archive, super::common::index("CLI fixture"), &[
        ("term_bank_1.json", serde_json::to_vec(&json!([
            ["猫", "ねこ", "", "", 9007199254740993_u64, [{"type": "structured-content", "content": {
                "tag": "div", "content": ["cat ", {"tag": "ruby", "content": ["猫", {"tag": "rt", "content": "ねこ"}]}]
            }}], 1, ""],
            ["食べる", "たべる", "", "v1", 0, ["eat"], 2, ""],
            ["喰べる", "たべる", "", "v1", 0, [["食べる", ["variant"]]], 3, ""]
        ])).unwrap()),
    ]);
    (
        archive.to_str().unwrap().to_owned(),
        store.to_str().unwrap().to_owned(),
    )
}

#[test]
fn cli_import_reports_malformed_banks_as_invalid_archive() {
    let temporary = tempfile::tempdir().unwrap();
    let archive = temporary.path().join("broken.zip");
    let store = temporary.path().join("store");
    for bytes in [b"[".to_vec(), b"[[1]]".to_vec()] {
        super::common::write_zip(
            &archive,
            super::common::index("broken"),
            &[("term_bank_1.json", bytes)],
        );
        let output = run(&[
            "--format=json",
            "-q",
            "import",
            archive.to_str().unwrap(),
            store.to_str().unwrap(),
        ]);
        assert!(!output.status.success());
        assert!(output.stdout.is_empty());
        let error: Value = serde_json::from_slice(&output.stderr).unwrap();
        assert_eq!(error["error"]["code"], "InvalidArchive");
        assert!(
            error["error"]["message"]
                .as_str()
                .unwrap()
                .contains("term_bank_1.json")
        );
    }
}

#[test]
fn cli_frequency_without_a_mode_falls_back_and_respects_an_explicit_direction() {
    let temporary = tempfile::tempdir().unwrap();
    let source = temporary.path().join("terms.zip");
    let store = temporary.path().join("store");
    let frequency = temporary.path().join("legacy.zip");
    super::common::write_zip(
        &source,
        super::common::index("terms"),
        &[(
            "term_bank_1.json",
            serde_json::to_vec(&json!([
                ["生", "せい", null, "", 0, ["life"], 1, ""],
                ["生", "しょう", null, "", 0, ["life"], 2, ""],
            ]))
            .unwrap(),
        )],
    );
    super::common::write_zip(
        &frequency,
        super::common::index("legacy"),
        &[(
            "term_meta_bank_1.json",
            serde_json::to_vec(&json!([
                ["生", "freq", {"reading":"せい", "frequency":100}],
                ["生", "freq", {"reading":"しょう", "frequency":5}],
            ]))
            .unwrap(),
        )],
    );
    json_result(
        &run(&[
            "-q",
            "--format=json",
            "import",
            source.to_str().unwrap(),
            store.to_str().unwrap(),
        ]),
        "import",
    );
    for command in ["search", "search-at", "reader"] {
        // Without a direction the ZIP adds no prior, so the term bank order wins.
        for (mode, expected) in [
            (None, "せい"),
            (Some("rank"), "しょう"),
            (Some("occurrence"), "せい"),
        ] {
            let mut args = vec![
                "-q",
                "--format=json",
                command,
                store.to_str().unwrap(),
                "--frequency",
                frequency.to_str().unwrap(),
            ];
            if let Some(mode) = mode {
                args.extend(["--frequency-mode", mode]);
            }
            if command != "search" {
                args.push("0");
            }
            args.push("生");
            let output = run(&args);
            if mode.is_none() {
                assert!(output.status.success(), "{command}");
                let loud: Vec<_> = args.iter().copied().filter(|arg| *arg != "-q").collect();
                let stderr = String::from_utf8(run(&loud).stderr).unwrap();
                assert!(
                    stderr.contains("frequencyMode") && stderr.contains("--frequency-mode"),
                    "{command}: {stderr}"
                );
            }
            let result = json_result(&output, command);
            let response = if command == "search" {
                &result[0]["response"]
            } else {
                &result["response"]
            };
            let reading = if command == "reader" {
                &response["cards"][0]["word"]["reading"]
            } else {
                &response["hits"][0]["hit"]["reading"]
            };
            assert_eq!(reading, expected, "{command}, {mode:?}");
        }
        let output = run(&[
            "-q",
            "--format=json",
            command,
            store.to_str().unwrap(),
            "--frequency-mode",
            "rank",
            "0",
            "生",
        ]);
        assert!(!output.status.success());
        let error: Value = serde_json::from_slice(&output.stderr).unwrap();
        assert_eq!(error["error"]["code"], "InvalidArguments");
        assert!(
            error["error"]["message"]
                .as_str()
                .unwrap()
                .contains("--frequency")
        );
    }
}

#[test]
fn cli_help_covers_every_command_without_opening_a_store() {
    let executable = format!("tachibana{}", std::env::consts::EXE_SUFFIX);
    for command in [
        "import",
        "lookup",
        "search",
        "search-at",
        "resolve",
        "at",
        "list",
        "verify",
        "eval",
        "analyze",
        "reader",
    ] {
        for args in [vec![command, "--help"], vec!["help", command]] {
            let output = run(&args);
            assert!(
                output.status.success(),
                "{command}: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            assert!(output.stderr.is_empty());
            let text = String::from_utf8(output.stdout).unwrap();
            assert!(
                text.contains(&format!("Usage: {executable} {command}")),
                "{text}"
            );
            assert!(
                text.contains("--format") && text.contains("--quiet"),
                "{text}"
            );
        }
    }
    for args in [vec!["--help"], vec!["-h"], vec!["help"]] {
        let output = run(&args);
        assert!(output.status.success());
        assert!(output.stderr.is_empty());
        assert!(
            String::from_utf8(output.stdout)
                .unwrap()
                .contains("search-at")
        );
    }
}

#[test]
fn cli_help_groups_policy_flags_and_explains_their_dependencies() {
    for (command, heading, cost_flag) in [
        ("search-at", "Policy options:", "--weighted-costs"),
        ("eval", "Ablation variants:", "--transformation-costs"),
    ] {
        let output = run(&[command, "--help"]);
        assert!(output.status.success());
        let text = String::from_utf8(output.stdout).unwrap();
        let group = text.split(heading).nth(1).unwrap();
        for flag in ["--filter-katakana-names", cost_flag, "--nested-context"] {
            assert!(group.contains(flag), "{text}");
        }
        assert!(
            text.contains("--context") && text.contains("WeightedTieBreak"),
            "{text}"
        );
        assert!(text.contains("Examples:"), "{text}");
    }
}

#[test]
fn cli_clap_checks_flag_dependencies_before_accessing_files() {
    let temporary = tempfile::tempdir().unwrap();
    let missing = temporary.path().join("untouched");
    let missing = missing.to_str().unwrap();
    for (mut args, required) in [
        (
            vec!["search-at", missing, "--filter-katakana-names", "0", "トム"],
            "--context",
        ),
        (
            vec!["search-at", missing, "--nested-context", "0", "国家公務員"],
            "--context",
        ),
        (
            vec!["eval", missing, "unused.jsonl", "--filter-katakana-names"],
            "--context",
        ),
        (
            vec!["eval", missing, "unused.jsonl", "--nested-context"],
            "--context",
        ),
        (
            vec!["eval", missing, "unused.jsonl", "--reading-ranking"],
            "--context",
        ),
        (
            vec![
                "eval-cards",
                missing,
                "unused.jsonl",
                "--without-particle-filter",
            ],
            "--context",
        ),
        (
            vec![
                "eval-cards",
                missing,
                "unused.jsonl",
                "--normalized-spelling",
            ],
            "--context",
        ),
    ] {
        args.extend(["--format=json", "-q"]);
        let output = run(&args);
        assert!(!output.status.success());
        assert!(output.stdout.is_empty());
        let error: Value = serde_json::from_slice(&output.stderr).unwrap();
        assert_eq!(error["error"]["code"], "InvalidArguments");
        assert!(
            error["error"]["message"]
                .as_str()
                .unwrap()
                .contains(required),
            "{error}"
        );
    }
    assert!(!Path::new(missing).exists());
}

#[test]
fn cli_json_help_version_and_parse_errors_preserve_the_output_contract() {
    for args in [
        vec!["--format=json", "--help"],
        vec!["search-at", "--help", "--format=json", "-q"],
        vec!["--format", "json", "help", "eval"],
    ] {
        let output = run(&args);
        assert!(output.stderr.is_empty());
        let text = json_result(&output, "help");
        assert!(text.as_str().unwrap().contains("Usage:"));
        assert!(!text.as_str().unwrap().contains('\u{1b}'));
    }
    let version = run(&["--format=json", "--version"]);
    assert!(version.stderr.is_empty());
    assert!(
        json_result(&version, "version")
            .as_str()
            .unwrap()
            .contains(env!("CARGO_PKG_VERSION"))
    );
    for args in [
        vec!["unknown", "--format=json"],
        vec!["--format=json", "--format=text", "lookup", "unused", "猫"],
        vec!["at", "unused", "invalid", "猫", "--format=json"],
        vec!["help", "unknown", "--format=json"],
        vec![
            "search-at",
            "unused",
            "--unknown",
            "0",
            "猫",
            "--format=json",
        ],
    ] {
        let output = run(&args);
        assert!(!output.status.success());
        assert!(output.stdout.is_empty());
        let error: Value = serde_json::from_slice(&output.stderr).unwrap();
        assert_eq!(error["schema_version"], CONTRACT_SCHEMA_VERSION);
        assert_eq!(error["error"]["code"], "InvalidArguments");
    }
}

#[test]
fn cli_separator_preserves_flag_like_queries() {
    let temporary = tempfile::tempdir().unwrap();
    let (archive, store) = dictionary(temporary.path());
    assert!(run(&["import", &archive, &store, "-q"]).status.success());
    let output = run(&[
        "--format",
        "json",
        "-q",
        "lookup",
        &store,
        "--",
        "--help",
        "--format=json",
        "--quiet",
    ]);
    assert!(output.stderr.is_empty());
    let result = json_result(&output, "lookup");
    let queries: Vec<_> = result
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["query"].as_str().unwrap())
        .collect();
    assert_eq!(queries, ["--help", "--format=json", "--quiet"]);
}

#[test]
fn cli_clap_preserves_search_policies_and_global_option_positions() {
    let temporary = tempfile::tempdir().unwrap();
    let (archive, store) = dictionary(temporary.path());
    assert!(run(&["import", &archive, &store, "-q"]).status.success());
    for args in [
        vec![
            "search-at",
            &store,
            "--weighted-costs",
            "--diverse-spans",
            "0",
            "食べました",
            "--format=json",
            "-q",
            "--quiet",
        ],
        vec![
            "--format=json",
            "-q",
            "search-at",
            &store,
            "0",
            "食べました",
            "--weighted-costs",
            "--diverse-spans",
        ],
    ] {
        let output = run(&args);
        assert!(
            output.stderr.is_empty(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let result = json_result(&output, "search-at");
        assert_eq!(result["response"]["hits"][0]["hit"]["term"], "食べる");
    }
}

#[test]
fn cli_json_commands_use_the_host_contract_and_preserve_exact_numbers() {
    let temporary = tempfile::tempdir().unwrap();
    let (archive, store) = dictionary(temporary.path());
    let imported = json_result(
        &run(&["--format", "json", "--quiet", "import", &archive, &store]),
        "import",
    );
    assert_eq!(imported["entry_count"], 3);
    let listed = json_result(&run(&["list", &store, "--format=json", "-q"]), "list");
    assert_eq!(listed[0], imported);
    let output = run(&[
        "lookup", &store, "猫", "absent", "--format", "json", "--quiet",
    ]);
    assert!(output.stderr.is_empty());
    let lookup = json_result(&output, "lookup");
    assert_eq!(lookup[0]["articles"][0]["score"], "9007199254740993");
    assert!(lookup[0]["articles"][0].get("raw_json").is_none());
    let response: ExactLookupResponse =
        serde_json::from_value(lookup[0]["response"].clone()).unwrap();
    let session = HostEngine::open(&store, &tachibana::contract::HostEngineOptions::default())
        .unwrap()
        .session()
        .unwrap();
    assert_eq!(
        response.hits[0].entry.snapshot_id,
        session.dictionaries()[0].snapshot_id
    );
    assert_eq!(lookup[1]["response"]["hits"], json!([]));
    let search = json_result(
        &run(&["--format", "json", "-q", "search", &store, "食べました"]),
        "search",
    );
    assert_eq!(search[0]["response"]["hits"][0]["hit"]["term"], "食べる");
    for command in ["at", "search-at"] {
        let value = json_result(
            &run(&[
                command, &store, "--utf16", "2", "🍡猫", "--format", "json", "--quiet",
            ]),
            command,
        );
        assert_eq!(
            value["response"]["hits"][0]["span"]["utf8"],
            json!({"start": 4, "end": 7})
        );
        assert_eq!(
            value["response"]["hits"][0]["span"]["utf16"],
            json!({"start": 2, "end": 3})
        );
    }
    let resolved = json_result(
        &run(&["resolve", &store, "喰べる", "--format", "json", "--quiet"]),
        "resolve",
    );
    assert_eq!(
        resolved[0]["resolutions"][0]["paths"][0]["steps"][0]["target"]["term"],
        "食べる"
    );
    assert_eq!(resolved[0]["articles"].as_array().unwrap().len(), 2);
}

#[test]
fn cli_text_renders_unmarked_content_and_resolved_articles() {
    let temporary = tempfile::tempdir().unwrap();
    let (archive, store) = dictionary(temporary.path());
    assert!(
        run(&["import", &archive, &store, "--quiet"])
            .status
            .success()
    );
    let output = run(&["lookup", &store, "猫", "--quiet"]);
    assert!(output.status.success());
    assert!(output.stderr.is_empty());
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(text.contains("• cat 猫"), "{text}");
    assert!(!text.contains("ねこねこ"));
    let output = run(&["resolve", &store, "喰べる", "--quiet"]);
    assert!(output.status.success());
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(text.contains("喰べる → 食べる"));
    assert!(text.contains("• eat"));
}

#[test]
fn cli_text_prints_an_article_whose_score_is_outside_f64() {
    let temporary = tempfile::tempdir().unwrap();
    let archive = temporary.path().join("large-score.zip");
    let store = temporary.path().join("store");
    super::common::write_zip(
        &archive,
        super::common::index("Large score"),
        &[(
            "term_bank_1.json",
            r#"[["犬", "いぬ", "", "", 1e400, ["dog"], 1, ""]]"#
                .as_bytes()
                .to_vec(),
        )],
    );
    let (archive, store) = (archive.to_str().unwrap(), store.to_str().unwrap());
    assert!(run(&["import", archive, store, "-q"]).status.success());
    let output = run(&["lookup", store, "犬", "--quiet"]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(String::from_utf8(output.stdout).unwrap().contains("• dog"));
}

#[test]
fn cli_json_errors_are_structured_on_stderr_even_in_quiet_mode() {
    let temporary = tempfile::tempdir().unwrap();
    let (archive, store) = dictionary(temporary.path());
    assert!(
        run(&["import", &archive, &store, "--quiet"])
            .status
            .success()
    );
    for (args, code) in [
        (
            vec!["--format", "json", "--quiet", "unknown", &store],
            "InvalidArguments",
        ),
        (
            vec![
                "--format", "json", "--quiet", "at", &store, "--utf16", "1", "🍡猫",
            ],
            "InvalidPosition",
        ),
        (
            vec!["--format", "json", "at", &store, "--utf16", "1", "🍡猫"],
            "InvalidPosition",
        ),
        (
            vec!["--format", "json", "--quiet", "at", &store, "invalid", "猫"],
            "InvalidArguments",
        ),
    ] {
        let output = run(&args);
        assert!(!output.status.success());
        assert!(output.stdout.is_empty());
        let error: Value = serde_json::from_slice(&output.stderr).unwrap();
        assert_eq!(error["schema_version"], CONTRACT_SCHEMA_VERSION);
        assert_eq!(error["error"]["code"], code);
    }
}

#[test]
fn cli_exits_successfully_when_the_output_pipe_is_closed() {
    let temporary = tempfile::tempdir().unwrap();
    let (archive, store) = dictionary(temporary.path());
    assert!(
        run(&["import", &archive, &store, "--quiet"])
            .status
            .success()
    );
    let mut child = Command::new(env!("CARGO_BIN_EXE_tachibana"))
        .args(["--format", "json", "--quiet", "lookup", &store])
        .args(std::iter::repeat_n("猫", 128))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    drop(child.stdout.take());
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn cli_reader_prints_the_cards_of_the_contract_for_a_tap() {
    let temporary = tempfile::tempdir().unwrap();
    let (archive, store) = dictionary(temporary.path());
    assert!(run(&["import", &archive, &store, "-q"]).status.success());

    let output = run(&["--format", "json", "-q", "reader", &store, "0", "猫です"]);
    let result = json_result(&output, "reader");
    assert_eq!(result["text"], "猫です");
    let response = &result["response"];
    assert_eq!(response["cards"][0]["word"]["term"], "猫");
    assert_eq!(response["cards"][0]["word"]["reading"], "ねこ");
    assert_eq!(
        response["decision"]["highlight"]["utf8"],
        json!({"start": 0, "end": 3})
    );
    // Without an analyzer there is no token.
    assert!(response["decision"]["token"].is_null());

    let text = run(&["-q", "reader", &store, "0", "猫です"]);
    assert!(text.status.success());
    let text = String::from_utf8(text.stdout).unwrap();
    assert!(text.contains("highlight: 0..3 «猫»"), "{text}");
    assert!(text.contains("#1 猫 [ねこ]"), "{text}");
    assert!(text.contains("cat"), "{text}");

    // Ruby that contradicts the card's reading is accepted; a malformed one is an argument error.
    let ruby = run(&[
        "--format",
        "json",
        "-q",
        "reader",
        &store,
        "--ruby",
        "0..3=ねこ",
        "0",
        "猫です",
    ]);
    json_result(&ruby, "reader");
    let bad = run(&[
        "--format",
        "json",
        "-q",
        "reader",
        &store,
        "--ruby",
        "oops",
        "0",
        "猫です",
    ]);
    assert!(!bad.status.success());
    let error: Value = serde_json::from_slice(&bad.stderr).unwrap();
    assert_eq!(error["error"]["code"], "InvalidArguments");
    assert!(
        error["error"]["message"]
            .as_str()
            .unwrap()
            .contains("--ruby"),
        "{error}"
    );
}

#[cfg(not(feature = "sudachi"))]
#[test]
fn cli_analyze_needs_a_build_with_the_analyzer() {
    let output = run(&["--format", "json", "-q", "analyze", "unused.dic", "猫"]);
    assert!(!output.status.success());
    let error: Value = serde_json::from_slice(&output.stderr).unwrap();
    assert_eq!(error["error"]["code"], "InvalidLookupOptions");
}

#[cfg(feature = "sudachi")]
#[test]
#[ignore = "requires SudachiDict small (TACHIBANA_SUDACHI_DICTIONARY)"]
fn cli_analyze_prints_the_tokens_and_the_units() {
    let dictionary = std::env::var("TACHIBANA_SUDACHI_DICTIONARY")
        .expect("TACHIBANA_SUDACHI_DICTIONARY names the system.dic of SudachiDict small");
    let dictionary = dictionary.as_str();
    let output = run(&[
        "--format",
        "json",
        "-q",
        "analyze",
        dictionary,
        "買わなかった",
    ]);
    let result = json_result(&output, "analyze");
    let tokens = result["tokens"].as_array().unwrap();
    assert_eq!(tokens[0]["surface"], "買わ");
    assert_eq!(tokens[0]["lemma"], "買う");
    assert_eq!(tokens[0]["reading"], "カワ");
    assert_eq!(tokens[0]["inflected"], true);
    assert_eq!(tokens[0]["span"]["utf8"], json!({"start": 0, "end": 6}));
    assert_eq!(tokens[0]["pos"][0], "動詞");
    // 終止形 is the dictionary form: the last token, た, is not inflected.
    assert_eq!(tokens.last().unwrap()["inflected"], false);
    assert!(result["units"].as_array().unwrap().is_empty());

    let text = run(&["-q", "analyze", dictionary, "これは猫です"]);
    assert!(text.status.success());
    let text = String::from_utf8(text.stdout).unwrap();
    assert!(text.contains("0..6 これ | lemma これ"), "{text}");
    assert!(text.contains("代名詞"), "{text}");
}

#[test]
fn terminal_controls_are_escaped_in_text_and_preserved_in_json() {
    let temporary = tempfile::tempdir().unwrap();
    let archive = temporary.path().join("controls.zip");
    let store = temporary.path().join("store");
    let raw = "cat\x1b[31mred\x1b[0m\r\u{9b}\x7f";
    super::common::write_zip(
        &archive,
        super::common::index("title\x1b]0;unsafe\x07"),
        &[(
            "term_bank_1.json",
            serde_json::to_vec(&json!([["猫", "ねこ", "", "", 0, [raw], 1, ""]])).unwrap(),
        )],
    );
    let archive = archive.to_str().unwrap();
    let store = store.to_str().unwrap();
    let imported = run(&["import", archive, store, "-q"]);
    assert!(imported.status.success());
    assert!(!imported.stdout.contains(&0x1b));
    let output = run(&["lookup", store, "猫", "-q"]);
    assert!(output.status.success());
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(
        text.contains("cat\\u{1b}[31mred\\u{1b}[0m\\r\\u{9b}\\u{7f}"),
        "{text}"
    );
    let output = run(&["--format=json", "lookup", store, "猫", "-q"]);
    assert!(!output.stdout.contains(&0x1b));
    let value = json_result(&output, "lookup");
    assert_eq!(value[0]["articles"][0]["glossary"][0]["text"], raw);
    let error = run(&["--unknown\x1b[31m"]);
    assert!(!error.status.success());
    assert!(!error.stderr.contains(&0x1b));
}

#[test]
fn utf16_text_ranges_follow_the_requested_coordinate_unit() {
    let temporary = tempfile::tempdir().unwrap();
    let (archive, store) = dictionary(temporary.path());
    assert!(run(&["import", &archive, &store, "-q"]).status.success());
    for command in ["at", "search-at", "reader"] {
        let output = run(&[command, &store, "--utf16", "2", "🍡猫", "-q"]);
        assert!(output.status.success());
        let text = String::from_utf8(output.stdout).unwrap();
        assert!(text.contains("Range units: UTF-16"), "{text}");
        assert!(text.contains("2..3"), "{text}");
        assert!(!text.contains("4..7"), "{text}");
        let help = run(&[command, "--help"]);
        assert!(
            String::from_utf8(help.stdout)
                .unwrap()
                .contains("text ranges")
        );
    }
}

#[test]
fn failed_imports_leave_a_valid_empty_installation_with_an_explicit_cli_error() {
    let temporary = tempfile::tempdir().unwrap();
    let archive = temporary.path().join("bad.zip");
    let store = temporary.path().join("store");
    std::fs::write(&archive, b"not a zip").unwrap();
    let store = store.to_str().unwrap();
    assert!(
        !run(&["import", archive.to_str().unwrap(), store, "-q"])
            .status
            .success()
    );
    for command in ["lookup", "search", "resolve", "at", "search-at", "reader"] {
        let mut args = vec!["--format=json", command, store, "-q"];
        if matches!(command, "at" | "search-at" | "reader") {
            args.push("0");
        }
        args.push("猫");
        let output = run(&args);
        assert!(!output.status.success(), "{command}");
        let value: Value = serde_json::from_slice(&output.stderr).unwrap();
        assert_eq!(
            value["error"]["code"], "EmptyInstallation",
            "{command}: {value}"
        );
    }
    assert_eq!(
        json_result(&run(&["--format=json", "list", store, "-q"]), "list"),
        json!([])
    );
    assert_eq!(
        json_result(&run(&["--format=json", "verify", store, "-q"]), "verify"),
        json!({"snapshots": 0})
    );
}

#[test]
fn verify_scans_imported_snapshots_and_reports_corrupt_bodies() {
    let temporary = tempfile::tempdir().unwrap();
    let (archive, store) = dictionary(temporary.path());
    assert!(run(&["import", &archive, &store, "-q"]).status.success());
    assert_eq!(
        json_result(&run(&["--format=json", "verify", &store, "-q"]), "verify"),
        json!({"snapshots": 1})
    );
    let snapshot = std::fs::read_dir(Path::new(&store).join("snapshots"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path()
        .join("dictionary.sqlite3");
    rusqlite::Connection::open(snapshot)
        .unwrap()
        .execute("UPDATE bodies SET json=x'00ff'", [])
        .unwrap();
    let output = run(&["--format=json", "verify", &store, "-q"]);
    assert!(!output.status.success());
    let value: Value = serde_json::from_slice(&output.stderr).unwrap();
    assert_eq!(value["error"]["code"], "CorruptData");
}
