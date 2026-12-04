use std::assert_matches;
use std::{
    io::Cursor,
    path::Path,
    sync::{Arc, Barrier},
    thread,
};

use jp_dictionary::{
    CancellationToken, FormOfOptions, JapaneseLookupOptions, LookupAtOptions, READER_LOOKUP_LIMIT,
    READER_WORD_HITS,
};
use jp_dictionary::{
    DictionaryId, Engine, Error, ImportOptions, Importer, Inflection, InflectionClass, MatchKind,
    NormalizationRule, TextCoordinateMap, Utf8Offset, Utf8Span, Utf16Offset, Utf16Span,
    contract::{
        ArticleRequest, ContractEntryRef, ContractError, ContractErrorCode, ContractFormOfOutcome,
        ContractGlossaryItem, ContractRuby, ContractSpan, CoordinateUnit, DualOffset, DualSpan,
        ExactLookupRequest, FormOfRequest, HostEngine, HostEngineConfig, HostSession,
        JapanesePositionLookupRequest, JapanesePositionLookupResponse, JapaneseQueryLookupRequest,
        JapaneseQueryLookupResponse, MetadataRequest, ReaderLookupRequest, ResourceRequest,
        TextPositionLookupRequest, convert_offset, convert_span,
    },
    decode_utf16_strict, encode_utf16_units,
};
use serde_json::{Value, json};
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

fn assert_send_sync<T: Send + Sync>() {}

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
    let options = ImportOptions {
        dictionary_id: replace,
        ..Default::default()
    };
    let info = Importer::new(root)
        .unwrap()
        .import_yomitan(&zip_path, &options)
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
fn host_contract_types_are_send_and_sync() {
    assert_send_sync::<HostEngine>();
    assert_send_sync::<HostSession>();
    assert_send_sync::<ContractError>();
    assert_send_sync::<ExactLookupRequest>();
    assert_send_sync::<TextPositionLookupRequest>();
    assert_send_sync::<JapaneseQueryLookupRequest>();
    assert_send_sync::<JapanesePositionLookupRequest>();
    assert_send_sync::<JapaneseQueryLookupResponse>();
    assert_send_sync::<JapanesePositionLookupResponse>();
    assert_send_sync::<FormOfRequest>();
    assert_send_sync::<ArticleRequest>();
    assert_send_sync::<ResourceRequest>();
    assert_send_sync::<MetadataRequest>();
}

#[test]
fn host_contract_exposes_span_diversification_and_defaults_missing_new_fields_to_legacy_behavior() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    let mut terms: Vec<_> = (0..8)
        .map(|i| json!([format!("長語{i}"), "あねこ", null, "", 0, ["long"], 1, ""]))
        .collect();
    terms.push(json!(["猫", "ねこ", null, "", 0, ["cat"], 1, ""]));
    install_fixture(&root, json!(terms), None);
    let session = HostEngine::open(&root, &jp_dictionary::contract::HostEngineConfig::default())
        .unwrap()
        .session()
        .unwrap();
    let mut options = {
        let mut options = JapaneseLookupOptions::default();
        options.limit = 2;
        options.diversify_spans = true;
        options
    };
    let response = session
        .lookup_japanese_at(&JapanesePositionLookupRequest {
            request_id: 1,
            text: "🍡あねこ。".to_owned(),
            position: 3,
            unit: CoordinateUnit::Utf16CodeUnits,
            options: options.clone(),
        })
        .unwrap();
    assert_eq!(response.hits[1].hit.term, "猫");
    assert_eq!(response.hits[1].span.utf8, ContractSpan::new(7, 13));
    assert_eq!(response.hits[1].span.utf16, ContractSpan::new(3, 5));
    options.normalization = Some(jp_dictionary::NormalizationOptions::default());
    let mut legacy = serde_json::to_value(&options).unwrap();
    legacy.as_object_mut().unwrap().remove("diversify_spans");
    legacy["normalization"]
        .as_object_mut()
        .unwrap()
        .remove("hiragana_to_katakana");
    let decoded: JapaneseLookupOptions = serde_json::from_value(legacy).unwrap();
    assert!(!decoded.diversify_spans);
    assert!(!decoded.normalization.unwrap().hiragana_to_katakana);
}

fn write_frequency_profile(path: &Path, rows: Value) {
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    for (name, data) in [
        (
            "index.json",
            json!({
                "title": "Frequency Fixture", "revision": "1", "format": 3,
                "frequencyMode": "rank-based"
            }),
        ),
        ("term_meta_bank_1.json", rows),
    ] {
        writer.start_file(name, options).unwrap();
        serde_json::to_writer(&mut writer, &data).unwrap();
    }
    std::fs::write(path, writer.finish().unwrap().into_inner()).unwrap();
}

