use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::io::Cursor;
use tachibana::{
    ContextMode, ContextStatus, DictionaryKind, FrequencyMode, LimitReason, MatchOrigin,
    contract::{
        AnalyzeTextRequest, AnalyzeTextResponse, Article, ArticleRequest, CONTRACT_SCHEMA_VERSION,
        ContractError, ContractErrorCode, CoordinateUnit, EntryRef, ExactLookupRequest,
        FormOfRequest, HostCatalog, HostEngine, HostEngineOptions, HostFrequency, ImportJob,
        ImportPhase, ImportRequest, JapaneseLookupAtRequest, JapaneseLookupRequest,
        LoadSelectedRequest, LookupAtRequest, LookupDecision, MetadataRequest, ResolveRequest,
        ResourceRequest, Ruby, Span, TokenInfo,
    },
    diagnostics::{Reason, Stage},
    search::{
        ContextFallback, ContextPolicies, ContextPromotion, FormOfLimit, FormOfOptions, Inflection,
        InflectionClass, JapaneseLookupLimit, JapaneseLookupOptions, JapaneseRanking,
        LookupAtLimit, LookupAtOptions, MatchKind, MorphologyGroups, NormalizationOptions,
        NormalizationRule, TransformationRanking,
    },
};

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
    variants!(ContextPromotion: DictionaryExpressionAtStart, NestedUnitsAtTap, ParticleBeforeSplitPair);
    variants!(JapaneseRanking: SourceOrder, Lexical, Frequency, FrequencyGuarded);
    variants!(TransformationRanking: PathLength, WeightedTieBreak);
    variants!(MatchKind: Term, Reading, Both);
    variants!(DictionaryKind: Terms, Frequency, Pitch, Ipa, Kanji);
    variants!(ImportPhase: Idle, Terms, Meta, Resources, ReadyToPublish, Publishing, Done);
}

/// Responses are built by the session; the fixture builds one from its JSON form.
fn token_info() -> TokenInfo {
    serde_json::from_value(json!({
        "span": {"utf8": {"start": 4, "end": 7}, "utf16": {"start": 2, "end": 3}},
        "lemma": "猫",
        "reading": "ねこ",
        "oov": false,
        "tags": [{"name": "名詞", "category": "partOfSpeech", "order": 0, "notes": "", "score": 0}],
    }))
    .unwrap()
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
    let entry = EntryRef {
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
        options.context.normalized_spelling = true;
        options.context.particle_pairs = true;
        options.context.kana_expressions = true;
        options.context.final_particle_pairs = true;
        options.context.particle_capture = true;
        options.word_hits = 8;
        options
    };
    json!({
        "requests": {
            "AnalyzeTextRequest": serialized(AnalyzeTextRequest::new(7, "🍡猫")),
            "ExactLookupRequest": serialized(ExactLookupRequest::new(7, "猫", 16)),
            "LookupAtRequest": serialized(LookupAtRequest::new(7, "🍡猫", 2, CoordinateUnit::Utf16CodeUnits)),
            "JapaneseLookupRequest": serialized(JapaneseLookupRequest::new(7, "猫").with_options(japanese)),
            "JapaneseLookupAtRequest": serialized(JapaneseLookupAtRequest::new(7, "🍡猫", 4, CoordinateUnit::Utf8Bytes)),
            "FormOfRequest": serialized(FormOfRequest::new(7, entry.clone())),
            "ArticleRequest": serialized(ArticleRequest::new(7, entry.clone())),
            "ResourceRequest": serialized(ResourceRequest::new(7, entry.snapshot_id.clone(), "cat.png")),
            "MetadataRequest": serialized(MetadataRequest::new(7, entry.snapshot_id)),
        },
        "options": {
            "LookupAtOptions": serialized(LookupAtOptions::default()),
            "FormOfOptions": serialized(FormOfOptions::default()),
            "JapaneseLookupOptions": serialized(JapaneseLookupOptions::default()),
            "HostEngineOptions": serialized(HostEngineOptions::default()),
            "HostEngineOptionsCustom": serialized({ let mut config = HostEngineOptions::default(); config.frequency = HostFrequency::Installed {
                    preferred: Some("00000000-0000-4000-8000-000000000001".into()),
                    mode: Some(tachibana::FrequencyMode::Rank),
                }; config }),
        },
        "analyze_text_response": serialized(
            serde_json::from_value::<AnalyzeTextResponse>(json!({
                "request_id": 7,
                "tokens": [token_info()],
            }))
            .unwrap()
        ),
        "token_info": serialized(token_info()),
    })
}

