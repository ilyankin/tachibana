//! Independently sourced word forms; expected answers never come from the deinflection rules.

use crate::common;
use jp_dictionary::CancellationToken;
use jp_dictionary::{
    Engine, ImportOptions, Importer, InflectionClass, JapaneseLookupOptions, Utf8Offset,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashSet};

const FORMS: &str = include_str!("../third_party/j-unimorph/paradigms.tsv");
const PROVENANCE: &str = include_str!("../third_party/j-unimorph/provenance.json");

#[test]
fn pinned_junimorph_paradigms_recover_the_lemma_and_its_class() {
    let metadata: Value = serde_json::from_str(PROVENANCE).unwrap();
    assert_eq!(
        format!("{:x}", Sha256::digest(FORMS)),
        metadata["fixture_sha256"]
    );
    let lexemes: BTreeMap<String, InflectionClass> =
        serde_json::from_value(metadata["lexemes"].clone()).unwrap();
    let mut excluded: HashSet<_> = metadata["scope_exclusions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            assert!(!row["reason"].as_str().unwrap().is_empty());
            (
                row["lemma"].as_str().unwrap(),
                row["form"].as_str().unwrap(),
                row["features"].as_str().unwrap(),
            )
        })
        .collect();
    let mut cases = Vec::new();
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for (index, line) in FORMS.lines().enumerate() {
        let fields: Vec<_> = line.split('\t').collect();
        assert_eq!(fields.len(), 3, "fixture line {}", index + 1);
        let (lemma, form, features) = (fields[0], fields[1], fields[2]);
        *counts.entry(lemma).or_default() += 1;
        if !excluded.remove(&(lemma, form, features)) {
            cases.push((lemma, form));
        }
    }
    assert!(
        excluded.is_empty(),
        "scope exclusions must refer to actual source rows"
    );
    assert_eq!(
        FORMS.lines().count(),
        metadata["rows"].as_u64().unwrap() as usize
    );
    assert_eq!(
        serde_json::to_value(counts).unwrap(),
        metadata["rows_per_lemma"]
    );
    check_forms(&lexemes, cases);
}

#[test]
fn adjective_and_irregular_control_forms_keep_their_class_and_tapped_span() {
    use InflectionClass::{Godan, IAdjective};
    // Handwritten controls supplement the verb-only upstream data; よい is the inflected stem of いい.
    let paradigms: &[(&str, InflectionClass, &[&str])] = &[
        (
            "高い",
            IAdjective,
            &[
                "高い",
                "高かった",
                "高くない",
                "高くなかった",
                "高くて",
                "高ければ",
            ],
        ),
        ("いい", IAdjective, &["いい", "いいです"]),
        (
            "よい",
            IAdjective,
            &["よかった", "よくない", "よくなかった", "よくて", "よければ"],
        ),
        (
            "問う",
            Godan,
            &["問う", "問うた", "問うて", "問わない", "問いました"],
        ),
        (
            "いらっしゃる",
            Godan,
            &[
                "いらっしゃる",
                "いらっしゃいます",
                "いらっしゃいました",
                "いらっしゃい",
            ],
        ),
        (
            "なさる",
            Godan,
            &["なさいます", "なさいませんでした", "なさい"],
        ),
        (
            "くださる",
            Godan,
            &["くださいます", "くださいました", "ください"],
        ),
        ("おっしゃる", Godan, &["おっしゃいます", "おっしゃいました"]),
        ("ござる", Godan, &["ございます", "ございました"]),
    ];
    let lexemes = paradigms
        .iter()
        .map(|&(lemma, class, _)| (lemma.to_owned(), class))
        .collect();
    let cases = paradigms
        .iter()
        .flat_map(|&(lemma, _, forms)| forms.iter().map(move |&form| (lemma, form)))
        .collect();
    check_forms(&lexemes, cases);
}

fn check_forms(lexemes: &BTreeMap<String, InflectionClass>, cases: Vec<(&str, &str)>) {
    let temporary = tempfile::tempdir().unwrap();
    let archive = temporary.path().join("paradigms.zip");
    let rows: Vec<_> = lexemes
        .iter()
        .enumerate()
        .map(|(i, (lemma, class))| {
            json!([lemma, "", null, class.dictionary_rule(), 0, [lemma], i, ""])
        })
        .collect();
    common::write_zip(
        &archive,
        common::index("paradigms"),
        &[("term_bank_1.json", serde_json::to_vec(&rows).unwrap())],
    );
    let root = temporary.path().join("store");
    Importer::new(&root)
        .unwrap()
        .import_yomitan(&archive, &ImportOptions::default())
        .unwrap();
    let session = Engine::open(root).unwrap().session().unwrap();
    let mut options = JapaneseLookupOptions::default();
    options.limit = 1000;
    let mut failures = Vec::new();
    let mut forms = HashSet::new();
    for (lemma, form) in cases {
        // Feature labels can name the same surface form; search that pair only once.
        if !forms.insert((lemma, form)) {
            continue;
        }
        let result = session
            .lookup_japanese(form, &options, &CancellationToken::default())
            .unwrap();
        assert!(
            !result.truncated(),
            "{lemma}: {form}: {:?}",
            result.limits_reached
        );
        let found = result.hits.iter().any(|hit| {
            hit.hit.term == lemma
                && hit.span.range() == (0..form.len())
                && match hit.transformations.last() {
                    Some(step) => step.to == lemma && step.required_class == lexemes[lemma],
                    None => form == lemma,
                }
        });
        if !found {
            failures.push(format!("{lemma}\t{form}"));
        }
        // Sample every lemma inside text without multiplying the whole paradigm by its character count.
        if forms.insert((lemma, "")) {
            let text = format!("🙂{form}。");
            for (byte, _) in form.char_indices() {
                let offset = Utf8Offset::new(&text, "🙂".len() + byte).unwrap();
                assert_eq!(
                    offset.to_utf16(&text).unwrap().get(),
                    2 + form[..byte].encode_utf16().count()
                );
                let at = session
                    .lookup_japanese_at(&text, offset, &options, &CancellationToken::default())
                    .unwrap();
                assert!(
                    at.hits.iter().any(|hit| hit.hit.term == lemma
                        && hit.span.range() == ("🙂".len().."🙂".len() + form.len())),
                    "tap: {lemma}: {form}: {byte}"
                );
            }
        }
    }
    assert!(
        failures.is_empty(),
        "missing paradigms:\n{}",
        failures.join("\n")
    );
}