#[test]
fn guarded_ranking_requires_an_attached_frequency_prior() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    install_fixture(
        &root,
        json!([
            ["看る", "みる", null, "v1", 0, ["nurse"], 1, ""],
            ["見る", "みる", null, "v1", 0, ["see"], 2, ""]
        ]),
        None,
    );
    let frequency = temporary.path().join("frequency.zip");
    write_frequency_profile(
        &frequency,
        json!([
            ["看る", "freq", {"reading": "みる", "frequency": 1000}],
            ["見る", "freq", {"reading": "みる", "frequency": 10}]
        ]),
    );
    let request = JapaneseQueryLookupRequest {
        request_id: 7,
        query: "みる".to_owned(),
        options: {
            let mut options = JapaneseLookupOptions::default();
            options.ranking = jp_dictionary::JapaneseRanking::FrequencyGuarded;
            options
        },
    };

    let terms = |response: JapaneseQueryLookupResponse| -> Vec<String> {
        response
            .hits
            .into_iter()
            .map(|found| found.hit.term)
            .collect()
    };

    let plain = HostEngine::open(&root, &jp_dictionary::contract::HostEngineConfig::default())
        .unwrap()
        .session()
        .unwrap();
    let error = plain.lookup_japanese(&request).unwrap_err();
    assert_eq!(error.code, ContractErrorCode::InvalidLookupOptions);
    assert_eq!(error.request_id, Some(7));
    let lexical = JapaneseQueryLookupRequest {
        options: JapaneseLookupOptions::default(),
        ..request.clone()
    };
    assert_eq!(
        terms(plain.lookup_japanese(&lexical).unwrap()),
        ["看る", "見る"]
    );

    let prior = Engine::open(&root)
        .unwrap()
        .open_frequency_archive(&frequency, None)
        .unwrap()
        .unwrap();
    let session = HostEngine::from_engine(
        Engine::open(&root)
            .unwrap()
            .with_frequency(jp_dictionary::FrequencySource::Archive(prior)),
    )
    .session()
    .unwrap();
    assert_eq!(
        terms(session.lookup_japanese(&request).unwrap()),
        ["見る", "看る"]
    );
    assert_eq!(
        plain.reader_options(),
        JapaneseLookupOptions::reader(false, false)
    );
    assert_eq!(
        session.reader_options(),
        JapaneseLookupOptions::reader(false, true)
    );
}

/// A reader tap groups the hits of one headword and reading into one card, across dictionaries, in the order the
/// engine ranked them, and highlights the span of the first card.
#[test]
fn reader_tap_groups_hits_into_cards_and_highlights_the_first_card() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    for terms in [
        json!([
            ["日本", "にほん", null, "", 0, ["Japan"], 1, ""],
            ["日本", "にっぽん", null, "", 0, ["Japan, formal"], 2, ""],
            ["日", "ひ", null, "", 0, ["sun"], 3, ""]
        ]),
        json!([["日本", "にほん", null, "", 0, ["Japan"], 1, ""]]),
    ] {
        install_fixture(&root, terms, None);
    }
    let session = HostEngine::open(&root, &jp_dictionary::contract::HostEngineConfig::default())
        .unwrap()
        .session()
        .unwrap();
    let text = "🍡日本へ行く。";
    let tap = session
        .lookup_reader_at(&ReaderLookupRequest {
            request_id: 3,
            text: text.to_owned(),
            position: 2,
            unit: CoordinateUnit::Utf16CodeUnits,
            ruby: Vec::new(),
        })
        .unwrap();
    let lookup = session
        .lookup_japanese_at(&JapanesePositionLookupRequest {
            request_id: 3,
            text: text.to_owned(),
            position: 2,
            unit: CoordinateUnit::Utf16CodeUnits,
            options: session.reader_options(),
        })
        .unwrap();

    let cards: Vec<(&str, &str, usize)> = tap
        .words
        .iter()
        .map(|word| (word.term.as_str(), word.reading.as_str(), word.hits.len()))
        .collect();
    assert_eq!(
        cards,
        [
            ("日本", "にほん", 2),
            ("日本", "にっぽん", 1),
            ("日", "ひ", 1)
        ]
    );
    for word in &tap.words {
        assert!(
            word.hits
                .iter()
                .all(|found| found.hit.term == word.term && found.hit.reading == word.reading)
        );
        assert_eq!(word.span, word.hits[0].span);
    }
    // The cards keep the engine's order: each card stands where its first hit stood.
    let mut regrouped = lookup.hits.clone();
    let first_index = |term: &str, reading: &str| {
        lookup
            .hits
            .iter()
            .position(|found| found.hit.term == term && found.hit.reading == reading)
            .unwrap()
    };
    regrouped.sort_by_key(|found| first_index(&found.hit.term, &found.hit.reading));
    let flattened: Vec<_> = tap
        .words
        .iter()
        .flat_map(|word| word.hits.clone())
        .collect();
    assert_eq!(flattened, regrouped);
    assert_eq!(tap.highlight, Some(lookup.hits[0].span));
    assert_eq!(tap.highlight.unwrap().utf16, ContractSpan::new(2, 4));
    assert_eq!(tap.resolved_position, lookup.resolved_position);

    let nothing = session
        .lookup_reader_at(&ReaderLookupRequest {
            request_id: 4,
            text: "。".to_owned(),
            position: 0,
            unit: CoordinateUnit::Utf16CodeUnits,
            ruby: Vec::new(),
        })
        .unwrap();
    assert!(nothing.words.is_empty());
    assert_eq!(nothing.highlight, None);
}

