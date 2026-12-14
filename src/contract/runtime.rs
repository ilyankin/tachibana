//! Thread-safe host engine and pinned sessions.

use super::{
    AnalyzeTextRequest, AnalyzeTextResponse, Article, ArticleRequest, ArticleResponse,
    ArticlesRequest, ArticlesResponse, ContractError, CoordinateUnit, DictionaryInfo, DualSpan,
    EntryRef, ExactLookupRequest, ExactLookupResponse, FormOfPath, FormOfRequest, FormOfResponse,
    JapaneseLookupAtRequest, JapaneseLookupAtResponse, JapaneseLookupHit, JapaneseLookupRequest,
    JapaneseLookupResponse, LookupAtHit, LookupAtRequest, LookupAtResponse, LookupHit, Metadata,
    MetadataRequest, MetadataResponse, ReaderCard, ReaderCardsResponse, ReaderLookupOptions,
    ReaderLookupRequest, ReaderLookupResponse, ReaderWord, ResourceRequest, ResourceResponse, Tag,
    TagsRequest, TagsResponse, TermMeta, TermMetaRequest, TermMetaResponse, analysis, limits,
};
use super::{
    cancellation::{CancellationRegistry, RequestRegistration},
    coordinates::{checked_u32_offset, map_dual_span, map_span, resolve_tap_position},
    reader::reader_card,
};
use crate as native;
use crate::{
    AnalyzedToken, CancellationToken, ContextAnalyzer, ContextPromotion, Engine, Error,
    FrequencyMode, FrequencySource, JapaneseLookupOptions, LookupSession, SnapshotId, TermKey,
    TextCoordinateMap, TextPosition, Utf8Span,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    fmt,
    path::Path,
    str::FromStr,
    sync::{Arc, Mutex},
};

