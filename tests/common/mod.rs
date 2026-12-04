#![allow(dead_code)]
//! Helpers shared by integration tests: synthetic Yomitan archives.

use serde_json::{Value, json};
use std::{fs::File, io::Write, path::Path};
use zip::{ZipWriter, write::SimpleFileOptions};

/// Writes `index.json` plus the given files into a ZIP.
pub(crate) fn write_zip(path: &Path, index: Value, files: &[(&str, Vec<u8>)]) {
    let mut archive = ZipWriter::new(File::create(path).unwrap());
    let options = SimpleFileOptions::default();
    archive.start_file("index.json", options).unwrap();
    archive
        .write_all(&serde_json::to_vec(&index).unwrap())
        .unwrap();
    for (name, bytes) in files {
        archive.start_file(*name, options).unwrap();
        archive.write_all(bytes).unwrap();
    }
    archive.finish().unwrap();
}

/// `n` Yomitan v3 term rows with terms `語0`, `語1`, … and reading `ご`.
pub(crate) fn term_rows(n: usize) -> Value {
    Value::Array(
        (0..n)
            .map(|i| {
                json!([
                    format!("語{i}"),
                    "ご",
                    null,
                    "",
                    0,
                    [format!("значение {i}")],
                    i,
                    ""
                ])
            })
            .collect(),
    )
}

pub(crate) fn index(title: &str) -> Value {
    json!({"title": title, "revision": "1", "format": 3})
}

/// A small term dictionary archive with `rows` entries.
pub(crate) fn synthetic_zip(path: &Path, title: &str, rows: usize) {
    write_zip(
        path,
        index(title),
        &[(
            "term_bank_1.json",
            serde_json::to_vec(&term_rows(rows)).unwrap(),
        )],
    );
}

pub(crate) mod cases;

/// Loads a standalone frequency ZIP that declares its direction; an absent `frequencyMode` is an error here, as
/// `FrequencyDictionary::open_yomitan` returns `None` for it.
pub(crate) fn open_frequency(
    path: impl AsRef<Path>,
) -> Result<jp_dictionary::FrequencyDictionary, jp_dictionary::Error> {
    jp_dictionary::FrequencyDictionary::open_yomitan(path, None)?.ok_or_else(|| {
        jp_dictionary::Error::InvalidArchive(
            "frequencyMode is absent; specify Rank or Occurrence explicitly".into(),
        )
    })
}

/// Lowercase hex SHA-256, the form `source_sha256` stores.
pub(crate) fn sha256_hex(bytes: impl AsRef<[u8]>) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}
