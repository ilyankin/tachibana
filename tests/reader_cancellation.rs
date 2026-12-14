//! A reader call registers its request id once, for all of its steps, so `cancel` finds the call whichever step runs.

use crate::common;
use serde_json::json;
use std::sync::{
    Arc, OnceLock,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};
use tachibana::{
    AnalyzedToken, ContextAnalyzer, Engine, Error, ImportOptions, Importer, Utf8Span,
    contract::{
        ContractErrorCode, CoordinateUnit, HostEngine, HostSession, ReaderLookupOptions,
        ReaderLookupRequest,
    },
};

const REQUEST_ID: u64 = 5;

/// One token over the whole text. From its second analysis it cancels the request that is being served and records
/// what `cancel` answered.
#[derive(Debug)]
struct CancellingAnalyzer {
    session: Arc<OnceLock<Arc<HostSession>>>,
    calls: AtomicUsize,
    cancel_found_the_call: AtomicBool,
}

impl ContextAnalyzer for CancellingAnalyzer {
    fn analyze(&self, text: &str) -> Result<Vec<AnalyzedToken>, Error> {
        if self.calls.fetch_add(1, Ordering::SeqCst) == 1 {
            let found = self.session.get().unwrap().cancel(REQUEST_ID);
            self.cancel_found_the_call.store(found, Ordering::SeqCst);
        }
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
    let handle = Arc::new(OnceLock::new());
    let analyzer = Arc::new(CancellingAnalyzer {
        session: Arc::clone(&handle),
        calls: AtomicUsize::new(0),
        cancel_found_the_call: AtomicBool::new(false),
    });
    let engine = Engine::open(&root)
        .unwrap()
        .with_context_analyzer(analyzer.clone());
    let session = Arc::new(HostEngine::from(engine).session().unwrap());
    handle.set(Arc::clone(&session)).unwrap();

    // The token 猫が is longer than the only entry, so no card spans it. The reader asks for the nested units of the
    // token (a second analysis, after the search) and then for the cards of its lemma 猫, a later step of the call.
    let request =
        ReaderLookupRequest::new(REQUEST_ID, "猫が".to_owned(), 0, CoordinateUnit::Utf8Bytes);
    let config = {
        let mut config = ReaderLookupOptions::default();
        config.nested_units = Some(false);
        config
    };
    let error = session
        .lookup_reader_cards(&request.clone().with_options(config.clone()))
        .unwrap_err();
    assert_eq!(analyzer.calls.load(Ordering::SeqCst), 2);
    assert!(
        analyzer.cancel_found_the_call.load(Ordering::SeqCst),
        "cancel answered that no request was running"
    );
    assert_eq!(error.code, ContractErrorCode::Cancelled);
    assert_eq!(error.request_id, Some(REQUEST_ID));
}

#[test]
fn v2_cancellation_follows_only_explicit_tokens_even_with_duplicate_ids() {
    use tachibana::{CancellationToken, contract::ResolveRequest};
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
