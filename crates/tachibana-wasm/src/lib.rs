//! WebAssembly bindings for the `@ilyankin/tachibana` browser package.
//!
//! Runs inside a dedicated Web Worker (OPFS `sahpool` or MemVFS), caches open `HostEngine` and `HostSession`
//! handles across lookups, automatically scales OPFS pool capacity before imports, and streams `system.dic`
//! into [`SudachiAnalyzer`] without duplicating 115 MB buffers across the JS/WASM boundary.

#![cfg(all(target_family = "wasm", target_os = "unknown"))]
#![deny(unsafe_code)]
// A panic aborts the whole WebAssembly module, so the library reports errors instead.
#![cfg_attr(
    not(test),
    warn(clippy::panic, clippy::unreachable, clippy::unwrap_used)
)]
#[cfg(target_feature = "atomics")]
compile_error!("tachibana-wasm requires a single-threaded wasm32 build without atomics");

pub mod archive;
mod error;
pub mod import_workers;
mod storage;

use std::{
    io::{Cursor, Read, Seek},
    sync::Arc,
};

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use tachibana::{
    CancellationToken, ContextAnalyzer, HostStore,
    contract::{
        AnalyzeTextRequest, ArticleRequest, ArticlesRequest, CONTRACT_SCHEMA_VERSION,
        ExactLookupRequest, FormOfRequest, HostCatalog, HostEngine, HostEngineOptions, HostSession,
        ImportJob, ImportPhase, ImportProgress, ImportRequest, InstalledDictionary,
        JapaneseLookupAtRequest, JapaneseLookupRequest, LoadSelectedRequest, LookupAtRequest,
        MetadataRequest, ResolutionId, ResolveRequest, ResourceRequest, TagsRequest,
        TermMetaRequest,
    },
};
use tachibana_sudachi::SudachiAnalyzer;
use tsify::Tsify;
use wasm_bindgen::prelude::*;

use crate::{
    archive::{ArchiveReader, ArchiveSource},
    error::{context_error, into_js_error, invalid_argument},
    import_workers::{ImportWorkers, JsWorkers},
    storage::{DEFAULT_INITIAL_CAPACITY, StorageBackend, open_memory, open_opfs},
};

/// Minimum interval between JS progress callbacks during import (milliseconds).
const PROGRESS_THROTTLE_MS: f64 = 50.0;

/// Runtime status snapshot of an open [`WasmEngine`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[tsify(large_number_types_as_bigints)]
pub struct WasmStatus {
    /// Active storage backend (`"opfs"` or `"memory"`).
    pub storage: String,
    /// OPFS directory name when `storage == "opfs"`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub directory: Option<String>,
    /// Serialized host contract version (`CONTRACT_SCHEMA_VERSION`).
    pub contract_schema_version: u32,
    /// Total number of installed dictionaries (enabled and disabled).
    pub dictionary_count: u32,
    /// Whether an enabled frequency dictionary is attached to the active session.
    pub has_frequency_dictionary: bool,
    /// Whether a Sudachi morphological analyzer is currently loaded in memory.
    pub has_sudachi: bool,
    /// Size of the loaded Sudachi dictionary in bytes (`0` when unloaded).
    pub sudachi_bytes: u64,
    /// Total OPFS pool file slots (`None` in memory mode).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pool_capacity: Option<u32>,
    /// Currently used OPFS pool file slots (`None` in memory mode).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pool_file_count: Option<u32>,
}

/// Chunked staging buffer for loading a Sudachi `system.dic` directly into WASM linear memory.
///
/// Pre-allocating the target capacity and appending 2–4 MiB chunks avoids holding a full duplicate
/// 115 MB `ArrayBuffer` on the JavaScript heap alongside the WASM copy.
#[wasm_bindgen]
pub struct SudachiUpload {
    bytes: Vec<u8>,
}

#[wasm_bindgen]
impl SudachiUpload {
    /// Allocates a staging buffer with space reserved for `total_bytes`.
    #[wasm_bindgen(constructor)]
    pub fn new(total_bytes: usize) -> Self {
        Self {
            bytes: Vec::with_capacity(total_bytes),
        }
    }

