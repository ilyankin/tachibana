//! Integration tests for the `tachibana-ffi` Megazord host bridge.
#![forbid(unsafe_code)]

use std::{
    io::{Cursor, Write},
    sync::Arc,
};
use tachibana::contract::{
    AnalyzeTextRequest, CONTRACT_SCHEMA_VERSION, ContractErrorCode, CoordinateUnit,
    HostEngineOptions, ImportPhase, ImportRequest, LoadSelectedRequest, MetadataRequest,
    ResolveRequest, ResourceRequest, TagsRequest,
};
use tachibana_ffi::{
    FfiCancellation, FfiCatalog, FfiEngine, FfiError, FfiImportJob, FfiSudachi,
    contract_schema_version, sudachi_compiled_in,
};
use tempfile::TempDir;
use zip::{ZipWriter, write::SimpleFileOptions};

fn build_test_yomitan_zip(title: &str, revision: &str) -> Vec<u8> {
    let mut buffer = Cursor::new(Vec::new());
    {
        let mut zip = ZipWriter::new(&mut buffer);
        let options = SimpleFileOptions::default();

        zip.start_file("index.json", options).unwrap();
        write!(
            zip,
            r#"{{"title":"{title}","format":3,"revision":"{revision}","sequenced":true}}"#
        )
        .unwrap();

        zip.start_file("tag_bank_1.json", options).unwrap();
        zip.write_all(br#"[["v1","partOfSpeech",1,"Ichidan verb",0]]"#)
            .unwrap();

        zip.start_file("term_bank_1.json", options).unwrap();
        zip.write_all(
            r#"[
                ["食べる","たべる","v1","v1",10,["to eat"],1,""],
                ["猫","ねこ","n","",5,["cat"],2,""]
            ]"#
            .as_bytes(),
        )
        .unwrap();

        zip.start_file("styles.css", options).unwrap();
        zip.write_all(b".entry { color: black; }").unwrap();

        zip.finish().unwrap();
    }
    buffer.into_inner()
}

#[test]
fn metadata_helpers_match_contract() {
    assert_eq!(contract_schema_version(), CONTRACT_SCHEMA_VERSION);
    assert_eq!(sudachi_compiled_in(), cfg!(feature = "sudachi"));
}

#[test]
fn catalog_lifecycle_and_conflict_propagation() {
    let dir = TempDir::new().unwrap();
    let root = dir.path().to_str().unwrap().to_string();

    let catalog = FfiCatalog::open(root.clone()).unwrap();
    assert!(catalog.list().unwrap().is_empty());

    let archive = build_test_yomitan_zip("DemoDict", "rev-1");
    let archive_path = dir.path().join("demo.zip");
    std::fs::write(&archive_path, &archive).unwrap();

    let job = Arc::new(FfiImportJob::new());
    assert_eq!(job.progress().phase, ImportPhase::Idle);

    let installed = catalog
        .import_file(
            archive_path.to_str().unwrap().to_string(),
            ImportRequest::new(),
            Arc::clone(&job),
        )
        .unwrap();
    assert_eq!(job.progress().phase, ImportPhase::Done);
    assert_eq!(installed.title, "DemoDict");
    assert_eq!(installed.entry_count, 2);
    assert!(installed.enabled);

    // Re-importing the same title without `replace` surfaces a typed InstallConflict.
    let err = catalog
        .import_bytes(
            build_test_yomitan_zip("DemoDict", "rev-2"),
            ImportRequest::new(),
            Arc::new(FfiImportJob::new()),
        )
        .unwrap_err();
    match err {
        FfiError::Host {
            code,
            conflict: Some(conflict),
            ..
        } => {
            assert_eq!(code, ContractErrorCode::AlreadyInstalled);
            assert_eq!(conflict.dictionary_id, installed.dictionary_id);
            assert_eq!(conflict.revision, "rev-1");
            assert_eq!(conflict.archive_revision, "rev-2");
        }
        other => panic!("expected AlreadyInstalled with conflict, got {other:?}"),
    }

    // Replacing succeeds and preserves dictionary ID.
    let replaced = catalog
        .import_bytes(
            build_test_yomitan_zip("DemoDict", "rev-2"),
            ImportRequest::replacing(installed.dictionary_id.clone()),
            Arc::new(FfiImportJob::new()),
        )
        .unwrap();
    assert_eq!(replaced.dictionary_id, installed.dictionary_id);
    assert_eq!(replaced.revision, "rev-2");

    catalog
        .rename(installed.dictionary_id.clone(), Some("My Dict".to_string()))
        .unwrap();
    catalog
        .set_enabled(installed.dictionary_id.clone(), false)
        .unwrap();
    catalog
        .set_order(vec![installed.dictionary_id.clone()])
        .unwrap();

    let listed = catalog.list().unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].custom_title.as_deref(), Some("My Dict"));
    assert!(!listed[0].enabled);

    catalog.collect_garbage().unwrap();
    catalog.delete(installed.dictionary_id).unwrap();
    assert!(catalog.list().unwrap().is_empty());
}

