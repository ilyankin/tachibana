use jp_dictionary::{
    ContextFallback, ContextPolicies, ContextPromotion, ExperimentalPolicies, FormOfLimit,
    Inflection, InflectionClass, JapaneseLookupLimit, JapaneseRanking, LookupAtLimit, MatchKind,
    MorphologyGroups, NormalizationOptions, NormalizationRule, TransformationRanking,
    contract::{
        AnalyzeTextRequest, AnalyzeTextResponse, ArticleRequest, CONTRACT_SCHEMA_VERSION,
        ContractArticle, ContractDictionaryKind, ContractEntryRef, ContractError,
        ContractErrorCode, ContractImportPhase, ContractRuby, ContractSpan, ContractTag,
        ContractTokenInfo, CoordinateUnit, DualSpan, ExactLookupRequest, FormOfRequest, HostEngine,
        HostEngineConfig, HostFrequency, HostInstaller, ImportJob, JapanesePositionLookupRequest,
        JapaneseQueryLookupRequest, MetadataRequest, ReaderCardsResponse, ReaderLookupConfig,
        ReaderLookupProfile, ReaderLookupRequest, ResourceRequest, TextPositionLookupRequest,
    },
};
use jp_dictionary::{FormOfOptions, JapaneseLookupOptions, LookupAtOptions};
use serde_json::{Value, json};
use std::io::Cursor;

#[test]
fn serialized_codes_are_explicit_and_match_the_v1_contract() {
    let fixture: Value =
        serde_json::from_str(include_str!("fixtures/contract-codes-v1.json")).unwrap();
    macro_rules! check {
        ($($ty:ident),+ $(,)?) => {$(
            for expected in fixture[stringify!($ty)].as_array().unwrap() {
                let code: $ty = serde_json::from_value(expected.clone()).unwrap();
                assert_eq!(code.as_str(), expected.as_str().unwrap());
                assert_eq!(serde_json::to_value(code).unwrap(), *expected);
            }
        )+};
    }
    check!(
        InflectionClass,
        Inflection,
        NormalizationRule,
        JapaneseLookupLimit,
        LookupAtLimit,
        FormOfLimit,
        ContextFallback,
        ContextPromotion,
        ContractErrorCode
    );
    assert_eq!(
        serde_json::to_value(InflectionClass::ALL).unwrap(),
        fixture["InflectionClass"]
    );
    macro_rules! variants {
        ($ty:ident: $($variant:ident),+ $(,)?) => {{
            let values = [$($ty::$variant),+];
            assert_eq!(serde_json::to_value(values).unwrap(), fixture[stringify!($ty)]);
            let decoded: Vec<$ty> = serde_json::from_value(fixture[stringify!($ty)].clone()).unwrap();
            assert_eq!(decoded, values);
        }};
    }
    variants!(CoordinateUnit: Utf8Bytes, Utf16CodeUnits);
    variants!(ContextPromotion: DictionaryExpressionAtStart, NestedUnitsAtTap);
    variants!(ReaderLookupProfile: Automatic, Extended, Contextual, Recall);
    variants!(JapaneseRanking: SourceOrder, Lexical, Frequency, FrequencyGuarded);
    variants!(TransformationRanking: PathLength, WeightedTieBreak);
    variants!(MatchKind: Term, Reading, Both);
    variants!(ContractDictionaryKind: Terms, Frequency, Pitch, Ipa, Kanji);
    variants!(ContractImportPhase: Idle, Terms, Meta, Resources, ReadyToPublish, Publishing, Done);
}

fn token_info() -> ContractTokenInfo {
    ContractTokenInfo {
        span: DualSpan {
            utf8: ContractSpan::new(4, 7),
            utf16: ContractSpan::new(2, 3),
        },
        lemma: "猫".into(),
        reading: "ねこ".into(),
        oov: false,
        tags: vec![ContractTag {
            name: "名詞".into(),
            category: "partOfSpeech".into(),
            order: 0,
            notes: String::new(),
            score: 0,
        }],
    }
}