    /// Appends the next slice of `system.dic` bytes.
    pub fn push_chunk(&mut self, chunk: &[u8]) {
        self.bytes.extend_from_slice(chunk);
    }

    /// Number of bytes written into the staging buffer so far.
    pub fn bytes_loaded(&self) -> usize {
        self.bytes.len()
    }
}

/// Owned WebAssembly dictionary installation, lookup engine, and optional Sudachi analyzer.
#[wasm_bindgen]
pub struct WasmEngine {
    backend: StorageBackend,
    store: HostStore,
    catalog: HostCatalog,
    options: HostEngineOptions,
    sudachi: Option<(Arc<dyn ContextAnalyzer>, u64)>,
    engine: Option<HostEngine>,
    session: Option<HostSession>,
}

fn serialize_js<T: Serialize>(value: &T) -> Result<JsValue, JsValue> {
    let serializer =
        serde_wasm_bindgen::Serializer::new().serialize_large_number_types_as_bigints(true);
    value
        .serialize(&serializer)
        .map_err(|e| invalid_argument(format!("failed to serialize response: {e}")))
}

fn from_js_dto<T: Tsify + DeserializeOwned>(value: JsValue, label: &str) -> Result<T, JsValue> {
    T::from_js(value).map_err(|e| invalid_argument(format!("invalid {label}: {e}")))
}

fn into_js_dto<T: Tsify + Serialize>(value: T) -> Result<JsValue, JsValue>
where
    T::JsType: Into<JsValue>,
{
    value
        .into_js()
        .map(Into::into)
        .map_err(|e| invalid_argument(format!("failed to encode response: {e}")))
}

fn import_request(request: JsValue) -> Result<ImportRequest, JsValue> {
    if request.is_undefined() || request.is_null() {
        Ok(ImportRequest::new())
    } else {
        from_js_dto::<ImportRequest>(request, "ImportRequest")
    }
}

/// Passes progress on to `on_progress`: every phase, and within a phase an update per [`PROGRESS_THROTTLE_MS`].
fn progress_observer(on_progress: Option<js_sys::Function>) -> impl FnMut(ImportProgress) {
    let mut last_emit = 0.0_f64;
    let mut last_phase: Option<ImportPhase> = None;
    move |progress| {
        if let Some(cb) = &on_progress {
            let now = js_sys::Date::now();
            let phase_changed = last_phase != Some(progress.phase);
            let is_done = progress.phase == ImportPhase::Done;
            if phase_changed || is_done || now - last_emit >= PROGRESS_THROTTLE_MS {
                last_emit = now;
                last_phase = Some(progress.phase);
                if let Ok(js_progress) = progress.into_js() {
                    let js_val: JsValue = js_progress.into();
                    let _ = cb.call1(&JsValue::NULL, &js_val);
                }
            }
        }
    }
}

/// One type for every archive: the import code is large, and each reader type would add another copy of it.
trait ReadSeek: Read + Seek {}
impl<T: Read + Seek> ReadSeek for T {}

#[wasm_bindgen]
impl WasmEngine {
    /// Opens an OPFS-backed installation in `directory` inside a dedicated Web Worker.
    pub async fn open_opfs(
        directory: &str,
        initial_capacity: Option<u32>,
    ) -> Result<WasmEngine, JsValue> {
        let cap = initial_capacity
            .map(|c| c as usize)
            .unwrap_or(DEFAULT_INITIAL_CAPACITY);
        let (store, backend) = open_opfs(directory, cap).await?;
        Self::from_store(store, backend)
    }

    /// Opens an in-memory installation backed by `sqlite-wasm-rs`'s MemVFS.
    pub fn open_memory() -> Result<WasmEngine, JsValue> {
        let (store, backend) = open_memory();
        Self::from_store(store, backend)
    }

