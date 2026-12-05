#![allow(dead_code)]
//! Helpers shared by integration tests: synthetic Yomitan archives.

use serde_json::{Value, json};
use std::{
    fs::File,
    io::Write,
    path::{Path, PathBuf},
};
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

/// A metadata-only Yomitan archive with one term metadata bank.
pub(crate) fn term_meta_zip(path: &Path, title: &str, rows: Value) {
    write_zip(
        path,
        index(title),
        &[("term_meta_bank_1.json", serde_json::to_vec(&rows).unwrap())],
    );
}

/// The pinned full Kolobok release used by the opt-in corpus tests.
pub(crate) fn kolobok_archive() -> PathBuf {
    let path = std::env::var_os("TACHIBANA_TEST_KOLOBOK").map_or_else(
        || Path::new(env!("CARGO_MANIFEST_DIR")).join("data/jp-ru-kolobok-400k-v1.0.1-yomitan.zip"),
        PathBuf::from,
    );
    assert!(
        path.is_file(),
        "missing {} (see tests/README.md)",
        path.display()
    );
    path
}

pub(crate) mod cases;

/// Loads a standalone frequency ZIP that declares its direction; an absent `frequencyMode` is an error here, as
/// `FrequencyDictionary::open` returns `None` for it.
pub(crate) fn open_frequency(
    path: impl AsRef<Path>,
) -> Result<tachibana::FrequencyDictionary, tachibana::Error> {
    tachibana::FrequencyDictionary::open(path, None)?.ok_or_else(|| {
        tachibana::Error::InvalidArchive(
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

/// Option sets of earlier evaluation variants. Regression tests and frozen pools were recorded with them, so they live
/// here after the variants left `eval`.
pub(crate) mod presets {
    use tachibana::{
        FormOfOptions, JapaneseLookupOptions, JapaneseRanking, MorphologyGroups,
        NormalizationOptions,
    };

    /// Variant C of `../docs/EVALUATION.md`: bounded deinflection, character-level normalization and inline `FormOf`.
    pub(crate) fn variant_c() -> JapaneseLookupOptions {
        let mut options = JapaneseLookupOptions::default();
        options.normalization = Some(NormalizationOptions::default());
        options.form_of = Some(FormOfOptions::default());
        options.ranking = JapaneseRanking::SourceOrder;
        let mut morphology = MorphologyGroups::default();
        morphology.extended = false;
        morphology.stem = false;
        morphology.connective = false;
        morphology.auxiliary = false;
        morphology.kansai = false;
        options.morphology = morphology;
        options
    }

    /// Variant C with lexical article ranking.
    pub(crate) fn variant_c_lexical() -> JapaneseLookupOptions {
        let mut options = variant_c();
        options.ranking = JapaneseRanking::Lexical;
        options
    }

    /// The profile on which context ranking was first evaluated: Top-20, normalization, FormOf, `FrequencyGuarded`,
    /// span diversification and context ranking, with the default morphology groups. Requires an attached frequency
    /// dictionary and context analyzer.
    pub(crate) fn contextual_core() -> JapaneseLookupOptions {
        let mut options = JapaneseLookupOptions::default();
        options.normalization = Some(NormalizationOptions::default());
        options.form_of = Some(FormOfOptions::default());
        options.ranking = JapaneseRanking::FrequencyGuarded;
        options.diversify_spans = true;
        options.context.rerank = true;
        options
    }

    /// The profile of the saved context-retrieval-v3 pools, before the orthographic additions of ADR 0014: no script
    /// boundary, emphatic, NFKC, kanji-variant or variation-selector steps.
    pub(crate) fn context_retrieval_v3() -> NormalizationOptions {
        let mut options = NormalizationOptions::default();
        options.kana_script_boundary = false;
        options.emphatic_sequences = false;
        options.nfkc = false;
        options.kanji_variants = false;
        options.variation_selectors = false;
        options
    }
}
