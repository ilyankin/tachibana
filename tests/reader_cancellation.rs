//! A v2 reader call carries one cancellation token across analysis, selection, and card loading.

use crate::common;
use serde_json::json;
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};
use tachibana::{
    AnalyzedToken, CancellationToken, ContextAnalyzer, Engine, Error, ImportOptions, Importer,
    Utf8Span,
    contract::{ContractErrorCode, CoordinateUnit, HostEngine, ResolveRequest},
};

const REQUEST_ID: u64 = 5;

/// Cancels the shared token during analysis, proving later selection and article-loading steps stop immediately.
#[derive(Debug)]
struct CancellingAnalyzer {
    token: CancellationToken,
    calls: AtomicUsize,
}

impl ContextAnalyzer for CancellingAnalyzer {
    fn analyze(&self, text: &str) -> Result<Vec<AnalyzedToken>, Error> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.token.cancel();
        Ok(vec![
            AnalyzedToken::new(text.to_owned(), Utf8Span::new(text, 0..text.len())?)
                .with_lemma("猫".to_owned())
                .with_pos(vec!["名詞".to_owned()]),
        ])
    }
}

#[test]
fn cancel_reaches_a_reader_call_during_its_late_steps() {
    let directory = tempfile::tempdir().unwrap();
    let archive = directory.path().join("cancel.zip");
    common::write_zip(
        &archive,
        common::index("cancel"),
        &[(
            "term_bank_1.json",
            serde_json::to_vec(&json!([["猫", "ねこ", "", "", 0, ["cat"], 1, ""]])).unwrap(),
        )],
    );
    let root = directory.path().join("store");
    Importer::open(&root)
        .unwrap()
        .import_file(archive, &ImportOptions::default())
        .unwrap();
    let token = CancellationToken::default();
    let analyzer = Arc::new(CancellingAnalyzer {
        token: token.clone(),
        calls: AtomicUsize::new(0),
    });
    let engine = Engine::open(&root)
        .unwrap()
        .with_context_analyzer(analyzer.clone());
    let session = HostEngine::from(engine).session().unwrap();

    let request = ResolveRequest::new(REQUEST_ID, "猫が", 0, CoordinateUnit::Utf8Bytes);
    let error = session.lookup_cards(&request, &token).unwrap_err();
    assert_eq!(analyzer.calls.load(Ordering::SeqCst), 1);
    assert_eq!(error.code, ContractErrorCode::Cancelled);
    assert_eq!(error.request_id, Some(REQUEST_ID));
}

#[test]
fn v2_cancellation_follows_only_explicit_tokens_even_with_duplicate_ids() {
    let dir = tempfile::tempdir().unwrap();
    Importer::open(dir.path()).unwrap();
    let host = HostEngine::from(Engine::open(dir.path()).unwrap());
    let a = host.session().unwrap();
    let b = host.session().unwrap();
    let req = ResolveRequest::new(5, "猫", 0, CoordinateUnit::Utf8Bytes);
    let token = CancellationToken::default();
    let shared = token.clone();
    let other = CancellationToken::default();
    a.lookup_cards(&req, &token).unwrap();
    token.cancel();
    for session in [&a, &b] {
        let error = session.resolve(&req, &shared).unwrap_err();
        assert_eq!(
            (error.code, error.request_id),
            (ContractErrorCode::Cancelled, Some(5))
        );
        assert_eq!(session.lookup_cards(&req, &other).unwrap().request_id, 5);
    }
    assert!(!host.cancel(5));
    assert!(b.lookup_cards(&req, &other).is_ok());
}