    fn from_store(store: HostStore, backend: StorageBackend) -> Result<WasmEngine, JsValue> {
        let catalog = HostCatalog::open_store(store.clone()).map_err(into_js_error)?;
        Ok(Self {
            backend,
            store,
            catalog,
            options: HostEngineOptions::default(),
            sudachi: None,
            engine: None,
            session: None,
        })
    }

    fn invalidate_session(&mut self) {
        self.session = None;
    }

    fn invalidate_engine(&mut self) {
        self.session = None;
        self.engine = None;
    }

    fn ensure_engine(&mut self) -> Result<&HostEngine, JsValue> {
        if self.engine.is_none() {
            let mut engine =
                HostEngine::open_store(self.store.clone(), &self.options).map_err(into_js_error)?;
            if let Some((analyzer, _)) = &self.sudachi {
                engine = engine.with_context_analyzer(Arc::clone(analyzer));
            }
            self.engine = Some(engine);
        }
        Ok(self.engine.as_ref().expect("engine initialized"))
    }

    fn ensure_session(&mut self) -> Result<&HostSession, JsValue> {
        if self.session.is_none() {
            let engine = self.ensure_engine()?;
            let session = engine.session().map_err(into_js_error)?;
            self.session = Some(session);
        }
        Ok(self.session.as_ref().expect("session initialized"))
    }

    /// Ensures the OPFS `sahpool` has enough free slots before calling [`Self::install`].
    pub async fn ensure_import_capacity(&self) -> Result<(), JsValue> {
        self.backend.ensure_import_capacity().await
    }

    /// Installs a Yomitan dictionary or frequency ZIP archive and returns `InstalledDictionary`.
    ///
    /// Pass `request` as an `ImportRequest` object (or `undefined`/`null` for a new dictionary).
    /// When `on_progress` is supplied, it receives throttled `ImportProgress` updates.
    pub fn install(
        &mut self,
        zip: Vec<u8>,
        request: JsValue,
        on_progress: Option<js_sys::Function>,
    ) -> Result<JsValue, JsValue> {
        let import_request = import_request(request)?;
        let installed = self
            .catalog
            .import(
                Cursor::new(zip),
                &import_request,
                &ImportJob::new(),
                progress_observer(on_progress),
            )
            .map_err(into_js_error)?;
        self.installed(installed)
    }

    /// [`Self::install`] with the term banks of a large archive prepared by `workers`. The engine takes no other call
    /// until the promise settles.
    pub async fn install_with_workers(
        &mut self,
        zip: Vec<u8>,
        request: JsValue,
        on_progress: Option<js_sys::Function>,
        workers: ImportWorkers,
    ) -> Result<JsValue, JsValue> {
        self.install_reader(&mut Cursor::new(zip), request, on_progress, workers)
            .await
    }

    /// [`Self::install_with_workers`] for an archive that stays in JavaScript and is read in parts. Memory use then does
    /// not depend on the size of the archive.
    pub async fn install_from_source(
        &mut self,
        source: ArchiveSource,
        request: JsValue,
        on_progress: Option<js_sys::Function>,
        workers: ImportWorkers,
    ) -> Result<JsValue, JsValue> {
        self.install_reader(
            &mut ArchiveReader::new(source),
            request,
            on_progress,
            workers,
        )
        .await
    }

    async fn install_reader(
        &mut self,
        archive: &mut dyn ReadSeek,
        request: JsValue,
        on_progress: Option<js_sys::Function>,
        workers: ImportWorkers,
    ) -> Result<JsValue, JsValue> {
        let import_request = import_request(request)?;
        let installed = self
            .catalog
            .import_with(
                archive,
                &import_request,
                &ImportJob::new(),
                progress_observer(on_progress),
                Some(&JsWorkers(workers)),
            )
            .await
            .map_err(into_js_error)?;
        self.installed(installed)
    }

    fn installed(&mut self, installed: InstalledDictionary) -> Result<JsValue, JsValue> {
        // Drop the old session so replaced snapshot files can be reclaimed immediately.
        self.invalidate_session();
        let _ = self.catalog.collect_garbage();
        into_js_dto(installed)
    }

