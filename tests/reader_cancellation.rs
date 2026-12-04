//! A reader call registers its request id once, for all of its steps, so `cancel` finds the call whichever step runs.

use crate::common;
use jp_dictionary::{
    AnalyzedToken, ContextAnalyzer, Engine, Error, ImportOptions, Importer, Utf8Span,
    contract::{
        ContractErrorCode, CoordinateUnit, HostEngine, HostSession, ReaderLookupConfig,
        ReaderLookupRequest,
    },
};
use serde_json::json;
use std::sync::{
    Arc, OnceLock,
    atomic::{AtomicBool, AtomicUsize, Ordering},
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
        Ok(vec![AnalyzedToken::new(
            text.to_owned(),
            "猫".to_owned(),
            text.to_owned(),
            vec!["名詞".to_owned()],
            Utf8Span::new(text, 0..text.len())?,
            false,
        )])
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
    Importer::new(&root)
        .unwrap()
        .import_yomitan(archive, &ImportOptions::default())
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
    let session = Arc::new(HostEngine::from_engine(engine).session().unwrap());
    handle.set(Arc::clone(&session)).unwrap();

    // The token 猫が is longer than the only entry, so no card spans it. The reader asks for the nested units of the
    // token (a second analysis, after the search) and then for the cards of its lemma 猫, a later step of the call.
    let request = ReaderLookupRequest {
        request_id: REQUEST_ID,
        text: "猫が".to_owned(),
        position: 0,
        unit: CoordinateUnit::Utf8Bytes,
        ruby: Vec::new(),
    };
    let config = {
        let mut config = ReaderLookupConfig::default();
        config.nested_units = Some(false);
        config
    };
    let error = session
        .lookup_reader_cards_with(&request, &config)
        .unwrap_err();
    assert_eq!(analyzer.calls.load(Ordering::SeqCst), 2);
    assert!(
        analyzer.cancel_found_the_call.load(Ordering::SeqCst),
        "cancel answered that no request was running"
    );
    assert_eq!(error.code, ContractErrorCode::Cancelled);
    assert_eq!(error.request_id, Some(REQUEST_ID));
}
