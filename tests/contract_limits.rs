use jp_dictionary::{Importer, contract::*};

#[test]
fn every_text_lookup_rejects_oversized_requests_with_their_request_id() {
    let dir = tempfile::tempdir().unwrap();
    Importer::new(dir.path()).unwrap();
    let session = HostEngine::open(
        dir.path(),
        &jp_dictionary::contract::HostEngineConfig::default(),
    )
    .unwrap()
    .session()
    .unwrap();
    let text = "a".repeat(MAX_LOOKUP_TEXT_BYTES as usize + 1);
    let errors = [
        session
            .lookup_exact(&ExactLookupRequest {
                request_id: 12,
                query: text.clone(),
                limit: 10,
            })
            .unwrap_err(),
        session
            .lookup_at(&TextPositionLookupRequest {
                request_id: 12,
                text: text.clone(),
                position: 0,
                unit: CoordinateUnit::Utf8Bytes,
                options: Default::default(),
            })
            .unwrap_err(),
        session
            .lookup_japanese(&JapaneseQueryLookupRequest {
                request_id: 12,
                query: text.clone(),
                options: Default::default(),
            })
            .unwrap_err(),
        session
            .lookup_japanese_at(&JapanesePositionLookupRequest {
                request_id: 12,
                text: text.clone(),
                position: 0,
                unit: CoordinateUnit::Utf8Bytes,
                options: Default::default(),
            })
            .unwrap_err(),
        session
            .lookup_reader_at(&ReaderLookupRequest {
                request_id: 12,
                text,
                position: 0,
                unit: CoordinateUnit::Utf8Bytes,
                ruby: Vec::new(),
            })
            .unwrap_err(),
    ];
    for error in errors {
        assert_eq!(error.code, ContractErrorCode::LimitExceeded);
        assert_eq!(error.request_id, Some(12));
    }
    session
        .lookup_exact(&ExactLookupRequest {
            request_id: 13,
            query: "a".repeat(MAX_LOOKUP_TEXT_BYTES as usize),
            limit: 10,
        })
        .unwrap();
}

#[test]
fn ruby_limits_apply_before_conversion_and_accept_the_exact_bounds() {
    let dir = tempfile::tempdir().unwrap();
    Importer::new(dir.path()).unwrap();
    let session = HostEngine::open(
        dir.path(),
        &jp_dictionary::contract::HostEngineConfig::default(),
    )
    .unwrap()
    .session()
    .unwrap();
    let mut request = ReaderLookupRequest {
        request_id: 42,
        text: "猫".into(),
        position: 0,
        unit: CoordinateUnit::Utf8Bytes,
        ruby: vec![
            ContractRuby {
                base: ContractSpan::new(0, 0),
                reading: String::new()
            };
            MAX_LOOKUP_RUBY_COUNT as usize
        ],
    };
    session.lookup_reader_at(&request).unwrap();
    request.ruby.push(ContractRuby {
        base: ContractSpan::new(1, 2),
        reading: String::new(),
    });
    let error = session.lookup_reader_at(&request).unwrap_err();
    assert_eq!(error.code, ContractErrorCode::LimitExceeded);
    assert_eq!(error.request_id, Some(42));
    request.ruby = vec![ContractRuby {
        base: ContractSpan::new(0, 0),
        reading: "a".repeat(MAX_LOOKUP_RUBY_READING_BYTES as usize),
    }];
    session.lookup_reader_at(&request).unwrap();
    request.ruby[0].reading.push('a');
    assert_eq!(
        session.lookup_reader_at(&request).unwrap_err().code,
        ContractErrorCode::LimitExceeded
    );
}

#[test]
fn ruby_coordinate_conversion_preserves_unicode_boundaries_and_errors() {
    let dir = tempfile::tempdir().unwrap();
    Importer::new(dir.path()).unwrap();
    let session = HostEngine::open(
        dir.path(),
        &jp_dictionary::contract::HostEngineConfig::default(),
    )
    .unwrap()
    .session()
    .unwrap();
    for (unit, valid, invalid) in [
        (
            CoordinateUnit::Utf8Bytes,
            ContractSpan::new(4, 7),
            ContractSpan::new(1, 4),
        ),
        (
            CoordinateUnit::Utf16CodeUnits,
            ContractSpan::new(2, 3),
            ContractSpan::new(1, 2),
        ),
    ] {
        let mut request = ReaderLookupRequest {
            request_id: 17,
            text: "🍡猫".into(),
            position: 0,
            unit,
            ruby: vec![ContractRuby {
                base: valid,
                reading: "ねこ".into(),
            }],
        };
        session.lookup_reader_at(&request).unwrap();
        for base in [
            invalid,
            ContractSpan::new(100, 101),
            ContractSpan::new(3, 2),
        ] {
            request.ruby[0].base = base;
            let error = session.lookup_reader_at(&request).unwrap_err();
            assert_eq!(error.code, ContractErrorCode::InvalidSpan);
            assert_eq!(error.request_id, Some(17));
        }
    }
}
