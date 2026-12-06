use serde_json::{Value, json};
use std::{fs::File, io::Write, path::Path};
use tachibana::{ImportOptions, Importer};
use zip::{ZipWriter, write::SimpleFileOptions};

fn row(term: &str, reading: &str, glossary: Value) -> Value {
    // Repeated sequence numbers must not become graph identity.
    json!([term, reading, null, "uninterpreted-pos", 0, glossary, 1, ""])
}

fn install(
    root: &Path,
    rows: Value,
    replace: Option<tachibana::DictionaryId>,
) -> tachibana::DictionaryInfo {
    let source = root.parent().unwrap().join("source.zip");
    let mut archive = ZipWriter::new(File::create(&source).unwrap());
    for (name, value) in [
        (
            "index.json",
            json!({"title":"same title", "revision":"1", "format":3}),
        ),
        ("term_bank_1.json", rows),
    ] {
        archive
            .start_file(name, SimpleFileOptions::default())
            .unwrap();
        archive
            .write_all(&serde_json::to_vec(&value).unwrap())
            .unwrap();
    }
    archive.finish().unwrap();
    Importer::open(root)
        .unwrap()
        .import_file(&source, &{
            let mut options = ImportOptions::default();
            options.replace = replace;
            options
        })
        .unwrap()
}

#[test]
fn cli_shows_dictionary_form_translation_missing_target_and_cycle() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    install(
        &root,
        json!([
            row("食べました", "", json!([["食べる", ["polite", "past"]]])),
            row("食べる", "たべる", json!(["есть"])),
            row("missing-link", "", json!([["missing", []]])),
            row("loop", "", json!([["loop", []]]))
        ]),
        None,
    );
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_tachibana"))
        .arg("resolve")
        .arg(&root)
        .args(["食べました", "missing-link", "loop", "absent"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    for expected in [
        "食べました → 食べる",
        "polite → past",
        "• есть",
        "Target not found: \"missing\"",
        "Link traversal stopped at a cycle",
        "No matches found",
    ] {
        assert!(stdout.contains(expected), "missing {expected:?}: {stdout}");
    }
}
