//! The library in WebAssembly: install a Yomitan ZIP from bytes into the memory VFS of sqlite-wasm-rs, tap a word and
//! delete the dictionary, the path a browser host takes with a persistent VFS. Native builds compile this file empty.
//!
//! ```sh
//! CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUNNER=wasm-bindgen-test-runner \
//!     cargo test --target wasm32-unknown-unknown --no-default-features --test wasm
//! ```

#![cfg(all(target_family = "wasm", target_os = "unknown"))]

use jp_dictionary::contract::{
    CoordinateUnit, HostEngine, HostEngineConfig, HostInstaller, ImportJob, ReaderLookupRequest,
};
use jp_dictionary::{FileStore, HostStore};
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

#[wasm_bindgen_test]
fn a_dictionary_is_installed_tapped_and_deleted_in_webassembly() {
    vfs().clear_all();
    let calls = Rc::new(RefCell::new(0));
    let store = HostStore::new(Arc::new(MemoryStore(calls.clone())));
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
