//! Thread-safe host engine and pinned sessions.

use super::{
    AnalyzeTextRequest, AnalyzeTextResponse, ArticleRequest, ArticleResponse, ContractArticle,
    ContractDictionaryInfo, ContractEntryRef, ContractError, ContractFormOfPath,
    ContractJapaneseLookupHit, ContractJapaneseLookupOptions, ContractLookupHit, ContractMetadata,
    ContractReaderCard, ContractReaderWord, ContractTag, ContractTermMeta, ContractTextLookupHit,
    CoordinateUnit, DualOffset, DualSpan, ExactLookupRequest, ExactLookupResponse, FormOfRequest,
    FormOfResponse, JapaneseLookupResponse, JapanesePositionLookupRequest,
    JapaneseQueryLookupRequest, MetadataRequest, MetadataResponse, ReaderCardsResponse,
    ReaderLookupConfig, ReaderLookupRequest, ReaderLookupResponse, ResourceRequest,
    ResourceResponse, TermKey, TextPositionLookupRequest, TextPositionLookupResponse, analysis,
    limits,
};
use super::{
    cancellation::CancellationRegistry,
    coordinates::{
        checked_u32_counter, checked_u32_offset, map_dual_span, map_span, resolve_tap_position,
    },
    reader::reader_card,
};
use crate::{
    AnalyzedToken, ContextAnalyzer, Engine, Error, FormOfOptions, FrequencyMode, JapaneseLookupHit,
    LookupAtOptions, LookupSession, SnapshotId, TextCoordinateMap, Utf8Span,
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

/// Optional components a host attaches when it opens an installation by path. Frequencies are not among them: a host
/// installs the frequency dictionary and selects it with [`HostEngine::with_installed_frequency_dictionary`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
pub struct HostEngineConfig {
    /// Sudachi system dictionary (`system_*.dic`); required by `context_ranking`.
    /// A library built without the `sudachi` feature rejects it with `ContextAnalysis`.
    #[serde(default)]
    pub sudachi_dictionary: Option<String>,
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

impl HostEngine {
    /// Explicitly scans the catalog and all active snapshots, including disabled dictionaries.
    pub fn verify_integrity(&self) -> Result<u64, ContractError> {
        self.engine
            .verify_integrity()
            .map_err(|error| ContractError::from_engine(None, error))
    }

    pub fn open(root: impl AsRef<Path>) -> Result<Self, ContractError> {
        Self::open_with(root, &HostEngineConfig::default())
    }

    /// Opens an installation with the context analyzer that [`ContractJapaneseLookupOptions::contextual`] requires.
    pub fn open_with(
        root: impl AsRef<Path>,
        config: &HostEngineConfig,
    ) -> Result<Self, ContractError> {
        let engine = Engine::open(root).map_err(|err| ContractError::from_engine(None, err))?;
        Self::configured(engine, config)
    }

    /// Opens an installation in a host's file store, such as a SQLite VFS of the browser. The paths of `config` are
    /// files of the host's file system; a browser leaves them empty.
    pub fn open_store_with(
        store: crate::HostStore,
        config: &HostEngineConfig,
    ) -> Result<Self, ContractError> {
        let engine =
            Engine::open_store(store).map_err(|err| ContractError::from_engine(None, err))?;
        Self::configured(engine, config)
    }

    fn configured(mut engine: Engine, config: &HostEngineConfig) -> Result<Self, ContractError> {
        if let Some(path) = &config.sudachi_dictionary {
            let analyzer =
                open_sudachi(path).map_err(|err| ContractError::from_engine(None, err))?;
            engine = engine.with_context_analyzer(analyzer);
        }
        Ok(Self::from_engine(engine))
    }

    pub fn from_engine(engine: Engine) -> Self {
        Self {
            engine,
            cancellations: Arc::new(CancellationRegistry::default()),
        }
    }

    /// Select an enabled installed frequency dictionary at session creation; `None` uses installation order.
    /// A missing, disabled or unsuitable preference falls back to the first usable enabled dictionary.
    pub fn with_installed_frequency_dictionary(
        mut self,
        preferred: Option<&str>,
    ) -> Result<Self, ContractError> {
        let preferred = preferred
            .map(str::parse)
            .transpose()
            .map_err(|err| ContractError::from_engine(None, err))?;
        self.engine = self.engine.with_installed_frequency_dictionary(preferred);
        Ok(self)
    }

    /// Prefer an installed frequency dictionary and read its values in `mode`, overriding its declared direction.
    /// A disabled or unusable preference falls back to a dictionary with its own declared direction.
    pub fn with_installed_frequency_dictionary_with_mode(
        mut self,
        preferred: &str,
        mode: FrequencyMode,
    ) -> Result<Self, ContractError> {
        let preferred = preferred
            .parse()
            .map_err(|err| ContractError::from_engine(None, err))?;
        self.engine = self
            .engine
            .with_installed_frequency_dictionary_with_mode(preferred, mode);
        Ok(self)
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
    dictionaries: Vec<ContractDictionaryInfo>,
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
        let dictionaries = session
            .dictionaries()
            .map(ContractDictionaryInfo::from)
            .collect();
        Self {
            session: Mutex::new(session),
            dictionaries,
            cancellations,
        }
    }

    /// Pinned dictionary snapshots visible to this session.
    pub fn dictionaries(&self) -> Vec<ContractDictionaryInfo> {
        self.dictionaries.clone()
    }

    /// Whether guarded frequency ranking is available in this pinned session.
    pub fn has_frequency_dictionary(&self) -> bool {
        self.lock_session().frequency_dictionary().is_some()
    }

    /// The options of a reader tap in this session: [`ContractJapaneseLookupOptions::reader`] for the attached context
    /// analyzer and frequency dictionary.
    pub fn reader_options(&self) -> ContractJapaneseLookupOptions {
        self.reader_options_with(&ReaderLookupConfig::default())
    }

    /// Resolve a client's reader policy against the analyzer and frequency dictionary attached to this session.
    pub fn reader_options_with(
        &self,
        config: &ReaderLookupConfig,
    ) -> ContractJapaneseLookupOptions {
        let session = self.lock_session();
        config.options(
            session.context_analyzer().is_some(),
            session.frequency_dictionary().is_some(),
        )
    }

    /// Cancels an in-flight or upcoming request by its `request_id` without waiting
    /// on the session SQLite lock.
    pub fn cancel(&self, request_id: u64) -> bool {
        self.cancellations.cancel(request_id)
    }

    pub fn metadata(&self, request: &MetadataRequest) -> Result<MetadataResponse, ContractError> {
        let registration = self.cancellations.register(request.request_id);
        registration
            .token
            .check()
            .map_err(|err| ContractError::from_engine(Some(request.request_id), err))?;
        let snapshot = SnapshotId::from_str(&request.snapshot_id)
            .map_err(|err| ContractError::from_engine(Some(request.request_id), err))?;
        let session = self.lock_session();
        let metadata = session
            .metadata(&snapshot)
            .map_err(|err| ContractError::from_engine(Some(request.request_id), err))?;
        Ok(MetadataResponse {
            request_id: request.request_id,
            metadata: ContractMetadata::from_engine(&snapshot, metadata),
        })
    }

    pub fn lookup_exact(
        &self,
        request: &ExactLookupRequest,
    ) -> Result<ExactLookupResponse, ContractError> {
        limits::text(&request.query, request.request_id)?;
        let registration = self.cancellations.register(request.request_id);
        registration
            .token
            .check()
            .map_err(|err| ContractError::from_engine(Some(request.request_id), err))?;
        let mut session = self.lock_session();
        registration
            .token
            .check()
            .map_err(|err| ContractError::from_engine(Some(request.request_id), err))?;
        let results = session
            .lookup_exact(&request.query, request.limit as usize)
            .map_err(|err| ContractError::from_engine(Some(request.request_id), err))?;
        Ok(ExactLookupResponse {
            request_id: request.request_id,
            hits: results.hits.iter().map(ContractLookupHit::from).collect(),
            truncated: results.truncated,
        })
    }

    pub fn lookup_at(
        &self,
        request: &TextPositionLookupRequest,
    ) -> Result<TextPositionLookupResponse, ContractError> {
        limits::text(&request.text, request.request_id)?;
        let registration = self.cancellations.register(request.request_id);
        registration
            .token
            .check()
            .map_err(|err| ContractError::from_engine(Some(request.request_id), err))?;
        let map = TextCoordinateMap::new(&request.text);
        let (utf8_offset, resolved_position) = resolve_tap_position(
            &map,
            request.position,
            request.unit,
            Some(request.request_id),
        )?;
        let text_utf8_len = checked_u32_offset(map.utf8_len(), Some(request.request_id))?;
        let text_utf16_len = checked_u32_offset(map.utf16_len(), Some(request.request_id))?;

        let options = LookupAtOptions {
            limit: request.options.limit as usize,
            max_word_chars: request.options.max_word_chars as usize,
            max_candidates: request.options.max_candidates as usize,
            cancellation: registration.token.clone(),
        };

        let mut session = self.lock_session();
        let results = session
            .lookup_at(&request.text, utf8_offset, &options)
            .map_err(|err| ContractError::from_engine(Some(request.request_id), err))?;
        let truncated = results.truncated();
        let mut hits = Vec::with_capacity(results.hits.len());
        for found in &results.hits {
            hits.push(ContractTextLookupHit {
                hit: ContractLookupHit::from(&found.hit),
                span: map_dual_span(&map, found.span, Some(request.request_id))?,
            });
        }
        Ok(TextPositionLookupResponse {
            request_id: request.request_id,
            resolved_position,
            text_utf8_len,
            text_utf16_len,
            hits,
            limits_reached: results.limits_reached,
            candidates_searched: checked_u32_counter(
                results.candidates_searched,
                Some(request.request_id),
            )?,
            truncated,
        })
    }

    pub fn lookup_japanese(
        &self,
        request: &JapaneseQueryLookupRequest,
    ) -> Result<JapaneseLookupResponse, ContractError> {
        limits::text(&request.query, request.request_id)?;
        let registration = self.cancellations.register(request.request_id);
        registration
            .token
            .check()
            .map_err(|err| ContractError::from_engine(Some(request.request_id), err))?;
        let map = TextCoordinateMap::new(&request.query);
        let text_utf8_len = checked_u32_offset(map.utf8_len(), Some(request.request_id))?;
        let text_utf16_len = checked_u32_offset(map.utf16_len(), Some(request.request_id))?;
        let options = request.options.to_engine(registration.token.clone());

        let mut session = self.lock_session();
        let results = session
            .lookup_japanese(&request.query, &options)
            .map_err(|err| ContractError::from_engine(Some(request.request_id), err))?;
        build_japanese_response(
            request.request_id,
            None,
            text_utf8_len,
            text_utf16_len,
            &map,
            results,
        )
    }

    pub fn lookup_japanese_at(
        &self,
        request: &JapanesePositionLookupRequest,
    ) -> Result<JapaneseLookupResponse, ContractError> {
        limits::text(&request.text, request.request_id)?;
        let map = TextCoordinateMap::new(&request.text);
        self.lookup_japanese_at_mapped(
            request.request_id,
            &request.text,
            (request.position, request.unit),
            &request.options,
            &map,
        )
    }

    fn lookup_japanese_at_mapped(
        &self,
        request_id: u64,
        text: &str,
        position: (u32, CoordinateUnit),
        options: &ContractJapaneseLookupOptions,
        map: &TextCoordinateMap,
    ) -> Result<JapaneseLookupResponse, ContractError> {
        let registration = self.cancellations.register(request_id);
        registration
            .token
            .check()
            .map_err(|err| ContractError::from_engine(Some(request_id), err))?;
        let (utf8_offset, resolved_position) =
            resolve_tap_position(map, position.0, position.1, Some(request_id))?;
        let text_utf8_len = checked_u32_offset(map.utf8_len(), Some(request_id))?;
        let text_utf16_len = checked_u32_offset(map.utf16_len(), Some(request_id))?;
        let options = options.to_engine(registration.token.clone());

        let mut session = self.lock_session();
        let results = session
            .lookup_japanese_at(text, utf8_offset, &options)
            .map_err(|err| ContractError::from_engine(Some(request_id), err))?;
        build_japanese_response(
            request_id,
            Some(resolved_position),
            text_utf8_len,
            text_utf16_len,
            map,
            results,
        )
    }

    /// A tap in the reader with [`Self::reader_options`]: the hits grouped into cards by headword and reading, and the
    /// span of the first card to highlight.
    pub fn lookup_reader_at(
        &self,
        request: &ReaderLookupRequest,
    ) -> Result<ReaderLookupResponse, ContractError> {
        self.lookup_reader_at_with(request, &ReaderLookupConfig::default())
    }

    /// A reader lookup with an explicit client policy; the request's text, coordinates and ruby stay unchanged.
    pub fn lookup_reader_at_with(
        &self,
        request: &ReaderLookupRequest,
        config: &ReaderLookupConfig,
    ) -> Result<ReaderLookupResponse, ContractError> {
        limits::reader(request)?;
        let map = TextCoordinateMap::new(&request.text);
        let ruby = request
            .ruby
            .iter()
            .map(|ruby| {
                map_span(&map, ruby.base, request.unit, request.request_id)
                    .map(|base| (base, ruby.reading.as_str()))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let response = self.lookup_japanese_at_mapped(
            request.request_id,
            &request.text,
            (request.position, request.unit),
            &self.reader_options_with(config),
            &map,
        )?;
        let resolved_position = response
            .resolved_position
            .expect("a position lookup resolves its position");
        ReaderLookupResponse::from_lookup(response, resolved_position, &request.text, &ruby)
    }

    /// A tap in the reader with its cards built: [`Self::lookup_reader_at`], then the articles of every hit, the
    /// metadata of every card and the tags of every dictionary involved. A reader shows the result as it is; the two
    /// phases stay available for hosts that load articles on demand.
    pub fn lookup_reader_cards(
        &self,
        request: &ReaderLookupRequest,
    ) -> Result<ReaderCardsResponse, ContractError> {
        self.lookup_reader_cards_with(request, &ReaderLookupConfig::default())
    }

    /// Build the same dictionary-neutral cards with a client-selected profile and hit limit.
    pub fn lookup_reader_cards_with(
        &self,
        request: &ReaderLookupRequest,
        config: &ReaderLookupConfig,
    ) -> Result<ReaderCardsResponse, ContractError> {
        let found = self.lookup_reader_at_with(request, config)?;
        let request_id = request.request_id;
        // The analyzer shapes the cards only when the profile ranks by context: `Extended` and `Recall` keep the
        // cards of the dictionaries as the search found them.
        let context_requested = self.reader_options_with(config).context_ranking;
        let with_analyzer = context_requested && found.context.is_some();
        let mut cards = self.cards_for(request_id, found.words)?;
        let mut highlight = found.highlight;
        let mut token_info = None;
        // Only the contextual profile uses the analyzer's word; the other profiles keep the dictionaries' cards and
        // leave `token` empty, so they do not analyze the text at all.
        let tapped = if with_analyzer {
            self.tapped_token(request)?
        } else {
            None
        };
        if let Some(TappedAnalysis {
            token: Some(token),
            map,
        }) = tapped
        {
            let span = map_dual_span(&map, token.span, Some(request_id))?;
            if !token.oov {
                analysis::drop_inflected_cards(&mut cards, &token);
                if !analysis::covers_token(&cards, &token) {
                    // No card spans the analyzer's word. The cards for its normalized form or lemma lead; after
                    // them come the fragments of the token that the analyzer also sees as units.
                    let units = self.nested_unit_spans(request, &token)?;
                    analysis::keep_unit_fragments(&mut cards, &units);
                    let mut own = self.cards_for_lemma(request_id, &token, span)?;
                    own.append(&mut cards);
                    cards = own;
                }
                analysis::add_tags(&mut cards, &token);
                highlight = cards.first().map(|card| card.word.span);
            }
            highlight = highlight.or(Some(span));
            token_info = Some(analysis::info(&token, span));
        }
        Ok(ReaderCardsResponse {
            request_id: found.request_id,
            resolved_position: found.resolved_position,
            highlight,
            cards,
            limits_reached: found.limits_reached,
            truncated: found.truncated,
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
        let registration = self.cancellations.register(request.request_id);
        let failed = |error| ContractError::from_engine(Some(request.request_id), error);
        registration.token.check().map_err(failed)?;
        let analysis = {
            let session = self.lock_session();
            if session.context_analyzer().is_none() {
                return Ok(AnalyzeTextResponse {
                    request_id: request.request_id,
                    tokens: Vec::new(),
                });
            }
            session.analyze_text(&request.text, false).map_err(failed)?
        };
        let Some(analysis) = analysis else {
            return Err(failed(Error::ContextAnalysis(
                "the analyzer could not analyze the text".into(),
            )));
        };
        let map = TextCoordinateMap::new(&request.text);
        let tokens = analysis
            .tokens
            .iter()
            .map(|token| {
                registration.token.check().map_err(failed)?;
                let span = map_dual_span(&map, token.span, Some(request.request_id))?;
                Ok(analysis::info(token, span))
            })
            .collect::<Result<_, ContractError>>()?;
        Ok(AnalyzeTextResponse {
            request_id: request.request_id,
            tokens,
        })
    }

    /// The analyzer's token under the tap, with the coordinate map of the text. `None` without an analyzer; the token is
    /// absent when the tap is outside every token or on a symbol.
    fn tapped_token(
        &self,
        request: &ReaderLookupRequest,
    ) -> Result<Option<TappedAnalysis>, ContractError> {
        let analysis = {
            let session = self.lock_session();
            if session.context_analyzer().is_none() {
                return Ok(None);
            }
            session
                .analyze_text(&request.text, false)
                .map_err(|err| ContractError::from_engine(Some(request.request_id), err))?
        };
        let Some(analysis) = analysis else {
            return Ok(None);
        };
        let map = TextCoordinateMap::new(&request.text);
        let (tap, _) = resolve_tap_position(
            &map,
            request.position,
            request.unit,
            Some(request.request_id),
        )?;
        let token = analysis
            .tokens
            .iter()
            .find(|token| {
                token.span.start().get() <= tap.get() && tap.get() < token.span.end().get()
            })
            .filter(|token| analysis::has_word(token))
            .cloned();
        Ok(Some(TappedAnalysis { token, map }))
    }

    /// The spans of the analyzer's nested A and B units inside `token`; empty for an analyzer without units.
    fn nested_unit_spans(
        &self,
        request: &ReaderLookupRequest,
        token: &AnalyzedToken,
    ) -> Result<Vec<Utf8Span>, ContractError> {
        let analysis = self
            .lock_session()
            .analyze_text(&request.text, true)
            .map_err(|err| ContractError::from_engine(Some(request.request_id), err))?;
        Ok(analysis
            .iter()
            .flat_map(|analysis| &analysis.units)
            .filter(|unit| unit.parent == token.span)
            .flat_map(|unit| unit.tokens.iter().map(|part| part.span))
            .collect())
    }

    /// The cards of the dictionaries for the analyzer's normalized form or lemma of the token, whichever of them
    /// differs from the surface and has an entry; the highlight is the token.
    fn cards_for_lemma(
        &self,
        request_id: u64,
        token: &AnalyzedToken,
        span: DualSpan,
    ) -> Result<Vec<ContractReaderCard>, ContractError> {
        let reading = analysis::form_reading(token);
        let mut terms = Vec::new();
        for term in [&token.normalized, &token.lemma] {
            if !term.is_empty() && *term != token.surface && !terms.contains(&term) {
                terms.push(term);
            }
        }
        for term in terms {
            let cards = self.cards_for_exact_term(request_id, term, &reading, span)?;
            if !cards.is_empty() {
                return Ok(cards);
            }
        }
        Ok(Vec::new())
    }

    /// One card per reading of the entries whose headword is exactly `term`, the reading `preferred_reading` first.
    fn cards_for_exact_term(
        &self,
        request_id: u64,
        term: &str,
        preferred_reading: &str,
        span: DualSpan,
    ) -> Result<Vec<ContractReaderCard>, ContractError> {
        let hits = self.headword_hits(request_id, term)?;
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
        let words: Vec<ContractReaderWord> = readings
            .into_iter()
            .map(|reading| ContractReaderWord {
                term: term.to_owned(),
                reading: reading.to_owned(),
                span,
                hits: hits
                    .iter()
                    .filter(|hit| hit.reading == reading)
                    .map(|hit| ContractJapaneseLookupHit {
                        hit: hit.clone(),
                        span,
                        normalizations: Vec::new(),
                        transformations: Vec::new(),
                        form_of: Vec::new(),
                    })
                    .collect(),
            })
            .collect();
        self.cards_for(request_id, words)
    }

    /// The entries whose headword is exactly `term`, with the cancellation checks of every lookup.
    fn headword_hits(
        &self,
        request_id: u64,
        term: &str,
    ) -> Result<Vec<ContractLookupHit>, ContractError> {
        let registration = self.cancellations.register(request_id);
        let check = || {
            registration
                .token
                .check()
                .map_err(|err| ContractError::from_engine(Some(request_id), err))
        };
        check()?;
        let mut session = self.lock_session();
        check()?;
        let results = session
            .lookup_headword(term, LEMMA_LOOKUP_HITS as usize)
            .map_err(|err| ContractError::from_engine(Some(request_id), err))?;
        Ok(results.hits.iter().map(ContractLookupHit::from).collect())
    }

    /// The cards of `words`: the articles of their hits, the tag banks of the dictionaries involved and the metadata
    /// of each word.
    fn cards_for(
        &self,
        request_id: u64,
        words: Vec<ContractReaderWord>,
    ) -> Result<Vec<ContractReaderCard>, ContractError> {
        let references: Vec<ContractEntryRef> = words
            .iter()
            .flat_map(|word| word.hits.iter().map(|hit| hit.hit.entry.clone()))
            .collect();
        let mut articles: HashMap<ContractEntryRef, ContractArticle> = HashMap::new();
        for article in self.articles(request_id, &references)? {
            articles.insert(article.entry.clone(), article);
        }
        let keys: Vec<TermKey> = words
            .iter()
            .map(|word| TermKey {
                term: word.term.clone(),
                reading: word.reading.clone(),
            })
            .collect();
        let meta = self.term_meta_batch(request_id, &keys)?;
        let mut banks: HashMap<String, Vec<ContractTag>> = HashMap::new();
        for reference in &references {
            if !banks.contains_key(&reference.snapshot_id) {
                let bank = self.tags(request_id, &reference.snapshot_id)?;
                banks.insert(reference.snapshot_id.clone(), bank);
            }
        }
        Ok(words
            .into_iter()
            .zip(meta)
            .map(|(word, meta)| reader_card(&self.dictionaries, word, meta, &articles, &banks))
            .collect())
    }

    pub fn resolve_form_of(
        &self,
        request: &FormOfRequest,
    ) -> Result<FormOfResponse, ContractError> {
        let registration = self.cancellations.register(request.request_id);
        registration
            .token
            .check()
            .map_err(|err| ContractError::from_engine(Some(request.request_id), err))?;
        let entry_ref = request.entry.to_engine(Some(request.request_id))?;
        let options = FormOfOptions {
            max_depth: request.options.max_depth as usize,
            max_links: request.options.max_links as usize,
            max_targets: request.options.max_targets as usize,
            cancellation: registration.token.clone(),
        };

        let mut session = self.lock_session();
        let resolution = session
            .resolve_form_of(&entry_ref, &options)
            .map_err(|err| ContractError::from_engine(Some(request.request_id), err))?;
        let truncated = resolution.truncated();
        let mut paths = Vec::with_capacity(resolution.paths.len());
        for path in &resolution.paths {
            paths.push(ContractFormOfPath::from_engine(
                path,
                Some(request.request_id),
            )?);
        }
        Ok(FormOfResponse {
            request_id: request.request_id,
            paths,
            limits_reached: resolution.limits_reached,
            links_read: checked_u32_counter(resolution.links_read, Some(request.request_id))?,
            targets_followed: checked_u32_counter(
                resolution.targets_followed,
                Some(request.request_id),
            )?,
            truncated,
        })
    }

    pub fn load_article(&self, request: &ArticleRequest) -> Result<ArticleResponse, ContractError> {
        let registration = self.cancellations.register(request.request_id);
        registration
            .token
            .check()
            .map_err(|err| ContractError::from_engine(Some(request.request_id), err))?;
        let entry_ref = request.entry.to_engine(Some(request.request_id))?;
        let mut session = self.lock_session();
        registration
            .token
            .check()
            .map_err(|err| ContractError::from_engine(Some(request.request_id), err))?;
        let entry = session
            .load_article(&entry_ref)
            .map_err(|err| ContractError::from_engine(Some(request.request_id), err))?;
        let article = ContractArticle::from_engine(&request.entry, &entry);
        Ok(ArticleResponse {
            request_id: request.request_id,
            article,
        })
    }

    pub fn load_resource(
        &self,
        request: &ResourceRequest,
    ) -> Result<ResourceResponse, ContractError> {
        let registration = self.cancellations.register(request.request_id);
        registration
            .token
            .check()
            .map_err(|err| ContractError::from_engine(Some(request.request_id), err))?;
        let snapshot = SnapshotId::from_str(&request.snapshot_id)
            .map_err(|err| ContractError::from_engine(Some(request.request_id), err))?;
        let mut session = self.lock_session();
        registration
            .token
            .check()
            .map_err(|err| ContractError::from_engine(Some(request.request_id), err))?;
        let bytes = session
            .load_resource(&snapshot, &request.path)
            .map_err(|err| ContractError::from_engine(Some(request.request_id), err))?;
        Ok(ResourceResponse {
            request_id: request.request_id,
            snapshot_id: request.snapshot_id.clone(),
            path: request.path.clone(),
            bytes,
        })
    }

    /// Frequency, pitch and IPA data for each key, in key order.
    pub fn term_meta_batch(
        &self,
        request_id: u64,
        keys: &[TermKey],
    ) -> Result<Vec<ContractTermMeta>, ContractError> {
        let registration = self.cancellations.register(request_id);
        let cancelled = |error| ContractError::from_engine(Some(request_id), error);
        registration.token.check().map_err(cancelled)?;
        let session = self.lock_session();
        registration.token.check().map_err(cancelled)?;
        let pairs: Vec<(&str, &str)> = keys
            .iter()
            .map(|key| (key.term.as_str(), key.reading.as_str()))
            .collect();
        let found = session.term_meta(&pairs).map_err(cancelled)?;
        Ok(keys
            .iter()
            .zip(found)
            .map(|(key, meta)| ContractTermMeta::from_engine(key, meta))
            .collect())
    }

    /// Tag definitions of one pinned snapshot; empty when the dictionary had no `tag_bank`.
    pub fn tags(
        &self,
        request_id: u64,
        snapshot_id: &str,
    ) -> Result<Vec<ContractTag>, ContractError> {
        let registration = self.cancellations.register(request_id);
        let failed = |error| ContractError::from_engine(Some(request_id), error);
        registration.token.check().map_err(failed)?;
        let snapshot = SnapshotId::from_str(snapshot_id).map_err(failed)?;
        let session = self.lock_session();
        Ok(session
            .tags(&snapshot)
            .map_err(failed)?
            .into_iter()
            .map(ContractTag::from)
            .collect())
    }

    /// Loads several articles under one lock; the first failure aborts the call.
    pub fn articles(
        &self,
        request_id: u64,
        entries: &[ContractEntryRef],
    ) -> Result<Vec<ContractArticle>, ContractError> {
        let registration = self.cancellations.register(request_id);
        let failed = |error| ContractError::from_engine(Some(request_id), error);
        let mut session = self.lock_session();
        let mut articles = Vec::with_capacity(entries.len());
        for entry in entries {
            registration.token.check().map_err(failed)?;
            let reference = entry.to_engine(Some(request_id))?;
            let loaded = session.load_article(&reference).map_err(failed)?;
            articles.push(ContractArticle::from_engine(entry, &loaded));
        }
        Ok(articles)
    }

    fn lock_session(&self) -> std::sync::MutexGuard<'_, LookupSession> {
        self.session
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

#[cfg(feature = "sudachi")]
fn open_sudachi(path: &str) -> Result<Arc<dyn ContextAnalyzer>, Error> {
    Ok(Arc::new(crate::SudachiAnalyzer::open(path)?))
}

#[cfg(not(feature = "sudachi"))]
fn open_sudachi(_path: &str) -> Result<Arc<dyn ContextAnalyzer>, Error> {
    Err(Error::ContextAnalysis(
        "jp-dictionary was built without the `sudachi` feature".into(),
    ))
}

fn build_japanese_response(
    request_id: u64,
    resolved_position: Option<DualOffset>,
    text_utf8_len: u32,
    text_utf16_len: u32,
    map: &TextCoordinateMap,
    results: crate::JapaneseLookupResults,
) -> Result<JapaneseLookupResponse, ContractError> {
    let truncated = results.truncated();
    let mut hits = Vec::with_capacity(results.hits.len());
    for found in &results.hits {
        hits.push(convert_japanese_hit(map, found, Some(request_id))?);
    }
    Ok(JapaneseLookupResponse {
        request_id,
        resolved_position,
        text_utf8_len,
        text_utf16_len,
        hits,
        limits_reached: results.limits_reached,
        source_candidates: checked_u32_counter(results.source_candidates, Some(request_id))?,
        candidates_generated: checked_u32_counter(results.candidates_generated, Some(request_id))?,
        katakana_name_candidates_filtered: checked_u32_counter(
            results.katakana_name_candidates_filtered,
            Some(request_id),
        )?,
        candidates_searched: checked_u32_counter(results.candidates_searched, Some(request_id))?,
        form_of_links_read: checked_u32_counter(results.form_of_links_read, Some(request_id))?,
        form_of_targets_followed: checked_u32_counter(
            results.form_of_targets_followed,
            Some(request_id),
        )?,
        truncated,
        context: results.context,
    })
}

fn convert_japanese_hit(
    map: &TextCoordinateMap,
    found: &JapaneseLookupHit,
    request_id: Option<u64>,
) -> Result<ContractJapaneseLookupHit, ContractError> {
    let mut form_of = Vec::with_capacity(found.form_of.len());
    for path in &found.form_of {
        form_of.push(ContractFormOfPath::from_engine(path, request_id)?);
    }
    Ok(ContractJapaneseLookupHit {
        hit: ContractLookupHit::from(&found.hit),
        span: map_dual_span(map, found.span, request_id)?,
        normalizations: found.normalizations.clone(),
        transformations: found.transformations.clone(),
        form_of,
    })
}

/// One analysis of a reader request: the token under the tap (when any) and the coordinate map.
struct TappedAnalysis {
    token: Option<AnalyzedToken>,
    map: TextCoordinateMap,
}
