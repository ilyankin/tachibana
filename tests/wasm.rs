//! The library in WebAssembly: install a Yomitan ZIP from bytes into the memory VFS of sqlite-wasm-rs, tap a word and
//! delete the dictionary, the path a browser host takes with a persistent VFS. Native builds compile this file empty.
//!
//! ```sh
//! CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUNNER=wasm-bindgen-test-runner \
//!     cargo test --target wasm32-unknown-unknown --no-default-features --features import --test wasm
//! ```

#![cfg(all(target_family = "wasm", target_os = "unknown"))]

use serde_json::json;
use sqlite_wasm_rs::vfs::{VfsFilesManager, memvfs::MemVfsUtil};
use std::{
    cell::RefCell,
    io::{self, Cursor, Write},
    rc::Rc,
    sync::Arc,
};
use tachibana::contract::{
    CONTRACT_SCHEMA_VERSION, CardsResponse, ContractErrorCode, CoordinateUnit, HostEngine,
    HostEngineOptions, HostInstaller, ImportJob, LoadSelectedRequest, ResolveRequest,
};
use tachibana::{CancellationToken, Engine, FileStore, HostStore};
use wasm_bindgen_test::wasm_bindgen_test;
use zip::{ZipWriter, write::SimpleFileOptions};

/// The memory VFS, the default VFS of sqlite-wasm-rs; its files are named by `name` itself.
#[derive(Debug)]
struct MemoryStore(Rc<RefCell<usize>>);

#[allow(
    clippy::arc_with_non_send_sync,
    reason = "HostStore uses Arc on every target; the single-threaded wasm host must accept Rc state"
)]
fn memory_store(calls: Rc<RefCell<usize>>) -> HostStore {
    HostStore::new(Arc::new(MemoryStore(calls)))
}

/// The memory VFS, or `None` before SQLite has started and installed it (then it holds no files).
fn vfs() -> Option<MemVfsUtil> {
    // SAFETY: wasm32-unknown-unknown runs the test on one thread, the thread on which SQLite installs the memory VFS.
    unsafe { MemVfsUtil::get() }.ok()
}

/// The names of the files in the memory VFS.
fn files() -> Vec<String> {
    vfs().map_or_else(Vec::new, |vfs| {
        let Ok(names) = vfs.names();
        names
    })
}

/// Whether the memory VFS holds the file `name`.
fn has_file(name: &str) -> bool {
    vfs().is_some_and(|vfs| {
        let Ok(found) = vfs.contains(name);
        found
    })
}

/// Removes the file `name` from the memory VFS.
fn remove_file(name: &str) {
    if let Some(vfs) = vfs() {
        let Ok(_) = vfs.remove(name);
    }
}

/// Removes every file of the memory VFS, so a test starts from an empty store.
fn clear_files() {
    if let Some(vfs) = vfs() {
        let Ok(()) = vfs.clear();
    }
}

impl FileStore for MemoryStore {
    fn path(&self, name: &str) -> String {
        *self.0.borrow_mut() += 1;
        name.to_owned()
    }
    fn exists(&self, name: &str) -> io::Result<bool> {
        Ok(has_file(name))
    }
    fn remove(&self, name: &str) -> io::Result<()> {
        remove_file(name);
        Ok(())
    }
    fn list(&self) -> io::Result<Vec<String>> {
        Ok(files())
    }
}

fn zip() -> Vec<u8> {
    zip_titled("wasm")
}

/// The archive of [`zip`] under another title: the installer refuses a second dictionary with an installed title.
fn zip_titled(title: &str) -> Vec<u8> {
    let rows = json!([
        ["食べる", "たべる", null, "v1", 0, ["есть"], 1, ""],
        ["白熊", "しろくま", null, "", 0, ["белый медведь"], 2, ""]
    ]);
    zip_rows_titled(rows, title)
}

fn zip_rows(rows: serde_json::Value) -> Vec<u8> {
    zip_rows_titled(rows, "wasm")
}

fn zip_rows_titled(rows: serde_json::Value, title: &str) -> Vec<u8> {
    let mut archive = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default();
    archive.start_file("index.json", options).unwrap();
    archive
        .write_all(
            &serde_json::to_vec(&json!({"title": title, "revision": "1", "format": 3})).unwrap(),
        )
        .unwrap();
    archive.start_file("term_bank_1.json", options).unwrap();
    archive
        .write_all(&serde_json::to_vec(&rows).unwrap())
        .unwrap();
    archive.finish().unwrap().into_inner()
}

fn training_meaning(index: usize) -> String {
    (0..16)
        .map(|part| {
            format!("語{index}の定義{part}。日本語の用例と意味を保存し、圧縮後も正確に読み戻す。")
        })
        .collect()
}

