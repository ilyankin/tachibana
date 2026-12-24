use crate::meta::{
    self, MetaSource, SourcedFrequency, SourcedIpa, SourcedPitch, Tag, TermKey, TermMeta,
};
use crate::{
    Analysis, ContextMode, ContextStatus, DictionaryInfo, DictionaryMetadata, Entry, EntryRef,
    Error, FormOfLink, FormOfOptions, FormOfResolution, FrequencyDictionary, FrequencyMode,
    LookupAtOptions, LookupAtResults, LookupHit, LookupResults, SnapshotId, Utf8Offset,
    diagnostics::{Observer, Reason, Stage, TraceEvent},
    installation::EntryHeader,
    query::{PreparedAnalysis, ReaderContext},
    ranking::RankedHit,
    storage::{
        Location, catalog,
        sqlite::{self, Reader, TagBank},
        validate_path,
    },
};
use crate::{
    CancellationToken, ContextAnalyzer, DictionaryId, DictionaryKind, InflectionClass,
    JapaneseLookupOptions, JapaneseLookupResults, TextPosition,
};
use rusqlite::TransactionBehavior;
use serde_json::value::RawValue;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet, hash_map::Entry as MapEntry};
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

/// Installed priors built for a snapshot and direction; `None` records a dictionary without usable values.
type InstalledPriors = Vec<(SnapshotId, FrequencyMode, Option<Arc<FrequencyDictionary>>)>;

/// Cheap, shareable descriptor of an existing installation. Does not read a ZIP.
#[derive(Debug, Clone)]
pub struct Engine {
    location: Location,
    frequency: Option<FrequencySource>,
    context: Option<Arc<dyn ContextAnalyzer>>,
    /// Shared by clones. Snapshots are immutable, so an entry stays valid until its snapshot leaves the active set.
    installed_priors: Arc<Mutex<InstalledPriors>>,
}

/// Where an engine takes its frequency prior from.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum FrequencySource {
    /// One immutable prior loaded from a ZIP; existing engines and sessions retain their profile.
    Archive(Arc<FrequencyDictionary>),
    /// The preferred enabled frequency dictionary of the installation, falling back to installation order. Selection
    /// and values are pinned with the other snapshots when a session opens. Dictionaries without a known
    /// `frequencyMode` are skipped unless `mode` names the direction of `preferred`.
    Installed {
        /// Preferred frequency dictionary to try first when enabled; `None` uses installation order.
        preferred: Option<DictionaryId>,
        /// Overrides the declared direction of `preferred` only; fallbacks keep their declared direction.
        mode: Option<FrequencyMode>,
    },
}

impl Engine {
    /// Opens an existing installation at directory `root` and verifies that its catalog is readable.
    pub fn open(root: impl AsRef<Path>) -> Result<Self, Error> {
        Self::open_location(Location::directory(root.as_ref())?)
    }

    /// Opens an installation kept in a host's [`crate::FileStore`], such as a SQLite VFS of the browser.
    pub fn open_store(store: crate::HostStore) -> Result<Self, Error> {
        Self::open_location(Location::Store(store))
    }

    fn open_location(location: Location) -> Result<Self, Error> {
        let connection = catalog::open(&location, false)?;
        catalog::active(&connection)?;
        Ok(Self {
            location,
            frequency: None,
            context: None,
            installed_priors: Arc::default(),
        })
    }

    /// Select the frequency prior; existing engines and sessions retain theirs.
    pub fn with_frequency(mut self, source: FrequencySource) -> Self {
        self.frequency = Some(source);
        self
    }

    /// Loads a frequency ZIP as an immutable prior for [`FrequencySource::Archive`]. `Ok(None)` means the
    /// archive is valid but neither it nor `mode` gives a direction, so its numbers cannot rank.
    ///
    /// When the same archive is installed here (equal SHA-256, disabled dictionaries included), the prior comes
    /// from the installed index and the ZIP is only hashed, not parsed. Otherwise the ZIP is parsed as by
    /// [`FrequencyDictionary::open`]. Nothing is written to disk.
    #[cfg(feature = "import")]
    pub fn open_frequency_archive(
        &self,
        path: impl AsRef<Path>,
        mode: Option<FrequencyMode>,
    ) -> Result<Option<Arc<FrequencyDictionary>>, Error> {
        let path = path.as_ref();
        if let Some(prior) = self.installed_archive_prior(path, mode)? {
            return Ok(Some(prior));
        }
        Ok(FrequencyDictionary::open(path, mode)?.map(Arc::new))
    }

