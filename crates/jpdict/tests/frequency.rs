use jp_dictionary::{ImportOptions, Importer};
use serde_json::{Value, json};
use std::{
    fs::File,
    io::Write,
    path::{Path, PathBuf},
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
    Importer::open(&store)
        .unwrap()
        .import_file(source, &ImportOptions::default())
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