fn serialized<T>(value: T) -> Value
where
    T: serde::Serialize + serde::de::DeserializeOwned + PartialEq + std::fmt::Debug,
{
    let json = serde_json::to_value(&value).unwrap();
    assert_eq!(serde_json::from_value::<T>(json.clone()).unwrap(), value);
    json
}

/// Construct inputs independently of the golden JSON so field names, defaults and nondefault options stay pinned.
fn contract_inputs() -> Value {
    let entry = ContractEntryRef {
        snapshot_id: "00000000-0000-4000-8000-000000000002".into(),
        entry_id: 1,
    };
    let japanese = JapaneseLookupOptions {
        normalization: Some(NormalizationOptions::default()),
        form_of: Some(FormOfOptions::default()),
        ranking: JapaneseRanking::FrequencyGuarded,
        transformation_ranking: TransformationRanking::WeightedTieBreak,
        diversify_spans: true,
        morphology: MorphologyGroups {
            kansai: true,
            ..MorphologyGroups::default()
        },
        forward_span_chars: 2,
        context: ContextPolicies {
            rerank: true,
            filter_katakana_names: true,
            nested_units: true,
            reading_ranking: true,
            particle_pairs: true,
            kana_expressions: true,
        },
        experimental: ExperimentalPolicies {
            boundary_ranking: true,
            rendaku: true,
        },
        word_hits: 8,
        ..Default::default()
    };
    let reader = ReaderLookupConfig {
        profile: ReaderLookupProfile::Contextual,
        limit: 24,
        word_hits: Some(8),
        filter_katakana_names: Some(true),
        transformation_ranking: Some(TransformationRanking::WeightedTieBreak),
        nested_units: Some(true),
        reading_ranking: Some(true),
        particle_pairs: Some(true),
        kana_expressions: Some(true),
        experimental: ExperimentalPolicies {
            boundary_ranking: true,
            rendaku: true,
        },
    };
    json!({
        "requests": {
            "AnalyzeTextRequest": serialized(AnalyzeTextRequest {
                request_id: 7,
                text: "🍡猫".into(),
            }),
            "ExactLookupRequest": serialized(ExactLookupRequest {
                request_id: 7,
                query: "猫".into(),
                limit: 16,
            }),
            "TextPositionLookupRequest": serialized(TextPositionLookupRequest {
                request_id: 7,
                text: "🍡猫".into(),
                position: 2,
                unit: CoordinateUnit::Utf16CodeUnits,
                options: LookupAtOptions::default(),
            }),
            "JapaneseQueryLookupRequest": serialized(JapaneseQueryLookupRequest {
                request_id: 7,
                query: "猫".into(),
                options: japanese,
            }),
            "JapanesePositionLookupRequest": serialized(JapanesePositionLookupRequest {
                request_id: 7,
                text: "🍡猫".into(),
                position: 4,
                unit: CoordinateUnit::Utf8Bytes,
                options: JapaneseLookupOptions::default(),
            }),
            "ReaderLookupRequest": serialized(ReaderLookupRequest {
                request_id: 7,
                text: "🍡猫".into(),
                position: 2,
                unit: CoordinateUnit::Utf16CodeUnits,
                ruby: vec![ContractRuby {
                    base: ContractSpan::new(2, 3),
                    reading: "ねこ".into(),
                }],
            }),
            "FormOfRequest": serialized(FormOfRequest {
                request_id: 7,
                entry: entry.clone(),
                options: FormOfOptions::default(),
            }),
            "ArticleRequest": serialized(ArticleRequest {
                request_id: 7,
                entry: entry.clone(),
            }),
            "ResourceRequest": serialized(ResourceRequest {
                request_id: 7,
                snapshot_id: entry.snapshot_id.clone(),
                path: "cat.png".into(),
            }),
            "MetadataRequest": serialized(MetadataRequest {
                request_id: 7,
                snapshot_id: entry.snapshot_id,
            }),
        },
        "options": {
            "LookupAtOptions": serialized(LookupAtOptions::default()),
            "FormOfOptions": serialized(FormOfOptions::default()),
            "JapaneseLookupOptions": serialized(JapaneseLookupOptions::default()),
            "ReaderLookupConfig": serialized(ReaderLookupConfig::default()),
            "ReaderLookupConfigCustom": serialized(reader),
            "HostEngineConfig": serialized(HostEngineConfig::default()),
            "HostEngineConfigCustom": serialized(HostEngineConfig {
                sudachi_dictionary: Some("system.dic".into()),
                frequency: HostFrequency::Installed {
                    preferred: Some("00000000-0000-4000-8000-000000000001".into()),
                    mode: Some(jp_dictionary::FrequencyMode::Rank),
                },
            }),
        },
        "analyze_text_response": serialized(AnalyzeTextResponse {
            request_id: 7,
            tokens: vec![token_info()],
        }),
        "token_info": serialized(token_info()),
    })
}

