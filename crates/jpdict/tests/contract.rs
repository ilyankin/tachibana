use std::{io::Cursor, path::Path};

use jp_dictionary::{DictionaryId, ImportOptions, Importer};
use serde_json::{Value, json};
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
    let info = Importer::open(root)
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

    let bin = env!("CARGO_BIN_EXE_jpdict");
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
