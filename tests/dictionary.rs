use std::io::{Cursor, Write};

use jp_dictionary::{Dictionary, Error};
use serde_json::{Value, json};
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

fn metadata() -> Value {
    json!({"title": "Тест", "revision": "1", "format": 3, "attribution": "Test attribution"})
}

fn archive(index: Value, files: &[(&str, Value)]) -> Cursor<Vec<u8>> {
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    writer.start_file("index.json", options).unwrap();
    writer
        .write_all(&serde_json::to_vec(&index).unwrap())
        .unwrap();
    for (name, contents) in files {
        writer.start_file(*name, options).unwrap();
        writer
            .write_all(&serde_json::to_vec(contents).unwrap())
            .unwrap();
    }
    let mut data = writer.finish().unwrap();
    data.set_position(0);
    data
}

fn row(term: &str, reading: &str, glossary: Value, sequence: i64) -> Value {
    json!([term, reading, "", "", 0, glossary, sequence, ""])
}

#[test]
fn finds_all_exact_spellings_and_readings_without_duplicate_rows() {
    let dictionary = Dictionary::from_reader(archive(
        metadata(),
        &[(
            "term_bank_1.json",
            json!([
                row("猫", "ねこ", json!(["кошка", "кот"]), 1),
                row("ねこ", "ねこ", json!(["кошка"]), 1),
                row("猫", "ねこま", json!(["кошка"]), 2)
            ]),
        )],
    ))
    .unwrap();

    assert_eq!(dictionary.entries().len(), 3);
    assert_eq!(dictionary.metadata().attribution(), "Test attribution");
    let cats: Vec<_> = dictionary.lookup("猫").collect();
    assert_eq!(cats.len(), 2);
    assert_eq!(cats[0].meanings().unwrap(), ["кошка", "кот"]);
    assert_eq!(dictionary.lookup("ねこ").count(), 2);
    assert_eq!(dictionary.lookup("食べました").count(), 0);
    assert_eq!(dictionary.lookup("").count(), 0);
    assert_eq!(dictionary.lookup(" 猫").count(), 0);
}

#[test]
fn extracts_translations_and_explanations_without_examples_or_metadata() {
    let glossary = json!([{
        "type": "structured-content",
        "content": [
            {"tag": "span", "data": {"content": "part-of-speech-info"}, "content": "ПОС"},
            {"tag": "ul", "data": {"content": "glossary"}, "content": [
                {"tag": "li", "content": ["есть ", {"tag": "span", "content": "пищу"}]},
                {"tag": "li", "content": ["жить", {"tag": "br"}, "за счёт чего-либо"]},
                {"tag": "li", "content": {"tag": "ruby", "content": ["猫", {"tag": "rt", "content": "ねこ"}]}}
            ]},
            {"tag": "div", "data": {"content": "info-gloss-content"}, "content": "пояснение"},
            {"tag": "div", "data": {"content": "example-sentence"}, "content": "ПРИМЕР"},
            {"tag": "div", "data": {"content": "xref-glossary"}, "content": "ЧУЖАЯ СТАТЬЯ"},
            {"tag": "div", "data": {"content": "attribution"}, "content": "ИСТОЧНИК"}
        ]
    }]);
    let dictionary = Dictionary::from_reader(archive(
        metadata(),
        &[(
            "term_bank_1.json",
            json!([row("食べる", "たべる", glossary, 3)]),
        )],
    ))
    .unwrap();
    let entry = dictionary.lookup("食べる").next().unwrap();
    assert_eq!(
        entry.meanings().unwrap(),
        ["есть пищу", "жить\nза счёт чего-либо", "猫", "пояснение"]
    );
}

#[test]
fn projects_unmarked_structured_content_without_changing_semantic_meanings() {
    let glossary = json!([
        {"type": "structured-content", "content": [
            {"tag": "div", "content": "cat"},
            {"tag": "ruby", "content": ["猫", {"tag": "rp", "content": "("}, {"tag": "rt", "content": "ねこ"}, {"tag": "rp", "content": ")"}]},
            {"tag": "table", "content": {"tag": "tr", "content": [
                {"tag": "td", "content": "left"}, {"tag": "td", "content": "right"}
            ]}},
            {"tag": "img", "path": "cat.png", "alt": "cat image"}
        ]},
        {"type": "future-definition", "content": "preserved, not interpreted"},
        ["猫", ["variant"]]
    ]);
    let dictionary = Dictionary::from_reader(archive(
        metadata(),
        &[(
            "term_bank_1.json",
            json!([row("猫", "ねこ", glossary.clone(), 1)]),
        )],
    ))
    .unwrap();
    let entry = dictionary.lookup("猫").next().unwrap();
    assert!(entry.meanings().unwrap().is_empty());
    assert_eq!(
        entry.glossary_text().unwrap(),
        ["cat\n猫\nleft right\ncat image"]
    );
    assert_eq!(
        entry.record().glossary.len(),
        glossary.as_array().unwrap().len()
    );
}