    /// Lists all installed dictionaries in priority order (`InstalledDictionary[]`).
    pub fn list(&self) -> Result<JsValue, JsValue> {
        let list = self.catalog.list().map_err(into_js_error)?;
        serialize_js(&list)
    }

    /// Deletes dictionary `dictionary_id` and reclaims its snapshot files.
    pub fn delete(&mut self, dictionary_id: &str) -> Result<(), JsValue> {
        self.invalidate_session();
        self.catalog.delete(dictionary_id).map_err(into_js_error)?;
        let _ = self.catalog.collect_garbage();
        Ok(())
    }

    /// Sets or clears (`None`) the user-defined display title for `dictionary_id`.
    pub fn rename(&mut self, dictionary_id: &str, title: Option<String>) -> Result<(), JsValue> {
        self.catalog
            .rename(dictionary_id, title.as_deref())
            .map_err(into_js_error)?;
        self.invalidate_session();
        Ok(())
    }

    /// Enables or disables `dictionary_id` for subsequent lookups.
    pub fn set_enabled(&mut self, dictionary_id: &str, enabled: bool) -> Result<(), JsValue> {
        self.catalog
            .set_enabled(dictionary_id, enabled)
            .map_err(into_js_error)?;
        self.invalidate_session();
        Ok(())
    }

    /// Reorders all installed dictionaries; `ids` must list every installed ID once.
    pub fn set_order(&mut self, ids: Vec<String>) -> Result<(), JsValue> {
        self.catalog.set_order(&ids).map_err(into_js_error)?;
        self.invalidate_session();
        Ok(())
    }

    /// Removes unreferenced snapshot files and interrupted import leftovers.
    pub fn collect_garbage(&mut self) -> Result<(), JsValue> {
        self.invalidate_session();
        self.catalog.collect_garbage().map_err(into_js_error)
    }

    /// Updates `HostEngineOptions` (for example, enabling installed frequency ranking).
    pub fn configure(&mut self, options: JsValue) -> Result<(), JsValue> {
        let parsed = from_js_dto::<HostEngineOptions>(options, "HostEngineOptions")?;
        self.options = parsed;
        self.invalidate_engine();
        Ok(())
    }

    /// Builds a [`SudachiAnalyzer`] from the staged `upload` bytes and attaches it to the engine.
    pub fn load_sudachi(&mut self, upload: SudachiUpload) -> Result<(), JsValue> {
        let byte_len = upload.bytes.len() as u64;
        // Release any previous analyzer first to avoid holding two 115 MB dictionaries simultaneously.
        self.sudachi = None;
        self.invalidate_engine();
        let analyzer =
            SudachiAnalyzer::from_bytes(upload.bytes).map_err(|e| context_error(e.to_string()))?;
        self.sudachi = Some((Arc::new(analyzer), byte_len));
        self.invalidate_engine();
        Ok(())
    }

    /// Detaches and drops the loaded Sudachi analyzer, freeing its dictionary memory.
    pub fn unload_sudachi(&mut self) {
        self.sudachi = None;
        self.invalidate_engine();
    }

    /// Scans the catalog and all active snapshots for SQLite integrity; returns verified snapshot count.
    pub fn verify_integrity(&mut self) -> Result<u64, JsValue> {
        let engine = self.ensure_engine()?;
        engine.verify_integrity().map_err(into_js_error)
    }

    /// Returns a [`WasmStatus`] snapshot of storage, dictionaries, frequencies, and Sudachi state.
    pub fn status(&mut self) -> Result<JsValue, JsValue> {
        let dictionary_count = self.catalog.list().map_err(into_js_error)?.len() as u32;
        let has_frequency_dictionary = self.ensure_session()?.has_frequency_dictionary();
        let (pool_capacity, pool_file_count) = self.backend.pool_stats();
        let (has_sudachi, sudachi_bytes) = match &self.sudachi {
            Some((_, bytes)) => (true, *bytes),
            None => (false, 0),
        };
        let status = WasmStatus {
            storage: self.backend.kind().to_owned(),
            directory: self.backend.directory().map(str::to_owned),
            contract_schema_version: CONTRACT_SCHEMA_VERSION,
            dictionary_count,
            has_frequency_dictionary,
            has_sudachi,
            sudachi_bytes,
            pool_capacity,
            pool_file_count,
        };
        into_js_dto(status)
    }

