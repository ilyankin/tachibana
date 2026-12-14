use tachibana::{CancellationToken, Importer, contract::*};

#[test]
fn every_text_lookup_rejects_oversized_requests_with_their_request_id() {
    let dir = tempfile::tempdir().unwrap();
    Importer::open(dir.path()).unwrap();
    let session = HostEngine::open(
        dir.path(),
        &tachibana::contract::HostEngineOptions::default(),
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
            .resolve(
                &ResolveRequest::new(12, text, 0, CoordinateUnit::Utf8Bytes),
                &CancellationToken::default(),
            )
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
        &tachibana::contract::HostEngineOptions::default(),
    )
    .unwrap()
    .session()
    .unwrap();
    let cancel = CancellationToken::default();
    let mut request = ResolveRequest::new(42, "猫", 0, CoordinateUnit::Utf8Bytes);
    request.ruby = vec![
        Ruby {
            base: Span::new(0, 0),
            reading: String::new(),
        };
        MAX_LOOKUP_RUBY_COUNT as usize
    ];
    let resolved = session.resolve(&request, &cancel).unwrap();
    session.release_resolution(&resolved.resolution_id).unwrap();
    request.ruby.push(Ruby {
        base: Span::new(1, 2),
        reading: String::new(),
    });
    let error = session.resolve(&request, &cancel).unwrap_err();
    assert_eq!(error.code, ContractErrorCode::LimitExceeded);
    assert_eq!(error.request_id, Some(42));
    request.ruby = vec![Ruby {
        base: Span::new(0, 0),
        reading: "a".repeat(MAX_LOOKUP_RUBY_READING_BYTES as usize),
    }];
    let resolved = session.resolve(&request, &cancel).unwrap();
    session.release_resolution(&resolved.resolution_id).unwrap();
    request.ruby[0].reading.push('a');
    assert_eq!(
        session.resolve(&request, &cancel).unwrap_err().code,
        ContractErrorCode::LimitExceeded
    );
}

#[test]
fn ruby_coordinate_conversion_preserves_unicode_boundaries_and_errors() {
    let dir = tempfile::tempdir().unwrap();
    Importer::open(dir.path()).unwrap();
    let session = HostEngine::open(
        dir.path(),
        &tachibana::contract::HostEngineOptions::default(),
    )
    .unwrap()
    .session()
    .unwrap();
    let cancel = CancellationToken::default();
    for (unit, valid, invalid) in [
        (CoordinateUnit::Utf8Bytes, Span::new(4, 7), Span::new(1, 4)),
        (
            CoordinateUnit::Utf16CodeUnits,
            Span::new(2, 3),
            Span::new(1, 2),
        ),
    ] {
        let mut request = ResolveRequest::new(17, "🍡猫", 0, unit);
        request.ruby = vec![Ruby {
            base: valid,
            reading: "ねこ".into(),
        }];
        session.lookup_cards(&request, &cancel).unwrap();
        for base in [invalid, Span::new(100, 101), Span::new(3, 2)] {
            request.ruby[0].base = base;
            let error = session.lookup_cards(&request, &cancel).unwrap_err();
            assert_eq!(error.code, ContractErrorCode::InvalidSpan);
            assert_eq!(error.request_id, Some(17));
        }
    }
}

#[test]
fn v2_limits_reject_bad_inputs_and_never_evict_an_existing_selection() {
    let dir = tempfile::tempdir().unwrap();
    Importer::open(dir.path()).unwrap();
    let session = HostEngine::open(dir.path(), &Default::default())
        .unwrap()
        .session()
        .unwrap();
    let cancel = Default::default();
    let mut req = ResolveRequest::new(42, "猫", 0, CoordinateUnit::Utf8Bytes);
    req.schema_version = 3;
    let err = session.lookup_cards(&req, &cancel).unwrap_err();
    assert_eq!(err.code, ContractErrorCode::UnsupportedContractVersion);
    assert_eq!(err.request_id, Some(42));
    req.schema_version = 2;
    req.max_words = Some(0);
    assert_eq!(
        session.resolve(&req, &cancel).unwrap_err().code,
        ContractErrorCode::InvalidLimit
    );
    req.max_words = None;
    req.text = "x".repeat(MAX_LOOKUP_TEXT_BYTES as usize + 1);
    assert_eq!(
        session.resolve(&req, &cancel).unwrap_err().code,
        ContractErrorCode::LimitExceeded
    );
    req.text = "猫".into();
    req.ruby.push(Ruby {
        base: Span::new(0, 3),
        reading: "a".repeat(MAX_LOOKUP_RUBY_READING_BYTES as usize + 1),
    });
    assert_eq!(
        session.lookup_cards(&req, &cancel).unwrap_err().code,
        ContractErrorCode::LimitExceeded
    );
    req.ruby.clear();
    let first = session.resolve(&req, &cancel).unwrap();
    assert_eq!(first.decision.outcome, "NoMatch");
    assert!(first.decision.highlight.is_none());
    let mut batch = LoadSelectedRequest::new(9, first.resolution_id.clone(), vec![]);
    batch.schema_version = 1;
    assert_eq!(
        session.load_selected(&batch, &cancel).unwrap_err().code,
        ContractErrorCode::UnsupportedContractVersion
    );
    batch.schema_version = 2;
    for _ in 1..MAX_RESOLUTIONS {
        session.resolve(&req, &cancel).unwrap();
    }
    assert_eq!(
        session.resolve(&req, &cancel).unwrap_err().code,
        ContractErrorCode::ResolutionCapacity
    );
    assert!(
        session
            .lookup_cards(&req, &cancel)
            .unwrap()
            .cards
            .is_empty()
    );
    assert!(
        session
            .load_selected(&batch, &cancel)
            .unwrap()
            .cards
            .is_empty()
    );
    session.release_resolution(&first.resolution_id).unwrap();
    assert_ne!(
        session.resolve(&req, &cancel).unwrap().resolution_id,
        first.resolution_id
    );
    assert_eq!(
        session.load_selected(&batch, &cancel).unwrap_err().code,
        ContractErrorCode::StaleResolution
    );
}