#[test]
fn older_requests_tokens_and_reader_responses_keep_their_additive_defaults() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/contract-v1.json")).unwrap();
    let mut request = fixture["inputs"]["requests"]["ReaderLookupRequest"].clone();
    request.as_object_mut().unwrap().remove("ruby");
    assert!(
        serde_json::from_value::<ReaderLookupRequest>(request)
            .unwrap()
            .ruby
            .is_empty()
    );
    let mut token = fixture["inputs"]["token_info"].clone();
    token.as_object_mut().unwrap().remove("reading");
    assert!(
        serde_json::from_value::<ContractTokenInfo>(token)
            .unwrap()
            .reading
            .is_empty()
    );
    let reader: ReaderCardsResponse = serde_json::from_value(fixture["reader"].clone()).unwrap();
    assert!(reader.token.is_none());
    assert!(
        serde_json::to_value(&reader)
            .unwrap()
            .get("tokens")
            .is_none()
    );
    let token: ContractTokenInfo =
        serde_json::from_value(fixture["inputs"]["token_info"].clone()).unwrap();
    let with_token = ReaderCardsResponse {
        token: Some(token),
        ..reader
    };
    let encoded = serialized(with_token);
    assert_eq!(encoded["token"], fixture["inputs"]["token_info"]);
    assert_eq!(
        serde_json::from_value::<ReaderLookupConfig>(json!({})).unwrap(),
        ReaderLookupConfig::default()
    );
}

#[test]
fn reader_policy_is_configurable_without_changing_existing_defaults() {
    let temporary = tempfile::tempdir().unwrap();
    let archive = temporary.path().join("dictionary.zip");
    super::common::write_zip(
        &archive,
        super::common::index("Reader policy"),
        &[(
            "term_bank_1.json",
            serde_json::to_vec(&json!([
                ["猫", "ねこ", "", "", 0, ["cat"], 1, ""],
                ["猫", "ねこ", "", "", 0, ["another article"], 2, ""]
            ]))
            .unwrap(),
        )],
    );
    let root = temporary.path().join("store");
    let installer = HostInstaller::open(&root).unwrap();
    installer
        .import(
            std::fs::File::open(&archive).unwrap(),
            &jp_dictionary::contract::ImportRequest::default(),
            &ImportJob::new(),
            |_| {},
        )
        .unwrap();
    let session = HostEngine::open(&root, &jp_dictionary::contract::HostEngineConfig::default())
        .unwrap()
        .session()
        .unwrap();
    let request = ReaderLookupRequest {
        request_id: 1,
        text: "🍡猫".to_owned(),
        position: 2,
        unit: CoordinateUnit::Utf16CodeUnits,
        ruby: Vec::new(),
    };
    let legacy = session.lookup_reader_cards(&request).unwrap();
    let defaults = session
        .lookup_reader_cards_with(&request, &ReaderLookupConfig::default())
        .unwrap();
    assert_eq!(legacy, defaults);
    let config: ReaderLookupConfig = serde_json::from_value(json!({"limit": 1})).unwrap();
    assert_eq!(config.profile, ReaderLookupProfile::Automatic);
    let limited = session.lookup_reader_cards_with(&request, &config).unwrap();
    assert_eq!(limited.cards[0].word.hits.len(), 1);
    assert!(!limited.limits_reached.is_empty());
    assert_eq!(limited.highlight, legacy.highlight);
    let contextual = ReaderLookupConfig {
        profile: ReaderLookupProfile::Contextual,
        limit: 16,
        ..Default::default()
    };
    assert_eq!(
        session
            .lookup_reader_cards_with(&request, &contextual)
            .unwrap_err()
            .code,
        ContractErrorCode::InvalidLookupOptions
    );
    let invalid = ReaderLookupConfig {
        limit: 0,
        ..Default::default()
    };
    assert_eq!(
        session
            .lookup_reader_at_with(&request, &invalid)
            .unwrap_err()
            .code,
        ContractErrorCode::InvalidLimit
    );
    let recall = ReaderLookupConfig {
        profile: ReaderLookupProfile::Recall,
        limit: 1,
        ..Default::default()
    };
    assert!(!session.reader_options_with(&recall).context.rerank);
    assert_eq!(session.reader_options_with(&recall).limit, 1);
}

