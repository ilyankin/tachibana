use std::{io::Cursor, path::Path};

use serde_json::{Value, json};
use tachibana::{Catalog, DictionaryId, ImportOptions};
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

fn build_archive(terms: Value) -> Vec<u8> {
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    writer.start_file("index.json", options).unwrap();
    serde_json::to_writer(
        &mut writer,
        &json!({
            "title": "Contract Fixture",
            "revision": "2026.10",
            "format": 3,
            "attribution": "Fixture Author",
            "description": "Host contract test dictionary"
        }),
    )
    .unwrap();
    writer.start_file("term_bank_1.json", options).unwrap();
    serde_json::to_writer(&mut writer, &terms).unwrap();
    writer.start_file("styles.css", options).unwrap();
    std::io::Write::write_all(&mut writer, b".gloss { color: #222; }").unwrap();
    writer.finish().unwrap().into_inner()
}

fn install_fixture(root: &Path, terms: Value, replace: Option<DictionaryId>) -> String {
    let zip_path = root.parent().unwrap().join("contract-fixture.zip");
    std::fs::write(&zip_path, build_archive(terms)).unwrap();
    let options = {
        let mut options = ImportOptions::default();
        options.replace = replace;
        options
    };
    let info = Catalog::open(root)
        .unwrap()
        .import_file(&zip_path, &options)
        .unwrap();
    info.dictionary_id.to_string()
}

fn kolobok_text_gloss(meaning: &str) -> Value {
    json!([{
        "type": "structured-content",
        "content": [{
            "tag": "div",
            "data": {"content": "glossary"},
            "content": [meaning]
        }]
    }])
}
#[test]
fn cli_supports_utf16_search_at_and_rejects_mid_surrogate_offset() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("store");
    install_fixture(
        &root,
        json!([[
            "食べる",
            "たべる",
            null,
            "v1",
            10,
            kolobok_text_gloss("есть"),
            1,
            ""
        ]]),
        None,
    );

    let bin = env!("CARGO_BIN_EXE_tachibana");
    // '🍡' is 2 UTF-16 units (0..2); '食' starts at UTF-16 unit 2
    let ok_out = std::process::Command::new(bin)
        .args([
            "search-at",
            root.to_str().unwrap(),
            "--utf16",
            "2",
            "🍡食べました。",
        ])
        .output()
        .unwrap();
    assert!(ok_out.status.success());
    let stdout = String::from_utf8_lossy(&ok_out.stdout);
    assert!(stdout.contains("2..7: 食べました → 食べる [たべる]"));

    // UTF-16 unit 1 is inside '🍡' surrogate pair -> must fail
    let bad_out = std::process::Command::new(bin)
        .args([
            "search-at",
            root.to_str().unwrap(),
            "--utf16",
            "1",
            "🍡食べました。",
        ])
        .output()
        .unwrap();
    assert!(!bad_out.status.success());
    let stderr = String::from_utf8_lossy(&bad_out.stderr);
    assert!(stderr.contains("invalid UTF-16 lookup position: 1"));
}