#[wasm_bindgen_test]
fn a_rust_trained_dictionary_compresses_and_reads_articles_in_webassembly() {
    clear_files();
    let rows: Vec<_> = (0..256)
        .map(|index| {
            json!([
                format!("語{index}"),
                "ご",
                null,
                "",
                0,
                [training_meaning(index)],
                index,
                ""
            ])
        })
        .collect();
    let store = memory_store(Rc::default());
    let installer = HostInstaller::open_store(store.clone()).unwrap();
    let installed = installer
        .import(
            Cursor::new(zip_rows(json!(rows))),
            &tachibana::contract::ImportRequest::default(),
            &ImportJob::new(),
            |_| {},
        )
        .unwrap();
    assert_eq!(installed.entry_count, 256);

    let connection = rusqlite::Connection::open(format!(
        "snapshots/{}/dictionary.sqlite3",
        installed.snapshot_id
    ))
    .unwrap();
    let dictionary: Vec<u8> = connection
        .query_row("SELECT dict FROM codec", [], |row| row.get(0))
        .unwrap();
    assert!(
        !dictionary.is_empty(),
        "training must not silently fall back to an empty dictionary"
    );
    structured_zstd::decoding::DictionaryHandle::decode_dict(&dictionary).unwrap();
    drop(connection);

    let session = Engine::open_store(store).unwrap().session().unwrap();
    for index in 0..256 {
        let hits = session
            .lookup_headword(&format!("語{index}"), 1)
            .unwrap()
            .hits;
        assert_eq!(hits.len(), 1);
        let entry = session.load_article(&hits[0].entry).unwrap();
        assert_eq!(entry.glossary_text().unwrap(), [training_meaning(index)]);
    }
}

#[wasm_bindgen_test]
fn a_dictionary_is_installed_tapped_and_deleted_in_webassembly() {
    clear_files();
    let calls = Rc::new(RefCell::new(0));
    let store = memory_store(calls.clone());
    let installer = HostInstaller::open_store(store.clone()).unwrap();
    let installed = installer
        .import(
            Cursor::new(zip()),
            &tachibana::contract::ImportRequest::default(),
            &ImportJob::new(),
            |_| {},
        )
        .unwrap();
    assert_eq!(installed.entry_count, 2);
    assert!(installed.size_bytes > 0);

    let engine = HostEngine::open_store(store.clone(), &HostEngineOptions::default()).unwrap();
    let session = engine.session().unwrap();
    let cancel = CancellationToken::default();
    let text = "パンを食べました";
    let response = session
        .resolve(
            &ResolveRequest::new(
                1,
                text,
                text.find('食').unwrap() as u32,
                CoordinateUnit::Utf8Bytes,
            ),
            &cancel,
        )
        .unwrap();
    assert_eq!(response.schema_version, CONTRACT_SCHEMA_VERSION);
    assert_eq!(response.words[0].word.term, "食べる");
    let highlight = response.decision.highlight.unwrap().utf8;
    assert_eq!(
        &text[highlight.start as usize..highlight.end as usize],
        "食べました"
    );
    session.release_resolution(&response.resolution_id).unwrap();

    installer.delete(&installed.dictionary_id).unwrap();
    assert_eq!(files().len(), 2, "the open session keeps the snapshot");
    drop(session);
    assert_eq!(files(), ["catalog.sqlite3"]);
    assert!(*calls.borrow() > 0);
}