    /// `None` sends the caller to the ZIP, which also reports every malformed archive: a missing or invalid
    /// direction, an oversized file and an installed dictionary without usable values all end up there.
    #[cfg(feature = "import")]
    fn installed_archive_prior(
        &self,
        path: &Path,
        mode: Option<FrequencyMode>,
    ) -> Result<Option<Arc<FrequencyDictionary>>, Error> {
        let Some(digest) = FrequencyDictionary::archive_sha256(path)? else {
            return Ok(None);
        };
        let _snapshots = self.location.lock_snapshots(false)?;
        let mut connection = catalog::open(&self.location, false)?;
        let transaction = connection
            .transaction_with_behavior(TransactionBehavior::Deferred)
            .map_err(Error::storage)?;
        let active = catalog::active(&transaction)?;
        for (dictionary, snapshot) in &active {
            let (info, metadata) = sqlite::read_info(&self.location, dictionary, snapshot)?;
            if info.source_sha256 != digest || !info.kinds.contains(&DictionaryKind::Frequency) {
                continue;
            }
            let Some(mode) = mode.or(info.frequency_mode) else {
                return Ok(None);
            };
            return self.installed_prior(&info, &metadata, mode);
        }
        Ok(None)
    }

    /// Scans the catalog and every active snapshot, including disabled dictionaries. Checks SQLite integrity,
    /// decompresses and parses every article, and verifies filters and row counts. Returns the snapshot count.
    /// This is an explicit diagnostic scan, not a checksum of the original imported bytes.
    pub fn verify_integrity(&self) -> Result<u64, Error> {
        let _snapshots = self.location.lock_snapshots(false)?;
        let mut connection = catalog::open(&self.location, false)?;
        let transaction = connection
            .transaction_with_behavior(TransactionBehavior::Deferred)
            .map_err(Error::storage)?;
        crate::storage::verify_integrity(&transaction)?;
        let active = catalog::active(&transaction)?;
        for (dictionary, snapshot) in &active {
            let reader = Reader::open(&self.location, dictionary, snapshot, None)?;
            reader.verify_integrity()?;
            FrequencyDictionary::from_installed(
                &self.location,
                &reader.info,
                &reader.metadata,
                reader.info.frequency_mode.unwrap_or(FrequencyMode::Rank),
            )?;
        }
        transaction.commit().map_err(Error::storage)?;
        Ok(active.len() as u64)
    }

    /// Attach the analyzer used by `JapaneseLookupOptions::context`;
    /// existing sessions retain their analyzer.
    pub fn with_context_analyzer(mut self, analyzer: Arc<dyn ContextAnalyzer>) -> Self {
        self.context = Some(analyzer);
        self
    }

    /// Each session owns its read-only connections and pins the current snapshots.
    pub fn session(&self) -> Result<LookupSession, Error> {
        let _snapshots = self.location.lock_snapshots(false)?;
        let mut connection = catalog::open(&self.location, false)?;
        let transaction = connection
            .transaction_with_behavior(TransactionBehavior::Deferred)
            .map_err(Error::storage)?;
        let mut rows = catalog::rows(&transaction)?;
        rows.retain(|row| row.enabled);
        let active: Vec<(DictionaryId, SnapshotId)> = rows
            .iter()
            .map(|row| (row.dictionary.clone(), row.snapshot.clone()))
            .collect();
        let frequency = match &self.frequency {
            Some(FrequencySource::Archive(profile)) => Some(profile.clone()),
            Some(FrequencySource::Installed { preferred, mode }) => {
                self.installed_frequency(&active, preferred.as_ref(), *mode)?
            }
            None => None,
        };
        let mut readers = Vec::new();
        for row in rows {
            let mut reader = Reader::open(
                &self.location,
                &row.dictionary,
                &row.snapshot,
                frequency.clone(),
            )?;
            if let Some(title) = row.title {
                reader.info.title = title;
            }
            readers.push(reader);
        }
        transaction.commit().map_err(Error::storage)?;
        // Detached decisions keep only the presentation inputs, without connections or snapshot pins.
        let identity = Arc::new(SessionIdentity {
            dictionaries: readers
                .iter()
                .map(|reader| {
                    let info = &reader.info;
                    (
                        info.dictionary_id.clone(),
                        info.snapshot_id.clone(),
                        info.title.clone(),
                    )
                })
                .collect(),
            installed: match &self.frequency {
                Some(FrequencySource::Installed { preferred, mode }) => {
                    Some((preferred.clone(), *mode))
                }
                _ => None,
            },
            frequency: frequency.as_ref().map(|profile| {
                let info = profile.info();
                (info.source_sha256.clone(), info.mode)
            }),
        });
        Ok(LookupSession {
            identity,
            readers,
            frequency,
            context: self.context.clone(),
            analysis_cache: RefCell::new(None),
        })
    }