#[test]
fn a_summary_keeps_unmarked_content_next_to_semantic_and_plain_definitions() {
    let record: jp_dictionary::model::TermEntry = serde_json::from_value(row(
        "猫",
        "ねこ",
        json!([
            "plain",
            {"type": "structured-content", "content": {"tag": "div", "content": "unmarked"}},
            {"type": "structured-content", "content": [
                {"tag": "div", "data": {"content": "glossary"}, "content": "meaning"},
                {"tag": "div", "data": {"content": "example-sentence"}, "content": "example"}
            ]}
        ]),
        1,
    ))
    .unwrap();
    assert_eq!(
        jp_dictionary::content::glossary_summary(&record).unwrap(),
        ["plain", "unmarked", "meaning"]
    );
    assert_eq!(
        jp_dictionary::content::marked_meanings(&record).unwrap(),
        ["plain", "meaning"]
    );
}

#[test]
fn handles_a_single_gloss_item_and_explanation_only_entries() {
    let dictionary = Dictionary::from_reader(archive(
        metadata(),
        &[("term_bank_1.json", json!([
            row("一", "いち", json!([{
                "type": "structured-content", "content": {
                    "tag": "ul", "data": {"content": "glossary"},
                    "content": {"tag": "li", "content": "один"}
                }
            }]), 1),
            row("ヾ", "ヾ", json!([{
                "type": "structured-content", "content": {
                    "tag": "div", "data": {"content": "info-gloss-content"}, "content": "знак повтора"
                }
            }]), 2)
        ]))],
    ))
    .unwrap();
    assert_eq!(
        dictionary.lookup("一").next().unwrap().meanings().unwrap(),
        ["один"]
    );
    assert_eq!(
        dictionary.lookup("ヾ").next().unwrap().meanings().unwrap(),
        ["знак повтора"]
    );
}

#[test]
fn exposes_dictionary_form_paths_instead_of_treating_them_as_translations() {
    let dictionary = Dictionary::from_reader(archive(
        metadata(),
        &[(
            "term_bank_1.json",
            json!([row(
                "舊",
                "",
                json!([
                    {"type": "structured-content", "content": {
                        "tag": "div", "data": {"content": "redirect-glossary"}, "content": "⟶旧"
                    }},
                    ["旧", ["вариант написания: 舊"]]
                ]),
                -1
            )]),
        )],
    ))
    .unwrap();
    let entry = dictionary.lookup("舊").next().unwrap();
    assert!(entry.meanings().unwrap().is_empty());
    let form = entry.form_of().next().unwrap();
    assert_eq!(form.term, "旧");
    assert_eq!(form.rules, ["вариант написания: 舊"]);
    assert_eq!(entry.sequence(), -1);
    assert_eq!(dictionary.lookup("").count(), 0);
}

#[test]
fn reads_all_banks_in_numeric_order_and_ignores_other_files() {
    let dictionary = Dictionary::from_reader(archive(
        metadata(),
        &[
            (
                "term_bank_10.json",
                json!([row("語", "ご", json!(["десятый"]), 10)]),
            ),
            (
                "term_bank_2.json",
                json!([row("語", "ご", json!(["второй"]), 2)]),
            ),
            ("term_bank_extra.json", json!("not a term bank")),
            ("nested/term_bank_1.json", json!("not a root term bank")),
            ("tag_bank_1.json", json!([])),
        ],
    ))
    .unwrap();
    let sequences: Vec<_> = dictionary
        .lookup("語")
        .map(|entry| entry.sequence())
        .collect();
    assert_eq!(sequences, [2, 10]);
}