#[test]
fn reader_v2_lazy_and_eager_with_resources_and_cancellation() {
    let dir = TempDir::new().unwrap();
    let root = dir.path().to_str().unwrap().to_string();

    let catalog = FfiCatalog::open(root.clone()).unwrap();
    let installed = catalog
        .import_bytes(
            build_test_yomitan_zip("ReaderDict", "1"),
            ImportRequest::new(),
            Arc::new(FfiImportJob::new()),
        )
        .unwrap();

    let engine = FfiEngine::open(root, HostEngineOptions::default()).unwrap();
    assert!(engine.verify_integrity().unwrap() >= 1);

    let session = engine.session().unwrap();
    assert!(!session.has_context_analyzer());
    assert!(!session.has_frequency_dictionary());
    assert_eq!(session.dictionaries().len(), 1);

    let tap = ResolveRequest::new(42, "昨日、食べました。", 3, CoordinateUnit::Utf16CodeUnits);

    let cancel = Arc::new(FfiCancellation::new());
    let resolved = session.resolve(tap.clone(), Arc::clone(&cancel)).unwrap();
    assert_eq!(resolved.request_id, 42);
    assert!(!resolved.words.is_empty());
    assert_eq!(resolved.words[0].term, "食べる");

    let word_ids = vec![resolved.words[0].id.clone()];
    let load_req = LoadSelectedRequest::new(43, resolved.resolution_id.clone(), word_ids);
    let loaded = session
        .load_selected(load_req.clone(), Arc::clone(&cancel))
        .unwrap();
    assert_eq!(loaded.words.len(), 1);
    assert_eq!(loaded.words[0].details.term, "食べる");

    let eager = session
        .lookup_words(tap.clone(), Arc::clone(&cancel))
        .unwrap();
    assert_eq!(eager.words[0], loaded.words[0].details);

    session
        .release_resolution(resolved.resolution_id.clone())
        .unwrap();
    // Idempotent release on owner succeeds.
    session.release_resolution(resolved.resolution_id).unwrap();

    // Subsequent load_selected returns StaleResolution.
    let stale_err = session
        .load_selected(load_req, Arc::clone(&cancel))
        .unwrap_err();
    assert!(matches!(
        stale_err,
        FfiError::Host {
            code: ContractErrorCode::StaleResolution,
            request_id: Some(43),
            ..
        }
    ));

    // Pre-cancelled token aborts before touching SQLite.
    cancel.cancel();
    assert!(cancel.is_cancelled());
    let cancelled_err = session.resolve(tap, cancel).unwrap_err();
    assert!(matches!(
        cancelled_err,
        FfiError::Host {
            code: ContractErrorCode::Cancelled,
            request_id: Some(42),
            ..
        }
    ));

    // Metadata, tags, resource bytes, and analyze_text without Sudachi.
    let meta = session
        .metadata(MetadataRequest::new(50, installed.snapshot_id.clone()))
        .unwrap();
    assert_eq!(meta.metadata.title, "ReaderDict");

    let tags = session
        .tags(TagsRequest::new(51, installed.snapshot_id.clone()))
        .unwrap();
    assert_eq!(tags.tags.len(), 1);
    assert_eq!(tags.tags[0].name, "v1");

    let css = session
        .load_resource(ResourceRequest::new(
            52,
            installed.snapshot_id,
            "styles.css",
        ))
        .unwrap();
    assert_eq!(
        css.bytes.as_deref(),
        Some(b".entry { color: black; }".as_slice())
    );

    let analysis = session
        .analyze_text(AnalyzeTextRequest::new(53, "猫"))
        .unwrap();
    assert!(analysis.tokens.is_empty());
}

#[test]
fn sudachi_missing_file_returns_typed_error() {
    let err = FfiSudachi::open("/nonexistent/tachibana/system.dic".to_string())
        .err()
        .expect("missing system.dic must fail");
    if cfg!(feature = "sudachi") {
        assert!(matches!(
            err,
            FfiError::Host {
                code: ContractErrorCode::ContextAnalysis,
                ..
            }
        ));
    } else {
        assert!(matches!(err, FfiError::SudachiUnavailable { .. }));
    }
}