/// Book ruby overrides default ranking when it selects a reading: `皆` with ruby `みん` followed by `な` puts
/// `皆【みんな】` ahead of `皆【みな】`, even though plain lookup ranks `皆【みな】` first.
#[test]
fn reader_tap_puts_the_card_the_ruby_confirms_first_and_covers_its_okurigana() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    install_fixture(
        &root,
        json!([
            ["皆", "みな", null, "", 0, ["all"], 1, ""],
            ["皆", "みんな", null, "", 0, ["everyone"], 2, ""],
            ["前", "まえ", null, "", 0, ["front"], 3, ""]
        ]),
        None,
    );
    let session = HostEngine::open(&root, &jp_dictionary::contract::HostEngineConfig::default())
        .unwrap()
        .session()
        .unwrap();
    let tap = |ruby: Vec<ContractRuby>| {
        session.lookup_reader_at(&ReaderLookupRequest {
            request_id: 5,
            text: "🍡皆なの前".to_owned(),
            position: 2,
            unit: CoordinateUnit::Utf16CodeUnits,
            ruby,
        })
    };
    let cards = |response: &jp_dictionary::contract::ReaderLookupResponse| -> Vec<String> {
        response
            .words
            .iter()
            .map(|word| format!("{}【{}】", word.term, word.reading))
            .collect()
    };
    let minna = |reading: &str| ContractRuby {
        base: ContractSpan::new(2, 3),
        reading: reading.to_owned(),
    };

    let plain = tap(Vec::new()).unwrap();
    assert_eq!(cards(&plain), ["皆【みな】", "皆【みんな】"]);
    assert_eq!(plain.highlight.unwrap().utf16, ContractSpan::new(2, 3));

    let ruby = tap(vec![minna("みん")]).unwrap();
    assert_eq!(cards(&ruby), ["皆【みんな】", "皆【みな】"]);
    let highlight = ruby.highlight.unwrap();
    assert_eq!(highlight.utf16, ContractSpan::new(2, 4));
    assert_eq!(highlight.utf8, ContractSpan::new(4, 10));
    assert_eq!(ruby.words[1].span.utf16, ContractSpan::new(2, 3));

    // Ruby that agrees with the order the engine chose changes nothing but the span.
    let mina = tap(vec![minna("み")]).unwrap();
    assert_eq!(cards(&mina), ["皆【みな】", "皆【みんな】"]);
    assert_eq!(mina.highlight.unwrap().utf16, ContractSpan::new(2, 4));

    let error = tap(vec![ContractRuby {
        base: ContractSpan::new(1, 3),
        reading: "みん".to_owned(),
    }])
    .unwrap_err();
    assert_eq!(error.code, ContractErrorCode::InvalidSpan);
    assert_eq!(error.request_id, Some(5));
}

/// The reader takes the context profile when Sudachi is attached and guarded frequency ranking when a frequency
/// dictionary is; without a frequency dictionary the ranking stays lexical.
#[test]
fn reader_options_follow_the_attached_context_analyzer_and_frequency_dictionary() {
    use jp_dictionary::JapaneseRanking::{FrequencyGuarded, Lexical};
    let extended = JapaneseLookupOptions::extended;
    let contextual = JapaneseLookupOptions::contextual;
    for (context, frequency, profile, ranking, diversify_spans) in [
        (false, false, extended(), Lexical, false),
        (false, true, extended(), FrequencyGuarded, true),
        (true, false, contextual(), Lexical, true),
        (true, true, contextual(), FrequencyGuarded, true),
    ] {
        assert_eq!(
            JapaneseLookupOptions::reader(context, frequency),
            {
                let mut options = profile;
                options.limit = READER_LOOKUP_LIMIT;
                options.word_hits = READER_WORD_HITS;
                options.ranking = ranking;
                options.diversify_spans = diversify_spans;
                options.transformation_ranking =
                    jp_dictionary::TransformationRanking::WeightedTieBreak;
                options
            },
            "context {context}, frequency {frequency}"
        );
    }
}

#[test]
fn host_engine_config_reports_missing_components_with_stable_codes() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    install_fixture(
        &root,
        json!([["猫", "ねこ", null, "", 0, ["cat"], 1, ""]]),
        None,
    );
    let missing = temporary
        .path()
        .join("missing")
        .to_str()
        .unwrap()
        .to_owned();
    let open = |config: HostEngineConfig| HostEngine::open(&root, &config).unwrap_err();

    // Without the `sudachi` feature the analyzer is unavailable; with it the file is missing.
    let sudachi = open({
        let mut config = HostEngineConfig::default();
        config.sudachi_dictionary = Some(missing);
        config
    });
    assert_eq!(sudachi.code, ContractErrorCode::ContextAnalysis);
    assert_eq!(sudachi.request_id, None);

    let legacy: HostEngineConfig = serde_json::from_value(json!({})).unwrap();
    assert_eq!(legacy, HostEngineConfig::default());
}

#[test]
fn host_contract_selects_lexical_ranking_and_preserves_original_dual_spans() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    install_fixture(
        &root,
        json!([
            ["出来た", "できた", null, "", 0, ["done"], 1, ""],
            ["出来る", "できる", null, "v1", 200, ["can"], 2, ""],
        ]),
        None,
    );
    let engine =
        HostEngine::open(&root, &jp_dictionary::contract::HostEngineConfig::default()).unwrap();
    let session = engine.session().unwrap();
    for (request_id, options, expected) in [
        (1, jp_dictionary::eval::presets::variant_c(), "出来た"),
        (
            2,
            jp_dictionary::eval::presets::variant_c_lexical(),
            "出来る",
        ),
    ] {
        let mut options = options;
        options.limit = 1;
        let serialized = serde_json::to_string(&options).unwrap();
        let response = session
            .lookup_japanese_at(&JapanesePositionLookupRequest {
                request_id,
                text: "🍡出来た。".to_owned(),
                position: 3,
                unit: CoordinateUnit::Utf16CodeUnits,
                options: serde_json::from_str(&serialized).unwrap(),
            })
            .unwrap();
        assert_eq!(response.hits[0].hit.term, expected);
        assert_eq!(
            response.hits[0].span,
            DualSpan {
                utf8: ContractSpan::new(4, 13),
                utf16: ContractSpan::new(2, 5),
            }
        );
    }
}

