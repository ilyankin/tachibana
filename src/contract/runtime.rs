//! Thread-safe host engine and pinned sessions.

use super::{
    AnalyzeTextRequest, AnalyzeTextResponse, Article, ArticleRequest, ArticleResponse,
    ArticlesRequest, ArticlesResponse, ContractError, CoordinateUnit, DictionaryInfo,
    DictionaryMetadata, EntryRef, ExactLookupRequest, ExactLookupResponse, FormOfPath,
    FormOfRequest, FormOfResponse, JapaneseLookupAtRequest, JapaneseLookupAtResponse,
    JapaneseLookupHit, JapaneseLookupRequest, JapaneseLookupResponse, LookupAtHit, LookupAtRequest,
    LookupAtResponse, LookupHit, MetadataRequest, MetadataResponse, ResourceRequest,
    ResourceResponse, Tag, TagsRequest, TagsResponse, TermMeta, TermMetaRequest, TermMetaResponse,
    analysis, limits,
};
use super::{
    cancellation::{CancellationRegistry, RequestRegistration},
    coordinates::{checked_u32_offset, map_dual_span, resolve_tap_position},
};
use crate as native;
use crate::{
    CancellationToken, ContextAnalyzer, Engine, Error, FrequencyMode, FrequencySource,
    JapaneseLookupOptions, LookupSession, SnapshotId, TermKey, TextCoordinateMap, TextPosition,
};
use serde::{Deserialize, Serialize};
use std::{
    fmt,
    path::Path,
    str::FromStr,
    sync::{Arc, Mutex},
};

/// Which frequency dictionary of the installation ranks lookups.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(tag = "type")]
#[non_exhaustive]
pub enum HostFrequency {
    /// No frequency prior; the frequency ranking options of a request are rejected.
    #[default]
    Off,
    /// An enabled installed frequency dictionary, chosen when a session opens. A missing, disabled or unsuitable
    /// `preferred` falls back to the first usable enabled dictionary in installation order.
    Installed {
        /// Dictionary id; `None` uses installation order.
        #[serde(default)]
        preferred: Option<String>,
        /// Reads the values of `preferred` in this direction instead of the declared one; fallbacks keep their own.
        #[serde(default)]
        mode: Option<FrequencyMode>,
    },
}

/// Optional components a host attaches when it opens an installation. The context analyzer is not data: the host
/// attaches it with [`HostEngine::with_context_analyzer`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[non_exhaustive]
pub struct HostEngineOptions {
    /// The installed frequency dictionary that ranks lookups; a host installs it like any dictionary.
    #[serde(default)]
    pub frequency: HostFrequency,
}

/// Host engine handle, `Send + Sync` on native targets for bindings that share objects across host threads.
#[derive(Clone)]
pub struct HostEngine {
    engine: Engine,
    cancellations: Arc<CancellationRegistry>,
}

impl fmt::Debug for HostEngine {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HostEngine")
            .field("engine", &self.engine)
            .finish()
    }
}

/// A host engine over an engine the host configured itself.
impl From<Engine> for HostEngine {
    fn from(engine: Engine) -> Self {
        Self {
            engine,
            cancellations: Arc::new(CancellationRegistry::default()),
        }
    }
}

impl HostEngine {
    /// Explicitly scans the catalog and all active snapshots, including disabled dictionaries.
    pub fn verify_integrity(&self) -> Result<u64, ContractError> {
        self.engine
            .verify_integrity()
            .map_err(|error| ContractError::from_engine(None, error))
    }

    /// Opens an installation with the components of `config`. The context analyzer that
    /// [`JapaneseLookupOptions::contextual`] requires comes with [`Self::with_context_analyzer`].
    pub fn open(root: impl AsRef<Path>, config: &HostEngineOptions) -> Result<Self, ContractError> {
        let engine = Engine::open(root).map_err(|err| ContractError::from_engine(None, err))?;
        Self::configured(engine, config)
    }

    /// Opens an installation in a host's file store, such as a SQLite VFS of the browser.
    pub fn open_store(
        store: crate::HostStore,
        config: &HostEngineOptions,
    ) -> Result<Self, ContractError> {
        let engine =
            Engine::open_store(store).map_err(|err| ContractError::from_engine(None, err))?;
        Self::configured(engine, config)
    }