#[cfg(feature = "typescript")]
#[wasm_bindgen_test]
fn typescript_reader_cards_preserve_64_bit_integers() {
    use tachibana::contract::{
        Article, EntryRef, Frequency, LoadedCardsResponse, ResolutionId, ResolveResponse,
        SourceLocation, Tag,
    };
    use tsify::Tsify;

    clear_files();
    let fixture: serde_json::Value =
        serde_json::from_str(include_str!("fixtures/contract-v2.json")).unwrap();
    let tap: ResolveRequest = serde_json::from_value(fixture["tap"].clone()).unwrap();
    assert_eq!(tap.request_id, u64::MAX);
    assert_eq!(tap.text, "🍡生");
    assert_eq!(tap.position, 2);
    assert_eq!(tap.unit, CoordinateUnit::Utf16CodeUnits);

    let store = memory_store(Rc::new(RefCell::new(0)));
    let installer = HostInstaller::open_store(store.clone()).unwrap();
    installer
        .import(
            Cursor::new(zip_rows(json!([
                ["生", "せい", null, "", 10, ["life"], i64::MIN, ""],
                ["生", "しょう", null, "", 5, ["birth"], 2, ""],
                ["生", "なま", null, "", 1, ["raw"], 3, ""]
            ]))),
            &tachibana::contract::ImportRequest::default(),
            &ImportJob::new(),
            |_| {},
        )
        .unwrap();
    let engine = HostEngine::open_store(store, &HostEngineOptions::default()).unwrap();
    let session = engine.session().unwrap();
    let cancel = CancellationToken::default();

    let req = ResolveRequest::from_js(tap.into_js().expect("encode u64::MAX")).unwrap();
    let resolved = session.resolve(&req, &cancel).unwrap();
    let decoded_resolved =
        ResolveResponse::from_js(resolved.clone().into_js().expect("encode resolve")).unwrap();
    assert_eq!(decoded_resolved, resolved);
    assert_eq!(decoded_resolved.schema_version, CONTRACT_SCHEMA_VERSION);
    assert_eq!(decoded_resolved.request_id, u64::MAX);
    assert_eq!(decoded_resolved.decision.resolved_position.utf8, 4);
    assert_eq!(decoded_resolved.decision.resolved_position.utf16, 2);
    assert_eq!(decoded_resolved.words.len(), 3);

    // Duplicate/reordered subset [2, 0, 0] collapses to selection order [0, 2].
    let load = LoadSelectedRequest::new(
        u64::MAX,
        resolved.resolution_id.clone(),
        vec![
            resolved.words[2].id.clone(),
            resolved.words[0].id.clone(),
            resolved.words[0].id.clone(),
        ],
    );
    let load = LoadSelectedRequest::from_js(load.into_js().unwrap()).unwrap();
    let subset = session.load_selected(&load, &cancel).unwrap();
    let decoded_subset = LoadedCardsResponse::from_js(subset.clone().into_js().unwrap()).unwrap();
    assert_eq!(decoded_subset, subset);
    assert_eq!(decoded_subset.cards.len(), 2);
    assert_eq!(decoded_subset.cards[0].id, resolved.words[0].id);
    assert_eq!(decoded_subset.cards[1].id, resolved.words[2].id);

    // Empty subset succeeds and preserves the original highlight.
    let empty_load = LoadSelectedRequest::new(9, resolved.resolution_id.clone(), vec![]);
    let empty_subset = session.load_selected(&empty_load, &cancel).unwrap();
    assert!(empty_subset.cards.is_empty());
    assert_eq!(empty_subset.decision.highlight, resolved.decision.highlight);

    // Eager lookup_cards matches full selection and preserves i64::MIN and u64::MAX.
    let eager = session.lookup_cards(&req, &cancel).unwrap();
    let decoded = CardsResponse::from_js(eager.clone().into_js().unwrap()).unwrap();
    assert_eq!(decoded, eager);
    assert_eq!(decoded.request_id, u64::MAX);
    assert_eq!(decoded.cards[0], subset.cards[0].card);
    assert_eq!(decoded.cards[2], subset.cards[1].card);
    let article = &decoded.cards[0].sections[0].articles[0];
    assert_eq!(article.sequence, i64::MIN);
    assert_eq!(article.source.bank, 1);

    // Idempotent release invalidates subsequent loads; unsupported schema versions fail.
    session.release_resolution(&resolved.resolution_id).unwrap();
    session.release_resolution(&resolved.resolution_id).unwrap();
    assert_eq!(
        session.load_selected(&load, &cancel).unwrap_err().code,
        ContractErrorCode::StaleResolution
    );
    let mut bad_version = req.clone();
    bad_version.schema_version = 1;
    assert_eq!(
        session.resolve(&bad_version, &cancel).unwrap_err().code,
        ContractErrorCode::UnsupportedContractVersion
    );

    assert!(ResolutionId::DECL.contains("sequence: bigint"));
    assert!(CardsResponse::DECL.contains("request_id: bigint"));
    assert!(ResolveResponse::DECL.contains("request_id: bigint"));
    assert!(LoadedCardsResponse::DECL.contains("request_id: bigint"));
    assert!(EntryRef::DECL.contains("entry_id: bigint"));
    assert!(SourceLocation::DECL.contains("bank: bigint"));
    assert!(Article::DECL.contains("sequence: bigint"));
    assert!(Article::DECL.contains("score_f64: number"));
    assert!(Frequency::DECL.contains("value: bigint | undefined"));
    assert!(Tag::DECL.contains("order: bigint"));
}