#[test]
fn reports_unsupported_format_and_missing_term_banks() {
    let mut index = metadata();
    index["format"] = json!(2);
    assert!(matches!(
        Dictionary::from_reader(archive(index, &[])),
        Err(Error::UnsupportedFormat(2))
    ));
    assert!(matches!(
        Dictionary::from_reader(archive(metadata(), &[])),
        Err(Error::MissingTermBanks)
    ));
}

#[test]
fn accepts_the_old_version_synonym_of_format_and_prefers_format() {
    let banks = [(
        "term_bank_1.json",
        json!([row("猫", "ねこ", json!(["кошка"]), 1)]),
    )];
    let mut only_version = metadata();
    only_version.as_object_mut().unwrap().remove("format");
    only_version["version"] = json!(3);
    let dictionary = Dictionary::from_reader(archive(only_version, &banks)).unwrap();
    assert_eq!(dictionary.metadata().format(), 3);
    assert_eq!(dictionary.lookup("猫").count(), 1);

    let mut both = metadata();
    both["version"] = json!(2);
    let dictionary = Dictionary::from_reader(archive(both, &banks)).unwrap();
    assert_eq!(dictionary.metadata().format(), 3);

    let mut format_two = metadata();
    format_two["format"] = json!(2);
    format_two["version"] = json!(3);
    assert!(matches!(
        Dictionary::from_reader(archive(format_two, &banks)),
        Err(Error::UnsupportedFormat(2))
    ));

    let mut neither = metadata();
    neither.as_object_mut().unwrap().remove("format");
    assert!(matches!(
        Dictionary::from_reader(archive(neither, &banks)),
        Err(Error::Json { .. })
    ));
}

#[test]
fn rejects_malformed_rows_with_the_bank_name() {
    let result = Dictionary::from_reader(archive(
        metadata(),
        &[("term_bank_2.json", json!([["incomplete row"]]))],
    ));
    assert!(
        matches!(result, Err(Error::InvalidEntry { location, .. }) if location.bank == 2 && location.row == 1)
    );
}

#[test]
fn rejects_unknown_glossary_shapes_with_row_context() {
    let result = Dictionary::from_reader(archive(
        metadata(),
        &[("term_bank_1.json", json!([row("語", "ご", json!([42]), 1)]))],
    ));
    assert!(
        matches!(result, Err(Error::InvalidEntry { location, .. }) if location.bank == 1 && location.row == 1)
    );
}

#[test]
fn rejects_invalid_zip_and_missing_index() {
    assert!(matches!(
        Dictionary::from_reader(Cursor::new(b"not a ZIP")),
        Err(Error::Zip(_))
    ));
    let writer = ZipWriter::new(Cursor::new(Vec::new()));
    let mut data = writer.finish().unwrap();
    data.set_position(0);
    assert!(matches!(Dictionary::from_reader(data), Err(Error::Zip(_))));
}

#[test]
fn preserves_complete_source_records_metadata_and_form_of_chains() {
    use jp_dictionary::model::{GlossaryKind, SourceLocation, TermEntry};

    let index: Value =
        serde_json::from_str(include_str!("fixtures/yomitan-v3-index.json")).unwrap();
    let rows: Value = serde_json::from_str(include_str!("fixtures/yomitan-v3-terms.json")).unwrap();
    let dictionary = Dictionary::from_reader(archive(
        index.clone(),
        &[("term_bank_2.json", rows.clone())],
    ))
    .unwrap();

    // Optional absent metadata stays absent, while unknown attributes survive.
    assert_eq!(serde_json::to_value(dictionary.metadata()).unwrap(), index);
    assert_eq!(dictionary.metadata().attribution(), "");
    for (position, entry) in dictionary.entries().iter().enumerate() {
        assert_eq!(
            entry.source(),
            SourceLocation {
                bank: 2,
                row: position + 1
            }
        );
        let saved = serde_json::to_string(entry.record()).unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(&saved).unwrap(),
            rows[position]
        );
        let restored: TermEntry = serde_json::from_str(&saved).unwrap();
        assert_eq!(serde_json::to_value(restored).unwrap(), rows[position]);
    }

    let entry = dictionary.lookup("食べました").next().unwrap();
    let record = entry.record();
    assert!(record.definition_tags.is_none());
    assert_eq!(record.rules, "v1");
    assert_eq!(record.score.to_string(), "9007199254740993");
    assert_eq!(record.term_tags, "common");
    assert_eq!(entry.meanings().unwrap(), ["ел; ела", "есть пищу"]);
    let form = entry.form_of().next().unwrap();
    assert_eq!(form.term, "食べる");
    assert_eq!(form.rules, ["вежливая форма", "прошедшее время"]);
    assert!(matches!(
        record.glossary[1].kind(),
        GlossaryKind::StructuredContent
    ));
    assert!(
        matches!(record.glossary[2].kind(), GlossaryKind::Image { path } if path == "media/test.svg")
    );
    assert!(matches!(record.glossary[4].kind(), GlossaryKind::Unknown));
    assert_eq!(
        record.glossary[1].json().unwrap()["content"][1]["content"],
        "пример сохраняется"
    );

    let lemma = dictionary.lookup("食べる").next().unwrap();
    assert_eq!(lemma.reading(), "");
    assert_eq!(lemma.record().effective_reading(), "食べる");
    assert_eq!(lemma.record().definition_tags.as_deref(), Some(""));
    assert_eq!(lemma.sequence(), entry.sequence());
    assert_ne!(lemma.source(), entry.source());
    assert_eq!(dictionary.lookup("食べる").count(), 1);
    assert_eq!(dictionary.lookup("").count(), 0);

    let generic = dictionary.lookup("猫").next().unwrap();
    assert!(generic.meanings().unwrap().is_empty());
    assert_eq!(
        generic.record().glossary[0].json().unwrap()["content"]["content"],
        "текст без маркеров Колобка"
    );
}

