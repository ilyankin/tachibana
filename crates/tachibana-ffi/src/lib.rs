//! UniFFI host bridge for Kotlin Multiplatform (Android, iOS, JVM) and native mobile hosts.
//!
//! Exposes the full v2 [`tachibana::contract`] surface, [`HostCatalog`] installation management, and optional
//! [`tachibana_sudachi::SudachiAnalyzer`] (loaded by file path via `mmap` so `system.dic` stays outside the binary
//! and off the JVM/native heap).
#![forbid(unsafe_code)]

use std::{fmt, fs::File, io::Cursor, sync::Arc};
#[cfg(feature = "sudachi")]
use tachibana::ContextAnalyzer;
use tachibana::{
    CancellationToken,
    contract::{
        AnalyzeTextRequest, AnalyzeTextResponse, ArticleRequest, ArticleResponse, ArticlesRequest,
        ArticlesResponse, CONTRACT_SCHEMA_VERSION, ContractError, ContractErrorCode,
        DictionaryInfo, ExactLookupRequest, ExactLookupResponse, FormOfRequest, FormOfResponse,
        HostCatalog, HostEngine, HostEngineOptions, HostSession, ImportJob, ImportProgress,
        ImportRequest, InstallConflict, InstalledDictionary, JapaneseLookupAtRequest,
        JapaneseLookupAtResponse, JapaneseLookupRequest, JapaneseLookupResponse,
        LoadSelectedRequest, LoadSelectedResponse, LookupAtRequest, LookupAtResponse,
        LookupWordsResponse, MetadataRequest, MetadataResponse, ResolutionId, ResolveRequest,
        ResolveResponse, ResourceRequest, ResourceResponse, TagsRequest, TagsResponse,
        TermMetaRequest, TermMetaResponse,
    },
};
#[cfg(feature = "sudachi")]
use tachibana_sudachi::SudachiAnalyzer;

uniffi::setup_scaffolding!();

/// Structured host error crossing the UniFFI boundary.
///
/// Uses `detail` instead of `message` so generated Kotlin `Exception` subclasses do not collide with
/// `Throwable.message`.
#[derive(Debug, uniffi::Error)]
pub enum FfiError {
    /// Error from the dictionary engine, catalog, or host contract validation.
    Host {
        /// Machine-readable error category.
        code: ContractErrorCode,
        /// Human-readable error details.
        detail: String,
        /// Correlated request identifier, when available.
        request_id: Option<u64>,
        /// Populated when `code == ContractErrorCode::AlreadyInstalled`.
        conflict: Option<Box<InstallConflict>>,
    },
    /// Sudachi support was disabled at compile time (`--no-default-features`).
    SudachiUnavailable {
        /// Human-readable explanation.
        detail: String,
    },
}

impl fmt::Display for FfiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Host {
                code,
                detail,
                request_id: Some(req),
                ..
            } => write!(f, "[{code:?} req={req}] {detail}"),
            Self::Host {
                code,
                detail,
                request_id: None,
                ..
            } => write!(f, "[{code:?}] {detail}"),
            Self::SudachiUnavailable { detail } => write!(f, "[SudachiUnavailable] {detail}"),
        }
    }
}

impl std::error::Error for FfiError {}

impl From<ContractError> for FfiError {
    fn from(error: ContractError) -> Self {
        Self::Host {
            code: error.code,
            detail: error.message,
            request_id: error.request_id,
            conflict: error.conflict,
        }
    }
}

/// Returns the supported host contract schema version (`2`).
#[uniffi::export]
pub fn contract_schema_version() -> u32 {
    CONTRACT_SCHEMA_VERSION
}

/// Returns whether this native binary was compiled with the `sudachi` feature enabled.
#[uniffi::export]
pub fn sudachi_compiled_in() -> bool {
    cfg!(feature = "sudachi")
}

/// Cooperative cancellation token shared across one or more reader calls.
#[derive(uniffi::Object, Default)]
pub struct FfiCancellation(CancellationToken);