    /// Closes open sessions/handles and pauses the OPFS pool before releasing cross-tab leadership.
    pub fn pause_storage(&mut self) -> Result<(), JsValue> {
        self.invalidate_engine();
        self.backend.pause()
    }

    /// Reads the `index.json` metadata of a pinned snapshot (`MetadataRequest` -> `MetadataResponse`).
    pub fn metadata(&mut self, request: JsValue) -> Result<JsValue, JsValue> {
        let req = from_js_dto::<MetadataRequest>(request, "MetadataRequest")?;
        let res = self
            .ensure_session()?
            .metadata(&req)
            .map_err(into_js_error)?;
        into_js_dto(res)
    }

    /// Looks up exact term or reading matches (`ExactLookupRequest` -> `ExactLookupResponse`).
    pub fn lookup_exact(&mut self, request: JsValue) -> Result<JsValue, JsValue> {
        let req = from_js_dto::<ExactLookupRequest>(request, "ExactLookupRequest")?;
        let res = self
            .ensure_session()?
            .lookup_exact(&req)
            .map_err(into_js_error)?;
        into_js_dto(res)
    }

    /// Scans direct prefix matches at a text offset (`LookupAtRequest` -> `LookupAtResponse`).
    pub fn lookup_at(&mut self, request: JsValue) -> Result<JsValue, JsValue> {
        let req = from_js_dto::<LookupAtRequest>(request, "LookupAtRequest")?;
        let res = self
            .ensure_session()?
            .lookup_at(&req)
            .map_err(into_js_error)?;
        into_js_dto(res)
    }

    /// Runs whole-query Japanese lookup (`JapaneseLookupRequest` -> `JapaneseLookupResponse`).
    pub fn lookup_japanese(&mut self, request: JsValue) -> Result<JsValue, JsValue> {
        let req = from_js_dto::<JapaneseLookupRequest>(request, "JapaneseLookupRequest")?;
        let res = self
            .ensure_session()?
            .lookup_japanese(&req)
            .map_err(into_js_error)?;
        into_js_dto(res)
    }

    /// Runs Japanese lookup at a text offset (`JapaneseLookupAtRequest` -> `JapaneseLookupAtResponse`).
    pub fn lookup_japanese_at(&mut self, request: JsValue) -> Result<JsValue, JsValue> {
        let req = from_js_dto::<JapaneseLookupAtRequest>(request, "JapaneseLookupAtRequest")?;
        let res = self
            .ensure_session()?
            .lookup_japanese_at(&req)
            .map_err(into_js_error)?;
        into_js_dto(res)
    }

    /// Resolves a reader tap without loading article bodies (`ResolveRequest` -> `ResolveResponse`).
    pub fn resolve(&mut self, request: JsValue) -> Result<JsValue, JsValue> {
        let req = from_js_dto::<ResolveRequest>(request, "ResolveRequest")?;
        let cancel = CancellationToken::default();
        let res = self
            .ensure_session()?
            .resolve(&req, &cancel)
            .map_err(into_js_error)?;
        into_js_dto(res)
    }

    /// Loads a selected subset of words from a pinned resolution (`LoadSelectedRequest` -> `LoadSelectedResponse`).
    pub fn load_selected(&mut self, request: JsValue) -> Result<JsValue, JsValue> {
        let req = from_js_dto::<LoadSelectedRequest>(request, "LoadSelectedRequest")?;
        let cancel = CancellationToken::default();
        let res = self
            .ensure_session()?
            .load_selected(&req, &cancel)
            .map_err(into_js_error)?;
        into_js_dto(res)
    }

    /// Releases a previously resolved handle (`ResolutionId`). Idempotent for the owning session.
    pub fn release_resolution(&mut self, resolution_id: JsValue) -> Result<(), JsValue> {
        let id = from_js_dto::<ResolutionId>(resolution_id, "ResolutionId")?;
        self.ensure_session()?
            .release_resolution(&id)
            .map_err(into_js_error)
    }

