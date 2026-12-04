use jp_dictionary::{ImportOptions, Importer};
use serde_json::json;
use std::{fs::File, io::Write, path::Path};
use zip::{ZipWriter, write::SimpleFileOptions};

fn install(root: &Path, terms: &[(&str, &str)]) -> jp_dictionary::DictionaryInfo {
    let path = root.parent().unwrap().join("source.zip");
    let rows: Vec<_> = terms
        .iter()
        .enumerate()
        .map(|(id, &(term, reading))| {
            json!([
                term,
                reading,
                "",
                "",
                0,
                [format!("article: {term}")],
                id,
                ""
            ])
        })
        .collect();
    let mut archive = ZipWriter::new(File::create(&path).unwrap());
    for (name, value) in [
        (
            "index.json",
            json!({"title": "test", "revision": "1", "format": 3}),
        ),
        ("term_bank_1.json", json!(rows)),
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
        .import_file(&path, &ImportOptions::default())
        .unwrap()
}

#[test]
fn cli_looks_up_the_original_span_and_rejects_a_byte_inside_an_emoji() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    install(&root, &[("日本", "にほん")]);
    let run = |offset: &str| {
        std::process::Command::new(env!("CARGO_BIN_EXE_jpdict"))
            .arg("at")
            .arg(&root)
            .arg(offset)
            .arg("🍡日本へ行く。")
            .output()
            .unwrap()
    };
    let valid = run("7");
    assert!(
        valid.status.success(),
        "{}",
        String::from_utf8_lossy(&valid.stderr)
    );
    let output = String::from_utf8_lossy(&valid.stdout);
    assert!(output.contains("4..10: 日本 → 日本 [にほん]"), "{output}");
    assert!(output.contains("article: 日本"));
    let invalid = run("1");
    assert!(!invalid.status.success());
    assert!(String::from_utf8_lossy(&invalid.stderr).contains("invalid UTF-8 lookup position"));
}