#[uniffi::export]
impl FfiCancellation {
    /// Creates an active, uncancelled token.
    #[uniffi::constructor]
    pub fn new() -> Self {
        Self::default()
    }

    /// Signals cancellation; idempotent and thread-safe.
    pub fn cancel(&self) {
        self.0.cancel();
    }

    /// Returns whether cancellation has been signalled.
    pub fn is_cancelled(&self) -> bool {
        self.0.is_cancelled()
    }
}

/// Lock-free progress and cancellation handle for one dictionary import.
#[derive(uniffi::Object, Default)]
pub struct FfiImportJob(ImportJob);

#[uniffi::export]
impl FfiImportJob {
    /// Creates an idle import job handle.
    #[uniffi::constructor]
    pub fn new() -> Self {
        Self::default()
    }

    /// Reads the latest progress snapshot using relaxed atomics.
    pub fn progress(&self) -> ImportProgress {
        self.0.progress()
    }

    /// Cancels the in-flight import at the next row without publishing partial snapshots.
    pub fn cancel(&self) {
        self.0.cancel();
    }
}

/// Loaded Sudachi morphological analyzer backed by a memory-mapped `system.dic` file.
///
/// Share one `FfiSudachi` instance across reopened [`FfiEngine`] handles to avoid remapping the dictionary file.
#[derive(uniffi::Object)]
pub struct FfiSudachi {
    #[cfg(feature = "sudachi")]
    inner: Arc<dyn ContextAnalyzer>,
}

#[uniffi::export]
impl FfiSudachi {
    /// Opens a Sudachi system dictionary (`system_*.dic`) from `system_dic_path` via read-only `mmap`.
    #[uniffi::constructor]
    pub fn open(system_dic_path: String) -> Result<Self, FfiError> {
        #[cfg(feature = "sudachi")]
        {
            let analyzer =
                SudachiAnalyzer::open(&system_dic_path).map_err(|err| FfiError::Host {
                    code: ContractErrorCode::ContextAnalysis,
                    detail: err.to_string(),
                    request_id: None,
                    conflict: None,
                })?;
            Ok(Self {
                inner: Arc::new(analyzer),
            })
        }
        #[cfg(not(feature = "sudachi"))]
        {
            let _ = system_dic_path;
            Err(FfiError::SudachiUnavailable {
                detail: "tachibana-ffi was built without the sudachi feature".to_string(),
            })
        }
    }
}

/// Manages installed dictionaries in one directory-backed catalog.
#[derive(uniffi::Object)]
pub struct FfiCatalog(HostCatalog);

#[uniffi::export]
impl FfiCatalog {
    /// Opens or initializes the catalog at `root` and collects leftover files from interrupted imports.
    #[uniffi::constructor]
    pub fn open(root: String) -> Result<Self, FfiError> {
        Ok(Self(HostCatalog::open(root)?))
    }

    /// Lists all installed dictionaries in lookup priority order.
    pub fn list(&self) -> Result<Vec<InstalledDictionary>, FfiError> {
        Ok(self.0.list()?)
    }

    /// Installs a Yomitan ZIP archive from a file path on disk.
    pub fn import_file(
        &self,
        archive_path: String,
        request: ImportRequest,
        job: Arc<FfiImportJob>,
    ) -> Result<InstalledDictionary, FfiError> {
        let file = File::open(&archive_path).map_err(|err| FfiError::Host {
            code: ContractErrorCode::Io,
            detail: format!("failed to open archive {archive_path}: {err}"),
            request_id: None,
            conflict: None,
        })?;
        Ok(self.0.import(file, &request, &job.0, |_| {})?)
    }

    /// Installs a Yomitan ZIP archive from in-memory bytes.
    pub fn import_bytes(
        &self,
        archive_bytes: Vec<u8>,
        request: ImportRequest,
        job: Arc<FfiImportJob>,
    ) -> Result<InstalledDictionary, FfiError> {
        Ok(self
            .0
            .import(Cursor::new(archive_bytes), &request, &job.0, |_| {})?)
    }