    /// Attaches the context analyzer that the contextual reader profiles rank by, such as `SudachiAnalyzer` of the
    /// `tachibana-sudachi` crate. Sessions opened after this call use it.
    pub fn with_context_analyzer(mut self, analyzer: Arc<dyn ContextAnalyzer>) -> Self {
        self.engine = self.engine.with_context_analyzer(analyzer);
        self
    }

    fn configured(mut engine: Engine, config: &HostEngineOptions) -> Result<Self, ContractError> {
        if let HostFrequency::Installed { preferred, mode } = &config.frequency {
            let preferred = preferred
                .as_deref()
                .map(str::parse)
                .transpose()
                .map_err(|err| ContractError::from_engine(None, err))?;
            engine = engine.with_frequency(FrequencySource::Installed {
                preferred,
                mode: *mode,
            });
        }
        Ok(Self::from(engine))
    }

    /// Opens a thread-safe [`HostSession`] pinning the currently active dictionary snapshots.
    pub fn session(&self) -> Result<HostSession, ContractError> {
        let session = self
            .engine
            .session()
            .map_err(|err| ContractError::from_engine(None, err))?;
        Ok(HostSession::new(session, Arc::clone(&self.cancellations)))
    }

    /// Signals cooperative cancellation for an in-flight or upcoming `request_id`.
    /// Returns `true` if the request was currently executing when cancelled.
    pub fn cancel(&self, request_id: u64) -> bool {
        self.cancellations.cancel(request_id)
    }
}

/// Pinned lookup session, `Send + Sync` on native targets for shared foreign-language objects.
///
/// Serializes SQLite reader access through an internal mutex while keeping
/// [`Self::cancel`] lock-free with respect to the SQLite connection so another
/// thread can abort an in-flight lookup between candidate batches.
pub struct HostSession {
    session: Mutex<LookupSession>,
    pub(super) resolutions: super::v2::Registry,
    dictionaries: Vec<DictionaryInfo>,
    cancellations: Arc<CancellationRegistry>,
}

impl fmt::Debug for HostSession {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HostSession")
            .field("dictionaries", &self.dictionaries)
            .finish()
    }
}

impl HostSession {
    fn new(session: LookupSession, cancellations: Arc<CancellationRegistry>) -> Self {
        let dictionaries = session.dictionaries().map(DictionaryInfo::from).collect();
        Self {
            session: Mutex::new(session),
            resolutions: Default::default(),
            dictionaries,
            cancellations,
        }
    }

    /// Pinned dictionary snapshots visible to this session.
    pub fn dictionaries(&self) -> Vec<DictionaryInfo> {
        self.dictionaries.clone()
    }

    /// Whether guarded frequency ranking is available in this pinned session.
    pub fn has_frequency_dictionary(&self) -> bool {
        self.lock_session().frequency_dictionary().is_some()
    }

    /// Whether a context analyzer is attached to this pinned session.
    pub fn has_context_analyzer(&self) -> bool {
        self.lock_session().context_analyzer().is_some()
    }

    /// Cancels an in-flight or upcoming request by its `request_id` without waiting
    /// on the session SQLite lock.
    pub fn cancel(&self, request_id: u64) -> bool {
        self.cancellations.cancel(request_id)
    }

    /// Starts a public call: registers `request_id` once, for every step of the call, so that [`Self::cancel`]
    /// reaches the step that is running and the ones after it.
    fn call(&self, request_id: u64) -> Result<Call, ContractError> {
        let call = Call {
            request_id,
            registration: self.cancellations.register(request_id),
        };
        call.check()?;
        Ok(call)
    }

    /// One step of a call that reads the dictionaries: checks cancellation, takes the session lock, checks again after
    /// the wait, and runs `f` with the call's token. Errors of the engine carry the request id. `f` must not call back
    /// into this session.
    fn run<T>(
        &self,
        call: &Call,
        f: impl FnOnce(&LookupSession, &CancellationToken) -> Result<T, Error>,
    ) -> Result<T, ContractError> {
        self.run_contract(call, |session, call| {
            f(session, &call.registration.token).map_err(|error| call.error(error))
        })
    }

    /// [`Self::run`] for a step that fails with contract errors already, such as one that converts ids.
    fn run_contract<T>(
        &self,
        call: &Call,
        f: impl FnOnce(&LookupSession, &Call) -> Result<T, ContractError>,
    ) -> Result<T, ContractError> {
        call.check()?;
        let session = self.lock_session();
        call.check()?;
        f(&session, call)
    }

