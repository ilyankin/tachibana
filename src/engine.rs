use crate::meta::{self, MetaSource, SourcedFrequency, SourcedIpa, SourcedPitch, TagRow, TermMeta};
use crate::{
    ContextAnalyzer, DictionaryId, DictionaryKind, InflectionClass, JapaneseLookupOptions,
    JapaneseLookupResults,
};
use crate::{
    DictionaryInfo, Entry, EntryRef, Error, FormOfLink, FormOfOptions, FormOfResolution,
    FrequencyDictionary, FrequencyMode, LookupAtOptions, LookupAtResults, LookupHit, LookupResults,
    Metadata, SnapshotId, Utf8Offset, Utf16Offset,
    ranking::RankedHit,
    storage::{
        Location, catalog,
        sqlite::{self, Reader},
        validate_path,
    },
};
use rusqlite::TransactionBehavior;
use serde_json::value::RawValue;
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

#[derive(Debug, Clone)]
enum FrequencySource {
    Archive(Arc<FrequencyDictionary>),
    Installed {
        preferred: Option<DictionaryId>,
        /// Applies to `preferred` only; fallbacks keep their declared direction.
        mode: Option<FrequencyMode>,
    },
}

impl Engine {
    pub fn open(root: impl AsRef<Path>) -> Result<Self, Error> {
        Self::open_location(Location::directory(root.as_ref())?)
    }

    /// Opens an installation kept in a host's [`crate::FileStore`], such as a SQLite VFS of the browser.
    pub fn open_store(store: crate::HostStore) -> Result<Self, Error> {
        Self::open_location(Location::Store(store))
    }

    fn open_location(location: Location) -> Result<Self, Error> {
        let connection = catalog::open(&location, false)?;
        catalog::active(&connection, false)?;
        Ok(Self {
            location,
            frequency: None,
            context: None,
            installed_priors: Arc::default(),
        })
    }

    /// Attach one immutable prior; existing engines and sessions retain their profile.
    pub fn with_frequency_dictionary(mut self, frequency: Arc<FrequencyDictionary>) -> Self {
        self.frequency = Some(FrequencySource::Archive(frequency));
        self
    }