    /// Sets lookup priority order; `ids` must contain every installed dictionary ID exactly once.
    pub fn set_order(&self, ids: Vec<String>) -> Result<(), FfiError> {
        Ok(self.0.set_order(&ids)?)
    }

    /// Enables or disables dictionary `id` for subsequent sessions.
    pub fn set_enabled(&self, id: String, enabled: bool) -> Result<(), FfiError> {
        Ok(self.0.set_enabled(&id, enabled)?)
    }

    /// Sets or clears (`None`) the user-defined display title for dictionary `id`.
    pub fn rename(&self, id: String, title: Option<String>) -> Result<(), FfiError> {
        Ok(self.0.rename(&id, title.as_deref())?)
    }

    /// Deletes dictionary `id` from the catalog and removes its snapshot files.
    pub fn delete(&self, id: String) -> Result<(), FfiError> {
        Ok(self.0.delete(&id)?)
    }

    /// Reclaims replaced snapshot files and leftovers from interrupted imports.
    pub fn collect_garbage(&self) -> Result<(), FfiError> {
        Ok(self.0.collect_garbage()?)
    }
}

/// Thread-safe handle to an opened dictionary installation and configuration.
#[derive(uniffi::Object)]
pub struct FfiEngine(HostEngine);

#[uniffi::export]
impl FfiEngine {
    /// Opens an existing installation at `root` without a context analyzer.
    #[uniffi::constructor]
    pub fn open(root: String, options: HostEngineOptions) -> Result<Self, FfiError> {
        Ok(Self(HostEngine::open(root, &options)?))
    }

    /// Opens an existing installation at `root` with a shared [`FfiSudachi`] analyzer attached.
    #[uniffi::constructor]
    pub fn open_with_sudachi(
        root: String,
        options: HostEngineOptions,
        sudachi: Arc<FfiSudachi>,
    ) -> Result<Self, FfiError> {
        let engine = HostEngine::open(root, &options)?;
        #[cfg(feature = "sudachi")]
        {
            Ok(Self(
                engine.with_context_analyzer(Arc::clone(&sudachi.inner)),
            ))
        }
        #[cfg(not(feature = "sudachi"))]
        {
            let _ = (engine, sudachi);
            Err(FfiError::SudachiUnavailable {
                detail: "tachibana-ffi was built without the sudachi feature".to_string(),
            })
        }
    }

    /// Opens a pinned lookup session over the currently active snapshots.
    pub fn session(&self) -> Result<Arc<FfiSession>, FfiError> {
        Ok(Arc::new(FfiSession(self.0.session()?)))
    }

    /// Verifies SQLite integrity of the catalog and all active snapshots; returns the verified count.
    pub fn verify_integrity(&self) -> Result<u64, FfiError> {
        Ok(self.0.verify_integrity()?)
    }

    /// Signals cooperative cancellation for a legacy non-v2 request by `request_id`.
    pub fn cancel(&self, request_id: u64) -> bool {
        self.0.cancel(request_id)
    }
}

/// Thread-safe pinned lookup session exposing the full v2 reader contract and low-level lookup operations.
#[derive(uniffi::Object)]
pub struct FfiSession(HostSession);

#[uniffi::export]
impl FfiSession {
    /// Pinned dictionary snapshots visible to this session in priority order.
    pub fn dictionaries(&self) -> Vec<DictionaryInfo> {
        self.0.dictionaries()
    }

    /// Whether an enabled installed frequency dictionary is active in this session.
    pub fn has_frequency_dictionary(&self) -> bool {
        self.0.has_frequency_dictionary()
    }

    /// Whether a context analyzer (such as Sudachi) is attached to this session.
    pub fn has_context_analyzer(&self) -> bool {
        self.0.has_context_analyzer()
    }

    /// Cancels an in-flight legacy non-v2 request by `request_id`.
    pub fn cancel(&self, request_id: u64) -> bool {
        self.0.cancel(request_id)
    }

    /// Resolves a tap position without loading article bodies. Always release the returned handle.
    pub fn resolve(
        &self,
        request: ResolveRequest,
        cancellation: Arc<FfiCancellation>,
    ) -> Result<ResolveResponse, FfiError> {
        Ok(self.0.resolve(&request, &cancellation.0)?)
    }