#[test]
fn preserves_original_glossary_json_spelling_and_unknown_attributes() {
    use jp_dictionary::model::Glossary;

    for input in [
        r#""\u732b""#,
        r#"{ "type": "structured-content", "content": {"tag":"future", "content":"猫"}, "x":1.2500 }"#,
        r#"{ "type": "image", "path":"猫.svg", "custom":900719925474099312345678901234567890 }"#,
        r#"[ "食べる", ["丁寧", "過去", "過去"] ]"#,
        r#"{ "type":"future", "amount":1.2300e+42, "extra": {"keep":true} }"#,
    ] {
        let gloss: Glossary = serde_json::from_str(input).unwrap();
        assert_eq!(gloss.raw_json().get(), input);
        assert_eq!(serde_json::to_string(&gloss).unwrap(), input);
        assert_eq!(
            gloss.json().unwrap(),
            serde_json::from_str::<Value>(input).unwrap()
        );
    }
}

#[test]
fn preserves_original_index_json_without_inventing_optional_fields() {
    use jp_dictionary::Metadata;

    let input = r#"{ "title":"猫", "revision":"1", "format":3, "future":1.2300e+42 }"#;
    let index: Metadata = serde_json::from_str(input).unwrap();
    assert_eq!(index.raw_json().get(), input);
    assert_eq!(serde_json::to_string(&index).unwrap(), input);
    assert_eq!(index.description(), "");
}

#[test]
fn rejects_malformed_known_glossaries_with_bank_and_row_context() {
    for bad_gloss in [
        json!({"type": "structured-content"}),
        json!({"type": "image", "path": 12}),
        json!(["食べる", "not a chain"]),
        json!(["食べる", [1]]),
        json!(["食べる", [], "extra field"]),
        json!(null),
    ] {
        let result = Dictionary::from_reader(archive(
            metadata(),
            &[(
                "term_bank_10.json",
                json!([
                    row("猫", "ねこ", json!(["кошка"]), 1),
                    row("語", "ご", json!([bad_gloss]), 2)
                ]),
            )],
        ));
        let error = result.unwrap_err();
        assert!(error.to_string().contains("term_bank_10.json, row 2"));
        assert!(std::error::Error::source(&error).is_some());
        assert!(
            matches!(error, Error::InvalidEntry { location, .. } if location.bank == 10 && location.row == 2)
        );
    }
}

#[test]
fn a_dictionary_without_the_jitendex_markers_has_no_marked_meanings_but_a_summary() {
    let record: jp_dictionary::model::TermEntry = serde_json::from_value(row(
        "猫",
        "ねこ",
        json!([{"type": "structured-content", "content": [
            {"tag": "div", "data": {"content": "definition"}, "content": "cat"},
            {"tag": "div", "content": "domestic animal"}
        ]}]),
        1,
    ))
    .unwrap();
    assert!(
        jp_dictionary::content::marked_meanings(&record)
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        jp_dictionary::content::glossary_summary(&record).unwrap(),
        ["cat\ndomestic animal"]
    );
}