    /// Reads the `index.json` metadata of a pinned snapshot.
    pub fn metadata(&self, request: &MetadataRequest) -> Result<MetadataResponse, ContractError> {
        let call = self.call(request.request_id)?;
        let snapshot =
            SnapshotId::from_str(&request.snapshot_id).map_err(|error| call.error(error))?;
        let metadata = self.run(&call, |session, _| {
            session
                .metadata(&snapshot)
                .map(|metadata| DictionaryMetadata::from_engine(&snapshot, metadata))
        })?;
        Ok(MetadataResponse {
            request_id: request.request_id,
            metadata,
        })
    }

    /// Looks up entries matching `request.query` exactly by term or reading.
    pub fn lookup_exact(
        &self,
        request: &ExactLookupRequest,
    ) -> Result<ExactLookupResponse, ContractError> {
        limits::text(&request.query, request.request_id)?;
        let call = self.call(request.request_id)?;
        let results = self.run(&call, |session, _| {
            session.lookup_exact(&request.query, request.limit)
        })?;
        Ok(ExactLookupResponse {
            request_id: request.request_id,
            hits: results.hits.iter().map(LookupHit::from).collect(),
            truncated: results.truncated,
        })
    }

    /// Scans direct prefix matches in `request.text` starting at `request.position`.
    pub fn lookup_at(&self, request: &LookupAtRequest) -> Result<LookupAtResponse, ContractError> {
        limits::text(&request.text, request.request_id)?;
        let call = self.call(request.request_id)?;
        let map = TextCoordinateMap::new(&request.text);
        let (utf8_offset, resolved_position) = resolve_tap_position(
            &map,
            request.position,
            request.unit,
            Some(request.request_id),
        )?;
        let text_utf8_len = checked_u32_offset(map.utf8_len(), Some(request.request_id))?;
        let text_utf16_len = checked_u32_offset(map.utf16_len(), Some(request.request_id))?;
        let results = self.run(&call, |session, token| {
            session.lookup_at(&request.text, utf8_offset, &request.options, token)
        })?;
        let mut hits = Vec::with_capacity(results.hits.len());
        for found in &results.hits {
            hits.push(LookupAtHit {
                hit: LookupHit::from(&found.hit),
                span: map_dual_span(&map, found.span, Some(request.request_id))?,
            });
        }
        Ok(LookupAtResponse {
            request_id: request.request_id,
            resolved_position,
            text_utf8_len,
            text_utf16_len,
            hits,
            limits_reached: results.limits_reached,
            candidates_searched: results.candidates_searched,
        })
    }

    /// Runs Japanese normalization and deinflection lookup over the whole `request.query`.
    pub fn lookup_japanese(
        &self,
        request: &JapaneseLookupRequest,
    ) -> Result<JapaneseLookupResponse, ContractError> {
        limits::text(&request.query, request.request_id)?;
        let call = self.call(request.request_id)?;
        let map = TextCoordinateMap::new(&request.query);
        let text_utf8_len = checked_u32_offset(map.utf8_len(), Some(request.request_id))?;
        let text_utf16_len = checked_u32_offset(map.utf16_len(), Some(request.request_id))?;
        let results = self.run(&call, |session, token| {
            session.lookup_japanese(&request.query, &request.options, token)
        })?;
        let (hits, limits_reached, stats, context) =
            convert_japanese_results(&map, results, request.request_id)?;
        Ok(JapaneseLookupResponse {
            request_id: request.request_id,
            text_utf8_len,
            text_utf16_len,
            hits,
            limits_reached,
            stats,
            context,
        })
    }

    /// Runs Japanese normalization and deinflection lookup at `request.position` in `request.text`.
    pub fn lookup_japanese_at(
        &self,
        request: &JapaneseLookupAtRequest,
    ) -> Result<JapaneseLookupAtResponse, ContractError> {
        limits::text(&request.text, request.request_id)?;
        let map = TextCoordinateMap::new(&request.text);
        let call = self.call(request.request_id)?;
        self.japanese_at(
            &call,
            &request.text,
            (request.position, request.unit),
            &request.options,
            &map,
        )
    }