#[test]
fn older_requests_and_tokens_keep_their_additive_defaults() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/contract-v1.json")).unwrap();
    let mut token = fixture["inputs"]["token_info"].clone();
    token.as_object_mut().unwrap().remove("reading");
    assert!(
        serde_json::from_value::<TokenInfo>(token)
            .unwrap()
            .reading
            .is_empty()
    );
    let token: TokenInfo = serde_json::from_value(fixture["inputs"]["token_info"].clone()).unwrap();
    assert_eq!(serialized(token), fixture["inputs"]["token_info"]);
    let tap = ResolveRequest::new(7, "🍡猫", 2, CoordinateUnit::Utf16CodeUnits);
    let mut raw = serde_json::to_value(&tap).unwrap();
    raw.as_object_mut().unwrap().remove("ruby");
    raw.as_object_mut().unwrap().remove("context");
    raw.as_object_mut().unwrap().remove("max_words");
    assert_eq!(serde_json::from_value::<ResolveRequest>(raw).unwrap(), tap);
}

#[test]
fn v2_reader_context_and_display_cap_are_enforced_without_changing_defaults() {
    let temporary = tempfile::tempdir().unwrap();
    let archive = temporary.path().join("dictionary.zip");
    super::common::write_zip(
        &archive,
        super::common::index("Reader policy"),
        &[(
            "term_bank_1.json",
            serde_json::to_vec(&json!([
                ["猫", "ねこ", "", "", 0, ["cat"], 1, ""],
                ["猫", "みょう", "", "", 0, ["archaic"], 2, ""]
            ]))
            .unwrap(),
        )],
    );
    let root = temporary.path().join("store");
    let installer = HostCatalog::open(&root).unwrap();
    installer
        .import(
            std::fs::File::open(&archive).unwrap(),
            &tachibana::contract::ImportRequest::default(),
            &ImportJob::new(),
            |_| {},
        )
        .unwrap();
    let session = HostEngine::open(&root, &tachibana::contract::HostEngineOptions::default())
        .unwrap()
        .session()
        .unwrap();
    let cancel = tachibana::CancellationToken::default();
    let request = ResolveRequest::new(1, "🍡猫", 2, CoordinateUnit::Utf16CodeUnits);
    let default_words = session.lookup_words(&request, &cancel).unwrap();
    assert_eq!(default_words.words.len(), 2);
    assert_eq!(default_words.decision.context_status, "Unavailable");

    let mut capped = request.clone();
    capped.max_words = Some(1);
    let limited = session.lookup_words(&capped, &cancel).unwrap();
    assert_eq!(limited.words.len(), 1);
    assert_eq!(limited.decision.limits_reached, vec!["MaxWords"]);
    assert_eq!(limited.decision.highlight, default_words.decision.highlight);

    let mut required = request.clone();
    required.context = Some(ContextMode::Required);
    assert_eq!(
        session.lookup_words(&required, &cancel).unwrap_err().code,
        ContractErrorCode::ContextAnalysis
    );

    let mut invalid = request;
    invalid.max_words = Some(0);
    assert_eq!(
        session.resolve(&invalid, &cancel).unwrap_err().code,
        ContractErrorCode::InvalidLimit
    );
}

