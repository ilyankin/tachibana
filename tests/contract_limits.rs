use jp_dictionary::{Importer, contract::*};

#[test]
fn every_text_lookup_rejects_oversized_requests_with_their_request_id() {
    let dir = tempfile::tempdir().unwrap();
    Importer::open(dir.path()).unwrap();
    let session = HostEngine::open(
        dir.path(),
        &jp_dictionary::contract::HostEngineOptions::default(),
    )
    .unwrap()
    .session()
    .unwrap();
    let text = "a".repeat(MAX_LOOKUP_TEXT_BYTES as usize + 1);
    let errors = [
        session
            .lookup_exact(&ExactLookupRequest::new(12, text.clone(), 10))
            .unwrap_err(),
        session
            .lookup_at(&LookupAtRequest::new(
                12,
                text.clone(),
                0,
                CoordinateUnit::Utf8Bytes,
            ))
            .unwrap_err(),
        session
            .lookup_japanese(&JapaneseLookupRequest::new(12, text.clone()))
            .unwrap_err(),
        session
            .lookup_japanese_at(&JapaneseLookupAtRequest::new(
                12,
                text.clone(),
                0,
                CoordinateUnit::Utf8Bytes,
            ))
            .unwrap_err(),
        session
            .lookup_reader(&ReaderLookupRequest::new(
                12,
                text,
                0,
                CoordinateUnit::Utf8Bytes,
            ))
            .unwrap_err(),
    ];
    for error in errors {
        assert_eq!(error.code, ContractErrorCode::LimitExceeded);
        assert_eq!(error.request_id, Some(12));
    }
    session
        .lookup_exact(&ExactLookupRequest::new(
            13,
            "a".repeat(MAX_LOOKUP_TEXT_BYTES as usize),
            10,
        ))
        .unwrap();
}

#[test]
fn ruby_limits_apply_before_conversion_and_accept_the_exact_bounds() {
    let dir = tempfile::tempdir().unwrap();
    Importer::open(dir.path()).unwrap();
    let session = HostEngine::open(
        dir.path(),
        &jp_dictionary::contract::HostEngineOptions::default(),
    )
    .unwrap()
    .session()
    .unwrap();
    let mut request =
        ReaderLookupRequest::new(42, "猫", 0, CoordinateUnit::Utf8Bytes).with_ruby(vec![
            Ruby {
                base: Span::new(0, 0),
                reading: String::new()
            };
            MAX_LOOKUP_RUBY_COUNT as usize
        ]);
    session.lookup_reader(&request).unwrap();
    request.ruby.push(Ruby {
        base: Span::new(1, 2),
        reading: String::new(),
    });
    let error = session.lookup_reader(&request).unwrap_err();
    assert_eq!(error.code, ContractErrorCode::LimitExceeded);
    assert_eq!(error.request_id, Some(42));
    request.ruby = vec![Ruby {
        base: Span::new(0, 0),
        reading: "a".repeat(MAX_LOOKUP_RUBY_READING_BYTES as usize),
    }];
    session.lookup_reader(&request).unwrap();
    request.ruby[0].reading.push('a');
    assert_eq!(
        session.lookup_reader(&request).unwrap_err().code,
        ContractErrorCode::LimitExceeded
    );
}

#[test]
fn ruby_coordinate_conversion_preserves_unicode_boundaries_and_errors() {
    let dir = tempfile::tempdir().unwrap();
    Importer::open(dir.path()).unwrap();
    let session = HostEngine::open(
        dir.path(),
        &jp_dictionary::contract::HostEngineOptions::default(),
    )
    .unwrap()
    .session()
    .unwrap();
    for (unit, valid, invalid) in [
        (CoordinateUnit::Utf8Bytes, Span::new(4, 7), Span::new(1, 4)),
        (
            CoordinateUnit::Utf16CodeUnits,
            Span::new(2, 3),
            Span::new(1, 2),
        ),
    ] {
        let mut request = ReaderLookupRequest::new(17, "🍡猫", 0, unit).with_ruby(vec![Ruby {
            base: valid,
            reading: "ねこ".into(),
        }]);
        session.lookup_reader(&request).unwrap();
        for base in [invalid, Span::new(100, 101), Span::new(3, 2)] {
            request.ruby[0].base = base;
            let error = session.lookup_reader(&request).unwrap_err();
            assert_eq!(error.code, ContractErrorCode::InvalidSpan);
            assert_eq!(error.request_id, Some(17));
        }
    }
}
