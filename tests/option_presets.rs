//! Measured option presets frozen in `fixtures/option-presets.json`. Changing any value shifts reader and evaluation
//! output, so changes must be deliberate. Values were recorded before flags were grouped into `morphology`, `context`,
//! and `experimental`.

use jp_dictionary::{JapaneseLookupOptions, eval::presets};
use serde_json::{Map, Value};

#[test]
fn presets_keep_their_frozen_values() {
    let expected: Map<String, Value> =
        serde_json::from_str(include_str!("fixtures/option-presets.json")).unwrap();
    let mut actual: Vec<(String, JapaneseLookupOptions)> = vec![
        ("default".into(), JapaneseLookupOptions::default()),
        ("variant_c".into(), presets::variant_c()),
        ("variant_c_lexical".into(), presets::variant_c_lexical()),
        ("contextual_core".into(), presets::contextual_core()),
        ("extended".into(), JapaneseLookupOptions::extended()),
        ("contextual".into(), JapaneseLookupOptions::contextual()),
        ("recall".into(), JapaneseLookupOptions::recall()),
    ];
    for context in [false, true] {
        for frequency in [false, true] {
            actual.push((
                format!("reader_{context}_{frequency}"),
                JapaneseLookupOptions::reader(context, frequency),
            ));
            actual.push((
                format!("reader_baseline_{context}_{frequency}"),
                presets::reader_baseline(context, frequency),
            ));
        }
    }
    assert_eq!(actual.len(), expected.len());
    for (name, options) in &actual {
        assert_eq!(
            serde_json::to_value(options).unwrap(),
            expected[name],
            "preset {name}"
        );
    }
}

/// Independent spot checks of the promoted contextual and extended profiles outside the JSON fixture.
#[test]
fn contextual_turns_on_the_analyzer_policies_and_extended_none() {
    let contextual = JapaneseLookupOptions::contextual();
    assert!(contextual.context.rerank);
    assert!(contextual.context.filter_katakana_names);
    assert!(contextual.context.nested_units);
    assert!(contextual.context.reading_ranking);
    assert!(contextual.context.particle_pairs);
    assert!(contextual.context.kana_expressions);
    assert!(contextual.context.particle_capture);
    assert_eq!(contextual.forward_span_chars, 0);
    let extended = JapaneseLookupOptions::extended();
    assert_eq!(extended.context, Default::default());
    assert_eq!(extended.forward_span_chars, 2);
    assert!(!extended.morphology.kansai && extended.morphology.stem);
    assert!(JapaneseLookupOptions::recall().morphology.kansai);
}