#[test]
fn serialized_contract_preserves_shared_v1_inputs_and_exact_article_scores() {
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
    HostCatalog::open(&root)
        .unwrap()
        .import(
            Cursor::new(std::fs::read(archive).unwrap()),
            &tachibana::contract::ImportRequest::default(),
            &ImportJob::new(),
            |_| {},
        )
        .unwrap();
    let session = HostEngine::open(&root, &tachibana::contract::HostEngineOptions::default())
        .unwrap()
        .session()
        .unwrap();
    let request = ResolveRequest::new(7, "🍡猫", 2, CoordinateUnit::Utf16CodeUnits);
    let words = session
        .lookup_words(&request, &tachibana::CancellationToken::default())
        .unwrap();
    let article = &words.words[0].sections[0].articles[0];
    let mut actual_article = serde_json::to_value(article).unwrap();
    let mut actual_inputs = contract_inputs();
    let actual_error = serde_json::to_value(ContractError::new(
        ContractErrorCode::InvalidPosition,
        "invalid UTF-16 position",
        Some(7),
    ))
    .unwrap();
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
    replace_ids(&mut actual_article, &info.dictionary_id, &info.snapshot_id);
    replace_ids(&mut actual_inputs, &info.dictionary_id, &info.snapshot_id);
    assert_eq!(actual_article, fixture["article"]);
    assert_eq!(actual_error, fixture["error"]);
    // Compare all surviving shared v1 inputs against the frozen fixture.
    for (section, key) in [
        ("requests", "AnalyzeTextRequest"),
        ("requests", "ExactLookupRequest"),
        ("requests", "LookupAtRequest"),
        ("requests", "JapaneseLookupRequest"),
        ("requests", "JapaneseLookupAtRequest"),
        ("requests", "FormOfRequest"),
        ("requests", "ArticleRequest"),
        ("requests", "ResourceRequest"),
        ("requests", "MetadataRequest"),
        ("options", "LookupAtOptions"),
        ("options", "FormOfOptions"),
        ("options", "JapaneseLookupOptions"),
        ("options", "HostEngineOptions"),
        ("options", "HostEngineOptionsCustom"),
    ] {
        assert_eq!(
            actual_inputs[section][key], fixture["inputs"][section][key],
            "{section}.{key}"
        );
    }
    assert_eq!(
        actual_inputs["analyze_text_response"],
        fixture["inputs"]["analyze_text_response"]
    );
    assert_eq!(actual_inputs["token_info"], fixture["inputs"]["token_info"]);
    let article: Article = serde_json::from_value(actual_article).unwrap();
    assert_eq!(article.score, "9007199254740993");
    assert_eq!(words.words[0].span.utf16, Span::new(2, 3));
    assert_eq!(
        serde_json::to_value(Ruby {
            base: Span::new(2, 3),
            reading: "ねこ".into(),
        })
        .unwrap(),
        fixture["inputs"]["requests"]["ReaderLookupRequest"]["ruby"][0]
    );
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
const ENUM_FIELDS_WITHOUT_UNIFFI_DEFAULT: [(&str, &str); 3] = [
    ("JapaneseLookupOptions", "ranking"),
    ("JapaneseLookupOptions", "transformation_ranking"),
    ("HostEngineOptions", "frequency"),
];

/// A bare `uniffi(default)` on a record field becomes the call `Record()` in Kotlin and Swift, which compiles only when
/// every field of that record has a UniFFI default of its own.
#[test]
fn a_record_default_needs_a_default_for_every_field_of_the_record() {
    let fields = uniffi_record_fields();
    let records: std::collections::HashSet<&str> =
        fields.iter().map(|field| field.record.as_str()).collect();
    for field in &fields {
        if field.uniffi_default.as_deref() != Some("default")
            || !records.contains(field.ty.as_str())
        {
            continue;
        }
        for inner in fields.iter().filter(|inner| inner.record == field.ty) {
            assert!(
                inner.uniffi_default.is_some(),
                "{}.{} defaults to {}(), but {}.{} has no uniffi(default)",
                field.record,
                field.name,
                field.ty,
                inner.record,
                inner.name
            );
        }
    }
}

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
                ty => container_defaults
                    .get(ty)
                    .cloned()
                    .unwrap_or_else(|| panic!("{at}: no serde default known for {ty}")),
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

#[test]
fn v2_requests_pin_versions_widths_defaults_and_codes() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/contract-v2.json")).unwrap();
    let codes: Value =
        serde_json::from_str(include_str!("fixtures/contract-codes-v2.json")).unwrap();
    assert_eq!(CONTRACT_SCHEMA_VERSION, 2);
    let input = fixture["tap"].clone();
    let request: ResolveRequest = serde_json::from_value(input.clone()).unwrap();
    assert_eq!(
        request,
        ResolveRequest::new(u64::MAX, "🍡生", 2, CoordinateUnit::Utf16CodeUnits)
    );
    assert_eq!(serialized(request), fixture["defaults"]);
    for (field, value) in [
        ("position", json!(4294967296u64)),
        ("request_id", json!(-1)),
        ("context", json!("Unknown")),
        ("options", json!({})),
    ] {
        let mut bad = input.clone();
        bad[field] = value;
        assert!(serde_json::from_value::<ResolveRequest>(bad).is_err());
    }
    let mut invalid = fixture["load"].clone();
    assert_eq!(
        serialized(serde_json::from_value::<LoadSelectedRequest>(invalid.clone()).unwrap()),
        invalid
    );
    invalid["text"] = json!("forged");
    assert!(serde_json::from_value::<LoadSelectedRequest>(invalid).is_err());
    for name in codes["ContractErrorCode"].as_array().unwrap() {
        let code: ContractErrorCode = serde_json::from_value(name.clone()).unwrap();
        assert_eq!(code.as_str(), name.as_str().unwrap());
    }
}