#[test]
fn utf16_and_utf8_coordinates_roundtrip_and_reject_mid_surrogate_offsets() {
    // Mixed string containing:
    // - ASCII 'A' (1 UTF-8 byte, 1 UTF-16 unit)
    // - Emoji '🍡' U+1F361 (4 UTF-8 bytes, 2 UTF-16 units)
    // - Extension B Kanji '𠮷' U+20BB7 (4 UTF-8 bytes, 2 UTF-16 units)
    // - Combining voicing 'か\u{3099}' (3 + 3 = 6 UTF-8 bytes, 1 + 1 = 2 UTF-16 units)
    // - ZWJ sequence '🧑‍💻' (4 + 3 + 4 = 11 UTF-8 bytes, 2 + 1 + 2 = 5 UTF-16 units)
    // - BMP Kanji '本' (3 UTF-8 bytes, 1 UTF-16 unit)
    let text = "A🍡𠮷か\u{3099}🧑‍💻本";
    let map = TextCoordinateMap::new(text);

    let expected_boundaries: &[(usize, usize)] = &[
        (0, 0),   // start before 'A'
        (1, 1),   // before '🍡'
        (5, 3),   // before '𠮷'
        (9, 5),   // before 'か'
        (12, 6),  // before '\u{3099}'
        (15, 7),  // before '🧑'
        (19, 9),  // before ZWJ '\u{200D}'
        (22, 10), // before '💻'
        (26, 12), // before '本'
        (29, 13), // end of text
    ];

    assert_eq!(map.utf8_len(), 29);
    assert_eq!(map.utf16_len(), 13);
    assert_eq!(map.scalar_count(), 9);

    for &(utf8_byte, utf16_unit) in expected_boundaries {
        let u8_off = Utf8Offset::new(text, utf8_byte).unwrap();
        let u16_off = Utf16Offset::new(text, utf16_unit).unwrap();
        assert_eq!(u8_off.to_utf16(text).unwrap(), u16_off);
        assert_eq!(u16_off.to_utf8(text).unwrap(), u8_off);
        assert_eq!(Utf8Offset::from_utf16(text, u16_off).unwrap(), u8_off);
        assert_eq!(Utf16Offset::from_utf8(text, u8_off).unwrap(), u16_off);
        assert_eq!(map.utf8_to_utf16(utf8_byte).unwrap(), u16_off);
        assert_eq!(map.utf16_to_utf8(utf16_unit).unwrap(), u8_off);

        let dual_from_u8 =
            convert_offset(text, utf8_byte as u32, CoordinateUnit::Utf8Bytes).unwrap();
        let dual_from_u16 =
            convert_offset(text, utf16_unit as u32, CoordinateUnit::Utf16CodeUnits).unwrap();
        assert_eq!(
            dual_from_u8,
            DualOffset {
                utf8: utf8_byte as u32,
                utf16: utf16_unit as u32,
            }
        );
        assert_eq!(dual_from_u16, dual_from_u8);
    }

    // Mid-surrogate UTF-16 offsets inside '🍡' (unit 2), '𠮷' (unit 4), '🧑' (unit 8), '💻' (unit 11)
    // and out-of-bounds unit 14 must all fail with InvalidUtf16Position.
    for invalid_u16 in [2usize, 4, 8, 11, 14, 100] {
        assert_matches!(
            Utf16Offset::new(text, invalid_u16),
            Err(Error::InvalidUtf16Position { offset }) if offset == invalid_u16);
        assert_matches!(
            map.utf16_to_utf8(invalid_u16),
            Err(Error::InvalidUtf16Position { offset }) if offset == invalid_u16);
        let err = convert_offset(text, invalid_u16 as u32, CoordinateUnit::Utf16CodeUnits)
            .expect_err("mid-surrogate or out-of-bounds UTF-16 offset must fail");
        assert_eq!(err.code, ContractErrorCode::InvalidPosition);
    }

    // Mid-byte UTF-8 offsets must fail with InvalidPosition.
    for invalid_u8 in [2usize, 3, 4, 6, 7, 8, 10, 11, 30] {
        assert_matches!(
            Utf8Offset::new(text, invalid_u8),
            Err(Error::InvalidPosition { offset }) if offset == invalid_u8);
        let err = convert_offset(text, invalid_u8 as u32, CoordinateUnit::Utf8Bytes)
            .expect_err("mid-byte UTF-8 offset must fail");
        assert_eq!(err.code, ContractErrorCode::InvalidPosition);
    }

    // Span conversions between UTF-8 and UTF-16 for "𠮷か\u{3099}" (UTF-8 5..15, UTF-16 3..7).
    let span_u8 = Utf8Span::new(text, 5..15).unwrap();
    let span_u16 = Utf16Span::new(text, 3..7).unwrap();
    assert_eq!(span_u8.to_utf16(text).unwrap(), span_u16);
    assert_eq!(span_u16.to_utf8(text).unwrap(), span_u8);
    assert_eq!(map.span_utf8_to_utf16(span_u8).unwrap(), span_u16);
    assert_eq!(map.span_utf16_to_utf8(span_u16).unwrap(), span_u8);

    let dual_span = convert_span(
        text,
        ContractSpan::new(3, 7),
        CoordinateUnit::Utf16CodeUnits,
    )
    .unwrap();
    assert_eq!(
        dual_span,
        DualSpan {
            utf8: ContractSpan::new(5, 15),
            utf16: ContractSpan::new(3, 7),
        }
    );

    // Reversed or mid-surrogate spans must fail with InvalidUtf16Span / InvalidSpan.
    assert_matches!(
        Utf16Span::new(text, 2..5),
        Err(Error::InvalidUtf16Span { start: 2, end: 5 })
    );
    let reversed_start = 5usize;
    let reversed_end = 3usize;
    assert_matches!(
        Utf16Span::new(text, reversed_start..reversed_end),
        Err(Error::InvalidUtf16Span { start: 5, end: 3 })
    );
    assert_eq!(
        convert_span(
            text,
            ContractSpan::new(2, 5),
            CoordinateUnit::Utf16CodeUnits
        )
        .unwrap_err()
        .code,
        ContractErrorCode::InvalidSpan
    );
}