/// Entries fetched for the lemma or the normalized form of a token the dictionaries have no card for.
const LEMMA_LOOKUP_HITS: u32 = 64;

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

    /// The options of a reader tap in this session: `options` resolved against the attached context analyzer and
    /// frequency dictionary.
    pub fn reader_options(&self, options: &ReaderLookupOptions) -> JapaneseLookupOptions {
        let session = self.lock_session();
        options.resolve(
            session.context_analyzer().is_some(),
            session.frequency_dictionary().is_some(),
        )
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
                .map(|metadata| Metadata::from_engine(&snapshot, metadata))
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

    /// A tap in the reader with the request's options: the hits grouped into cards by headword and reading, and the
    /// span of the first card to highlight.
    pub fn lookup_reader(
        &self,
        request: &ReaderLookupRequest,
    ) -> Result<ReaderLookupResponse, ContractError> {
        limits::reader(request)?;
        let map = TextCoordinateMap::new(&request.text);
        let call = self.call(request.request_id)?;
        let options = self.reader_options(&request.options.clone().unwrap_or_default());
        self.reader_words(&call, request, &options, &map)
    }

    /// The cards' words of a reader tap: the hits of the position lookup grouped by headword and reading, in the
    /// order of the ruby of the request.
    fn reader_words(
        &self,
        call: &Call,
        request: &ReaderLookupRequest,
        options: &JapaneseLookupOptions,
        map: &TextCoordinateMap,
    ) -> Result<ReaderLookupResponse, ContractError> {
        let ruby = request
            .ruby
            .iter()
            .map(|ruby| {
                map_span(map, ruby.base, request.unit, request.request_id)
                    .map(|base| (base, ruby.reading.as_str()))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let response = self.japanese_at(
            call,
            &request.text,
            (request.position, request.unit),
            options,
            map,
        )?;
        ReaderLookupResponse::from_lookup(response, &request.text, &ruby)
    }

    /// A tap in the reader with its cards built: [`Self::lookup_reader`], then the articles of every hit, the
    /// metadata of every card and the tags of every dictionary involved. A reader shows the result as it is; the two
    /// phases stay available for hosts that load articles on demand.
    pub fn lookup_reader_cards(
        &self,
        request: &ReaderLookupRequest,
    ) -> Result<ReaderCardsResponse, ContractError> {
        limits::reader(request)?;
        let map = TextCoordinateMap::new(&request.text);
        // One registration for the whole call: a cancellation that arrives during any step stops the next ones.
        let call = self.call(request.request_id)?;
        let options = self.reader_options(&request.options.clone().unwrap_or_default());
        let found = self.reader_words(&call, request, &options, &map)?;
        let request_id = request.request_id;
        // The analyzer shapes the cards only when the profile ranks by context: `Extended` and `Recall` keep the
        // cards of the dictionaries as the search found them.
        let with_analyzer = options.context.rerank && found.context.is_some();
        let mut highlight = found.highlight;
        let mut token_info = None;
        // Only the contextual profile uses the analyzer's word; the other profiles keep the dictionaries' cards and
        // leave `token` empty, so they do not analyze the text at all.
        let tapped = if with_analyzer {
            self.tapped_token(&call, request, &map)?
        } else {
            None
        };
        let expression_first = found.context.as_ref().is_some_and(|ranking| {
            ranking
                .promotions
                .contains(&ContextPromotion::DictionaryExpressionAtStart)
        });
        let polite = tapped.as_ref().filter(|t| {
            options.context.drop_particle_homophones
                && !expression_first
                && !t.oov
                && t.is_polite_stem()
        });
        let mut cards = self.cards_for(&call, found.words, polite)?;
        if let Some(ref token) = tapped {
            let span = map_dual_span(&map, token.span, Some(request_id))?;
            if !token.oov {
                analysis::drop_inflected_cards(&mut cards, token);
                if polite.is_none() && !analysis::covers_token(&cards, token) {
                    // No card spans the analyzer's word. The cards for its normalized form or lemma lead; after
                    // them come the fragments of the token that the analyzer also sees as units.
                    let units = self.nested_unit_spans(&call, request, token)?;
                    analysis::keep_unit_fragments(&mut cards, &units);
                    let mut own = self.cards_for_lemma(&call, token, span)?;
                    own.append(&mut cards);
                    cards = own;
                }
                if options.context.drop_particle_homophones && token.is_grammatical() {
                    let analyzed = self.analysis(&call, request)?;
                    let tokens = analyzed
                        .as_ref()
                        .map_or(&[][..], |analyzed| &analyzed.tokens);
                    analysis::drop_particle_homophones(
                        &mut cards,
                        &request.text,
                        token,
                        tokens,
                        expression_first,
                    );
                    if let Some(auxiliary) = polite {
                        self.prefer_auxiliary_lemma(&call, auxiliary, span, &mut cards)?;
                    }
                }
                analysis::add_tags(&mut cards, token);
                highlight = cards.first().map(|card| card.word.span);
            }
            highlight = highlight.or(Some(span));
            token_info = Some(analysis::info(token, span));
        }
        Ok(ReaderCardsResponse {
            request_id: found.request_id,
            resolved_position: found.resolved_position,
            highlight,
            cards,
            limits_reached: found.limits_reached,
            context: found.context,
            token: token_info,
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
            .tokens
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

    /// The analysis of `request.text`, the same cached one as [`Self::tapped_token`] uses; `None` when it fails.
    fn analysis(
        &self,
        call: &Call,
        request: &ReaderLookupRequest,
    ) -> Result<Option<Arc<native::ContextAnalysis>>, ContractError> {
        self.run(call, |session, _| {
            session.analyze_text(&request.text, false)
        })
    }

    /// The analyzer's token under the tap. `None` without an analyzer, when the analysis fails, when the tap is outside
    /// every token and on a symbol.
    fn tapped_token(
        &self,
        call: &Call,
        request: &ReaderLookupRequest,
        map: &TextCoordinateMap,
    ) -> Result<Option<AnalyzedToken>, ContractError> {
        let Some(analysis) = self.run(call, |session, _| {
            session.analyze_text(&request.text, false)
        })?
        else {
            return Ok(None);
        };
        let (tap, _) = resolve_tap_position(
            map,
            request.position,
            request.unit,
            Some(request.request_id),
        )?;
        Ok(analysis
            .tokens
            .iter()
            .find(|token| {
                token.span.start().get() <= tap.get() && tap.get() < token.span.end().get()
            })
            .filter(|token| analysis::has_word(token))
            .cloned())
    }

    /// The spans of the analyzer's nested A and B units inside `token`; empty for an analyzer without units.
    fn nested_unit_spans(
        &self,
        call: &Call,
        request: &ReaderLookupRequest,
        token: &AnalyzedToken,
    ) -> Result<Vec<Utf8Span>, ContractError> {
        let analysis = self.run(call, |session, _| session.analyze_text(&request.text, true))?;
        Ok(analysis
            .iter()
            .flat_map(|analysis| &analysis.units)
            .filter(|unit| unit.parent == token.span)
            .flat_map(|unit| unit.tokens.iter().map(|part| part.span))
            .collect())
    }

    /// A covering homophone blocks ordinary lemma recovery. Even a literal stem like まし may name a
    /// different entry. Prefer the auxiliary on the original span and reuse its card when already present.
    fn prefer_auxiliary_lemma(
        &self,
        call: &Call,
        token: &AnalyzedToken,
        span: DualSpan,
        cards: &mut Vec<ReaderCard>,
    ) -> Result<(), ContractError> {
        if let Some(index) = cards
            .iter()
            .position(|c| c.word.term == token.lemma && c.word.span == span)
        {
            cards[..=index].rotate_right(1);
        } else {
            let mut lemma =
                self.cards_for_exact_term(call, &token.lemma, &token.lemma, span, Some(token))?;
            if !lemma.is_empty() {
                lemma.append(cards);
                *cards = lemma;
            }
        }
        Ok(())
    }

    /// The cards of the dictionaries for the analyzer's normalized form or lemma of the token, whichever of them
    /// differs from the surface and has an entry; the highlight is the token.
    fn cards_for_lemma(
        &self,
        call: &Call,
        token: &AnalyzedToken,
        span: DualSpan,
    ) -> Result<Vec<ReaderCard>, ContractError> {
        let reading = analysis::form_reading(token);
        let mut terms = Vec::new();
        for term in [&token.normalized, &token.lemma] {
            if !term.is_empty() && *term != token.surface && !terms.contains(&term) {
                terms.push(term);
            }
        }
        for term in terms {
            let cards = self.cards_for_exact_term(call, term, &reading, span, None)?;
            if !cards.is_empty() {
                return Ok(cards);
            }
        }
        Ok(Vec::new())
    }

    /// One card per reading of the entries whose headword is exactly `term`, the reading `preferred_reading` first.
    fn cards_for_exact_term(
        &self,
        call: &Call,
        term: &str,
        preferred_reading: &str,
        span: DualSpan,
        auxiliary: Option<&AnalyzedToken>,
    ) -> Result<Vec<ReaderCard>, ContractError> {
        let hits = self.run(call, |session, _| {
            session.lookup_headword(term, LEMMA_LOOKUP_HITS)
        })?;
        let hits: Vec<LookupHit> = hits.hits.iter().map(LookupHit::from).collect();
        let mut readings: Vec<&str> = Vec::new();
        for hit in &hits {
            if !readings.contains(&hit.reading.as_str()) {
                readings.push(&hit.reading);
            }
        }
        // Stable: the readings keep the order of the hits, the preferred one moves to the front.
        readings.sort_by_key(|reading| *reading != preferred_reading);
        if readings.is_empty() {
            return Ok(Vec::new());
        }
        let words: Vec<ReaderWord> = readings
            .into_iter()
            .map(|reading| ReaderWord {
                term: term.to_owned(),
                reading: reading.to_owned(),
                span,
                hits: hits
                    .iter()
                    .filter(|hit| hit.reading == reading)
                    .map(|hit| JapaneseLookupHit {
                        hit: hit.clone(),
                        span,
                        normalizations: Vec::new(),
                        transformations: Vec::new(),
                        form_of: Vec::new(),
                    })
                    .collect(),
            })
            .collect();
        self.cards_for(call, words, auxiliary)
    }

    /// The cards of `words`: the articles of their hits, the tag banks of the dictionaries involved and the metadata
    /// of each word, read under one lock.
    fn cards_for(
        &self,
        call: &Call,
        words: Vec<ReaderWord>,
        auxiliary: Option<&AnalyzedToken>,
    ) -> Result<Vec<ReaderCard>, ContractError> {
        let references: Vec<EntryRef> = words
            .iter()
            .flat_map(|word| word.hits.iter().map(|hit| hit.hit.entry.clone()))
            .collect();
        let keys: Vec<TermKey> = words
            .iter()
            .map(|word| TermKey {
                term: word.term.clone(),
                reading: word.reading.clone(),
            })
            .collect();
        let (articles, meta, banks) = self.run_contract(call, |session, call| {
            let articles = load_articles(session, call, &references)?;
            let meta = term_meta(session, call, &keys)?;
            let mut banks: HashMap<String, Vec<Tag>> = HashMap::new();
            for reference in &references {
                if !banks.contains_key(&reference.snapshot_id) {
                    let bank = snapshot_tags(session, call, &reference.snapshot_id)?;
                    banks.insert(reference.snapshot_id.clone(), bank);
                }
            }
            Ok((articles, meta, banks))
        })?;
        let articles: HashMap<EntryRef, Article> = articles
            .into_iter()
            .map(|article| (article.entry.clone(), article))
            .collect();
        Ok(words
            .into_iter()
            .zip(meta)
            .filter_map(|(mut word, meta)| {
                // Filter before grouping so a mixed headword never inherits a rejected article's hits or tags.
                if auxiliary.is_some_and(|token| word.term == token.lemma) {
                    word.hits.retain(|hit| {
                        let entry = &hit.hit.entry;
                        analysis::allows_auxiliary(&articles[entry], &banks[&entry.snapshot_id])
                    });
                    if word.hits.is_empty() {
                        return None;
                    }
                }
                Some(reader_card(
                    &self.dictionaries,
                    word,
                    meta,
                    &articles,
                    &banks,
                ))
            })
            .collect())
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
    pub fn articles(&self, request: &ArticlesRequest) -> Result<ArticlesResponse, ContractError> {
        let call = self.call(request.request_id)?;
        let articles = self.run_contract(&call, |session, call| {
            load_articles(session, call, &request.entries)
        })?;
        Ok(ArticlesResponse {
            request_id: request.request_id,
            articles,
        })
    }

    fn lock_session(&self) -> std::sync::MutexGuard<'_, LookupSession> {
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

fn convert_japanese_hit(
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