    /// The position lookup that [`Self::lookup_japanese_at`] and the reader lookups share; `map` is the coordinate map
    /// of `text`.
    fn japanese_at(
        &self,
        call: &Call,
        text: &str,
        position: (u32, CoordinateUnit),
        options: &JapaneseLookupOptions,
        map: &TextCoordinateMap,
    ) -> Result<JapaneseLookupAtResponse, ContractError> {
        let request_id = call.request_id;
        let (utf8_offset, resolved_position) =
            resolve_tap_position(map, position.0, position.1, Some(request_id))?;
        let text_utf8_len = checked_u32_offset(map.utf8_len(), Some(request_id))?;
        let text_utf16_len = checked_u32_offset(map.utf16_len(), Some(request_id))?;
        let results = self.run(call, |session, token| {
            session.lookup_japanese_at(text, TextPosition::Utf8(utf8_offset), options, token)
        })?;
        let (hits, limits_reached, stats, context) =
            convert_japanese_results(map, results, request_id)?;
        Ok(JapaneseLookupAtResponse {
            request_id,
            resolved_position,
            text_utf8_len,
            text_utf16_len,
            hits,
            limits_reached,
            stats,
            context,
        })
    }

    /// The tokens of `request.text` with their readings. The analysis is the one a tap of the same text uses, so a
    /// reader that taps and then asks for the tokens analyzes once. An analyzer failure is an error here, because the
    /// caller asked for the tokens themselves: an empty list means the session has no analyzer.
    pub fn analyze_text(
        &self,
        request: &AnalyzeTextRequest,
    ) -> Result<AnalyzeTextResponse, ContractError> {
        limits::text(&request.text, request.request_id)?;
        let call = self.call(request.request_id)?;
        let (has_analyzer, analysis) = self.run(&call, |session, _| {
            if session.context_analyzer().is_none() {
                return Ok((false, None));
            }
            Ok((true, session.analyze_text(&request.text, false)?))
        })?;
        if !has_analyzer {
            return Ok(AnalyzeTextResponse {
                request_id: request.request_id,
                tokens: Vec::new(),
            });
        }
        let Some(analysis) = analysis else {
            return Err(call.error(Error::ContextAnalysis(
                "the analyzer could not analyze the text".into(),
            )));
        };
        let map = TextCoordinateMap::new(&request.text);
        let tokens = analysis
            .tokens()
            .iter()
            .map(|token| {
                call.check()?;
                let span = map_dual_span(&map, token.span, Some(request.request_id))?;
                Ok(analysis::info(token, span))
            })
            .collect::<Result<_, ContractError>>()?;
        Ok(AnalyzeTextResponse {
            request_id: request.request_id,
            tokens,
        })
    }

    /// Traverses outgoing `FormOf` links from `request.entry` within configured budgets.
    pub fn resolve_form_of(
        &self,
        request: &FormOfRequest,
    ) -> Result<FormOfResponse, ContractError> {
        let call = self.call(request.request_id)?;
        let entry_ref = request.entry.to_engine(Some(request.request_id))?;
        let resolution = self.run(&call, |session, token| {
            session.resolve_form_of(&entry_ref, &request.options, token)
        })?;
        let paths = resolution
            .paths
            .iter()
            .map(FormOfPath::from_engine)
            .collect();
        Ok(FormOfResponse {
            request_id: request.request_id,
            paths,
            limits_reached: resolution.limits_reached,
            links_read: resolution.links_read,
            targets_followed: resolution.targets_followed,
        })
    }

    /// Loads the Phase-2 article body for a single [`EntryRef`].
    pub fn load_article(&self, request: &ArticleRequest) -> Result<ArticleResponse, ContractError> {
        let call = self.call(request.request_id)?;
        let entry_ref = request.entry.to_engine(Some(request.request_id))?;
        let entry = self.run(&call, |session, _| session.load_article(&entry_ref))?;
        Ok(ArticleResponse {
            request_id: request.request_id,
            article: Article::from_engine(&request.entry, &entry),
        })
    }

    /// Loads raw bytes for a resource file stored in a pinned snapshot.
    pub fn load_resource(
        &self,
        request: &ResourceRequest,
    ) -> Result<ResourceResponse, ContractError> {
        let call = self.call(request.request_id)?;
        let snapshot =
            SnapshotId::from_str(&request.snapshot_id).map_err(|error| call.error(error))?;
        let bytes = self.run(&call, |session, _| {
            session.load_resource(&snapshot, &request.path)
        })?;
        Ok(ResourceResponse {
            request_id: request.request_id,
            snapshot_id: request.snapshot_id.clone(),
            path: request.path.clone(),
            bytes,
        })
    }

