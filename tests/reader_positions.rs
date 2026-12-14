use std::assert_matches;

use tachibana::{
    CancellationToken, Engine, Error, Importer, TextPosition, Utf8Offset, Utf8Span, Utf16Offset,
    Utf16Span, search::LookupAtOptions,
};

#[test]
fn span_identifies_the_borrowed_occurrence() {
    for (text, bytes, units) in [("🍡猫と猫", 10..13, 4..5), ("🍡ねことねこ", 13..19, 5..7)]
    {
        let (_, part) = text.split_once('と').unwrap();
        let copy = part.to_owned();
        let span = Utf8Span::of(text, part).unwrap();
        assert_eq!(span.range(), bytes);
        assert_eq!(span.to_utf16(text).unwrap().range(), units);
        assert_eq!(span, Utf8Span::new(text, bytes).unwrap());
        assert_eq!(Utf8Span::of(text, &copy), None);
        assert_eq!(Utf8Span::of(text, &part[..0]), None);
    }
}

#[test]
fn both_lookup_paths_select_the_second_cat_in_either_unit() {
    use serde_json::json;

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("store");
    let rows = json!([["猫", "ねこ", null, "", 0, ["cat"], 1, ""]]);
    crate::reader_cards::install(&root, &[("test", rows, json!([]))]);
    let session = Engine::open(&root).unwrap().session().unwrap();
    let text = "🍡猫と猫";
    let (_, last_cat) = text.split_once('と').unwrap();
    let span = Utf8Span::of(text, last_cat).unwrap();
    let cancel = CancellationToken::default();
    for tap in [
        TextPosition::from(span.start()),
        TextPosition::from(span.to_utf16(text).unwrap().start()),
    ] {
        let exact = session
            .lookup_at(text, tap, &LookupAtOptions::default(), &cancel)
            .unwrap();
        let japanese = session
            .lookup_japanese_at(
                text,
                tap,
                &tachibana::search::JapaneseLookupOptions::default(),
                &cancel,
            )
            .unwrap();
        assert_eq!(exact.hits[0].span.range(), 10..13);
        assert_eq!(japanese.hits[0].span.range(), 10..13);
    }
}

#[test]
fn lookup_rejects_invalid_positions_in_the_original_units() {
    let dir = tempfile::tempdir().unwrap();
    Importer::open(dir.path()).unwrap();
    let session = Engine::open(dir.path()).unwrap().session().unwrap();
    let text = "🍡猫と猫";
    let lookup = |position: TextPosition| {
        session.lookup_at(
            text,
            position,
            &LookupAtOptions::default(),
            &CancellationToken::default(),
        )
    };

    assert_matches!(
        Utf8Offset::new(text, 1),
        Err(Error::InvalidPosition { offset: 1 })
    );
    assert_matches!(
        Utf16Offset::new(text, 1),
        Err(Error::InvalidUtf16Position { offset: 1 })
    );
    for byte in [1, text.len(), text.len() + 1] {
        let position = Utf8Offset::new("abcdefghijklmn", byte).unwrap();
        assert_matches!(lookup(position.into()), Err(Error::InvalidPosition { offset }) if offset == byte);
    }
    for unit in [1, 5, 6] {
        let position = Utf16Offset::new("abcdef", unit).unwrap();
        assert_matches!(lookup(position.into()), Err(Error::InvalidUtf16Position { offset }) if offset == unit);
    }
}

#[test]
fn spans_preserve_variation_selectors_and_combining_dakuten() {
    let text = "🍡葛\u{e0100}か\u{3099}";
    for (start, end, start_unit, end_unit) in
        [(4, 11, 2, 5), (7, 11, 3, 5), (11, 17, 5, 7), (14, 17, 6, 7)]
    {
        let utf8 = Utf8Span::of(text, &text[start..end]).unwrap();
        let utf16 = Utf16Span::new(text, start_unit..end_unit).unwrap();
        assert_eq!(utf8.range(), start..end);
        assert_eq!(utf8.to_utf16(text).unwrap(), utf16);
        assert_eq!(utf16.to_utf8(text).unwrap(), utf8);
    }
    let end_utf8 = Utf8Span::new(text, 17..17).unwrap();
    let end_utf16 = Utf16Span::new(text, 7..7).unwrap();
    assert_eq!(end_utf8.to_utf16(text).unwrap(), end_utf16);
    assert_eq!(end_utf16.to_utf8(text).unwrap(), end_utf8);
}