#[test]
fn strict_utf16_buffer_decoding_rejects_unpaired_surrogates_at_exact_unit_index() {
    let original = "🍡𠮷野家を食べる";
    let units = encode_utf16_units(original);
    assert_eq!(decode_utf16_strict(&units).unwrap(), original);

    // Unpaired high surrogate at index 1 followed by BMP '日' (0x65E5)
    let unpaired_high = [0x3042u16, 0xD83C, 0x65E5];
    assert_matches!(
        decode_utf16_strict(&unpaired_high),
        Err(Error::InvalidUtf16Position { offset: 1 })
    );

    // Unpaired high surrogate at end of slice (index 2)
    let trailing_high = [0x3042u16, 0x3044, 0xD842];
    assert_matches!(
        decode_utf16_strict(&trailing_high),
        Err(Error::InvalidUtf16Position { offset: 2 })
    );

    // Unpaired low surrogate at index 0
    let leading_low = [0xDF61u16, 0x3042];
    assert_matches!(
        decode_utf16_strict(&leading_low),
        Err(Error::InvalidUtf16Position { offset: 0 })
    );

    // A supplementary character consumes two units before the invalid surrogate.
    for invalid in [0xD800, 0xDC00] {
        let after_pair = [0xD83C, 0xDF61, invalid];
        assert_matches!(
            decode_utf16_strict(&after_pair),
            Err(Error::InvalidUtf16Position { offset: 2 })
        );
    }
    assert_eq!(decode_utf16_strict(&[]).unwrap(), "");
    assert_eq!(
        decode_utf16_strict(&[0xD800, 0xDC00, 0xDBFF, 0xDFFF]).unwrap(),
        "\u{10000}\u{10FFFF}"
    );
}

