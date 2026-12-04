use jp_dictionary::{ImportOptions, Importer};
use serde_json::{Value, json};
use std::{fs::File, io::Write, path::Path};
use zip::{ZipWriter, write::SimpleFileOptions};

fn row(term: &str, reading: &str, rules: &str) -> Value {
    json!([
        term,
        reading,
        null,
        rules,
        0,
        [format!("meaning: {term}")],
        1,
        ""
    ])
}

fn rows() -> Value {
    json!([
        row("食べる", "たべる", "v1"),
        row("書く", "かく", "v5"),
        row("泳ぐ", "およぐ", "v5"),
        row("話す", "はなす", "v5"),
        row("待つ", "まつ", "v5"),
        row("死ぬ", "しぬ", "v5"),
        row("遊ぶ", "あそぶ", "v5"),
        row("読む", "よむ", "v5"),
        row("帰る", "かえる", "v5"),
        row("買う", "かう", "v5"),
        row("行く", "いく", "v5"),
        row("する", "する", "vs"),
        row("来る", "くる", "vk"),
        row("勉強", "べんきょう", "vs"),
        row("高い", "たかい", "adj-i"),
        row("ある", "ある", "v5"),
        row("いい", "いい", "adj-i"),
        row("よい", "よい", "adj-i"),
        row("問う", "とう", "v5"),
        row("猫", "ねこ", ""),
        row("かわいい", "", "adj-i")
    ])
}

fn install(
    root: &Path,
    rows: Value,
    replace: Option<jp_dictionary::DictionaryId>,
) -> jp_dictionary::DictionaryInfo {
    let source = root.parent().unwrap().join("source.zip");
    let mut zip = ZipWriter::new(File::create(&source).unwrap());
    for (name, value) in [
        (
            "index.json",
            json!({"title":"synthetic", "revision":"1", "format":3}),
        ),
        ("term_bank_1.json", rows),
    ] {
        zip.start_file(name, SimpleFileOptions::default()).unwrap();
        zip.write_all(&serde_json::to_vec(&value).unwrap()).unwrap();
    }
    zip.finish().unwrap();
    Importer::open(root)
        .unwrap()
        .import_file(source, &{
            let mut options = ImportOptions::default();
            options.replace = replace;
            options
        })
        .unwrap()
}

#[test]
fn cli_search_and_search_at_show_transformation_paths_without_changing_lookup() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    install(&root, rows(), None);
    let run = |args: &[&str]| {
        let mut command = std::process::Command::new(env!("CARGO_BIN_EXE_jpdict"));
        command.arg(args[0]).arg(&root).args(&args[1..]);
        command.output().unwrap()
    };
    for args in [
        vec!["search", "食べました"],
        vec!["search-at", "7", "🍡食べました。"],
    ] {
        let output = run(&args);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(stdout.contains("食べました → 食べる"), "{stdout}");
        assert!(stdout.contains("PolitePast, v1"));
        assert!(stdout.contains("meaning: 食べる"));
    }
    let norm_output = run(&["search", "ｶｷﾏｼﾀ"]);
    assert!(norm_output.status.success());
    let norm_stdout = String::from_utf8_lossy(&norm_output.stdout);
    assert!(
        norm_stdout.contains("ｶｷﾏｼﾀ → カキマシタ (HalfwidthKatakana)"),
        "{norm_stdout}"
    );
    assert!(
        norm_stdout.contains("カキマシタ → かきました (KatakanaToHiragana)"),
        "{norm_stdout}"
    );
    assert!(
        norm_stdout.contains("かきました → かく (PolitePast, v5)"),
        "{norm_stdout}"
    );
    assert!(!run(&["search-at", "1", "🍡食べました。"]).status.success());
    assert!(
        String::from_utf8_lossy(&run(&["lookup", "食べました"]).stdout)
            .contains("Ничего не найдено")
    );
}
