use jp_dictionary::{
    ContextFallback, ContextPromotion, FormOfLimit, Inflection, InflectionClass,
    JapaneseLookupLimit, LookupAtLimit, NormalizationRule,
    contract::{
        CONTRACT_SCHEMA_VERSION, ContractArticle, ContractError, ContractErrorCode, CoordinateUnit,
        HostEngine, HostInstaller, ImportJob, ReaderCardsResponse, ReaderLookupConfig,
        ReaderLookupProfile, ReaderLookupRequest,
    },
};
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
    installer.import(&archive, &ImportJob::new()).unwrap();
    let session = HostEngine::open(&root).unwrap().session().unwrap();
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
    assert!(limited.truncated);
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
    assert!(!session.reader_options_with(&recall).context_ranking);
    assert_eq!(session.reader_options_with(&recall).limit, 1);
}

#[test]
fn articles_cards_coordinates_and_errors_match_the_shared_v1_fixture() {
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
        .import_reader(
            Cursor::new(std::fs::read(archive).unwrap()),
            &ImportJob::new(),
        )
        .unwrap();
    let session = HostEngine::open(&root).unwrap().session().unwrap();
    let request = ReaderLookupRequest {
        request_id: 7,
        text: "🍡猫".to_owned(),
        position: 2,
        unit: CoordinateUnit::Utf16CodeUnits,
        ruby: Vec::new(),
    };
    let reader = session.lookup_reader_cards(&request).unwrap();
    let article = &reader.cards[0].sections[0].articles[0].article;
    let mut actual = json!({
        "schema_version": CONTRACT_SCHEMA_VERSION,
        "source_row": fixture["source_row"],
        "article": article,
        "reader": reader,
        "error": ContractError::new(ContractErrorCode::InvalidPosition, "invalid UTF-16 position", Some(7)),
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