#[test]
fn cli_reader_uses_v2_cards_word_caps_and_native_diagnostics() {
    use tachibana::contract::{
        CONTRACT_SCHEMA_VERSION, CoordinateUnit, HostEngine, HostEngineOptions,
        LookupWordsResponse, ResolveRequest,
    };

    let fixture: Value =
        serde_json::from_str(include_str!("../../../tests/fixtures/contract-v2.json")).unwrap();
    let tap: ResolveRequest = serde_json::from_value(fixture["tap"].clone()).unwrap();
    assert_eq!(tap.text, "🍡生");
    assert_eq!(tap.position, 2);
    assert_eq!(tap.unit, CoordinateUnit::Utf16CodeUnits);

    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("store");
    install_fixture(
        &root,
        json!([
            [
                "生",
                "せい",
                null,
                "",
                10,
                kolobok_text_gloss("life"),
                1,
                ""
            ],
            [
                "生",
                "しょう",
                null,
                "",
                5,
                kolobok_text_gloss("birth"),
                2,
                ""
            ],
            ["生", "なま", null, "", 1, kolobok_text_gloss("raw"), 3, ""]
        ]),
        None,
    );

    let bin = env!("CARGO_BIN_EXE_tachibana");
    let help = std::process::Command::new(bin)
        .args(["reader", "--help"])
        .output()
        .unwrap();
    assert!(help.status.success());
    let help_text = String::from_utf8(help.stdout).unwrap();
    assert!(help_text.contains("--max-words"), "{help_text}");
    assert!(help_text.contains("--explain"), "{help_text}");
    assert!(
        help_text.contains("word cap") && help_text.contains("hit budget"),
        "{help_text}"
    );

    // Full v2 reader call must match HostSession::lookup_words on the mixed Unicode fixture.
    let out = std::process::Command::new(bin)
        .args([
            "--format=json",
            "-q",
            "reader",
            root.to_str().unwrap(),
            "--utf16",
            &tap.position.to_string(),
            &tap.text,
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let envelope: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(envelope["schema_version"], CONTRACT_SCHEMA_VERSION);
    assert_eq!(envelope["command"], "reader");
    let result = &envelope["result"];
    assert_eq!(result["text"], tap.text);
    assert!(result.get("diagnostics").is_none());
    let response: LookupWordsResponse = serde_json::from_value(result["response"].clone()).unwrap();
    let host_session = HostEngine::open(&root, &HostEngineOptions::default())
        .unwrap()
        .session()
        .unwrap();
    let mut host_req = ResolveRequest::new(1, tap.text.clone(), tap.position, tap.unit);
    let expected = host_session
        .lookup_words(&host_req, &Default::default())
        .unwrap();
    assert_eq!(response, expected);
    assert_eq!(response.decision.resolved_position.utf8, 4);
    assert_eq!(response.decision.resolved_position.utf16, 2);
    assert_eq!(response.decision.outcome, "Found");
    assert_eq!(response.decision.context_status, "Unavailable");
    assert_eq!(response.words.len(), 3);
    assert_eq!(result["budgets"]["word_cap"], Value::Null);
    assert_eq!(result["budgets"]["word_cap_reached"], false);
    assert_eq!(result["budgets"]["retrieval_limits_reached"], json!([]));

    // Display word cap (--max-words) is distinct from retrieval hit budgets.
    let capped = std::process::Command::new(bin)
        .args([
            "--format=json",
            "-q",
            "reader",
            root.to_str().unwrap(),
            "--utf16",
            "--max-words",
            "1",
            &tap.position.to_string(),
            &tap.text,
        ])
        .output()
        .unwrap();
    assert!(
        capped.status.success(),
        "{}",
        String::from_utf8_lossy(&capped.stderr)
    );
    let capped_env: Value = serde_json::from_slice(&capped.stdout).unwrap();
    let capped_res: LookupWordsResponse =
        serde_json::from_value(capped_env["result"]["response"].clone()).unwrap();
    host_req.max_words = Some(1);
    let expected_capped = host_session
        .lookup_words(&host_req, &Default::default())
        .unwrap();
    assert_eq!(capped_res, expected_capped);
    assert_eq!(capped_res.words.len(), 1);
    assert_eq!(capped_res.decision.limits_reached, vec!["MaxWords"]);
    assert_eq!(capped_env["result"]["budgets"]["word_cap"], 1);
    assert_eq!(capped_env["result"]["budgets"]["word_cap_reached"], true);
    assert_eq!(
        capped_env["result"]["budgets"]["retrieval_limits_reached"],
        json!([])
    );

    // Zero word cap, mid-surrogate offset, and Required context without analyzer all return typed errors.
    for (extra, expected_code) in [
        (vec!["--max-words", "0", "2"], "InvalidLimit"),
        (vec!["1"], "InvalidPosition"),
        (vec!["--context-mode", "required", "2"], "ContextAnalysis"),
    ] {
        let mut args = vec![
            "--format=json",
            "-q",
            "reader",
            root.to_str().unwrap(),
            "--utf16",
        ];
        args.extend(extra);
        args.push(&tap.text);
        let err_out = std::process::Command::new(bin)
            .args(&args)
            .output()
            .unwrap();
        assert!(!err_out.status.success(), "{args:?}");
        let err_json: Value = serde_json::from_slice(&err_out.stderr).unwrap();
        assert_eq!(err_json["error"]["code"], expected_code, "{err_json}");
    }

    // Native observer diagnostics are emitted on demand via --explain without altering cards.
    let explained = std::process::Command::new(bin)
        .args([
            "--format=json",
            "-q",
            "reader",
            root.to_str().unwrap(),
            "--utf16",
            "--explain",
            &tap.position.to_string(),
            &tap.text,
        ])
        .output()
        .unwrap();
    assert!(
        explained.status.success(),
        "{}",
        String::from_utf8_lossy(&explained.stderr)
    );
    let explained_env: Value = serde_json::from_slice(&explained.stdout).unwrap();
    let explained_res: LookupWordsResponse =
        serde_json::from_value(explained_env["result"]["response"].clone()).unwrap();
    assert_eq!(explained_res, response);
    let diagnostics = &explained_env["result"]["diagnostics"];
    let events = diagnostics["events"].as_array().unwrap();
    assert!(!events.is_empty());
    assert!(
        events.iter().any(|e| e["reason"] == "SelectedWord"),
        "{events:?}"
    );
    assert!(
        events.iter().any(|e| e["reason"] == "HighlightWord"),
        "{events:?}"
    );
    assert_eq!(
        diagnostics["pre_filter_groups"].as_array().unwrap().len(),
        3
    );
}