#[test]
fn utf16_and_utf8_position_lookups_produce_identical_dual_spans_and_provenance() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("store");
    install_fixture(
        &root,
        json!([
            [
                "𠮷野家",
                "よしのや",
                null,
                "",
                10,
                kolobok_text_gloss("Ёсиноя"),
                100,
                ""
            ],
            [
                "学生",
                "がくせい",
                null,
                "",
                5,
                kolobok_text_gloss("студент"),
                101,
                ""
            ],
            [
                "喰べる",
                "たべる",
                null,
                "v1",
                1,
                [["食べる", ["альт. написание"]]],
                102,
                ""
            ],
            [
                "食べる",
                "たべる",
                null,
                "v1",
                20,
                kolobok_text_gloss("есть, кушать"),
                103,
                ""
            ]
        ]),
        None,
    );

    let host_engine =
        HostEngine::open(&root, &jp_dictionary::contract::HostEngineConfig::default()).unwrap();
    let session = host_engine.session().unwrap();
    assert_eq!(session.dictionaries().len(), 1);
    assert_eq!(session.dictionaries()[0].title, "Contract Fixture");

    // Text layout:
    // "🍡"            -> UTF-8 0..4   (4B), UTF-16 0..2   (2u16)
    // "𠮷野家"         -> UTF-8 4..14  (10B: 4+3+3), UTF-16 2..6 (4u16: 2+1+1)
    // "で"            -> UTF-8 14..17 (3B), UTF-16 6..7   (1u16)
    // "ｶﾞｸｾｲ"          -> UTF-8 17..32 (15B: 5 chars * 3B), UTF-16 7..12 (5u16)
    // "が"            -> UTF-8 32..35 (3B), UTF-16 12..13 (1u16)
    // "喰べさせられなかった" -> UTF-8 35..65 (30B: 10 chars * 3B), UTF-16 13..23 (10u16)
    // "。"            -> UTF-8 65..68 (3B), UTF-16 23..24 (1u16)
    let text = "🍡𠮷野家でｶﾞｸｾｲが喰べさせられなかった。";

    // UTF-16 unit 3 is the trailing surrogate of '𠮷' (2..4) and must be rejected
    let mid_yoshi = session
        .lookup_at(&TextPositionLookupRequest {
            request_id: 9,
            text: text.to_owned(),
            position: 3,
            unit: CoordinateUnit::Utf16CodeUnits,
            options: LookupAtOptions::default(),
        })
        .unwrap_err();
    assert_eq!(mid_yoshi.code, ContractErrorCode::InvalidPosition);

    // 1. Direct lookup_at on '野' (UTF-8 byte 8, UTF-16 code unit 4) inside "𠮷野家"
    let utf16_at = session
        .lookup_at(&TextPositionLookupRequest {
            request_id: 10,
            text: text.to_owned(),
            position: 4,
            unit: CoordinateUnit::Utf16CodeUnits,
            options: LookupAtOptions::default(),
        })
        .unwrap();
    let utf8_at = session
        .lookup_at(&TextPositionLookupRequest {
            request_id: 11,
            text: text.to_owned(),
            position: 8,
            unit: CoordinateUnit::Utf8Bytes,
            options: LookupAtOptions::default(),
        })
        .unwrap();

    assert_eq!(utf16_at.request_id, 10);
    assert_eq!(utf8_at.request_id, 11);
    assert_eq!(utf16_at.resolved_position, DualOffset { utf8: 8, utf16: 4 });
    assert_eq!(utf16_at.resolved_position, utf8_at.resolved_position);
    assert_eq!(utf16_at.text_utf8_len, 68);
    assert_eq!(utf16_at.text_utf16_len, 24);
    assert_eq!(utf16_at.hits, utf8_at.hits);
    assert_eq!(utf16_at.hits[0].hit.term, "𠮷野家");
    assert_eq!(
        utf16_at.hits[0].span,
        DualSpan {
            utf8: ContractSpan::new(4, 14),
            utf16: ContractSpan::new(2, 6),
        }
    );

    // 2. Japanese lookup on 'ｸ' (UTF-8 byte 23, UTF-16 code unit 9) inside "ｶﾞｸｾｲ"
    //    Halfwidth katakana + voicing 'ｶﾞｸｾｲ' (5 scalars = 15B / 5u16) normalizes to 'がくせい' (4 scalars = 12B / 4u16),
    //    matching '学生' [がくせい] while preserving the original source DualSpan (17..32 / 7..12).
    let jp_norm_u16 = session
        .lookup_japanese_at(&JapanesePositionLookupRequest {
            request_id: 20,
            text: text.to_owned(),
            position: 9,
            unit: CoordinateUnit::Utf16CodeUnits,
            options: jp_dictionary::eval::presets::variant_c(),
        })
        .unwrap();
    assert_eq!(jp_norm_u16.request_id, 20);
    assert_eq!(
        jp_norm_u16.resolved_position,
        DualOffset { utf8: 23, utf16: 9 }
    );
    assert_eq!(jp_norm_u16.hits[0].hit.term, "学生");
    assert_eq!(jp_norm_u16.hits[0].hit.matched_as, MatchKind::Reading);
    assert_eq!(
        jp_norm_u16.hits[0].span,
        DualSpan {
            utf8: ContractSpan::new(17, 32),
            utf16: ContractSpan::new(7, 12),
        }
    );
    assert!(
        jp_norm_u16.hits[0]
            .normalizations
            .iter()
            .any(|step| step.rule == NormalizationRule::HalfwidthKatakana)
    );
    assert!(
        jp_norm_u16.hits[0]
            .normalizations
            .iter()
            .any(|step| step.rule == NormalizationRule::KatakanaToHiragana)
    );

    // 3. Japanese lookup on 'せ' inside "喰べさせられなかった" (UTF-8 byte 44, UTF-16 unit 16)
    //    Deinflects 喰べさせられなかった -> 喰べさせられない -> 喰べさせられる -> 喰べる (3 steps)
    //    and inline-resolves FormOf 喰べる -> 食べる!
    let jp_deinflect_u16 = session
        .lookup_japanese_at(&JapanesePositionLookupRequest {
            request_id: 30,
            text: text.to_owned(),
            position: 16,
            unit: CoordinateUnit::Utf16CodeUnits,
            options: jp_dictionary::eval::presets::variant_c(),
        })
        .unwrap();
    let jp_deinflect_u8 = session
        .lookup_japanese_at(&JapanesePositionLookupRequest {
            request_id: 31,
            text: text.to_owned(),
            position: 44,
            unit: CoordinateUnit::Utf8Bytes,
            options: jp_dictionary::eval::presets::variant_c(),
        })
        .unwrap();

    assert_eq!(jp_deinflect_u16.hits, jp_deinflect_u8.hits);
    let top_hit = &jp_deinflect_u16.hits[0];
    assert_eq!(top_hit.hit.term, "喰べる");
    assert_eq!(
        top_hit.span,
        DualSpan {
            utf8: ContractSpan::new(35, 65),
            utf16: ContractSpan::new(13, 23),
        }
    );
    assert_eq!(top_hit.transformations.len(), 4);
    assert_eq!(top_hit.transformations[0].inflection, Inflection::Past);
    assert_eq!(top_hit.transformations[1].inflection, Inflection::Negative);
    assert_eq!(top_hit.transformations[2].inflection, Inflection::Passive);
    assert_eq!(top_hit.transformations[3].inflection, Inflection::Causative);
    assert_eq!(
        top_hit.transformations[3].required_class,
        InflectionClass::Ichidan
    );
    assert_eq!(top_hit.form_of.len(), 1);
    assert_eq!(top_hit.form_of[0].outcome, ContractFormOfOutcome::Terminal);
    assert_eq!(top_hit.form_of[0].steps[0].target.term, "食べる");

    // 4. Phase-2 load_article on the resolved FormOf target
    let target_ref = &top_hit.form_of[0].steps[0].target.entry;
    let article_resp = session
        .load_article(&ArticleRequest {
            request_id: 40,
            entry: target_ref.clone(),
        })
        .unwrap();
    assert_eq!(article_resp.request_id, 40);
    assert_eq!(article_resp.article.term, "食べる");
    assert_matches!(
        &article_resp.article.glossary[0],
        ContractGlossaryItem::StructuredContent { raw_json } if raw_json.contains("есть, кушать"));
    assert_eq!(article_resp.article.score, "20");
    assert_eq!(article_resp.article.score_f64, Some(20.0));
    assert_matches!(
        &article_resp.article.glossary[0],
        ContractGlossaryItem::StructuredContent { .. }
    );

    // Verify full JSON round-trip of JapaneseLookupResponse and ArticleResponse
    let serialized = serde_json::to_string(&jp_deinflect_u16).unwrap();
    let roundtripped: JapanesePositionLookupResponse = serde_json::from_str(&serialized).unwrap();
    assert_eq!(roundtripped, jp_deinflect_u16);

    // Also verify LookupSession::lookup_at and lookup_japanese_at directly
    let raw_session = Engine::open(&root).unwrap().session().unwrap();
    let raw_hit = raw_session
        .lookup_at(
            text,
            Utf16Offset::new(text, 4).unwrap(),
            &Default::default(),
            &CancellationToken::default(),
        )
        .unwrap();
    assert_eq!(raw_hit.hits[0].hit.term, "𠮷野家");
    assert_eq!(raw_hit.hits[0].span.to_utf16(text).unwrap().range(), 2..6);
}