#[test]
fn v2_presets_and_unknown_response_codes_round_trip() {
    let presets: Value =
        serde_json::from_str(include_str!("fixtures/option-presets-v2.json")).unwrap();
    for (name, context, max_words) in [
        ("automatic", None, None),
        ("dictionary_only", Some(ContextMode::Disabled), None),
        ("required_first", Some(ContextMode::Required), Some(1)),
    ] {
        let mut request = ResolveRequest::new(1, "猫", 0, CoordinateUnit::Utf8Bytes);
        request.context = context;
        request.max_words = max_words;
        let value = serialized(request);
        assert_eq!(
            json!({"context":value["context"],"max_words":value["max_words"],"ruby":value["ruby"]}),
            presets[name]
        );
    }
    let future = json!({"resolved_position":{"utf8":4,"utf16":2},"highlight":null,"token":null,
        "outcome":"FutureOutcome","context_status":"FutureAnalysis","limits_reached":["FutureLimit"]});
    assert_eq!(
        serialized(serde_json::from_value::<LookupDecision>(future.clone()).unwrap()),
        future
    );
}

fn strip_eval_only_fields(value: &mut Value) {
    if let Value::Object(map) = value {
        map.remove("normalized_spelling");
        map.remove("split_pairs");
        map.remove("hiragana_to_katakana_min_chars");
        for child in map.values_mut() {
            strip_eval_only_fields(child);
        }
    }
}

