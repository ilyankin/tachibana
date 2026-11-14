//! The library in WebAssembly: install a Yomitan ZIP from bytes into the memory VFS of sqlite-wasm-rs, tap a word and
//! delete the dictionary, the path a browser host takes with a persistent VFS. Native builds compile this file empty.
//!
//! ```sh
//! CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUNNER=wasm-bindgen-test-runner \
//!     cargo test --target wasm32-unknown-unknown --no-default-features --features import --test wasm
//! ```

#![cfg(all(target_family = "wasm", target_os = "unknown"))]

use jp_dictionary::contract::{
    CoordinateUnit, HostEngine, HostEngineConfig, HostInstaller, ImportJob, ReaderLookupRequest,
};
use jp_dictionary::{Engine, FileStore, HostStore};
use serde_json::json;
use sqlite_wasm_rs::{MemVfsUtil, WasmOsCallback};
use std::{
    cell::RefCell,
    io::{self, Cursor, Write},
    rc::Rc,
    sync::Arc,
};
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

fn vfs() -> MemVfsUtil<WasmOsCallback> {
    MemVfsUtil::new()
}

impl FileStore for MemoryStore {
    fn path(&self, name: &str) -> String {
        *self.0.borrow_mut() += 1;
        name.to_owned()
    }
    fn exists(&self, name: &str) -> io::Result<bool> {
        Ok(vfs().exists(name))
    }
    fn remove(&self, name: &str) -> io::Result<()> {
        vfs().delete_db(name);
        Ok(())
    }
    fn list(&self) -> io::Result<Vec<String>> {
        Ok(vfs().list())
    }
}

fn zip() -> Vec<u8> {
    let rows = json!([
        ["食べる", "たべる", null, "v1", 0, ["есть"], 1, ""],
        ["白熊", "しろくま", null, "", 0, ["белый медведь"], 2, ""]
    ]);
    zip_rows(rows)
}

fn zip_rows(rows: serde_json::Value) -> Vec<u8> {
    let mut archive = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default();
    archive.start_file("index.json", options).unwrap();
    archive
        .write_all(
            &serde_json::to_vec(&json!({"title": "wasm", "revision": "1", "format": 3})).unwrap(),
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
    vfs().clear_all();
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
        .import_reader(Cursor::new(zip_rows(json!(rows))), &ImportJob::new())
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

    let mut session = Engine::open_store(store).unwrap().session().unwrap();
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
    vfs().clear_all();
    let calls = Rc::new(RefCell::new(0));
    let store = memory_store(calls.clone());
    let installer = HostInstaller::open_store(store.clone()).unwrap();
    let installed = installer
        .import_reader(Cursor::new(zip()), &ImportJob::new())
        .unwrap();
    assert_eq!(installed.entry_count, 2);
    assert!(installed.size_bytes > 0);

    let engine = HostEngine::open_store_with(store.clone(), &HostEngineConfig::default()).unwrap();
    let session = engine.session().unwrap();
    let text = "パンを食べました";
    let response = session
        .lookup_reader_at(&ReaderLookupRequest {
            request_id: 1,
            text: text.into(),
            position: text.find('食').unwrap() as u32,
            unit: CoordinateUnit::Utf8Bytes,
            ruby: Vec::new(),
        })
        .unwrap();
    assert_eq!(response.words[0].term, "食べる");
    let highlight = response.highlight.unwrap().utf8;
    assert_eq!(
        &text[highlight.start as usize..highlight.end as usize],
        "食べました"
    );

    installer.delete(&installed.dictionary_id).unwrap();
    assert_eq!(vfs().list().len(), 2, "the open session keeps the snapshot");
    drop(session);
    assert_eq!(vfs().list(), ["catalog.sqlite3"]);
    assert!(*calls.borrow() > 0);
}