#[test]
fn serialized_contract_matches_the_shared_v1_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/contract-v1.json")).unwrap();
    let temporary = tempfile::tempdir().unwrap();
    let archive = temporary.path().join("dictionary.zip");
    super::common::write_zip(
        &archive,
        super::common::index("Contract compatibility"),
        &[(
            "term_bank_1.json",
            serde_json::to_vec(&json!([fixture["source_row"]])).unwrap(),
        )],
    );
    let root = temporary.path().join("store");
    HostInstaller::open(&root)
        .unwrap()
        .import(
            Cursor::new(std::fs::read(archive).unwrap()),
            &jp_dictionary::contract::ImportRequest::default(),
            &ImportJob::new(),
            |_| {},
        )
        .unwrap();
    let session = HostEngine::open(&root, &jp_dictionary::contract::HostEngineConfig::default())
        .unwrap()
        .session()
        .unwrap();
    let request = ReaderLookupRequest {
        request_id: 7,
        text: "🍡猫".to_owned(),
        position: 2,
        unit: CoordinateUnit::Utf16CodeUnits,
        ruby: Vec::new(),
    };
    let reader = session.lookup_reader_cards(&request).unwrap();
    let article = &reader.cards[0].sections[0].articles[0];
    let mut actual = json!({
        "schema_version": CONTRACT_SCHEMA_VERSION,
        "source_row": fixture["source_row"],
        "article": article,
        "reader": reader,
        "error": ContractError::new(ContractErrorCode::InvalidPosition, "invalid UTF-16 position", Some(7)),
        "inputs": contract_inputs(),
    });
    fn replace_ids(value: &mut Value, dictionary: &str, snapshot: &str) {
        match value {
            Value::String(text) if text == dictionary => {
                *text = "00000000-0000-4000-8000-000000000001".to_owned()
            }
            Value::String(text) if text == snapshot => {
                *text = "00000000-0000-4000-8000-000000000002".to_owned()
            }
            Value::Array(values) => values
                .iter_mut()
                .for_each(|value| replace_ids(value, dictionary, snapshot)),
            Value::Object(values) => values
                .values_mut()
                .for_each(|value| replace_ids(value, dictionary, snapshot)),
            _ => {}
        }
    }
    let info = &session.dictionaries()[0];
    replace_ids(&mut actual, &info.dictionary_id, &info.snapshot_id);
    assert_eq!(actual, fixture);
    let article: ContractArticle = serde_json::from_value(actual["article"].clone()).unwrap();
    assert_eq!(article.score, "9007199254740993");
    let _: ReaderCardsResponse = serde_json::from_value(actual["reader"].clone()).unwrap();
}