    /// Loads a frequency ZIP as an immutable prior for [`Self::with_frequency_dictionary`]. `Ok(None)` means the
    /// archive is valid but neither it nor `mode` gives a direction, so its numbers cannot rank.
    ///
    /// When the same archive is installed here (equal SHA-256, disabled dictionaries included), the prior comes
    /// from the installed index and the ZIP is only hashed, not parsed. Otherwise the ZIP is parsed as by
    /// [`FrequencyDictionary::open_yomitan_with_mode`]. Nothing is written to disk.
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
        Ok(FrequencyDictionary::open_yomitan_with_mode(path, mode)?.map(Arc::new))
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
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Deferred)?;
        let active = catalog::active(&transaction, false)?;
        for (dictionary, snapshot) in &active {
            let (info, metadata) = sqlite::read_info(&self.location, dictionary, snapshot)?;
            if info.source_sha256 != digest || !info.kinds.contains(&DictionaryKind::Frequency) {
                continue;
            }
            let Some(mode) = mode.or_else(|| FrequencyDictionary::declared_mode(&info)) else {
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
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Deferred)?;
        crate::storage::verify_integrity(&transaction)?;
        let active = catalog::active(&transaction, false)?;
        for (dictionary, snapshot) in &active {
            let reader = Reader::open(&self.location, dictionary, snapshot, None)?;
            reader.verify_integrity()?;
            FrequencyDictionary::from_installed(
                &self.location,
                &reader.info,
                &reader.metadata,
                FrequencyDictionary::declared_mode(&reader.info).unwrap_or(FrequencyMode::Rank),
            )?;
        }
        transaction.commit()?;
        Ok(active.len() as u64)
    }

    /// Use the preferred enabled frequency dictionary, falling back to installation order.
    /// Selection and values are pinned with the other snapshots when a session opens.
    /// Dictionaries without a known `frequencyMode` are skipped; see [`Self::with_installed_frequency_dictionary_with_mode`].
    pub fn with_installed_frequency_dictionary(mut self, preferred: Option<DictionaryId>) -> Self {
        self.frequency = Some(FrequencySource::Installed {
            preferred,
            mode: None,
        });
        self
    }

    /// Prefer an installed frequency dictionary and read its values in `mode`, overriding its declared direction.
    /// When `preferred` is disabled or unusable, the fallback keeps its own declared direction.
    /// Original metadata and existing engines and sessions retain their values.
    pub fn with_installed_frequency_dictionary_with_mode(
        mut self,
        preferred: DictionaryId,
        mode: FrequencyMode,
    ) -> Self {
        self.frequency = Some(FrequencySource::Installed {
            preferred: Some(preferred),
            mode: Some(mode),
        });
        self
    }

    /// Attach the analyzer used by `JapaneseLookupOptions::context_ranking`;
    /// existing sessions retain their analyzer.
    pub fn with_context_analyzer(mut self, analyzer: Arc<dyn ContextAnalyzer>) -> Self {
        self.context = Some(analyzer);
        self
    }

    /// Each session owns its read-only connections and pins the current snapshots.
    pub fn session(&self) -> Result<LookupSession, Error> {
        let _snapshots = self.location.lock_snapshots(false)?;
        let mut connection = catalog::open(&self.location, false)?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Deferred)?;
        let active = catalog::active(&transaction, true)?;
        let frequency = match &self.frequency {
            Some(FrequencySource::Archive(profile)) => Some(profile.clone()),
            Some(FrequencySource::Installed { preferred, mode }) => {
                self.installed_frequency(&active, preferred.as_ref(), *mode)?
            }
            None => None,
        };
        let mut readers = Vec::new();
        for (dictionary, snapshot) in active {
            readers.push(Reader::open(
                &self.location,
                &dictionary,
                &snapshot,
                frequency.clone(),
            )?);
        }
        transaction.commit()?;
        Ok(LookupSession {
            readers,
            frequency,
            context: self.context.clone(),
            analysis_cache: std::sync::Mutex::new(None),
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
            let Some(mode) = explicit.or_else(|| FrequencyDictionary::declared_mode(&info)) else {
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
        metadata: &Metadata,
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
pub struct LookupSession {
    readers: Vec<Reader>,
    frequency: Option<Arc<FrequencyDictionary>>,
    context: Option<Arc<dyn ContextAnalyzer>>,
    analysis_cache: std::sync::Mutex<Option<(String, bool, Arc<crate::ContextAnalysis>)>>,
}

impl LookupSession {
    pub fn frequency_dictionary(&self) -> Option<&FrequencyDictionary> {
        self.frequency.as_deref()
    }
    pub fn context_analyzer(&self) -> Option<&dyn ContextAnalyzer> {
        self.context.as_deref()
    }
    pub(crate) fn analyze_text(
        &self,
        text: &str,
        nested: bool,
    ) -> Result<Option<Arc<crate::ContextAnalysis>>, Error> {
        let Some(analyzer) = self.context.as_deref() else {
            return Ok(None);
        };
        {
            let cache = self
                .analysis_cache
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if let Some((cached_text, has_units, tokens)) = cache.as_ref()
                && cached_text == text
                && (!nested || *has_units)
            {
                return Ok(Some(tokens.clone()));
            }
        }
        let analyzed = if nested {
            analyzer.analyze_with_units(text)
        } else {
            analyzer.analyze(text).map(|tokens| crate::ContextAnalysis {
                tokens,
                units: Vec::new(),
            })
        };
        let tokens = match analyzed {
            Ok(tokens) => Arc::new(tokens),
            // An unavailable analyzer leaves the dictionary search complete. Do not cache failures: a later
            // request for the same text may succeed after a transient analyzer error.
            Err(Error::ContextAnalysis(_)) => return Ok(None),
            Err(error) => return Err(error),
        };
        let mut cache = self
            .analysis_cache
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *cache = Some((text.to_owned(), nested, tokens.clone()));
        Ok(Some(tokens))
    }
    pub fn dictionaries(&self) -> impl ExactSizeIterator<Item = &DictionaryInfo> {
        self.readers.iter().map(|reader| &reader.info)
    }

    pub fn metadata(&self, snapshot: &SnapshotId) -> Result<&Metadata, Error> {
        Ok(&self.reader(snapshot)?.metadata)
    }

    /// Deterministic installation/row order; no body JSON is read by this query.
    pub fn lookup_exact(&mut self, query: &str, limit: usize) -> Result<LookupResults, Error> {
        self.lookup_conditioned(query, None, limit)
    }

    /// Entries whose headword is exactly `query`, in dictionary order; unlike [`Self::lookup_exact`] a reading equal
    /// to `query` does not match, so homophones cannot use up the limit.
    pub fn lookup_headword(&mut self, query: &str, limit: usize) -> Result<LookupResults, Error> {
        self.lookup_matching(query, None, limit, true)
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
    /// use jp_dictionary::{Engine, JapaneseLookupOptions, Utf8Offset};
    /// # fn main() -> Result<(), jp_dictionary::Error> {
    /// let mut session = Engine::open("data/dictionaries")?.session()?;
    /// for found in session.lookup_japanese("食べました", &JapaneseLookupOptions::default())?.hits {
    ///     println!("{}: {:?}", found.hit.term, found.transformations);
    /// }
    /// let text = "🍡食べました。";
    /// let position = Utf8Offset::new(text, 7)?;
    /// for found in session.lookup_japanese_at(text, position, &JapaneseLookupOptions::default())?.hits {
    ///     println!("{} → {}", &text[found.span.range()], found.hit.term);
    /// }
    /// # Ok(())
    /// # }
    /// ```
    pub fn lookup_japanese(
        &mut self,
        query: &str,
        options: &JapaneseLookupOptions,
    ) -> Result<JapaneseLookupResults, Error> {
        crate::japanese_lookup::lookup(self, query, None, options)
    }

    /// The same linguistic pipeline over source fragments containing the tapped
    /// scalar. Each result retains the span of its original inflected source form.
    pub fn lookup_japanese_at(
        &mut self,
        text: &str,
        position: Utf8Offset,
        options: &JapaneseLookupOptions,
    ) -> Result<JapaneseLookupResults, Error> {
        crate::japanese_lookup::lookup(self, text, Some(position), options)
    }

    /// Runs [`Self::lookup_japanese_at`] at a validated UTF-16 code-unit boundary.
    pub fn lookup_japanese_at_utf16(
        &mut self,
        text: &str,
        position: Utf16Offset,
        options: &JapaneseLookupOptions,
    ) -> Result<JapaneseLookupResults, Error> {
        let utf8 = position.to_utf8(text)?;
        if utf8.get() >= text.len() {
            return Err(Error::InvalidUtf16Position {
                offset: position.get(),
            });
        }
        crate::japanese_lookup::lookup(self, text, Some(utf8), options)
    }

    pub fn load_article(&mut self, reference: &EntryRef) -> Result<Entry, Error> {
        self.reader(reference.snapshot())?.article(reference)
    }

    /// Follow dictionary-provided FormOf links in the source entry's pinned snapshot.
    /// Preserves source, link ordinals, rules and ambiguous paths. Reads link metadata
    /// and headers only; terminal does not imply that an article contains translations.
    /// Exact and text-position lookups do not implicitly invoke this operation.
    ///
    /// ```no_run
    /// use jp_dictionary::{Engine, FormOfOptions, FormOfOutcome};
    /// # fn main() -> Result<(), jp_dictionary::Error> {
    /// let mut session = Engine::open("data/dictionaries")?.session()?;
    /// for hit in session.lookup_exact("喰べる", 20)?.hits {
    ///     let resolution = session.resolve_form_of(&hit.entry, &FormOfOptions::default())?;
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
        &mut self,
        source: &EntryRef,
        options: &FormOfOptions,
    ) -> Result<FormOfResolution, Error> {
        crate::form_of::resolve(self, source, options)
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

    /// Exact source fragments containing the scalar at `position`, including starts
    /// to its left. Longer fragments first, then earlier starts, installation/row
    /// order. Returns headers and original spans; never reads article bodies.
    ///
    /// `position` must be a UTF-8 boundary strictly inside this text. Whitespace,
    /// punctuation and emoji are boundaries. This is not linguistic segmentation:
    /// deinflection is available separately through `lookup_japanese_at`.
    /// Normalization is not implemented. FormOf traversal is explicit through
    /// `resolve_form_of`, preserving this hit's original span.
    ///
    /// ```no_run
    /// use jp_dictionary::{Engine, LookupAtOptions, Utf8Offset};
    /// # fn main() -> Result<(), jp_dictionary::Error> {
    /// let mut session = Engine::open("data/dictionaries")?.session()?;
    /// let text = "🍡日本へ行く。";
    /// let position = Utf8Offset::new(text, 7)?; // 本, after the emoji and 日.
    /// for found in session.lookup_at(text, position, &LookupAtOptions::default())?.hits {
    ///     println!("{} → {}", &text[found.span.range()], found.hit.term);
    /// }
    /// # Ok(())
    /// # }
    /// ```
    pub fn lookup_at(
        &mut self,
        text: &str,
        position: Utf8Offset,
        options: &LookupAtOptions,
    ) -> Result<LookupAtResults, Error> {
        crate::lookup::lookup_at(self, text, position, options)
    }

    /// Runs [`Self::lookup_at`] at a validated UTF-16 code-unit boundary.
    pub fn lookup_at_utf16(
        &mut self,
        text: &str,
        position: Utf16Offset,
        options: &LookupAtOptions,
    ) -> Result<LookupAtResults, Error> {
        let utf8 = position.to_utf8(text)?;
        if utf8.get() >= text.len() {
            return Err(Error::InvalidUtf16Position {
                offset: position.get(),
            });
        }
        crate::lookup::lookup_at(self, text, utf8, options)
    }

    /// Frequency, pitch and IPA rows for each `(term, reading)` key, in key order. Dictionaries without
    /// metadata contribute nothing.
    pub fn term_meta(&self, keys: &[(&str, &str)]) -> Result<Vec<TermMeta>, Error> {
        keys.iter()
            .map(|&(term, reading)| {
                let mut found = TermMeta::default();
                for reader in &self.readers {
                    let source = MetaSource {
                        dictionary_id: reader.info.dictionary_id.clone(),
                        snapshot_id: reader.info.snapshot_id.clone(),
                        title: reader.info.title.clone(),
                    };
                    for (mode, row_reading, data) in reader.term_meta_rows(term)? {
                        if !meta::reading_matches(&row_reading, reading) {
                            continue;
                        }
                        let data: Box<RawValue> = serde_json::from_str(&data)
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
                                row: meta::parse_pitch(&data).map_err(corrupt)?,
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
                Ok(found)
            })
            .collect()
    }

    /// Rows of the snapshot's `tag_bank`; empty when it had none.
    pub fn tags(&self, snapshot: &SnapshotId) -> Result<Vec<TagRow>, Error> {
        self.reader(snapshot)?.tags()
    }

    /// Returns original resource bytes, including uninterpreted bank files and CSS.
    pub fn load_resource(
        &mut self,
        snapshot: &SnapshotId,
        path: &str,
    ) -> Result<Option<Vec<u8>>, Error> {
        validate_path(path)?;
        self.reader(snapshot)?.resource(path)
    }

    fn reader(&self, snapshot: &SnapshotId) -> Result<&Reader, Error> {
        self.readers
            .iter()
            .find(|reader| &reader.info.snapshot_id == snapshot)
            .ok_or_else(|| Error::SnapshotUnavailable(snapshot.to_string()))
    }
}