    /// Resolves and loads all selected words in one call without retaining a handle (`ResolveRequest` -> `LookupWordsResponse`).
    pub fn lookup_words(&mut self, request: JsValue) -> Result<JsValue, JsValue> {
        let req = from_js_dto::<ResolveRequest>(request, "ResolveRequest")?;
        let cancel = CancellationToken::default();
        let res = self
            .ensure_session()?
            .lookup_words(&req, &cancel)
            .map_err(into_js_error)?;
        into_js_dto(res)
    }

    /// Analyzes text into morphological tokens (`AnalyzeTextRequest` -> `AnalyzeTextResponse`).
    pub fn analyze_text(&mut self, request: JsValue) -> Result<JsValue, JsValue> {
        let req = from_js_dto::<AnalyzeTextRequest>(request, "AnalyzeTextRequest")?;
        let res = self
            .ensure_session()?
            .analyze_text(&req)
            .map_err(into_js_error)?;
        into_js_dto(res)
    }

    /// Resolves `FormOf` links from an entry (`FormOfRequest` -> `FormOfResponse`).
    pub fn resolve_form_of(&mut self, request: JsValue) -> Result<JsValue, JsValue> {
        let req = from_js_dto::<FormOfRequest>(request, "FormOfRequest")?;
        let res = self
            .ensure_session()?
            .resolve_form_of(&req)
            .map_err(into_js_error)?;
        into_js_dto(res)
    }

    /// Loads a single article body (`ArticleRequest` -> `ArticleResponse`).
    pub fn load_article(&mut self, request: JsValue) -> Result<JsValue, JsValue> {
        let req = from_js_dto::<ArticleRequest>(request, "ArticleRequest")?;
        let res = self
            .ensure_session()?
            .load_article(&req)
            .map_err(into_js_error)?;
        into_js_dto(res)
    }

    /// Loads multiple article bodies in one call (`ArticlesRequest` -> `ArticlesResponse`).
    pub fn load_articles(&mut self, request: JsValue) -> Result<JsValue, JsValue> {
        let req = from_js_dto::<ArticlesRequest>(request, "ArticlesRequest")?;
        let res = self
            .ensure_session()?
            .load_articles(&req)
            .map_err(into_js_error)?;
        into_js_dto(res)
    }

    /// Loads raw bytes for a snapshot resource (`ResourceRequest` -> `Uint8Array | undefined`).
    pub fn load_resource(
        &mut self,
        request: JsValue,
    ) -> Result<Option<js_sys::Uint8Array>, JsValue> {
        let req = from_js_dto::<ResourceRequest>(request, "ResourceRequest")?;
        let res = self
            .ensure_session()?
            .load_resource(&req)
            .map_err(into_js_error)?;
        Ok(res
            .bytes
            .map(|bytes| js_sys::Uint8Array::from(bytes.as_slice())))
    }

    /// Fetches aggregated frequency, pitch, and IPA metadata (`TermMetaRequest` -> `TermMetaResponse`).
    pub fn term_meta(&mut self, request: JsValue) -> Result<JsValue, JsValue> {
        let req = from_js_dto::<TermMetaRequest>(request, "TermMetaRequest")?;
        let res = self
            .ensure_session()?
            .term_meta(&req)
            .map_err(into_js_error)?;
        into_js_dto(res)
    }

