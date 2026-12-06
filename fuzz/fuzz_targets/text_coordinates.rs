#![no_main]

use arbitrary::Arbitrary;
use libfuzzer_sys::fuzz_target;
use tachibana::{TextCoordinateMap, Utf8Offset, Utf8Span, Utf16Offset, Utf16Span};

#[derive(Debug, Arbitrary)]
struct Input {
    text: String,
    utf8_pos: usize,
    utf16_pos: usize,
    span_start: usize,
    span_end: usize,
}

fuzz_target!(|input: Input| {
    let text = input.text.as_str();
    let map = TextCoordinateMap::new(text);
    assert_eq!(map.utf8_len(), text.len());

    if let Ok(offset) = Utf8Offset::new(text, input.utf8_pos) {
        let utf16 = offset.to_utf16(text).expect("valid utf8 offset converts");
        assert_eq!(map.utf8_to_utf16(input.utf8_pos).unwrap(), utf16);
        assert_eq!(utf16.to_utf8(text).unwrap(), offset);
        assert_eq!(map.utf16_to_utf8(utf16.get()).unwrap(), offset);
    }

    if let Ok(offset) = Utf16Offset::new(text, input.utf16_pos) {
        let utf8 = offset.to_utf8(text).expect("valid utf16 offset converts");
        assert_eq!(map.utf16_to_utf8(input.utf16_pos).unwrap(), utf8);
        assert_eq!(utf8.to_utf16(text).unwrap(), offset);
        assert_eq!(map.utf8_to_utf16(utf8.get()).unwrap(), offset);
    }

    if let Ok(span) = Utf8Span::new(text, input.span_start..input.span_end) {
        let _ = &text[span.range()];
        let utf16 = span.to_utf16(text).expect("valid utf8 span converts");
        assert_eq!(map.span_utf8_to_utf16(span).unwrap(), utf16);
        assert_eq!(utf16.to_utf8(text).unwrap(), span);
        assert_eq!(map.span_utf16_to_utf8(utf16).unwrap(), span);
    }

    if let Ok(span) = Utf16Span::new(text, input.span_start..input.span_end) {
        let utf8 = span.to_utf8(text).expect("valid utf16 span converts");
        let _ = &text[utf8.range()];
        assert_eq!(map.span_utf16_to_utf8(span).unwrap(), utf8);
        assert_eq!(utf8.to_utf16(text).unwrap(), span);
        assert_eq!(map.span_utf8_to_utf16(utf8).unwrap(), span);
    }
});