    /// Frequency, pitch and IPA data for each key, in key order.
    pub fn term_meta(&self, request: &TermMetaRequest) -> Result<TermMetaResponse, ContractError> {
        let call = self.call(request.request_id)?;
        let items = self.run_contract(&call, |session, call| {
            term_meta(session, call, &request.keys)
        })?;
        Ok(TermMetaResponse {
            request_id: request.request_id,
            items,
        })
    }

    /// Tag definitions of one pinned snapshot; empty when the dictionary had no `tag_bank`.
    pub fn tags(&self, request: &TagsRequest) -> Result<TagsResponse, ContractError> {
        let call = self.call(request.request_id)?;
        let tags = self.run_contract(&call, |session, call| {
            snapshot_tags(session, call, &request.snapshot_id)
        })?;
        Ok(TagsResponse {
            request_id: request.request_id,
            tags,
        })
    }

    /// Loads several articles under one lock; the first failure aborts the call.
    pub fn load_articles(
        &self,
        request: &ArticlesRequest,
    ) -> Result<ArticlesResponse, ContractError> {
        let call = self.call(request.request_id)?;
        let articles = self.run_contract(&call, |session, call| {
            load_articles(session, call, &request.entries)
        })?;
        Ok(ArticlesResponse {
            request_id: request.request_id,
            articles,
        })
    }

    pub(super) fn lock_session(&self) -> std::sync::MutexGuard<'_, LookupSession> {
        self.session
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

type JapaneseParts = (
    Vec<JapaneseLookupHit>,
    Vec<crate::JapaneseLookupLimit>,
    crate::JapaneseLookupStats,
    Option<crate::ContextRanking>,
);

/// The part of a Japanese lookup response that the query and the position variants share.
fn convert_japanese_results(
    map: &TextCoordinateMap,
    results: crate::JapaneseLookupResults,
    request_id: u64,
) -> Result<JapaneseParts, ContractError> {
    let mut hits = Vec::with_capacity(results.hits.len());
    for found in &results.hits {
        hits.push(convert_japanese_hit(map, found, Some(request_id))?);
    }
    Ok((hits, results.limits_reached, results.stats, results.context))
}

pub(crate) fn convert_japanese_hit(
    map: &TextCoordinateMap,
    found: &native::JapaneseLookupHit,
    request_id: Option<u64>,
) -> Result<JapaneseLookupHit, ContractError> {
    let mut form_of = Vec::with_capacity(found.form_of.len());
    for path in &found.form_of {
        form_of.push(FormOfPath::from_engine(path));
    }
    Ok(JapaneseLookupHit {
        hit: LookupHit::from(&found.hit),
        span: map_dual_span(map, found.span, request_id)?,
        normalizations: found.normalizations.clone(),
        transformations: found.transformations.clone(),
        form_of,
    })
}

/// One public call of a [`HostSession`]: its registration with the cancellation registry lives as long as the call.
struct Call {
    request_id: u64,
    registration: RequestRegistration,
}

impl Call {
    fn error(&self, error: Error) -> ContractError {
        ContractError::from_engine(Some(self.request_id), error)
    }

    fn check(&self) -> Result<(), ContractError> {
        self.registration
            .token
            .check()
            .map_err(|error| self.error(error))
    }
}

fn term_meta(
    session: &LookupSession,
    call: &Call,
    keys: &[TermKey],
) -> Result<Vec<TermMeta>, ContractError> {
    let found = session.term_meta(keys).map_err(|error| call.error(error))?;
    Ok(keys
        .iter()
        .zip(found)
        .map(|(key, meta)| TermMeta::from_engine(key, meta))
        .collect())
}

fn snapshot_tags(
    session: &LookupSession,
    call: &Call,
    snapshot_id: &str,
) -> Result<Vec<Tag>, ContractError> {
    let snapshot = SnapshotId::from_str(snapshot_id).map_err(|error| call.error(error))?;
    Ok(session
        .tags(&snapshot)
        .map_err(|error| call.error(error))?
        .into_iter()
        .map(Tag::from)
        .collect())
}

/// The articles of `entries`, checking cancellation before each one.
fn load_articles(
    session: &LookupSession,
    call: &Call,
    entries: &[EntryRef],
) -> Result<Vec<Article>, ContractError> {
    let mut articles = Vec::with_capacity(entries.len());
    for entry in entries {
        call.check()?;
        let reference = entry.to_engine(Some(call.request_id))?;
        let loaded = session
            .load_article(&reference)
            .map_err(|error| call.error(error))?;
        articles.push(Article::from_engine(entry, &loaded));
    }
    Ok(articles)
}
