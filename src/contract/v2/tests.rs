use super::*;
use crate::storage::sqlite::row_probe::on_row;
use crate::{
    Catalog, Engine,
    contract::{CoordinateUnit, HostEngine},
    engine::header_batch::install,
};
use serde_json::json;
use std::{
    sync::{Arc, mpsc},
    time::Duration,
};

fn fixture() -> (tempfile::TempDir, HostSession, ResolveRequest) {
    let dir = tempfile::tempdir().unwrap();
    install(
        &Catalog::open(dir.path()).unwrap(),
        "test",
        json!([["猫", "ねこ", null, "", 0, ["cat"], 1, ""]]),
        json!([]),
        None,
    );
    let session = HostEngine::from(Engine::open(dir.path()).unwrap())
        .session()
        .unwrap();
    (
        dir,
        session,
        ResolveRequest::new(7, "猫", 0, CoordinateUnit::Utf8Bytes),
    )
}
fn batch(s: &HostSession, req: &ResolveRequest) -> LoadSelectedRequest {
    let r = s.resolve(req, &Default::default()).unwrap();
    LoadSelectedRequest::new(8, r.resolution_id, vec![r.words[0].id.clone()])
}

#[test]
fn budget_rejection_is_atomic_and_retryable() {
    let (_dir, mut s, req) = fixture();
    let cancel = Default::default();
    let mut load = batch(&s, &req);
    assert_eq!(s.lock_session().article_reads(), 0);
    let id = load.word_ids[0].clone();
    load.word_ids[0].index = u32::MAX;
    assert_eq!(
        s.load_selected(&load, &cancel).unwrap_err().code,
        Code::InvalidWordId
    );
    load.word_ids = vec![id.clone(); MAX_SELECTED_WORDS as usize + 1];
    assert_eq!(
        s.load_selected(&load, &cancel).unwrap_err().code,
        Code::LimitExceeded
    );
    assert_eq!(s.lock_session().article_reads(), 0);
    load.word_ids = vec![id];
    s.resolutions.response_limit = 1;
    assert_eq!(
        s.resolve(&req, &cancel).unwrap_err().code,
        Code::ResponseTooLarge
    );
    assert_eq!(
        s.lookup_words(&req, &cancel).unwrap_err().code,
        Code::ResponseTooLarge
    );
    assert_eq!(
        s.load_selected(&load, &cancel).unwrap_err().code,
        Code::ResponseTooLarge
    );
    s.resolutions.response_limit = MAX_RESPONSE_BYTES as usize;
    s.resolutions.selection_limit = 1;
    assert_eq!(
        s.resolve(&req, &cancel).unwrap_err().code,
        Code::ResolutionCapacity
    );
    s.resolutions.selection_limit = MAX_SELECTION_BYTES as usize;
    assert_eq!(s.load_selected(&load, &cancel).unwrap().words.len(), 1);
    assert_eq!(s.resolve(&req, &cancel).unwrap().resolution_id.sequence, 2);
}

#[test]
fn response_limit_is_exact_when_the_bound_exceeds_it() {
    let (_dir, mut s, req) = fixture();
    let cancel = Default::default();
    let load = batch(&s, &req);
    let words = s.lookup_words(&req, &cancel).unwrap();
    let loaded = s.load_selected(&load, &cancel).unwrap();

    let exact = serde_json::to_vec(&words).unwrap().len();
    s.resolutions.response_limit = exact;
    assert_eq!(s.lookup_words(&req, &cancel).unwrap(), words);
    s.resolutions.response_limit = exact - 1;
    let error = s.lookup_words(&req, &cancel).unwrap_err();
    assert_eq!(error.code, Code::ResponseTooLarge);

    let exact = serde_json::to_vec(&loaded).unwrap().len();
    s.resolutions.response_limit = exact;
    assert_eq!(s.load_selected(&load, &cancel).unwrap(), loaded);
    s.resolutions.response_limit = exact - 1;
    let error = s.load_selected(&load, &cancel).unwrap_err();
    assert_eq!(error.code, Code::ResponseTooLarge);
}