    fn installed_frequency(
        &self,
        active: &[(DictionaryId, SnapshotId)],
        preferred: Option<&DictionaryId>,
        mode: Option<FrequencyMode>,
    ) -> Result<Option<Arc<FrequencyDictionary>>, Error> {
        self.priors()
            .retain(|(snapshot, _, _)| active.iter().any(|(_, active)| active == snapshot));
        let mut candidates: Vec<_> = active.iter().collect();
        candidates.sort_by_key(|(dictionary, _)| Some(dictionary) != preferred);
        for (dictionary, snapshot) in candidates {
            let (info, metadata) = sqlite::read_info(&self.location, dictionary, snapshot)?;
            if !info.kinds.contains(&DictionaryKind::Frequency) {
                continue;
            }
            let explicit = mode.filter(|_| Some(dictionary) == preferred);
            let Some(mode) = explicit.or(info.frequency_mode) else {
                continue;
            };
            if let Some(profile) = self.installed_prior(&info, &metadata, mode)? {
                return Ok(Some(profile));
            }
        }
        Ok(None)
    }

    /// Rebuilding from rows scans every frequency row, so sessions over the same snapshot share the result.
    fn installed_prior(
        &self,
        info: &DictionaryInfo,
        metadata: &DictionaryMetadata,
        mode: FrequencyMode,
    ) -> Result<Option<Arc<FrequencyDictionary>>, Error> {
        let cached = |priors: &InstalledPriors| {
            priors
                .iter()
                .find(|(snapshot, cached, _)| *snapshot == info.snapshot_id && *cached == mode)
                .map(|(_, _, prior)| prior.clone())
        };
        if let Some(prior) = cached(&self.priors()) {
            return Ok(prior);
        }
        let prior = FrequencyDictionary::from_installed(&self.location, info, metadata, mode)?
            .map(Arc::new);
        let mut priors = self.priors();
        if let Some(existing) = cached(&priors) {
            return Ok(existing);
        }
        priors.push((info.snapshot_id.clone(), mode, prior.clone()));
        Ok(prior)
    }

    fn priors(&self) -> std::sync::MutexGuard<'_, InstalledPriors> {
        self.installed_priors
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

/// A sequential lookup context. Its original snapshots stay readable across updates and garbage collection.
///
/// Its methods take `&self`, but a session is `!Sync` (it owns SQLite connections): share it across threads behind a
/// mutex, as `contract::HostSession` does.
///
/// ```compile_fail
/// fn sync<T: Sync>() {}
/// sync::<tachibana::LookupSession>();
/// ```
pub struct LookupSession {
    pub(crate) identity: Arc<SessionIdentity>,
    readers: Vec<Reader>,
    frequency: Option<Arc<FrequencyDictionary>>,
    context: Option<Arc<dyn ContextAnalyzer>>,
    /// Interior mutability without a lock: a session holds SQLite connections, which are `!Sync`, so it is
    /// confined to one thread at a time anyway (`HostSession` serializes access with its own mutex).
    analysis_cache: RefCell<Option<(String, bool, Analysis)>>,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct SessionIdentity {
    dictionaries: Vec<(DictionaryId, SnapshotId, String)>,
    installed: Option<(Option<DictionaryId>, Option<FrequencyMode>)>,
    frequency: Option<(String, FrequencyMode)>,
}

impl std::fmt::Debug for LookupSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LookupSession")
            .field("dictionaries", &self.readers.len())
            .field("frequency", &self.frequency.is_some())
            .field("context", &self.context.is_some())
            .finish_non_exhaustive()
    }
}

impl LookupSession {
    /// Frequency prior pinned for this session, if configured and available.
    pub fn frequency_dictionary(&self) -> Option<&FrequencyDictionary> {
        self.frequency.as_deref()
    }
    /// The options of a reader tap in this session: the contextual profile when an analyzer is attached, the extended
    /// one otherwise, ranked by the frequency dictionary when there is one.
    pub fn reader_options(&self) -> JapaneseLookupOptions {
        JapaneseLookupOptions::reader(
            self.context_analyzer().is_some(),
            self.frequency_dictionary().is_some(),
        )
    }