    /// Reads tag definitions of a pinned snapshot (`TagsRequest` -> `TagsResponse`).
    pub fn tags(&mut self, request: JsValue) -> Result<JsValue, JsValue> {
        let req = from_js_dto::<TagsRequest>(request, "TagsRequest")?;
        let res = self.ensure_session()?.tags(&req).map_err(into_js_error)?;
        into_js_dto(res)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::Write;
    use tachibana::contract::{
        ContractError, ContractErrorCode, CoordinateUnit, HostFrequency, InstalledDictionary,
        LoadSelectedResponse, LookupWordsResponse, ResolveResponse,
    };
    use wasm_bindgen_test::wasm_bindgen_test;
    use zip::{ZipWriter, write::SimpleFileOptions};

    fn test_zip(title: &str) -> Vec<u8> {
        let mut archive = ZipWriter::new(Cursor::new(Vec::new()));
        let options = SimpleFileOptions::default();
        archive.start_file("index.json", options).unwrap();
        archive
            .write_all(
                &serde_json::to_vec(&json!({ "title": title, "revision": "1", "format": 3 }))
                    .unwrap(),
            )
            .unwrap();
        archive.start_file("term_bank_1.json", options).unwrap();
        archive
            .write_all(
                &serde_json::to_vec(&json!([
                    ["食べる", "たべる", null, "v1", 0, ["to eat"], 1, ""],
                    ["猫", "ねこ", null, "", 0, ["cat"], 2, ""],
                    ["生", "せい", null, "", 10, ["life"], i64::MIN, ""],
                    ["生", "しょう", null, "", 5, ["birth"], 4, ""]
                ]))
                .unwrap(),
            )
            .unwrap();
        archive.start_file("styles.css", options).unwrap();
        archive.write_all(b"body { color: black; }").unwrap();
        archive.finish().unwrap().into_inner()
    }

    #[wasm_bindgen_test]
    fn wasm_engine_installs_looks_up_loads_resources_and_returns_structured_errors() {
        storage::clear_memory_vfs();
        let mut engine = WasmEngine::open_memory().unwrap();

        let installed_js = engine
            .install(test_zip("TestDict"), JsValue::UNDEFINED, None)
            .unwrap();
        let installed = InstalledDictionary::from_js(installed_js).unwrap();
        assert_eq!(installed.title, "TestDict");
        assert_eq!(installed.entry_count, 4);

        // Duplicate import returns a structured ContractError with AlreadyInstalled + conflict.
        let dup_err = engine
            .install(test_zip("TestDict"), JsValue::UNDEFINED, None)
            .unwrap_err();
        let contract_err = ContractError::from_js(dup_err).unwrap();
        assert_eq!(contract_err.code, ContractErrorCode::AlreadyInstalled);
        assert_eq!(
            contract_err.conflict.as_ref().unwrap().dictionary_id,
            installed.dictionary_id
        );

        // V2 resolve, subset load, eager parity, and release on the Task 10 mixed Unicode fixture.
        let fixture: serde_json::Value =
            serde_json::from_str(include_str!("../../../tests/fixtures/contract-v2.json")).unwrap();
        let req: ResolveRequest = serde_json::from_value(fixture["tap"].clone()).unwrap();
        assert_eq!(req.request_id, u64::MAX);
        assert_eq!(req.text, "🍡生");
        assert_eq!(req.position, 2);

        let resolved_js = engine
            .resolve(req.clone().into_js().unwrap().into())
            .unwrap();
        let resolved = ResolveResponse::from_js(resolved_js).unwrap();
        assert_eq!(resolved.schema_version, CONTRACT_SCHEMA_VERSION);
        assert_eq!(resolved.request_id, u64::MAX);
        assert_eq!(resolved.decision.resolved_position.utf8, 4);
        assert_eq!(resolved.decision.resolved_position.utf16, 2);
        assert_eq!(resolved.words.len(), 2);

        let subset_req = LoadSelectedRequest::new(
            u64::MAX,
            resolved.resolution_id.clone(),
            vec![
                resolved.words[1].id.clone(),
                resolved.words[0].id.clone(),
                resolved.words[0].id.clone(),
            ],
        );
        let subset_js = engine
            .load_selected(subset_req.clone().into_js().unwrap().into())
            .unwrap();
        let subset = LoadSelectedResponse::from_js(subset_js).unwrap();
        assert_eq!(subset.words.len(), 2);
        assert_eq!(subset.words[0].id, resolved.words[0].id);
        assert_eq!(subset.words[1].id, resolved.words[1].id);
        assert_eq!(
            subset.words[0].details.sections[0].articles[0].sequence,
            i64::MIN
        );

        let words_js = engine
            .lookup_words(req.clone().into_js().unwrap().into())
            .unwrap();
        let words = LookupWordsResponse::from_js(words_js).unwrap();
        assert_eq!(words.request_id, u64::MAX);
        assert_eq!(words.decision, resolved.decision);
        assert_eq!(words.words[0], subset.words[0].details);
        assert_eq!(words.words[1], subset.words[1].details);

        // Idempotent release invalidates future subset loads.
        engine
            .release_resolution(resolved.resolution_id.clone().into_js().unwrap().into())
            .unwrap();
        engine
            .release_resolution(resolved.resolution_id.clone().into_js().unwrap().into())
            .unwrap();
        let stale_err = ContractError::from_js(
            engine
                .load_selected(subset_req.into_js().unwrap().into())
                .unwrap_err(),
        )
        .unwrap();
        assert_eq!(stale_err.code, ContractErrorCode::StaleResolution);
        assert_eq!(stale_err.request_id, Some(u64::MAX));

        // Unsupported contract schema version fails explicitly.
        let mut old_req = ResolveRequest::new(7, "😀食べました", 2, CoordinateUnit::Utf16CodeUnits);
        old_req.schema_version = 1;
        let version_err = ContractError::from_js(
            engine
                .lookup_words(old_req.into_js().unwrap().into())
                .unwrap_err(),
        )
        .unwrap();
        assert_eq!(
            version_err.code,
            ContractErrorCode::UnsupportedContractVersion
        );
        assert_eq!(version_err.request_id, Some(7));

        // Reconfiguring the session invalidates live resolution handles as ForeignResolution.
        let live_js = engine
            .resolve(
                ResolveRequest::new(8, "😀食べました", 2, CoordinateUnit::Utf16CodeUnits)
                    .into_js()
                    .unwrap()
                    .into(),
            )
            .unwrap();
        let live = ResolveResponse::from_js(live_js).unwrap();
        assert_eq!(live.words[0].term, "食べる");
        engine.set_enabled(&installed.dictionary_id, true).unwrap();
        let foreign_err = ContractError::from_js(
            engine
                .load_selected(
                    LoadSelectedRequest::new(9, live.resolution_id, vec![live.words[0].id.clone()])
                        .into_js()
                        .unwrap()
                        .into(),
                )
                .unwrap_err(),
        )
        .unwrap();
        assert_eq!(foreign_err.code, ContractErrorCode::ForeignResolution);
        assert_eq!(foreign_err.request_id, Some(9));

        // Resource bytes come back as Uint8Array.
        let res_req = ResourceRequest::new(2, &installed.snapshot_id, "styles.css");
        let css = engine
            .load_resource(res_req.into_js().unwrap().into())
            .unwrap()
            .expect("styles.css present");
        assert_eq!(css.to_vec(), b"body { color: black; }");

        // Configure options and check status.
        let mut opts = HostEngineOptions::default();
        opts.frequency = HostFrequency::Installed {
            preferred: None,
            mode: None,
        };
        engine.configure(opts.into_js().unwrap().into()).unwrap();
        let status = WasmStatus::from_js(engine.status().unwrap()).unwrap();
        assert_eq!(status.storage, "memory");
        assert_eq!(status.dictionary_count, 1);
        assert!(!status.has_sudachi);

        // Invalid Sudachi bytes return ContextAnalysis error and keep engine usable.
        let mut upload = SudachiUpload::new(16);
        upload.push_chunk(b"not a sudachi dic");
        assert_eq!(upload.bytes_loaded(), 17);
        let sudachi_err = ContractError::from_js(engine.load_sudachi(upload).unwrap_err()).unwrap();
        assert_eq!(sudachi_err.code, ContractErrorCode::ContextAnalysis);

        // Delete removes the dictionary and invalidates the cached session.
        engine.delete(&installed.dictionary_id).unwrap();
        let status_after = WasmStatus::from_js(engine.status().unwrap()).unwrap();
        assert_eq!(status_after.dictionary_count, 0);
    }
}