    /// Loads selected words from a previously resolved handle in display order.
    pub fn load_selected(
        &self,
        request: LoadSelectedRequest,
        cancellation: Arc<FfiCancellation>,
    ) -> Result<LoadSelectedResponse, FfiError> {
        Ok(self.0.load_selected(&request, &cancellation.0)?)
    }

    /// Releases a resolution handle owned by this session (idempotent for the owner).
    pub fn release_resolution(&self, id: ResolutionId) -> Result<(), FfiError> {
        Ok(self.0.release_resolution(&id)?)
    }

    /// Resolves a tap position and eagerly loads all selected words without retaining a handle.
    pub fn lookup_words(
        &self,
        request: ResolveRequest,
        cancellation: Arc<FfiCancellation>,
    ) -> Result<LookupWordsResponse, FfiError> {
        Ok(self.0.lookup_words(&request, &cancellation.0)?)
    }

    /// Tokenizes `request.text` using the attached context analyzer; returns empty without one.
    pub fn analyze_text(
        &self,
        request: AnalyzeTextRequest,
    ) -> Result<AnalyzeTextResponse, FfiError> {
        Ok(self.0.analyze_text(&request)?)
    }

    /// Reads the preserved `index.json` metadata of a pinned snapshot.
    pub fn metadata(&self, request: MetadataRequest) -> Result<MetadataResponse, FfiError> {
        Ok(self.0.metadata(&request)?)
    }

    /// Loads raw bytes for a resource (CSS, image, etc.) stored in a pinned snapshot.
    pub fn load_resource(&self, request: ResourceRequest) -> Result<ResourceResponse, FfiError> {
        Ok(self.0.load_resource(&request)?)
    }

    /// Loads tag definitions for one pinned snapshot.
    pub fn tags(&self, request: TagsRequest) -> Result<TagsResponse, FfiError> {
        Ok(self.0.tags(&request)?)
    }

    /// Loads frequency, pitch, and IPA metadata for the requested keys.
    pub fn term_meta(&self, request: TermMetaRequest) -> Result<TermMetaResponse, FfiError> {
        Ok(self.0.term_meta(&request)?)
    }

    /// Exact term or reading lookup.
    pub fn lookup_exact(
        &self,
        request: ExactLookupRequest,
    ) -> Result<ExactLookupResponse, FfiError> {
        Ok(self.0.lookup_exact(&request)?)
    }

    /// Exact span lookup at a text position.
    pub fn lookup_at(&self, request: LookupAtRequest) -> Result<LookupAtResponse, FfiError> {
        Ok(self.0.lookup_at(&request)?)
    }

    /// Full Japanese normalization and deinflection lookup over the whole query.
    pub fn lookup_japanese(
        &self,
        request: JapaneseLookupRequest,
    ) -> Result<JapaneseLookupResponse, FfiError> {
        Ok(self.0.lookup_japanese(&request)?)
    }

    /// Japanese normalization and deinflection lookup at a text position.
    pub fn lookup_japanese_at(
        &self,
        request: JapaneseLookupAtRequest,
    ) -> Result<JapaneseLookupAtResponse, FfiError> {
        Ok(self.0.lookup_japanese_at(&request)?)
    }

    /// Traverses outgoing `FormOf` links from a reference entry.
    pub fn resolve_form_of(&self, request: FormOfRequest) -> Result<FormOfResponse, FfiError> {
        Ok(self.0.resolve_form_of(&request)?)
    }

    /// Loads the article body for a single [`tachibana::contract::EntryRef`].
    pub fn load_article(&self, request: ArticleRequest) -> Result<ArticleResponse, FfiError> {
        Ok(self.0.load_article(&request)?)
    }

    /// Loads article bodies for multiple entries under one lock.
    pub fn load_articles(&self, request: ArticlesRequest) -> Result<ArticlesResponse, FfiError> {
        Ok(self.0.load_articles(&request)?)
    }
}