#[test]
fn contract_enforces_two_phase_lazy_bodies_and_structured_error_codes() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("store");
    let dict_id = install_fixture(
        &root,
        json!([
            [
                "喰べる",
                "たべる",
                null,
                "v1",
                0,
                [["食べる", ["variant"]]],
                1,
                ""
            ],
            [
                "食べる",
                "たべる",
                null,
                "v1",
                10,
                kolobok_text_gloss("есть"),
                2,
                ""
            ]
        ]),
        None,
    );

    // Corrupt bodies in the old snapshot before a session opens, because a session keeps its snapshot locked
    // against writers: Phase-1 lookup still succeeds, Phase-2 load_article returns CorruptData
    let snapshot_dir = std::fs::read_dir(root.join("snapshots"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    rusqlite::Connection::open(snapshot_dir.join("dictionary.sqlite3"))
        .unwrap()
        .execute("UPDATE bodies SET json = 'corrupted'", [])
        .unwrap();

    let host_engine =
        HostEngine::open(&root, &jp_dictionary::contract::HostEngineConfig::default()).unwrap();
    let old_session = host_engine.session().unwrap();
    let old_snapshot_id = old_session.dictionaries()[0].snapshot_id.clone();

    // Check metadata and resource loading on old_session
    let meta = old_session
        .metadata(&MetadataRequest {
            request_id: 1,
            snapshot_id: old_snapshot_id.clone(),
        })
        .unwrap();
    assert_eq!(meta.metadata.title, "Contract Fixture");
    assert_eq!(meta.metadata.format, 3);

    let css = old_session
        .load_resource(&ResourceRequest {
            request_id: 2,
            snapshot_id: old_snapshot_id.clone(),
            path: "styles.css".to_owned(),
        })
        .unwrap();
    assert_eq!(css.bytes.as_deref(), Some(&b".gloss { color: #222; }"[..]));

    // Mid-surrogate and end-of-text positions return InvalidPosition with request_id preserved
    let text = "🍡食べました";
    let mid_surrogate_err = old_session
        .lookup_japanese_at(&JapanesePositionLookupRequest {
            request_id: 99,
            text: text.to_owned(),
            position: 1, // mid-surrogate of 🍡 (0..2 in UTF-16)
            unit: CoordinateUnit::Utf16CodeUnits,
            options: JapaneseLookupOptions::default(),
        })
        .unwrap_err();
    assert_eq!(mid_surrogate_err.code, ContractErrorCode::InvalidPosition);
    assert_eq!(mid_surrogate_err.request_id, Some(99));

    let eof_err = old_session
        .lookup_japanese_at(&JapanesePositionLookupRequest {
            request_id: 100,
            text: text.to_owned(),
            position: 7, // end of text in UTF-16 (2 + 5 = 7)
            unit: CoordinateUnit::Utf16CodeUnits,
            options: JapaneseLookupOptions::default(),
        })
        .unwrap_err();
    assert_eq!(eof_err.code, ContractErrorCode::InvalidPosition);
    assert_eq!(eof_err.request_id, Some(100));

    // Invalid limit and options return structured error codes
    let limit_err = old_session
        .lookup_exact(&ExactLookupRequest {
            request_id: 101,
            query: "食べる".to_owned(),
            limit: 0,
        })
        .unwrap_err();
    assert_eq!(limit_err.code, ContractErrorCode::InvalidLimit);
    assert_eq!(limit_err.request_id, Some(101));

    let bad_opts = {
        let mut options = JapaneseLookupOptions::default();
        options.max_depth = 99;
        options
    };
    let opts_err = old_session
        .lookup_japanese(&JapaneseQueryLookupRequest {
            request_id: 102,
            query: "食べました".to_owned(),
            options: bad_opts,
        })
        .unwrap_err();
    assert_eq!(opts_err.code, ContractErrorCode::InvalidLookupOptions);
    assert_eq!(opts_err.request_id, Some(102));

    // Invalid UUID and unavailable snapshot return InvalidId and SnapshotUnavailable
    let invalid_id_err = old_session
        .load_article(&ArticleRequest {
            request_id: 103,
            entry: ContractEntryRef {
                snapshot_id: "not-a-uuid".to_owned(),
                entry_id: 1,
            },
        })
        .unwrap_err();
    assert_eq!(invalid_id_err.code, ContractErrorCode::InvalidId);

    let missing_snap_err = old_session
        .load_article(&ArticleRequest {
            request_id: 104,
            entry: ContractEntryRef {
                snapshot_id: "00000000-0000-4000-8000-000000000000".to_owned(),
                entry_id: 1,
            },
        })
        .unwrap_err();
    assert_eq!(
        missing_snap_err.code,
        ContractErrorCode::SnapshotUnavailable
    );

    let missing_entry_err = old_session
        .load_article(&ArticleRequest {
            request_id: 105,
            entry: ContractEntryRef {
                snapshot_id: old_snapshot_id.clone(),
                entry_id: 999_999,
            },
        })
        .unwrap_err();
    assert_eq!(missing_entry_err.code, ContractErrorCode::EntryNotFound);

    // Replace the dictionary with a new snapshot; old_session must remain pinned to old_snapshot_id
    install_fixture(
        &root,
        json!([[
            "新しい",
            "あたらしい",
            null,
            "adj-i",
            1,
            kolobok_text_gloss("новый"),
            10,
            ""
        ]]),
        Some(dict_id.parse().unwrap()),
    );

    let new_session = host_engine.session().unwrap();
    assert_ne!(new_session.dictionaries()[0].snapshot_id, old_snapshot_id);

    // Old session still finds 喰べる and resolves FormOf -> 食べる
    let exact_old = old_session
        .lookup_exact(&ExactLookupRequest {
            request_id: 106,
            query: "喰べる".to_owned(),
            limit: 10,
        })
        .unwrap();
    assert_eq!(exact_old.hits.len(), 1);
    let resolved = old_session
        .resolve_form_of(&FormOfRequest {
            request_id: 107,
            entry: exact_old.hits[0].entry.clone(),
            options: FormOfOptions::default(),
        })
        .unwrap();
    assert_eq!(resolved.paths[0].steps[0].target.term, "食べる");

    let still_headers = old_session
        .lookup_exact(&ExactLookupRequest {
            request_id: 108,
            query: "食べる".to_owned(),
            limit: 10,
        })
        .unwrap();
    assert_eq!(still_headers.hits.len(), 1);

    let corrupt_err = old_session
        .load_article(&ArticleRequest {
            request_id: 109,
            entry: still_headers.hits[0].entry.clone(),
        })
        .unwrap_err();
    assert_eq!(corrupt_err.code, ContractErrorCode::CorruptData);
    assert_eq!(corrupt_err.request_id, Some(109));
}

#[test]
fn cancellation_and_concurrent_session_access_are_thread_safe() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("store");
    install_fixture(
        &root,
        json!([
            [
                "食べる",
                "たべる",
                null,
                "v1",
                10,
                kolobok_text_gloss("есть"),
                1,
                ""
            ],
            [
                "高い",
                "たかい",
                null,
                "adj-i",
                5,
                kolobok_text_gloss("высокий"),
                2,
                ""
            ]
        ]),
        None,
    );

    let host_engine =
        HostEngine::open(&root, &jp_dictionary::contract::HostEngineConfig::default()).unwrap();
    let session = Arc::new(host_engine.session().unwrap());

    // Pre-cancelling request_id = 500 aborts only request 500, leaving 501 unaffected.
    assert!(!session.cancel(500));
    let cancelled = session
        .lookup_japanese(&JapaneseQueryLookupRequest {
            request_id: 500,
            query: "食べました".to_owned(),
            options: jp_dictionary::eval::presets::variant_c(),
        })
        .unwrap_err();
    assert_eq!(cancelled.code, ContractErrorCode::Cancelled);
    assert_eq!(cancelled.request_id, Some(500));

    let succeeding = session
        .lookup_japanese(&JapaneseQueryLookupRequest {
            request_id: 501,
            query: "食べました".to_owned(),
            options: jp_dictionary::eval::presets::variant_c(),
        })
        .unwrap();
    assert_eq!(succeeding.request_id, 501);
    assert_eq!(succeeding.hits[0].hit.term, "食べる");

    // Concurrent multi-threaded lookups sharing Arc<HostSession>
    let thread_count = 6usize;
    let barrier = Arc::new(Barrier::new(thread_count));
    let mut handles = Vec::new();
    for tid in 0..thread_count {
        let session = Arc::clone(&session);
        let barrier = Arc::clone(&barrier);
        handles.push(thread::spawn(move || {
            barrier.wait();
            for iter in 0..10u64 {
                let req_id = 1000 + (tid as u64) * 100 + iter;
                let text = "🍡食べましたと高くなかった。";
                // Alternate between UTF-16 and UTF-8 requests across threads
                let (position, unit) = if (tid + iter as usize).is_multiple_of(2) {
                    (2, CoordinateUnit::Utf16CodeUnits) // '食' after '🍡' (2 UTF-16 units)
                } else {
                    (4, CoordinateUnit::Utf8Bytes) // '食' after '🍡' (4 UTF-8 bytes)
                };
                let resp = session
                    .lookup_japanese_at(&JapanesePositionLookupRequest {
                        request_id: req_id,
                        text: text.to_owned(),
                        position,
                        unit,
                        options: jp_dictionary::eval::presets::variant_c(),
                    })
                    .unwrap();
                assert_eq!(resp.request_id, req_id);
                assert_eq!(resp.hits[0].hit.term, "食べる");
                assert_eq!(
                    resp.hits[0].span,
                    DualSpan {
                        utf8: ContractSpan::new(4, 19),
                        utf16: ContractSpan::new(2, 7),
                    }
                );
            }
        }));
    }
    for handle in handles {
        handle.join().unwrap();
    }
}

#[cfg(feature = "cli")]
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
