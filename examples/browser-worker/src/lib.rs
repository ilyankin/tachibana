//! tachibana in a browser: a dedicated worker installs Yomitan ZIPs into the origin private file system (OPFS) and
//! answers taps with reader cards. `worker.js` next to this crate shows the JavaScript side.
//!
//! The `opfs-sahpool` VFS uses synchronous access handles, which exist only in dedicated workers, so the whole engine
//! lives in one worker; the page talks to it with `postMessage`.
#![cfg(all(target_family = "wasm", target_os = "unknown"))]
#[cfg(target_feature = "atomics")]
compile_error!(
    "the OPFS pool holds JavaScript handles, which a threaded build would share between threads"
);

use std::{fmt, io, io::Cursor, sync::Arc};

use sqlite_wasm_rs::{WasmOsCallback, vfs::VfsFilesManager};
use sqlite_wasm_vfs::sahpool::{self, OpfsSAHPoolCfgBuilder, OpfsSAHPoolUtil};
use tachibana::{
    CancellationToken, FileStore, HostStore,
    contract::{
        CoordinateUnit, HostEngine, HostEngineOptions, HostInstaller, ImportJob, ImportRequest,
        ResolveRequest,
    },
};
use wasm_bindgen::prelude::*;

/// The OPFS directory that holds the pool of SQLite files.
const DIRECTORY: &str = "tachibana";

/// The files of the pool, as the engine sees an installation in a host's store.
struct OpfsFiles(OpfsSAHPoolUtil);

impl fmt::Debug for OpfsFiles {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("OpfsFiles")
    }
}

impl FileStore for OpfsFiles {
    // The pool is the default VFS and names its files by the name SQLite opens.
    fn path(&self, name: &str) -> String {
        name.to_owned()
    }
    fn exists(&self, name: &str) -> io::Result<bool> {
        self.0.contains(name).map_err(io::Error::other)
    }
    fn remove(&self, name: &str) -> io::Result<()> {
        self.0.remove(name).map(drop).map_err(io::Error::other)
    }
    fn list(&self) -> io::Result<Vec<String>> {
        self.0.names().map_err(io::Error::other)
    }
}

/// The installation of this worker. Open one per worker: two pools over one OPFS directory would fight over its
/// access handles.
#[wasm_bindgen]
pub struct Dictionaries {
    store: HostStore,
    installer: HostInstaller,
}

#[wasm_bindgen]
impl Dictionaries {
    /// Registers the OPFS pool as the default SQLite VFS and opens the installation in it.
    pub async fn open() -> Result<Dictionaries, JsError> {
        let config = OpfsSAHPoolCfgBuilder::new().directory(DIRECTORY).build();
        let pool = sahpool::install::<WasmOsCallback>(&config, true)
            .await
            .map_err(error)?;
        // HostStore takes an Arc on every target. Without `atomics` the worker has one thread, so the JavaScript handles
        // of the pool never leave it.
        #[expect(
            clippy::arc_with_non_send_sync,
            reason = "single-threaded wasm32-unknown-unknown"
        )]
        let store = HostStore::new(Arc::new(OpfsFiles(pool)));
        let installer = HostInstaller::open_store(store.clone()).map_err(error)?;
        Ok(Self { store, installer })
    }

    /// Installs a Yomitan ZIP and returns its `InstalledDictionary`. The ZIP is not needed afterwards.
    pub fn install(&self, zip: Vec<u8>) -> Result<JsValue, JsError> {
        let installed = self
            .installer
            .import(
                Cursor::new(zip),
                &ImportRequest::new(),
                &ImportJob::new(),
                |_| {},
            )
            .map_err(error)?;
        Ok(serde_wasm_bindgen::to_value(&installed)?)
    }

    /// The installed dictionaries, in the order of the results.
    pub fn list(&self) -> Result<JsValue, JsError> {
        Ok(serde_wasm_bindgen::to_value(
            &self.installer.list().map_err(error)?,
        )?)
    }

    /// The reader cards for a tap at `position`, a UTF-16 offset as JavaScript strings count it.
    pub fn lookup(&self, text: String, position: u32) -> Result<JsValue, JsError> {
        // A real worker keeps the session between taps and opens a new one after an install or a delete.
        let engine = HostEngine::open_store(self.store.clone(), &HostEngineOptions::default())
            .map_err(error)?;
        let request = ResolveRequest::new(0, text, position, CoordinateUnit::Utf16CodeUnits);
        let cards = engine
            .session()
            .map_err(error)?
            .lookup_cards(&request, &CancellationToken::default())
            .map_err(error)?;
        Ok(serde_wasm_bindgen::to_value(&cards)?)
    }
}

fn error(error: impl fmt::Display) -> JsError {
    JsError::new(&error.to_string())
}