fn current_wire_and_reasons() -> Value {
    let stages = [
        Stage::Analysis,
        Stage::Retrieval,
        Stage::Ranking,
        Stage::Grouping,
        Stage::Ruby,
        Stage::Recovery,
        Stage::Filtering,
        Stage::SpanSelection,
    ]
    .into_iter()
    .map(|stage| format!("{stage:?}"))
    .collect::<Vec<_>>();

    let context_statuses = [
        ContextStatus::Disabled,
        ContextStatus::Unavailable,
        ContextStatus::Applied,
        ContextStatus::Failed,
    ];
    let context_fallbacks = [
        ContextFallback::InflectionPosConflict,
        ContextFallback::AnalyzerOov,
        ContextFallback::UnsupportedNormalizedSpan,
        ContextFallback::ParticleInsideLiteralWord,
        ContextFallback::SuffixInsideLiteralWord,
        ContextFallback::LiteralFormOfFragment,
        ContextFallback::SameArticleNormalization,
    ];
    let context_promotions = [
        ContextPromotion::DictionaryExpressionAtStart,
        ContextPromotion::NestedUnitsAtTap,
        ContextPromotion::ParticleBeforeSplitPair,
    ];
    let japanese_limits = [
        JapaneseLookupLimit::WordLength,
        JapaneseLookupLimit::SourceCandidates,
        JapaneseLookupLimit::Candidates,
        JapaneseLookupLimit::Depth,
        JapaneseLookupLimit::Results,
        JapaneseLookupLimit::RankingCandidates,
        JapaneseLookupLimit::FormOfDepth,
        JapaneseLookupLimit::FormOfLinks,
        JapaneseLookupLimit::FormOfTargets,
        JapaneseLookupLimit::WordHits,
    ];
    let match_origins = [
        MatchOrigin::Direct,
        MatchOrigin::Normalized,
        MatchOrigin::Lemma,
        MatchOrigin::AuxiliaryLemma,
    ];

    let mut reason_codes = Vec::new();
    for status in context_statuses {
        reason_codes.push(Reason::PrimaryAnalysis(status).as_str());
    }
    for fallback in context_fallbacks {
        reason_codes.push(Reason::ContextFallback(fallback).as_str());
    }
    for promotion in context_promotions {
        reason_codes.push(Reason::ContextPromotion(promotion).as_str());
    }
    for limit in japanese_limits {
        reason_codes.push(Reason::Limit(LimitReason::Lookup(limit)).as_str());
    }
    reason_codes.push(Reason::Limit(LimitReason::LemmaHits).as_str());
    reason_codes.push(Reason::Limit(LimitReason::MaxWords).as_str());
    for origin in match_origins {
        reason_codes.push(Reason::RecoveryProbe(origin).as_str());
        reason_codes.push(Reason::RecoveredHit(origin).as_str());
    }
    for reason in [
        Reason::SpellingAnalysisFailed,
        Reason::DictionaryHit,
        Reason::LexicalRanking,
        Reason::FrequencyRanking,
        Reason::ContextProposal,
        Reason::TappedAdjective,
        Reason::AdjectiveNounBoundary,
        Reason::WordHitExpansion,
        Reason::RejectedDuplicatePath,
        Reason::RejectedKatakanaName,
        Reason::WordGroup,
        Reason::RubyConfirmed,
        Reason::RubyContradicted,
        Reason::RubyReordered,
        Reason::TappedToken,
        Reason::RecoveryReading,
        Reason::RejectedAuxiliaryPartOfSpeech,
        Reason::RejectedInflectedClosedClass,
        Reason::RejectedTokenFragment,
        Reason::RejectedParticleHomophone,
        Reason::DemotedParticleHomophone,
        Reason::PreferredAuxiliary,
        Reason::RecoveredWordFirst,
        Reason::MergedWordEvidence,
        Reason::RepeatedEntryEvidence,
        Reason::SelectedWord,
        Reason::HighlightWord,
        Reason::HighlightToken,
    ] {
        reason_codes.push(reason.as_str());
    }
    reason_codes.sort_unstable();
    reason_codes.dedup();

    let contract_error_codes = [
        ContractErrorCode::InvalidPosition,
        ContractErrorCode::InvalidSpan,
        ContractErrorCode::InvalidLimit,
        ContractErrorCode::InvalidLookupOptions,
        ContractErrorCode::InvalidArgument,
        ContractErrorCode::InvalidId,
        ContractErrorCode::SnapshotUnavailable,
        ContractErrorCode::EntryNotFound,
        ContractErrorCode::UnknownDictionary,
        ContractErrorCode::Cancelled,
        ContractErrorCode::CorruptData,
        ContractErrorCode::Storage,
        ContractErrorCode::Io,
        ContractErrorCode::ContextAnalysis,
        ContractErrorCode::InvalidArchive,
        ContractErrorCode::UnsupportedFormat,
        ContractErrorCode::LimitExceeded,
        ContractErrorCode::DiskFull,
        ContractErrorCode::AlreadyInstalled,
        ContractErrorCode::SchemaVersion,
        ContractErrorCode::UnsupportedContractVersion,
        ContractErrorCode::InvalidWordId,
        ContractErrorCode::ForeignResolution,
        ContractErrorCode::StaleResolution,
        ContractErrorCode::ResolutionCapacity,
        ContractErrorCode::ResponseTooLarge,
    ];
    for code in contract_error_codes {
        let encoded = serde_json::to_value(code).unwrap();
        assert_eq!(encoded, json!(code.as_str()));
        assert_eq!(
            serde_json::from_value::<ContractErrorCode>(encoded).unwrap(),
            code
        );
    }

    let v1_codes: Value =
        serde_json::from_str(include_str!("fixtures/contract-codes-v1.json")).unwrap();
    let v2_codes: Value =
        serde_json::from_str(include_str!("fixtures/contract-codes-v2.json")).unwrap();
    let mut wire_codes: BTreeMap<String, Vec<String>> = BTreeMap::new();
    wire_codes.insert(
        "ContractErrorCode".into(),
        contract_error_codes
            .iter()
            .map(|c| c.as_str().to_owned())
            .collect(),
    );
    wire_codes.insert(
        "CoordinateUnit".into(),
        [CoordinateUnit::Utf8Bytes, CoordinateUnit::Utf16CodeUnits]
            .into_iter()
            .map(|v| {
                serde_json::to_value(v)
                    .unwrap()
                    .as_str()
                    .unwrap()
                    .to_owned()
            })
            .collect(),
    );
    wire_codes.insert(
        "ContextMode".into(),
        [
            ContextMode::Automatic,
            ContextMode::Disabled,
            ContextMode::Required,
        ]
        .into_iter()
        .map(|v| {
            serde_json::to_value(v)
                .unwrap()
                .as_str()
                .unwrap()
                .to_owned()
        })
        .collect(),
    );
    wire_codes.insert(
        "ContextStatus".into(),
        v2_codes["context_status"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap().to_owned())
            .collect(),
    );
    wire_codes.insert(
        "LookupOutcome".into(),
        v2_codes["outcome"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap().to_owned())
            .collect(),
    );
    wire_codes.insert(
        "LimitReason".into(),
        japanese_limits
            .iter()
            .map(|l| l.as_str().to_owned())
            .chain(["LemmaHits".to_owned(), "MaxWords".to_owned()])
            .collect(),
    );
    wire_codes.insert(
        "MatchOrigin".into(),
        match_origins.iter().map(|o| format!("{o:?}")).collect(),
    );
    wire_codes.insert(
        "FrequencyMode".into(),
        [FrequencyMode::Rank, FrequencyMode::Occurrence]
            .into_iter()
            .map(|v| {
                serde_json::to_value(v)
                    .unwrap()
                    .as_str()
                    .unwrap()
                    .to_owned()
            })
            .collect(),
    );
    for key in [
        "InflectionClass",
        "Inflection",
        "NormalizationRule",
        "JapaneseLookupLimit",
        "LookupAtLimit",
        "FormOfLimit",
        "ContextFallback",
        "ContextPromotion",
        "JapaneseRanking",
        "TransformationRanking",
        "MatchKind",
        "DictionaryKind",
        "ImportPhase",
    ] {
        wire_codes.insert(
            key.into(),
            v1_codes[key]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_str().unwrap().to_owned())
                .collect(),
        );
    }

    let resolve_default = serialized(ResolveRequest::new(
        0,
        "",
        0,
        CoordinateUnit::Utf16CodeUnits,
    ));
    let load_selected_default = serialized(
        serde_json::from_value::<LoadSelectedRequest>(json!({
            "schema_version": CONTRACT_SCHEMA_VERSION,
            "request_id": 0,
            "resolution_id": {
                "generation": "00000000-0000-4000-8000-000000000000",
                "sequence": 0
            },
            "word_ids": []
        }))
        .unwrap(),
    );
    let mut wire_defaults = json!({
        "ResolveRequest": resolve_default,
        "LoadSelectedRequest": load_selected_default,
        "HostEngineOptions": serialized(HostEngineOptions::default()),
        "ImportRequest": serialized(ImportRequest::default()),
        "LookupAtOptions": serialized(LookupAtOptions::default()),
        "FormOfOptions": serialized(FormOfOptions::default()),
        "JapaneseLookupOptions": serialized(JapaneseLookupOptions::default()),
        "MorphologyGroups": serialized(MorphologyGroups::default()),
        "ContextPolicies": serialized(ContextPolicies::default()),
        "NormalizationOptions": serialized(NormalizationOptions::default()),
    });
    strip_eval_only_fields(&mut wire_defaults);

    let option_presets_v2: Value =
        serde_json::from_str(include_str!("fixtures/option-presets-v2.json")).unwrap();

    let eval_only_uniffi = [
        ("ContextPolicies", "normalized_spelling"),
        ("ContextPolicies", "split_pairs"),
        ("NormalizationOptions", "hiragana_to_katakana_min_chars"),
    ];
    let mut uniffi_defaults: BTreeMap<String, String> = BTreeMap::new();
    for field in uniffi_record_fields() {
        if eval_only_uniffi.contains(&(field.record.as_str(), field.name.as_str())) {
            continue;
        }
        if let Some(default) = field.uniffi_default {
            uniffi_defaults.insert(format!("{}.{}", field.record, field.name), default);
        }
    }

    json!({
        "schema": "tachibana-wire-and-reasons-v2",
        "contract_schema_version": CONTRACT_SCHEMA_VERSION,
        "diagnostic_stages": stages,
        "diagnostic_reason_codes": reason_codes,
        "wire_codes": wire_codes,
        "wire_defaults": wire_defaults,
        "option_presets_v2": option_presets_v2,
        "uniffi_defaults": uniffi_defaults,
    })
}

