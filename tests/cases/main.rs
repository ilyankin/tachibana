//! Every row of the tables in `tests/cases/*.md` is one test: `cargo test --test cases -- 食べなかった` runs one row,
//! `CASES_UPDATE=1 cargo test --test cases` writes the engine's answers into `?` cells. How to read the tables is in
//! `tests/README.md`.

// Options are plain data with a `Default`: a test starts from the default and sets the fields it is about.
#![allow(clippy::field_reassign_with_default)]

#[path = "../common/mod.rs"]
mod common;

mod forms;
mod ranking;
mod spelling;
mod tap;

use common::cases::{self, Table};
use jp_dictionary::{FrequencyDictionary, ImportOptions, Importer};
use libtest_mimic::{Arguments, Trial};
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

fn tables(file: &str) -> Vec<Table> {
    cases::read(
        &Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/cases")
            .join(file),
    )
}

/// An installation of the «Слово | Чтение | Класс» tables in a temporary directory that lives as long as the tests that
/// hold it.
struct Store {
    _dir: tempfile::TempDir,
    root: PathBuf,
    frequency: Option<Arc<FrequencyDictionary>>,
}

impl Store {
    /// An `Оценка` column gives the dictionary's own score of an article (a larger one ranks first). A `Частота` column
    /// becomes a rank-based frequency dictionary (a smaller rank is more frequent).
    fn new(dictionaries: &[&Table]) -> Arc<Self> {
        let terms: Vec<Value> = dictionaries
            .iter()
            .flat_map(|table| table.rows.iter().map(move |row| (table.has("Оценка"), row)))
            .enumerate()
            .map(|(i, (scored, row))| {
                let term = row.value("Слово");
                let score: i64 = if scored {
                    row.get("Оценка").map_or(0, |s| s.parse().unwrap())
                } else {
                    0
                };
                json!([
                    term,
                    row.get("Чтение").unwrap_or(""),
                    null,
                    row.get("Класс").unwrap_or(""),
                    score,
                    [format!("meaning: {term}")],
                    i,
                    ""
                ])
            })
            .collect();
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("terms.zip");
        common::write_zip(
            &source,
            common::index("cases"),
            &[("term_bank_1.json", serde_json::to_vec(&terms).unwrap())],
        );
        let root = dir.path().join("store");
        Importer::new(&root)
            .unwrap()
            .import_yomitan(&source, &ImportOptions::default())
            .unwrap();
        let ranks: Vec<Value> = dictionaries
            .iter()
            .filter(|table| table.has("Частота"))
            .flat_map(|table| &table.rows)
            .filter_map(|row| {
                let rank: i64 = row.get("Частота")?.parse().unwrap();
                Some(json!([row.value("Слово"), "freq", rank]))
            })
            .collect();
        let frequency = (!ranks.is_empty()).then(|| {
            let path = dir.path().join("frequency.zip");
            common::write_zip(
                &path,
                json!({"title": "cases", "revision": "1", "format": 3, "frequencyMode": "rank-based"}),
                &[("term_meta_bank_1.json", serde_json::to_vec(&ranks).unwrap())],
            );
            Arc::new(crate::common::open_frequency(path).unwrap())
        });
        Arc::new(Self {
            _dir: dir,
            root,
            frequency,
        })
    }
}

fn main() {
    let arguments = Arguments::from_args();
    let mut trials: Vec<Trial> = Vec::new();
    trials.extend(forms::trials());
    trials.extend(spelling::trials());
    trials.extend(tap::trials());
    trials.extend(ranking::trials());
    let conclusion = libtest_mimic::run(&arguments, trials);
    cases::write_answers();
    conclusion.exit();
}