    /// Context analyzer attached to this session, if configured.
    pub fn context_analyzer(&self) -> Option<&dyn ContextAnalyzer> {
        self.context.as_deref()
    }

    /// Analyze the whole text, including any nested units the analyzer supplies.
    /// Returns [`Error::ContextUnavailable`] without an analyzer and propagates analyzer errors.
    pub fn analyze(&self, text: &str) -> Result<Analysis, Error> {
        self.primary_analysis(text, true, None)
    }

    /// The v1 profile is chosen before analysis and treats a recoverable failure as absent tokens.
    pub(crate) fn analyze_text(&self, text: &str, nested: bool) -> Result<Option<Analysis>, Error> {
        match self.primary_analysis(text, nested, None) {
            Ok(analysis) => Ok(Some(analysis)),
            Err(Error::ContextUnavailable | Error::ContextAnalysis(_)) => Ok(None),
            Err(error) => Err(error),
        }
    }

    fn primary_analysis(
        &self,
        text: &str,
        nested: bool,
        cancel: Option<&CancellationToken>,
    ) -> Result<Analysis, Error> {
        if let Some((cached_text, has_units, tokens)) = self.analysis_cache.borrow().as_ref()
            && cached_text == text
            && (!nested || *has_units)
        {
            return Ok(tokens.clone());
        }
        let analysis = self.analyze_original(text, nested, cancel, None)?;
        *self.analysis_cache.borrow_mut() = Some((text.to_owned(), nested, analysis.clone()));
        Ok(analysis)
    }

    pub(crate) fn analyze_original(
        &self,
        text: &str,
        nested: bool,
        cancel: Option<&CancellationToken>,
        primary: Option<&Analysis>,
    ) -> Result<Analysis, Error> {
        let analyzer = self.context_analyzer().ok_or(Error::ContextUnavailable)?;
        let output = if nested {
            analyzer.analyze_with_units(text)
        } else {
            analyzer.analyze(text).map(crate::ContextAnalysis::new)
        };
        if let Some(cancel) = cancel {
            cancel.check()?;
        }
        let analysis = Analysis::checked(text, output?, primary)?;
        if let Some(cancel) = cancel {
            cancel.check()?;
        }
        Ok(analysis)
    }

    fn reader_context(
        &self,
        text: &str,
        mode: ContextMode,
        cancel: &CancellationToken,
        prepared: Option<&PreparedAnalysis>,
    ) -> Result<ReaderContext, Error> {
        cancel.check()?;
        if mode == ContextMode::Disabled {
            return Ok(ReaderContext::Disabled);
        }
        let analysis = match prepared {
            Some(prepared) => prepared.with_units(self, text, cancel).cloned(),
            None => self.primary_analysis(text, true, Some(cancel)),
        };
        match analysis {
            Ok(tokens) => Ok(ReaderContext::Applied(tokens)),
            Err(Error::ContextUnavailable) if mode == ContextMode::Automatic => {
                Ok(ReaderContext::Unavailable)
            }
            Err(Error::ContextAnalysis(_)) if mode == ContextMode::Automatic => {
                Ok(ReaderContext::Failed)
            }
            Err(error) => Err(error),
        }
    }

