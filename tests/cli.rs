use jp_dictionary::contract::{CONTRACT_SCHEMA_VERSION, ExactLookupResponse, HostEngine};
use serde_json::{Value, json};
use std::{
    path::Path,
    process::{Command, Output, Stdio},
};

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_jpdict"))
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
fn cli_help_covers_every_command_without_opening_a_store() {
    for command in [
        "import",
        "lookup",
        "search",
        "search-at",
        "resolve",
        "at",
        "list",
        "eval",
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
            assert!(text.contains(&format!("Usage: jpdict {command}")), "{text}");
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
fn cli_help_groups_experiments_and_explains_their_dependencies() {
    for (command, cost_flag) in [
        ("search-at", "--weighted-costs"),
        ("eval", "--transformation-costs"),
    ] {
        let output = run(&[command, "--help"]);
        assert!(output.status.success());
        let text = String::from_utf8(output.stdout).unwrap();
        let experimental = text.split("Experimental options:").nth(1).unwrap();
        for flag in [
            "--filter-katakana-names",
            cost_flag,
            "--boundary-ranking",
            "--nested-context",
        ] {
            assert!(experimental.contains(flag), "{text}");
        }
        assert!(
            experimental.matches("[EXPERIMENTAL]").count() >= 4,
            "{text}"
        );
        assert!(
            text.contains("--context") && text.contains("WeightedTieBreak"),
            "{text}"
        );
        assert!(
            text.contains("По умолчанию") || text.contains("по умолчанию"),
            "{text}"
        );
        assert!(text.contains("Примеры:"), "{text}");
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
            vec!["eval", missing, "unused.jsonl", "--transformation-costs"],
            "--reader-profiles",
        ),
        (
            vec!["eval", missing, "unused.jsonl", "--boundary-ranking"],
            "--reader-profiles",
        ),
        (
            vec!["eval", missing, "unused.jsonl", "--context", "unused.dic"],
            "--reader-profiles",
        ),
        (
            vec![
                "eval",
                missing,
                "unused.jsonl",
                "--reader-profiles",
                "--filter-katakana-names",
            ],
            "--context",
        ),
        (
            vec![
                "eval",
                missing,
                "unused.jsonl",
                "--reader-profiles",
                "--nested-context",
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
            "--boundary-ranking",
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
            "--boundary-ranking",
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
    assert!(
        lookup[0]["articles"][0]["raw_json"]
            .as_str()
            .unwrap()
            .contains("9007199254740993")
    );
    let response: ExactLookupResponse =
        serde_json::from_value(lookup[0]["response"].clone()).unwrap();
    let session = HostEngine::open(&store).unwrap().session().unwrap();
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
    let mut child = Command::new(env!("CARGO_BIN_EXE_jpdict"))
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