#[wasm_bindgen_test]
fn repeated_store_updates_keep_live_sessions_and_collect_unused_snapshots() {
    clear_files();
    let calls = Rc::new(RefCell::new(0));
    let store = memory_store(calls.clone());
    let installer = HostInstaller::open_store(store.clone()).unwrap();
    let mut dictionaries: Vec<_> = (0..4)
        .map(|copy| {
            installer
                .import(
                    Cursor::new(zip_titled(&format!("wasm {copy}"))),
                    &tachibana::contract::ImportRequest::default(),
                    &ImportJob::new(),
                    |_| {},
                )
                .unwrap()
                .dictionary_id
        })
        .collect();
    let engine = HostEngine::open_store(store, &HostEngineOptions::default()).unwrap();
    let held = engine.session().unwrap();
    let text = "😀パンを食べました";
    let offset = text.find('食').unwrap();
    let mut pooled_pages = 0;
    for round in 0..80 {
        if round == 32 {
            pooled_pages = core::arch::wasm32::memory_size(0);
        }
        let unit = if round % 2 == 0 {
            CoordinateUnit::Utf8Bytes
        } else {
            CoordinateUnit::Utf16CodeUnits
        };
        let position = if unit == CoordinateUnit::Utf8Bytes {
            offset
        } else {
            text[..offset].encode_utf16().count()
        } as u32;
        let request = ResolveRequest::new(round, text, position, unit);
        let cancel = CancellationToken::default();
        for session in [&held, &engine.session().unwrap()] {
            let result = session.lookup_cards(&request, &cancel).unwrap();
            assert_eq!(result.cards[0].word.term, "食べる");
            assert_eq!(result.cards[0].sections.len(), 4);
            assert!(
                result.cards[0]
                    .sections
                    .iter()
                    .all(|section| !section.articles.is_empty())
            );
        }
        let index = round as usize % dictionaries.len();
        installer.delete(&dictionaries[index]).unwrap();
        dictionaries[index] = installer
            .import(
                Cursor::new(zip_titled(&format!("wasm {index}"))),
                &tachibana::contract::ImportRequest::default(),
                &ImportJob::new(),
                |_| {},
            )
            .unwrap()
            .dictionary_id;
        assert!(
            files().len() <= 9,
            "only the original and active snapshots may stay pinned"
        );
    }
    for id in dictionaries {
        installer.delete(&id).unwrap();
    }
    assert_eq!(
        files().len(),
        5,
        "the original session still pins four snapshots"
    );
    drop(held);
    installer.collect_garbage().unwrap();
    assert_eq!(files(), ["catalog.sqlite3"]);
    assert!(*calls.borrow() > 0);
    let final_pages = core::arch::wasm32::memory_size(0);
    assert!(
        final_pages <= pooled_pages + 4,
        "WASM heap memory must stabilize and not grow across repeated updates and queries \
         (round 32: {pooled_pages} pages, final: {final_pages} pages)"
    );
}

#[wasm_bindgen_test]
fn wasm_checks_integrity_limits_and_preserves_snapshots_without_a_catalog() {
    use tachibana::contract::{ContractErrorCode, MAX_LOOKUP_RUBY_COUNT, Ruby, Span};
    clear_files();
    let store = memory_store(Rc::default());
    let installer = HostInstaller::open_store(store.clone()).unwrap();
    let installed = installer
        .import(
            Cursor::new(zip()),
            &tachibana::contract::ImportRequest::default(),
            &ImportJob::new(),
            |_| {},
        )
        .unwrap();
    let engine = HostEngine::open_store(store.clone(), &HostEngineOptions::default()).unwrap();
    assert_eq!(engine.verify_integrity().unwrap(), 1);
    let session = engine.session().unwrap();
    let cancel = CancellationToken::default();
    let mut request = ResolveRequest::new(99, "🍡食べる", 2, CoordinateUnit::Utf16CodeUnits);
    request.ruby = vec![Ruby {
        base: Span::new(2, 5),
        reading: "たべる".into(),
    }];
    let resolved = session.resolve(&request, &cancel).unwrap();
    assert_eq!(resolved.words[0].word.term, "食べる");
    session.release_resolution(&resolved.resolution_id).unwrap();
    let mut large = request.clone();
    large.ruby = vec![
        Ruby {
            base: Span::new(0, 0),
            reading: String::new()
        };
        MAX_LOOKUP_RUBY_COUNT as usize + 1
    ];
    let error = session.resolve(&large, &cancel).unwrap_err();
    assert_eq!(error.code, ContractErrorCode::LimitExceeded);
    assert_eq!(error.request_id, Some(99));
    drop(session);
    drop(engine);
    let name = format!("snapshots/{}/dictionary.sqlite3", installed.snapshot_id);
    let connection = rusqlite::Connection::open(&name).unwrap();
    connection
        .execute("UPDATE codec SET filter=x''", [])
        .unwrap();
    drop(connection);
    let engine = HostEngine::open_store(store.clone(), &HostEngineOptions::default()).unwrap();
    assert_eq!(
        engine.session().unwrap_err().code,
        ContractErrorCode::CorruptData
    );
    drop(engine);
    drop(installer);
    remove_file("catalog.sqlite3");
    for _ in 0..2 {
        assert_eq!(
            HostInstaller::open_store(store.clone()).err().unwrap().code,
            ContractErrorCode::CorruptData
        );
        assert!(has_file(&name));
        assert!(!has_file("catalog.sqlite3"));
    }
}