    /// Select the reader profile once, after primary analysis. The resolver uses the returned
    /// context for token and unit access even if ranking made a secondary spelling probe.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn reader_candidates(
        &self,
        text: &str,
        position: Utf8Offset,
        mode: ContextMode,
        cancel: &CancellationToken,
        prepared: Option<&PreparedAnalysis>,
        options: Option<&JapaneseLookupOptions>,
        observer: &mut dyn Observer,
    ) -> Result<(ReaderContext, crate::japanese_lookup::RankedLookup, bool), Error> {
        let position = TextPosition::from(position).to_utf8(text)?;
        let context = self.reader_context(text, mode, cancel, prepared)?;
        let status = context.status();
        if let Some(trace) = observer.trace() {
            trace.push(TraceEvent::new(
                Stage::Analysis,
                Reason::PrimaryAnalysis(status),
            ));
        }
        let frequency = self.frequency_dictionary().is_some();
        let default;
        let options = match options {
            Some(options)
                if status != ContextStatus::Applied
                    && (options.context.rerank || options.context.filter_katakana_names) =>
            {
                // Preserve explicit retrieval budgets when contextual analysis falls back.
                let fallback = JapaneseLookupOptions::reader(false, frequency);
                default = JapaneseLookupOptions {
                    limit: options.limit,
                    word_hits: options.word_hits,
                    ..fallback
                };
                &default
            }
            Some(options) => options,
            None => {
                default =
                    JapaneseLookupOptions::reader(status == ContextStatus::Applied, frequency);
                &default
            }
        };
        let result = crate::japanese_lookup::lookup_analyzed(
            self,
            text,
            Some(position),
            options,
            cancel,
            context.analysis(),
            observer,
        )?;
        Ok((context, result, options.context.drop_particle_homophones))
    }

    /// Enabled dictionaries pinned in this session, in installation order.
    pub fn dictionaries(&self) -> impl ExactSizeIterator<Item = &DictionaryInfo> {
        self.readers.iter().map(|reader| &reader.info)
    }

    /// Parsed `index.json` metadata for a pinned `snapshot`, or [`Error::SnapshotUnavailable`] if not in this session.
    pub fn metadata(&self, snapshot: &SnapshotId) -> Result<&DictionaryMetadata, Error> {
        Ok(&self.reader(snapshot)?.metadata)
    }

    /// Deterministic installation/row order; no body JSON is read by this query.
    pub fn lookup_exact(&self, query: &str, limit: u32) -> Result<LookupResults, Error> {
        self.lookup_conditioned(query, None, checked_limit(limit)?)
    }

    /// Entries whose headword is exactly `query`, in dictionary order; unlike [`Self::lookup_exact`] a reading equal
    /// to `query` does not match, so homophones cannot use up the limit.
    pub fn lookup_headword(&self, query: &str, limit: u32) -> Result<LookupResults, Error> {
        self.lookup_matching(query, None, checked_limit(limit)?, true)
    }

    pub(crate) fn lookup_conditioned(
        &self,
        query: &str,
        class: Option<InflectionClass>,
        limit: usize,
    ) -> Result<LookupResults, Error> {
        self.lookup_matching(query, class, limit, false)
    }

    fn lookup_matching(
        &self,
        query: &str,
        class: Option<InflectionClass>,
        limit: usize,
        headword_only: bool,
    ) -> Result<LookupResults, Error> {
        let probe = limit
            .checked_add(1)
            .filter(|&value| i64::try_from(value).is_ok())
            .filter(|_| limit > 0)
            .ok_or(Error::InvalidLimit)?;
        let mut hits = Vec::new();
        if !query.is_empty() {
            for reader in &self.readers {
                if hits.len() == probe {
                    break;
                }
                let room = probe - hits.len();
                hits.extend(if headword_only {
                    reader.lookup_headword(query, room)?
                } else {
                    reader.lookup_conditioned(query, room, class)?
                });
            }
        }
        let truncated = hits.len() > limit;
        hits.truncate(limit);
        Ok(LookupResults { hits, truncated })
    }

    pub(crate) fn lookup_conditioned_batch(
        &self,
        queries: &[(&str, Option<InflectionClass>)],
        limit: usize,
    ) -> Result<Vec<Vec<LookupHit>>, Error> {
        let probe = limit
            .checked_add(1)
            .filter(|&value| i64::try_from(value).is_ok())
            .filter(|_| limit > 0)
            .ok_or(Error::InvalidLimit)?;
        let mut hits = vec![Vec::new(); queries.len()];
        for reader in &self.readers {
            let mut active_indices = Vec::new();
            let mut active_queries = Vec::new();
            for (index, &(query, class)) in queries.iter().enumerate() {
                if !query.is_empty() && hits[index].len() < probe {
                    active_indices.push(index);
                    active_queries.push((query, class));
                }
            }
            if active_queries.is_empty() {
                break;
            }
            for (index, found) in active_indices
                .into_iter()
                .zip(reader.lookup_conditioned_batch(&active_queries, probe)?)
            {
                let remaining = probe - hits[index].len();
                hits[index].extend(found.into_iter().take(remaining));
            }
        }
        Ok(hits)
    }

    /// Whether some dictionary can hold `word` as a headword or a reading. False means that none does.
    pub(crate) fn may_contain(&self, word: &str) -> bool {
        self.readers.iter().any(|reader| reader.may_contain(word))
    }

    pub(crate) fn lookup_ranked_batch(
        &self,
        queries: &[(&str, Option<InflectionClass>)],
        budget: usize,
        frequency: bool,
    ) -> Result<(Vec<Vec<RankedHit>>, bool), Error> {
        let mut hits = vec![Vec::new(); queries.len()];
        let mut remaining = budget;
        for (dictionary_order, reader) in self.readers.iter().enumerate() {
            let found = reader.lookup_ranked_batch(queries, remaining + 1, frequency)?;
            for (target, rows) in hits.iter_mut().zip(found) {
                for mut row in rows {
                    if remaining == 0 {
                        return Ok((hits, true));
                    }
                    row.dictionary_order = dictionary_order;
                    target.push(row);
                    remaining -= 1;
                }
            }
        }
        Ok((hits, false))
    }

    /// Direct and bounded deinflected candidates for the entire query. Derived
    /// candidates require matching dictionary rules; untagged rows are not guessed.
    /// Does not normalize or read article bodies; follows FormOf only when
    /// `options.form_of` is `Some(...)`.
    /// Lexical ranking is enabled by default within each original source span;
    /// `JapaneseRanking::SourceOrder` retains the original path/row ordering.
    ///
    /// ```no_run
    /// use tachibana::{CancellationToken, Engine, Utf8Offset, search::JapaneseLookupOptions};
    /// # fn main() -> Result<(), tachibana::Error> {
    /// let session = Engine::open("data/dictionaries")?.session()?;
    /// let cancel = CancellationToken::default();
    /// for found in session.lookup_japanese("食べました", &JapaneseLookupOptions::default(), &cancel)?.hits {
    ///     println!("{}: {:?}", found.hit.term, found.transformations);
    /// }
    /// let text = "🍡食べました。";
    /// let position = Utf8Offset::new(text, 7)?;
    /// for found in session.lookup_japanese_at(text, position, &JapaneseLookupOptions::default(), &cancel)?.hits {
    ///     println!("{} → {}", &text[found.span.range()], found.hit.term);
    /// }
    /// # Ok(())
    /// # }
    /// ```
    pub fn lookup_japanese(
        &self,
        query: &str,
        options: &JapaneseLookupOptions,
        cancellation: &CancellationToken,
    ) -> Result<JapaneseLookupResults, Error> {
        crate::japanese_lookup::lookup(self, query, None, options, cancellation)
    }

    /// The same linguistic pipeline over source fragments containing the tapped
    /// scalar. Each result retains the span of its original inflected source form.
    ///
    /// `position` must point to the start of a Unicode scalar in `text`. Invalid taps, including the end of
    /// the input, return [`Error::InvalidPosition`] for UTF-8 or [`Error::InvalidUtf16Position`] for UTF-16
    /// before context analysis runs.
    pub fn lookup_japanese_at(
        &self,
        text: &str,
        position: impl Into<TextPosition>,
        options: &JapaneseLookupOptions,
        cancellation: &CancellationToken,
    ) -> Result<JapaneseLookupResults, Error> {
        let position = position.into().to_utf8(text)?;
        crate::japanese_lookup::lookup(self, text, Some(position), options, cancellation)
    }

    /// Fetch selection data once per distinct reference, without reading article bodies.
    /// Validate each snapshot before issuing SQL. Callers keep their own ranking and multiplicity.
    pub(crate) fn entry_headers(
        &self,
        refs: &[EntryRef],
        cancel: &CancellationToken,
    ) -> Result<HashMap<EntryRef, EntryHeader>, Error> {
        self.read_entries(refs, cancel, Reader::entry_headers)
    }

    pub(crate) fn articles(
        &self,
        refs: &[EntryRef],
        cancel: &CancellationToken,
    ) -> Result<HashMap<EntryRef, Arc<Entry>>, Error> {
        self.read_entries(refs, cancel, Reader::articles)
    }

    fn read_entries<T>(
        &self,
        refs: &[EntryRef],
        cancel: &CancellationToken,
        read: impl Fn(
            &Reader,
            &[crate::EntryId],
            &CancellationToken,
        ) -> Result<Vec<(crate::EntryId, T)>, Error>,
    ) -> Result<HashMap<EntryRef, T>, Error> {
        cancel.check()?;
        if refs.is_empty() {
            return Ok(HashMap::new());
        }

        let mut seen = HashSet::new();
        let mut batches = HashMap::new();
        for reference in refs {
            cancel.check()?;
            if !seen.insert(reference) {
                continue;
            }
            let snapshot = reference.snapshot();
            let (_, ids) = match batches.entry(snapshot) {
                MapEntry::Occupied(batch) => batch.into_mut(),
                MapEntry::Vacant(slot) => slot.insert((self.reader(snapshot)?, Vec::new())),
            };
            ids.push(reference.id());
        }

        let mut records = HashMap::with_capacity(seen.len());
        for (snapshot, (reader, ids)) in batches {
            for (entry, record) in read(reader, &ids, cancel)? {
                records.insert(
                    EntryRef {
                        snapshot: snapshot.clone(),
                        entry,
                    },
                    record,
                );
            }
        }
        cancel.check()?;
        if records.len() != seen.len() {
            // Report the first missing input regardless of the snapshot query order.
            if let Some(missing) = refs.iter().find(|r| !records.contains_key(*r)) {
                return Err(Error::EntryNotFound(missing.clone()));
            }
        }
        Ok(records)
    }

    #[cfg(all(test, feature = "import", not(target_family = "wasm")))]
    pub(crate) fn article_reads(&self) -> usize {
        self.readers.iter().map(Reader::article_reads).sum()
    }

    /// Loads and decompresses the full article for `reference` from its pinned snapshot.
    /// Returns [`Error::SnapshotUnavailable`] if the snapshot is not in this session, or [`Error::EntryNotFound`]
    /// if the entry does not exist.
    pub fn load_article(&self, reference: &EntryRef) -> Result<Entry, Error> {
        self.reader(reference.snapshot())?.article(reference)
    }

    /// Follow dictionary-provided FormOf links in the source entry's pinned snapshot.
    /// Preserves source, link ordinals, rules and ambiguous paths. Reads link metadata
    /// and headers only; terminal does not imply that an article contains translations.
    /// Exact and text-position lookups do not implicitly invoke this operation.
    ///
    /// ```no_run
    /// use tachibana::{CancellationToken, Engine, search::{FormOfOptions, FormOfOutcome}};
    /// # fn main() -> Result<(), tachibana::Error> {
    /// let session = Engine::open("data/dictionaries")?.session()?;
    /// let cancel = CancellationToken::default();
    /// for hit in session.lookup_exact("喰べる", 20)?.hits {
    ///     let resolution = session.resolve_form_of(&hit.entry, &FormOfOptions::default(), &cancel)?;
    ///     for path in resolution.paths {
    ///         if matches!(path.outcome, FormOfOutcome::Terminal) {
    ///             if let Some(last) = path.steps.last() {
    ///                 let article = session.load_article(&last.target.entry)?;
    ///                 println!("{}: {:?}", article.term(), article.meanings());
    ///             }
    ///         }
    ///     }
    /// }
    /// # Ok(())
    /// # }
    /// ```
    pub fn resolve_form_of(
        &self,
        source: &EntryRef,
        options: &FormOfOptions,
        cancellation: &CancellationToken,
    ) -> Result<FormOfResolution, Error> {
        crate::form_of::resolve(self, source, options, cancellation)
    }

    pub(crate) fn form_of_links(
        &self,
        source: &EntryRef,
        limit: usize,
    ) -> Result<Vec<FormOfLink>, Error> {
        self.reader(source.snapshot())?.form_of_links(source, limit)
    }

    pub(crate) fn form_of_targets(
        &self,
        snapshot: &SnapshotId,
        term: &str,
        limit: usize,
    ) -> Result<Vec<LookupHit>, Error> {
        self.reader(snapshot)?.lookup(term, limit)
    }

    pub(crate) fn form_of_target_ranks(
        &self,
        snapshot: &SnapshotId,
        term: &str,
        limit: usize,
        frequency: bool,
    ) -> Result<Vec<RankedHit>, Error> {
        self.reader(snapshot)?
            .form_of_target_ranks(term, limit, frequency)
    }

    /// Exact source fragments containing the scalar at `position`, including starts
    /// to its left. Longer fragments first, then earlier starts, installation/row
    /// order. Returns headers and original spans; never reads article bodies.
    ///
    /// Pass a UTF-8 byte or UTF-16 code-unit offset at the start of a scalar in `text`.
    /// Whitespace, punctuation and emoji separate words. Use [`Self::lookup_japanese_at`]
    /// for normalization and deinflection or [`Self::resolve_form_of`] to follow dictionary links.
    ///
    /// ```no_run
    /// use tachibana::{CancellationToken, Engine, Utf8Span, search::LookupAtOptions};
    /// # fn main() -> Result<(), tachibana::Error> {
    /// let session = Engine::open("data/dictionaries")?.session()?;
    /// let cancel = CancellationToken::default();
    /// let text = "🍡猫と猫";
    /// let (_, last_cat) = text.split_once('と').unwrap();
    /// let position = Utf8Span::of(text, last_cat).unwrap().start();
    /// for found in session.lookup_at(text, position, &LookupAtOptions::default(), &cancel)?.hits {
    ///     println!("{} → {}", &text[found.span.range()], found.hit.term);
    /// }
    /// # Ok(())
    /// # }
    /// ```
    pub fn lookup_at(
        &self,
        text: &str,
        position: impl Into<TextPosition>,
        options: &LookupAtOptions,
        cancellation: &CancellationToken,
    ) -> Result<LookupAtResults, Error> {
        let position = position.into().to_utf8(text)?;
        crate::lookup::lookup_at(self, text, position, options, cancellation)
    }

    /// Frequency, pitch and IPA rows for each key, in key order. Dictionaries without metadata contribute nothing.
    pub fn term_meta(&self, keys: &[TermKey]) -> Result<Vec<TermMeta>, Error> {
        let keys: Vec<_> = keys
            .iter()
            .map(|key| (key.term.as_str(), key.reading.as_str()))
            .collect();
        self.metadata_for(&keys, &CancellationToken::default())
    }

    /// [`Self::term_meta`] for borrowed `(term, reading)` keys. Each dictionary reads a distinct term once.
    pub(crate) fn metadata_for(
        &self,
        keys: &[(&str, &str)],
        cancel: &CancellationToken,
    ) -> Result<Vec<TermMeta>, Error> {
        let mut found = vec![TermMeta::default(); keys.len()];
        for reader in &self.readers {
            let source = MetaSource {
                dictionary_id: reader.info.dictionary_id.clone(),
                snapshot_id: reader.info.snapshot_id.clone(),
                title: reader.info.title.clone(),
            };
            let mut terms = HashMap::new();
            for (found, &(term, reading)) in found.iter_mut().zip(keys) {
                cancel.check()?;
                let rows = match terms.entry(term) {
                    MapEntry::Occupied(rows) => rows.into_mut(),
                    MapEntry::Vacant(slot) => slot.insert(reader.term_meta_rows(term)?),
                };
                for (mode, row_reading, data) in rows {
                    if !meta::reading_matches(row_reading, reading) {
                        continue;
                    }
                    let data: Box<RawValue> = serde_json::from_str(data)
                        .map_err(|error| Error::InvalidStore(error.to_string()))?;
                    let corrupt = |message: String| {
                        Error::InvalidStore(format!("term_meta row of {term}: {message}"))
                    };
                    match mode.as_str() {
                        "freq" => found.frequencies.push(SourcedFrequency {
                            source: source.clone(),
                            value: meta::parse_frequency(&data).map_err(corrupt)?,
                        }),
                        "pitch" => found.pitches.push(SourcedPitch {
                            source: source.clone(),
                            pitch: meta::parse_pitch(&data).map_err(corrupt)?,
                        }),
                        "ipa" => {
                            let (reading, transcriptions) =
                                meta::parse_ipa(&data).map_err(corrupt)?;
                            found.ipa.push(SourcedIpa {
                                source: source.clone(),
                                reading,
                                transcriptions,
                            });
                        }
                        _ => {}
                    }
                }
            }
        }
        Ok(found)
    }

    /// Rows of the snapshot's `tag_bank`; empty when it had none.
    pub fn tags(&self, snapshot: &SnapshotId) -> Result<Vec<Tag>, Error> {
        self.reader(snapshot)?.tags()
    }

    /// Returns original resource bytes, including uninterpreted bank files and CSS.
    pub fn load_resource(
        &self,
        snapshot: &SnapshotId,
        path: &str,
    ) -> Result<Option<Vec<u8>>, Error> {
        validate_path(path)?;
        self.reader(snapshot)?.resource(path)
    }

    pub(crate) fn tag_bank(&self, snapshot: &SnapshotId) -> Result<&TagBank, Error> {
        self.reader(snapshot)?.tag_bank()
    }

    fn reader(&self, snapshot: &SnapshotId) -> Result<&Reader, Error> {
        self.readers
            .iter()
            .find(|reader| &reader.info.snapshot_id == snapshot)
            .ok_or_else(|| Error::SnapshotUnavailable(snapshot.clone()))
    }
}

/// A limit of `u32` for the public lookups: the probe row is one more, so `u32::MAX` is as invalid as 0 on every target.
fn checked_limit(limit: u32) -> Result<usize, Error> {
    limit
        .checked_add(1)
        .filter(|_| limit > 0)
        .map(|_| limit as usize)
        .ok_or(Error::InvalidLimit)
}

#[cfg(all(test, feature = "import", not(target_family = "wasm")))]
pub(crate) mod header_batch;

#[cfg(test)]
mod reader_context;

#[cfg(all(test, feature = "import", not(target_family = "wasm")))]
mod lazy_body;