#[test]
fn release_during_body_read_preserves_only_the_admitted_load() {
    let (_dir, s, req) = fixture();
    let request = batch(&s, &req);
    let (arrived, started) = mpsc::channel();
    let (resume, paused) = mpsc::channel();
    let timeout = Duration::from_secs(10);
    std::thread::scope(|scope| {
        let read = &request;
        let session = &s;
        let job = scope.spawn(move || {
            on_row(false, move || {
                arrived.send(()).unwrap();
                paused.recv_timeout(timeout).unwrap();
            });
            session.load_selected(read, &Default::default())
        });
        started.recv_timeout(timeout).unwrap();
        s.release_resolution(&request.resolution_id).unwrap();
        let denied = s.load_selected(&request, &Default::default());
        resume.send(()).unwrap();
        assert_eq!(denied.unwrap_err().code, Code::StaleResolution);
        assert_eq!(job.join().unwrap().unwrap().words.len(), 1);
    });
}

#[test]
fn token_cancellation_reaches_bodies_and_preserves_selection() {
    let (_dir, s, req) = fixture();
    let request = batch(&s, &req);
    {
        let cancel = CancellationToken::default();
        let signal = cancel.clone();
        on_row(false, move || signal.cancel());
        let err = s.load_selected(&request, &cancel).unwrap_err();
        assert_eq!((err.code, err.request_id), (Code::Cancelled, Some(8)));
        assert_eq!(
            s.load_selected(&request, &Default::default())
                .unwrap()
                .words
                .len(),
            1
        );
    }
    // A new session has no cached articles, so the lookup reads a body.
    let (_dir, s, req) = fixture();
    let cancel = CancellationToken::default();
    let signal = cancel.clone();
    on_row(false, move || signal.cancel());
    assert_eq!(
        s.lookup_words(&req, &cancel).unwrap_err().code,
        Code::Cancelled
    );
    assert!(s.lookup_words(&req, &Default::default()).is_ok());
}

#[test]
fn cancellation_during_auxiliary_header_read_never_publishes_a_handle() {
    #[derive(Debug)]
    struct Polite;
    impl crate::ContextAnalyzer for Polite {
        fn analyze(&self, text: &str) -> Result<Vec<crate::AnalyzedToken>, crate::Error> {
            Ok(vec![
                crate::AnalyzedToken::new(text, Utf8Span::new(text, 0..text.len())?)
                    .with_lemma("ます")
                    .with_pos(
                        ["助動詞", "*", "*", "*", "*", "連用形-一般"]
                            .map(String::from)
                            .to_vec(),
                    ),
            ])
        }
    }
    let dir = tempfile::tempdir().unwrap();
    install(
        &Catalog::open(dir.path()).unwrap(),
        "test",
        json!([["ます", "ます", null, "v5", 0, ["polite"], 1, "aux-v"]]),
        json!([["aux-v", "partOfSpeech", 0, "", 0]]),
        None,
    );
    let s = HostEngine::from(
        Engine::open(dir.path())
            .unwrap()
            .with_context_analyzer(Arc::new(Polite)),
    )
    .session()
    .unwrap();
    let req = ResolveRequest::new(7, "まし", 0, CoordinateUnit::Utf8Bytes);
    let cancel = CancellationToken::default();
    let signal = cancel.clone();
    on_row(true, move || signal.cancel());
    assert_eq!(s.resolve(&req, &cancel).unwrap_err().code, Code::Cancelled);
    assert_eq!(s.lock_session().article_reads(), 0);
    let r = s.resolve(&req, &Default::default()).unwrap();
    assert_eq!(r.resolution_id.sequence, 1);
    assert_eq!(r.words[0].term, "ます");
}
