use jp_dictionary::{
    ContextFallback, ContextPolicies, ContextPromotion, FormOfLimit, Inflection, InflectionClass,
    JapaneseLookupLimit, JapaneseRanking, LookupAtLimit, MatchKind, MorphologyGroups,
    NormalizationOptions, NormalizationRule, TransformationRanking,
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
    let japanese = {
        let mut options = JapaneseLookupOptions::default();
        options.normalization = Some(NormalizationOptions::default());
        options.form_of = Some(FormOfOptions::default());
        options.ranking = JapaneseRanking::FrequencyGuarded;
        options.transformation_ranking = TransformationRanking::WeightedTieBreak;
        options.diversify_spans = true;
        options.morphology.kansai = true;
        options.forward_span_chars = 2;
        options.context.rerank = true;
        options.context.filter_katakana_names = true;
        options.context.nested_units = true;
        options.context.reading_ranking = true;
        options.context.particle_pairs = true;
        options.context.kana_expressions = true;
        options.context.particle_capture = true;
        options.word_hits = 8;
        options
    };
    let reader = {
        let mut config = ReaderLookupConfig::default();
        config.profile = ReaderLookupProfile::Contextual;
        config.limit = 24;
        config.word_hits = Some(8);
        config.filter_katakana_names = Some(true);
        config.transformation_ranking = Some(TransformationRanking::WeightedTieBreak);
        config.nested_units = Some(true);
        config.reading_ranking = Some(true);
        config.particle_pairs = Some(true);
        config.kana_expressions = Some(true);
        config.particle_capture = Some(true);
        config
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
            "HostEngineConfigCustom": serialized({ let mut config = HostEngineConfig::default(); config.sudachi_dictionary = Some("system.dic".into()); config.frequency = HostFrequency::Installed {
                    preferred: Some("00000000-0000-4000-8000-000000000001".into()),
                    mode: Some(jp_dictionary::FrequencyMode::Rank),
                }; config }),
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
    let contextual = {
        let mut config = ReaderLookupConfig::default();
        config.profile = ReaderLookupProfile::Contextual;
        config.limit = 16;
        config
    };
    assert_eq!(
        session
            .lookup_reader_cards_with(&request, &contextual)
            .unwrap_err()
            .code,
        ContractErrorCode::InvalidLookupOptions
    );
    let invalid = {
        let mut config = ReaderLookupConfig::default();
        config.limit = 0;
        config
    };
    assert_eq!(
        session
            .lookup_reader_at_with(&request, &invalid)
            .unwrap_err()
            .code,
        ContractErrorCode::InvalidLimit
    );
    let recall = {
        let mut config = ReaderLookupConfig::default();
        config.profile = ReaderLookupProfile::Recall;
        config.limit = 1;
        config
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

/// A field of a `uniffi::Record` in `src/`: the serde attributes of its record and its own, and its UniFFI default.
struct RecordField {
    record: String,
    name: String,
    ty: String,
    serde_default: bool,
    uniffi_default: Option<String>,
}

/// Reads the fields of every `uniffi::Record` from the source, since the UniFFI defaults exist only as attributes.
fn uniffi_record_fields() -> Vec<RecordField> {
    fn walk(dir: &std::path::Path, files: &mut Vec<std::path::PathBuf>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(&path, files);
            } else if path.extension().is_some_and(|ext| ext == "rs") {
                files.push(path);
            }
        }
    }
    let mut files = Vec::new();
    walk(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut files,
    );
    let mut fields = Vec::new();
    for path in files {
        let source = std::fs::read_to_string(path).unwrap();
        let mut lines = source.lines().map(str::trim);
        while let Some(line) = lines.next() {
            if !line.contains("derive(uniffi::Record)") {
                continue;
            }
            let mut container_default = false;
            let record = loop {
                let line = lines.next().unwrap();
                container_default |= line.starts_with("#[serde(") && line.contains("default");
                if let Some(rest) = line.strip_prefix("pub struct ") {
                    break rest.split([' ', '<', '{']).next().unwrap().to_owned();
                }
            };
            let (mut serde_default, mut uniffi_default) = (false, None);
            for line in lines.by_ref().take_while(|line| *line != "}") {
                if line.starts_with("#[serde(") && line.contains("default") {
                    serde_default = true;
                } else if let Some(at) = line.find("uniffi(default") {
                    let value = line[at + "uniffi(default".len()..]
                        .split(')')
                        .next()
                        .unwrap();
                    let value = value.trim_start_matches([' ', '=']).trim();
                    uniffi_default =
                        Some(if value.is_empty() { "default" } else { value }.to_owned());
                } else if let Some(rest) = line.strip_prefix("pub ") {
                    let (name, ty) = rest.split_once(": ").unwrap();
                    fields.push(RecordField {
                        record: record.clone(),
                        name: name.to_owned(),
                        ty: ty.trim_end_matches(',').to_owned(),
                        serde_default: serde_default || container_default,
                        uniffi_default: uniffi_default.take(),
                    });
                    serde_default = false;
                }
            }
        }
    }
    fields
}

/// UniFFI 0.33 has no default value for an enum field: `uniffi(default)` fails the Kotlin and Swift generators. A new
/// enum field of an input record is `Option<…>` with `None` for the default instead.
const ENUM_FIELDS_WITHOUT_UNIFFI_DEFAULT: [(&str, &str); 4] = [
    ("JapaneseLookupOptions", "ranking"),
    ("JapaneseLookupOptions", "transformation_ranking"),
    ("ReaderLookupConfig", "profile"),
    ("HostEngineConfig", "frequency"),
];

/// A Kotlin or Swift host that builds a record without a field gets the value a JSON host gets when the field is
/// missing, so a new field with `#[serde(default)]` does not break the code that builds the record.
#[test]
fn every_field_with_a_serde_default_has_the_same_uniffi_default() {
    let container_defaults: std::collections::HashMap<&str, Value> = [
        (
            "JapaneseLookupOptions",
            serde_json::to_value(JapaneseLookupOptions::default()),
        ),
        (
            "MorphologyGroups",
            serde_json::to_value(MorphologyGroups::default()),
        ),
        (
            "ContextPolicies",
            serde_json::to_value(ContextPolicies::default()),
        ),
        (
            "FormOfOptions",
            serde_json::to_value(FormOfOptions::default()),
        ),
        (
            "LookupAtOptions",
            serde_json::to_value(LookupAtOptions::default()),
        ),
        (
            "ReaderLookupConfig",
            serde_json::to_value(ReaderLookupConfig::default()),
        ),
    ]
    .map(|(name, value)| (name, value.unwrap()))
    .into();
    let fields = uniffi_record_fields();
    assert!(
        fields
            .iter()
            .any(|field| field.record == "JapaneseLookupOptions")
    );
    for field in fields.iter().filter(|field| field.serde_default) {
        let at = format!("{}.{}", field.record, field.name);
        if ENUM_FIELDS_WITHOUT_UNIFFI_DEFAULT.contains(&(&field.record, &field.name)) {
            assert_eq!(field.uniffi_default, None, "{at}");
            continue;
        }
        let literal = field
            .uniffi_default
            .as_deref()
            .unwrap_or_else(|| panic!("{at} has a serde default and no uniffi(default)"));
        // A record that fills every missing field takes them from its `Default`; a field-level serde default is the
        // type's own default.
        let expected = match container_defaults.get(field.record.as_str()) {
            Some(defaults) => defaults[&field.name].clone(),
            None => match field.ty.split('<').next().unwrap() {
                "bool" => json!(false),
                "u32" | "u64" => json!(0),
                "String" => json!(""),
                "Option" => Value::Null,
                "Vec" => json!([]),
                ty => panic!("{at}: no serde default known for {ty}"),
            },
        };
        let actual = match literal {
            "None" => Value::Null,
            "[]" => json!([]),
            "default" => match container_defaults.get(field.ty.as_str()) {
                Some(nested) => nested.clone(),
                None => expected.clone(),
            },
            literal => serde_json::from_str(literal).unwrap_or_else(|_| panic!("{at}: {literal}")),
        };
        assert_eq!(actual, expected, "{at}");
    }
}