fn assert_defaults_compatible(prefix: &str, baseline: &Value, current: &Value) {
    match (baseline, current) {
        (Value::Object(bmap), Value::Object(cmap)) => {
            for (k, bval) in bmap {
                let cval = cmap
                    .get(k)
                    .unwrap_or_else(|| panic!("removed wire default field `{prefix}.{k}`"));
                assert_defaults_compatible(&format!("{prefix}.{k}"), bval, cval);
            }
        }
        _ => assert_eq!(current, baseline, "wire default `{prefix}` changed"),
    }
}

#[test]
fn v2_api_baseline_wire_and_reasons() {
    let current = current_wire_and_reasons();
    if let Ok(path) = std::env::var("TACHIBANA_WRITE_WIRE_SNAPSHOT") {
        let mut pretty = serde_json::to_string_pretty(&current).unwrap();
        pretty.push('\n');
        std::fs::write(path, pretty).unwrap();
        return;
    }
    let baseline_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/api-v2/wire-and-reasons.json");
    let baseline: Value = serde_json::from_str(
        &std::fs::read_to_string(&baseline_path)
            .unwrap_or_else(|e| panic!("missing {}: {e}", baseline_path.display())),
    )
    .unwrap();
    assert_eq!(
        current["contract_schema_version"],
        baseline["contract_schema_version"]
    );
    let current_stages = current["diagnostic_stages"].as_array().unwrap();
    for stage in baseline["diagnostic_stages"].as_array().unwrap() {
        assert!(
            current_stages.contains(stage),
            "removed diagnostic Stage {stage}"
        );
    }
    let current_reasons = current["diagnostic_reason_codes"].as_array().unwrap();
    for code in baseline["diagnostic_reason_codes"].as_array().unwrap() {
        assert!(
            current_reasons.contains(code),
            "removed diagnostic reason code {code}"
        );
    }
    for (enum_name, codes) in baseline["wire_codes"].as_object().unwrap() {
        let cur_codes = current["wire_codes"][enum_name]
            .as_array()
            .unwrap_or_else(|| panic!("removed wire code enum `{enum_name}`"));
        for code in codes.as_array().unwrap() {
            assert!(
                cur_codes.contains(code),
                "removed wire code {enum_name}::{code}"
            );
        }
    }
    assert_defaults_compatible(
        "wire_defaults",
        &baseline["wire_defaults"],
        &current["wire_defaults"],
    );
    assert_defaults_compatible(
        "option_presets_v2",
        &baseline["option_presets_v2"],
        &current["option_presets_v2"],
    );
    for (field_key, default) in baseline["uniffi_defaults"].as_object().unwrap() {
        assert_eq!(
            current["uniffi_defaults"].get(field_key),
            Some(default),
            "UniFFI default `{field_key}` changed or removed"
        );
    }
}
