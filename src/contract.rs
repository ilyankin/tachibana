//! Host integration contract for Kotlin Multiplatform (KMP) and Swift bindings.
//!
//! This module acts as an anti-corruption layer between the core engine and
//! foreign-language runtimes (UniFFI, JNI, C-ABI):
//! - [`HostEngine`] and [`HostSession`] implement `Send + Sync` so they can be
//!   shared safely across Kotlin Coroutines and Swift Concurrency tasks.
//! - All DTOs are owned, lifetime-free, and use fixed-width integer types
//!   (`u32`, `u64`, `i64`) instead of platform-dependent `usize` or borrowed
//!   `RawValue` / SQLite handles.
//! - Text lookups accept explicit [`CoordinateUnit`] (`Utf8Bytes` or
//!   `Utf16CodeUnits`) and return [`DualSpan`] (both UTF-8 byte ranges and
//!   UTF-16 code-unit ranges) on every hit.
//! - Every request/response carries a `request_id: u64` for asynchronous UI
//!   correlation and cooperative out-of-band cancellation via [`HostSession::cancel`].

use std::{
    collections::{HashMap, VecDeque},
    fmt,
    path::Path,
    str::FromStr,
    sync::{Arc, Mutex},
};

use serde::{Deserialize, Serialize};

use crate::{
    CancellationToken, ContextAnalyzer, ContextRanking, DeinflectionStep, DictionaryInfo, Engine,
    Entry, EntryId, EntryRef, Error, FormOfLimit, FormOfLink, FormOfOptions, FormOfOutcome,
    FormOfPath, FormOfStep, FrequencyDictionary, JapaneseLookupHit, JapaneseLookupLimit,
    JapaneseLookupOptions, JapaneseRanking, LookupAtLimit, LookupAtOptions, LookupHit,
    LookupSession, MatchKind, Metadata, NormalizationOptions, NormalizationStep, SnapshotId,
    TextCoordinateMap, Utf8Offset, Utf8Span, Utf16Offset, Utf16Span,
    model::{GlossaryKind, SourceLocation},
};

const MAX_PRE_CANCELLED_IDS: usize = 256;

/// Coordinate system used by the host platform when passing text offsets or spans.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
pub enum CoordinateUnit {
    /// UTF-8 byte offsets (Rust `&str`, Swift `String.utf8`, C strings).
    Utf8Bytes,
    /// UTF-16 code-unit offsets (Kotlin `String`/`CharSequence`, Swift `NSRange`/`String.utf16`).
    Utf16CodeUnits,
}

/// Same scalar boundary expressed simultaneously in UTF-8 bytes and UTF-16 code units.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
pub struct DualOffset {
    pub utf8: u32,
    pub utf16: u32,
}

/// Half-open `[start, end)` range in a single coordinate system.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
pub struct ContractSpan {
    pub start: u32,
    pub end: u32,
}

impl ContractSpan {
    pub const fn new(start: u32, end: u32) -> Self {
        Self { start, end }
    }

    pub const fn len(self) -> u32 {
        self.end.saturating_sub(self.start)
    }

    pub const fn is_empty(self) -> bool {
        self.start >= self.end
    }
}

/// Same source text range expressed in both UTF-8 bytes and UTF-16 code units.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
pub struct DualSpan {
    pub utf8: ContractSpan,
    pub utf16: ContractSpan,
}

/// Stable, exhaustive error category for KMP and Swift callers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
pub enum ContractErrorCode {
    InvalidPosition,
    InvalidSpan,
    InvalidLimit,
    InvalidLookupOptions,
    InvalidId,
    SnapshotUnavailable,
    EntryNotFound,
    UnknownDictionary,
    Cancelled,
    CorruptData,
    Storage,
    Io,
    ContextAnalysis,
    /// The file is not a usable Yomitan archive (not a ZIP, no banks, a broken metadata row).
    InvalidArchive,
    UnsupportedFormat,
    LimitExceeded,
    DiskFull,
}

/// Structured FFI-friendly error preserving error category, human-readable details
/// and optional `request_id` correlation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
pub struct ContractError {
    pub code: ContractErrorCode,
    pub message: String,
    pub request_id: Option<u64>,
}

impl ContractError {
    pub fn new(
        code: ContractErrorCode,
        message: impl Into<String>,
        request_id: Option<u64>,
    ) -> Self {
        Self {
            code,
            message: message.into(),
            request_id,
        }
    }

    /// The same error answered to `request_id`; [`convert_span`] and the other free helpers know no request.
    fn for_request(mut self, request_id: u64) -> Self {
        self.request_id = Some(request_id);
        self
    }

    pub fn from_engine(request_id: Option<u64>, error: Error) -> Self {
        let message = error.to_string();
        let code = match error {
            Error::InvalidPosition { .. } | Error::InvalidUtf16Position { .. } => {
                ContractErrorCode::InvalidPosition
            }
            Error::InvalidSpan { .. } | Error::InvalidUtf16Span { .. } => {
                ContractErrorCode::InvalidSpan
            }
            Error::InvalidLimit => ContractErrorCode::InvalidLimit,
            Error::InvalidLookupOptions(_) => ContractErrorCode::InvalidLookupOptions,
            Error::InvalidId(_) => ContractErrorCode::InvalidId,
            Error::SnapshotUnavailable(_) => ContractErrorCode::SnapshotUnavailable,
            Error::EntryNotFound(_) => ContractErrorCode::EntryNotFound,
            Error::UnknownDictionary(_) => ContractErrorCode::UnknownDictionary,
            Error::Cancelled => ContractErrorCode::Cancelled,
            Error::Io(source) if source.kind() == std::io::ErrorKind::StorageFull => {
                ContractErrorCode::DiskFull
            }
            Error::Io(_) => ContractErrorCode::Io,
            Error::Storage(_) => ContractErrorCode::Storage,
            Error::ContextAnalysis(_) => ContractErrorCode::ContextAnalysis,
            Error::Zip(_)
            | Error::MissingTermBanks
            | Error::InvalidMeta { .. }
            | Error::InvalidArchive(_) => ContractErrorCode::InvalidArchive,
            Error::UnsupportedFormat(_) => ContractErrorCode::UnsupportedFormat,
            Error::LimitExceeded { .. } => ContractErrorCode::LimitExceeded,
            Error::Json { .. }
            | Error::InvalidEntry { .. }
            | Error::InvalidStore(_)
            | Error::UnsupportedStorageVersion { .. } => ContractErrorCode::CorruptData,
        };
        Self {
            code,
            message,
            request_id,
        }
    }
}

impl fmt::Display for ContractError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(request_id) = self.request_id {
            write!(f, "[{:?} req={request_id}] {}", self.code, self.message)
        } else {
            write!(f, "[{:?}] {}", self.code, self.message)
        }
    }
}

impl std::error::Error for ContractError {}

/// Validates and converts a single cursor/boundary offset in `text` into both
/// UTF-8 byte and UTF-16 code-unit coordinates.
pub fn convert_offset(
    text: &str,
    offset: u32,
    unit: CoordinateUnit,
) -> Result<DualOffset, ContractError> {
    let raw = usize::try_from(offset).map_err(|_| {
        ContractError::new(
            ContractErrorCode::InvalidPosition,
            format!("offset overflow: {offset}"),
            None,
        )
    })?;
    let (utf8, utf16) = match unit {
        CoordinateUnit::Utf8Bytes => {
            let utf8 =
                Utf8Offset::new(text, raw).map_err(|err| ContractError::from_engine(None, err))?;
            let utf16 = utf8
                .to_utf16(text)
                .map_err(|err| ContractError::from_engine(None, err))?;
            (utf8.get(), utf16.get())
        }
        CoordinateUnit::Utf16CodeUnits => {
            let utf16 =
                Utf16Offset::new(text, raw).map_err(|err| ContractError::from_engine(None, err))?;
            let utf8 = utf16
                .to_utf8(text)
                .map_err(|err| ContractError::from_engine(None, err))?;
            (utf8.get(), utf16.get())
        }
    };
    Ok(DualOffset {
        utf8: checked_u32_offset(utf8, None)?,
        utf16: checked_u32_offset(utf16, None)?,
    })
}

/// Validates and converts a half-open span in `text` into both UTF-8 byte and
/// UTF-16 code-unit spans.
pub fn convert_span(
    text: &str,
    span: ContractSpan,
    unit: CoordinateUnit,
) -> Result<DualSpan, ContractError> {
    let start = usize::try_from(span.start).map_err(|_| {
        ContractError::new(
            ContractErrorCode::InvalidSpan,
            format!("span start overflow: {}", span.start),
            None,
        )
    })?;
    let end = usize::try_from(span.end).map_err(|_| {
        ContractError::new(
            ContractErrorCode::InvalidSpan,
            format!("span end overflow: {}", span.end),
            None,
        )
    })?;
    let (utf8, utf16) = match unit {
        CoordinateUnit::Utf8Bytes => {
            let utf8 = Utf8Span::new(text, start..end)
                .map_err(|err| ContractError::from_engine(None, err))?;
            let utf16 = utf8
                .to_utf16(text)
                .map_err(|err| ContractError::from_engine(None, err))?;
            (utf8, utf16)
        }
        CoordinateUnit::Utf16CodeUnits => {
            let utf16 = Utf16Span::new(text, start..end)
                .map_err(|err| ContractError::from_engine(None, err))?;
            let utf8 = utf16
                .to_utf8(text)
                .map_err(|err| ContractError::from_engine(None, err))?;
            (utf8, utf16)
        }
    };
    Ok(DualSpan {
        utf8: ContractSpan {
            start: checked_u32_span(utf8.start().get(), None)?,
            end: checked_u32_span(utf8.end().get(), None)?,
        },
        utf16: ContractSpan {
            start: checked_u32_span(utf16.start().get(), None)?,
            end: checked_u32_span(utf16.end().get(), None)?,
        },
    })
}

/// FFI-safe identifier of an entry inside a pinned dictionary snapshot.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
pub struct ContractEntryRef {
    pub snapshot_id: String,
    pub entry_id: i64,
}

impl From<&EntryRef> for ContractEntryRef {
    fn from(value: &EntryRef) -> Self {
        Self {
            snapshot_id: value.snapshot().to_string(),
            entry_id: value.id().get(),
        }
    }
}

impl ContractEntryRef {
    pub(crate) fn to_engine(&self, request_id: Option<u64>) -> Result<EntryRef, ContractError> {
        let snapshot = SnapshotId::from_str(&self.snapshot_id)
            .map_err(|err| ContractError::from_engine(request_id, err))?;
        Ok(EntryRef {
            snapshot,
            entry: EntryId(self.entry_id),
        })
    }
}

/// Fixed-width archive provenance (`term_bank_<bank>.json`, one-based row).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
pub struct ContractSourceLocation {
    pub bank: u64,
    pub row: u64,
}

impl From<SourceLocation> for ContractSourceLocation {
    fn from(value: SourceLocation) -> Self {
        Self {
            bank: value.bank,
            row: value.row as u64,
        }
    }
}

/// Installed dictionary summary pinned by a [`HostSession`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
pub struct ContractDictionaryInfo {
    pub dictionary_id: String,
    pub snapshot_id: String,
    pub title: String,
    pub revision: String,
    pub entry_count: u64,
    pub form_of_count: u64,
    pub resource_count: u64,
    pub source_sha256: String,
    pub uninterpreted_banks: Vec<String>,
    pub kinds: Vec<ContractDictionaryKind>,
    pub frequency_mode: Option<String>,
}

impl From<&DictionaryInfo> for ContractDictionaryInfo {
    fn from(info: &DictionaryInfo) -> Self {
        Self {
            dictionary_id: info.dictionary_id.to_string(),
            snapshot_id: info.snapshot_id.to_string(),
            title: info.title.clone(),
            revision: info.revision.clone(),
            entry_count: info.entry_count,
            form_of_count: info.form_of_count,
            resource_count: info.resource_count,
            source_sha256: info.source_sha256.clone(),
            uninterpreted_banks: info.uninterpreted_banks.clone(),
            kinds: info
                .kinds
                .iter()
                .map(ContractDictionaryKind::from)
                .collect(),
            frequency_mode: info.frequency_mode.clone(),
        }
    }
}

/// A term and reading to look up metadata for. An empty reading matches only rows without a reading.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
pub struct TermKey {
    pub term: String,
    pub reading: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
pub struct ContractFrequency {
    pub dictionary_id: String,
    pub snapshot_id: String,
    pub dictionary_title: String,
    pub value: Option<i64>,
    pub display: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
pub struct ContractPitchAccent {
    /// Mora after which the pitch falls; 0 is heiban. `None` when the dictionary gave a pattern.
    pub downstep: Option<u32>,
    /// `H`/`L` per mora when the dictionary gave a pattern.
    pub pattern: Option<String>,
    pub nasal: Vec<u32>,
    pub devoice: Vec<u32>,
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
pub struct ContractPitch {
    pub dictionary_id: String,
    pub snapshot_id: String,
    pub dictionary_title: String,
    pub reading: String,
    pub accents: Vec<ContractPitchAccent>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
pub struct ContractIpa {
    pub dictionary_id: String,
    pub snapshot_id: String,
    pub dictionary_title: String,
    pub reading: String,
    pub transcriptions: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
pub struct ContractTermMeta {
    pub term: String,
    pub reading: String,
    pub frequencies: Vec<ContractFrequency>,
    pub pitches: Vec<ContractPitch>,
    pub ipa: Vec<ContractIpa>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
pub struct ContractTag {
    pub name: String,
    pub category: String,
    pub order: i64,
    pub notes: String,
    pub score: i64,
}

impl ContractTermMeta {
    fn from_engine(key: &TermKey, meta: crate::meta::TermMeta) -> Self {
        use crate::meta::PitchPosition;
        Self {
            term: key.term.clone(),
            reading: key.reading.clone(),
            frequencies: meta
                .frequencies
                .into_iter()
                .map(|item| ContractFrequency {
                    dictionary_id: item.source.dictionary_id.to_string(),
                    snapshot_id: item.source.snapshot_id.to_string(),
                    dictionary_title: item.source.title,
                    value: item.value.value,
                    display: item.value.display,
                })
                .collect(),
            pitches: meta
                .pitches
                .into_iter()
                .map(|item| ContractPitch {
                    dictionary_id: item.source.dictionary_id.to_string(),
                    snapshot_id: item.source.snapshot_id.to_string(),
                    dictionary_title: item.source.title,
                    reading: item.row.reading,
                    accents: item
                        .row
                        .accents
                        .into_iter()
                        .map(|accent| {
                            let (downstep, pattern) = match accent.position {
                                PitchPosition::Downstep(value) => (Some(value), None),
                                PitchPosition::Pattern(text) => (None, Some(text)),
                            };
                            ContractPitchAccent {
                                downstep,
                                pattern,
                                nasal: accent.nasal,
                                devoice: accent.devoice,
                                tags: accent.tags,
                            }
                        })
                        .collect(),
                })
                .collect(),
            ipa: meta
                .ipa
                .into_iter()
                .map(|item| ContractIpa {
                    dictionary_id: item.source.dictionary_id.to_string(),
                    snapshot_id: item.source.snapshot_id.to_string(),
                    dictionary_title: item.source.title,
                    reading: item.reading,
                    transcriptions: item.transcriptions,
                })
                .collect(),
        }
    }
}

impl From<crate::meta::TagRow> for ContractTag {
    fn from(row: crate::meta::TagRow) -> Self {
        Self {
            name: row.name,
            category: row.category,
            order: row.order,
            notes: row.notes,
            score: row.score,
        }
    }
}

/// Snapshot metadata (`index.json`) with owned raw JSON string.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
pub struct ContractMetadata {
    pub snapshot_id: String,
    pub title: String,
    pub revision: String,
    pub format: u32,
    pub attribution: String,
    pub description: String,
    pub raw_json: String,
}

impl ContractMetadata {
    fn from_engine(snapshot_id: &SnapshotId, metadata: &Metadata) -> Self {
        Self {
            snapshot_id: snapshot_id.to_string(),
            title: metadata.title().to_owned(),
            revision: metadata.revision().to_owned(),
            format: metadata.format(),
            attribution: metadata.attribution().to_owned(),
            description: metadata.description().to_owned(),
            raw_json: metadata.raw_json().get().to_owned(),
        }
    }
}

/// Phase-1 lightweight lookup hit header (no article body loaded).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
pub struct ContractLookupHit {
    pub entry: ContractEntryRef,
    pub term: String,
    pub reading: String,
    pub source: ContractSourceLocation,
    pub matched_as: MatchKind,
}

impl From<&LookupHit> for ContractLookupHit {
    fn from(hit: &LookupHit) -> Self {
        Self {
            entry: ContractEntryRef::from(&hit.entry),
            term: hit.term.clone(),
            reading: hit.reading.clone(),
            source: ContractSourceLocation::from(hit.source),
            matched_as: hit.matched_as,
        }
    }
}

/// Phase-1 direct text-position lookup hit with both UTF-8 and UTF-16 source spans.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
pub struct ContractTextLookupHit {
    pub hit: ContractLookupHit,
    pub span: DualSpan,
}

/// Outgoing `FormOf` link header with fixed-width link ordinal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
pub struct ContractFormOfLink {
    pub source: ContractEntryRef,
    pub position: u32,
    pub term: String,
    pub rules: Vec<String>,
}

impl ContractFormOfLink {
    fn from_engine(link: &FormOfLink, request_id: Option<u64>) -> Result<Self, ContractError> {
        Ok(Self {
            source: ContractEntryRef::from(&link.source),
            position: checked_u32_counter(link.position, request_id)?,
            term: link.form.term.clone(),
            rules: link.form.rules.clone(),
        })
    }
}

/// One traversed `FormOf` edge from a source entry to a matching target header.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
pub struct ContractFormOfStep {
    pub link: ContractFormOfLink,
    pub target: ContractLookupHit,
}

impl ContractFormOfStep {
    fn from_engine(step: &FormOfStep, request_id: Option<u64>) -> Result<Self, ContractError> {
        Ok(Self {
            link: ContractFormOfLink::from_engine(&step.link, request_id)?,
            target: ContractLookupHit::from(&step.target),
        })
    }
}

/// Explicit termination status of a `FormOf` traversal path.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
pub enum ContractFormOfOutcome {
    Terminal,
    MissingTarget { link: ContractFormOfLink },
    Cycle,
    DepthLimit { link: ContractFormOfLink },
    LinkLimit { source: ContractEntryRef },
    TargetLimit { link: ContractFormOfLink },
}

impl ContractFormOfOutcome {
    fn from_engine(
        outcome: &FormOfOutcome,
        request_id: Option<u64>,
    ) -> Result<Self, ContractError> {
        Ok(match outcome {
            FormOfOutcome::Terminal => Self::Terminal,
            FormOfOutcome::MissingTarget(link) => Self::MissingTarget {
                link: ContractFormOfLink::from_engine(link, request_id)?,
            },
            FormOfOutcome::Cycle => Self::Cycle,
            FormOfOutcome::DepthLimit(link) => Self::DepthLimit {
                link: ContractFormOfLink::from_engine(link, request_id)?,
            },
            FormOfOutcome::LinkLimit(source) => Self::LinkLimit {
                source: ContractEntryRef::from(source),
            },
            FormOfOutcome::TargetLimit(link) => Self::TargetLimit {
                link: ContractFormOfLink::from_engine(link, request_id)?,
            },
        })
    }
}

/// Complete `FormOf` path from an entry to its terminal or budget-bounded outcome.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
pub struct ContractFormOfPath {
    pub steps: Vec<ContractFormOfStep>,
    pub outcome: ContractFormOfOutcome,
}

impl ContractFormOfPath {
    fn from_engine(path: &FormOfPath, request_id: Option<u64>) -> Result<Self, ContractError> {
        let mut steps = Vec::with_capacity(path.steps.len());
        for step in &path.steps {
            steps.push(ContractFormOfStep::from_engine(step, request_id)?);
        }
        Ok(Self {
            steps,
            outcome: ContractFormOfOutcome::from_engine(&path.outcome, request_id)?,
        })
    }
}

/// Phase-1 Japanese morphological + normalization lookup hit with dual coordinates
/// and full transformation provenance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
pub struct ContractJapaneseLookupHit {
    pub hit: ContractLookupHit,
    pub span: DualSpan,
    pub normalizations: Vec<NormalizationStep>,
    pub transformations: Vec<DeinflectionStep>,
    pub form_of: Vec<ContractFormOfPath>,
}

/// Owned glossary item DTO for Phase-2 article loading.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
pub enum ContractGlossaryItem {
    Text { text: String },
    StructuredContent { raw_json: String },
    Image { path: String, raw_json: String },
    FormOf { term: String, rules: Vec<String> },
    Unknown { raw_json: String },
}

/// Phase-2 full dictionary article DTO loaded by [`ContractEntryRef`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
pub struct ContractArticle {
    pub entry: ContractEntryRef,
    pub source: ContractSourceLocation,
    pub term: String,
    pub reading: String,
    pub effective_reading: String,
    pub definition_tags: Option<String>,
    pub rules: String,
    pub score: String,
    pub score_f64: Option<f64>,
    pub glossary: Vec<ContractGlossaryItem>,
    pub sequence: i64,
    pub term_tags: String,
    pub meanings: Vec<String>,
    pub raw_json: String,
}

impl ContractArticle {
    fn from_engine(
        reference: &ContractEntryRef,
        entry: &Entry,
        request_id: Option<u64>,
    ) -> Result<Self, ContractError> {
        let record = entry.record();
        let raw_json = serde_json::to_string(record).map_err(|err| {
            ContractError::new(
                ContractErrorCode::CorruptData,
                format!("cannot serialize term record: {err}"),
                request_id,
            )
        })?;
        let glossary = record
            .glossary
            .iter()
            .map(|item| {
                let raw = item.raw_json().get().to_owned();
                match item.kind() {
                    GlossaryKind::Text(text) => ContractGlossaryItem::Text { text: text.clone() },
                    GlossaryKind::StructuredContent => {
                        ContractGlossaryItem::StructuredContent { raw_json: raw }
                    }
                    GlossaryKind::Image { path } => ContractGlossaryItem::Image {
                        path: path.clone(),
                        raw_json: raw,
                    },
                    GlossaryKind::FormOf(form) => ContractGlossaryItem::FormOf {
                        term: form.term.clone(),
                        rules: form.rules.clone(),
                    },
                    GlossaryKind::Unknown => ContractGlossaryItem::Unknown { raw_json: raw },
                }
            })
            .collect();
        Ok(Self {
            entry: reference.clone(),
            source: ContractSourceLocation::from(entry.source()),
            term: record.term.clone(),
            reading: record.reading.clone(),
            effective_reading: record.effective_reading().to_owned(),
            definition_tags: record.definition_tags.clone(),
            rules: record.rules.clone(),
            score: record.score.to_string(),
            score_f64: record.score.as_f64(),
            glossary,
            sequence: record.sequence,
            term_tags: record.term_tags.clone(),
            meanings: entry.meanings().to_vec(),
            raw_json,
        })
    }
}

/// Request envelope for exact term/reading lookup.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
pub struct ExactLookupRequest {
    pub request_id: u64,
    pub query: String,
    pub limit: u32,
}

/// Response envelope for exact term/reading lookup.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
pub struct ExactLookupResponse {
    pub request_id: u64,
    pub hits: Vec<ContractLookupHit>,
    pub truncated: bool,
}

/// Fixed-width options for direct source-text lookup (`lookup_at`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
pub struct ContractLookupAtOptions {
    pub limit: u32,
    pub max_word_chars: u32,
    pub max_candidates: u32,
}

impl Default for ContractLookupAtOptions {
    fn default() -> Self {
        let defaults = LookupAtOptions::default();
        Self {
            limit: defaults.limit as u32,
            max_word_chars: defaults.max_word_chars as u32,
            max_candidates: defaults.max_candidates as u32,
        }
    }
}

/// Request envelope for direct source-text lookup at a UTF-8 or UTF-16 position.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
pub struct TextPositionLookupRequest {
    pub request_id: u64,
    pub text: String,
    pub position: u32,
    pub unit: CoordinateUnit,
    pub options: ContractLookupAtOptions,
}

/// Response envelope for direct source-text lookup.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
pub struct TextPositionLookupResponse {
    pub request_id: u64,
    pub resolved_position: DualOffset,
    pub text_utf8_len: u32,
    pub text_utf16_len: u32,
    pub hits: Vec<ContractTextLookupHit>,
    pub limits_reached: Vec<LookupAtLimit>,
    pub candidates_searched: u32,
    pub truncated: bool,
}

/// Fixed-width options for `FormOf` traversal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
pub struct ContractFormOfOptions {
    pub max_depth: u32,
    pub max_links: u32,
    pub max_targets: u32,
}

impl Default for ContractFormOfOptions {
    fn default() -> Self {
        let defaults = FormOfOptions::default();
        Self {
            max_depth: defaults.max_depth as u32,
            max_links: defaults.max_links as u32,
            max_targets: defaults.max_targets as u32,
        }
    }
}

/// Fixed-width options for Japanese morphological and normalization lookup.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
pub struct ContractJapaneseLookupOptions {
    pub limit: u32,
    pub max_word_chars: u32,
    pub max_source_candidates: u32,
    pub max_candidates: u32,
    pub max_depth: u32,
    pub normalization: Option<NormalizationOptions>,
    pub form_of: Option<ContractFormOfOptions>,
    #[serde(default)]
    pub ranking: JapaneseRanking,
    #[serde(default)]
    pub diversify_spans: bool,
    #[serde(default)]
    pub extended_morphology: bool,
    #[serde(default)]
    pub stem_morphology: bool,
    #[serde(default)]
    pub connective_morphology: bool,
    #[serde(default)]
    pub auxiliary_morphology: bool,
    #[serde(default)]
    pub kansai_morphology: bool,
    /// See `JapaneseLookupOptions::forward_span_chars`; 0 keeps the order by span length.
    #[serde(default)]
    pub forward_span_chars: u32,
    /// Requires a position request and an engine built with a context analyzer.
    #[serde(default)]
    pub context_ranking: bool,
}

impl Default for ContractJapaneseLookupOptions {
    fn default() -> Self {
        let defaults = JapaneseLookupOptions::default();
        Self {
            limit: defaults.limit as u32,
            max_word_chars: defaults.max_word_chars as u32,
            max_source_candidates: defaults.max_source_candidates as u32,
            max_candidates: defaults.max_candidates as u32,
            max_depth: defaults.max_depth as u32,
            normalization: None,
            form_of: None,
            ranking: defaults.ranking,
            diversify_spans: defaults.diversify_spans,
            extended_morphology: defaults.extended_morphology,
            stem_morphology: defaults.stem_morphology,
            connective_morphology: defaults.connective_morphology,
            auxiliary_morphology: defaults.auxiliary_morphology,
            kansai_morphology: defaults.kansai_morphology,
            forward_span_chars: defaults.forward_span_chars as u32,
            context_ranking: defaults.context_ranking,
        }
    }
}

/// Hits of one reader tap, over all dictionaries (an article of each term dictionary counts). On UD GSD the right word
/// is among 12 hits for 93.4% of the words, among 16 for 95.8%, among 24 for 96.1%; 16 adds 17% to the page and
/// nothing to the search time.
pub const READER_LOOKUP_LIMIT: u32 = 16;

impl ContractJapaneseLookupOptions {
    /// Preset corresponding to `Variant C` in `docs/EVALUATION.md`
    /// (bounded deinflection + character-level normalization + inline `FormOf`).
    pub fn variant_c() -> Self {
        Self {
            normalization: Some(NormalizationOptions::default()),
            form_of: Some(ContractFormOfOptions::default()),
            ranking: JapaneseRanking::SourceOrder,
            extended_morphology: false,
            stem_morphology: false,
            connective_morphology: false,
            auxiliary_morphology: false,
            kansai_morphology: false,
            ..Self::default()
        }
    }

    /// Variant C transformations with lexical article ranking enabled.
    pub fn variant_c_lexical() -> Self {
        Self {
            ranking: JapaneseRanking::Lexical,
            ..Self::variant_c()
        }
    }

    /// Normalization, FormOf and lexical ranking with the evaluated morphology groups;
    /// Kansai forms stay opt-in as in `JapaneseLookupOptions::default()`.
    pub fn extended() -> Self {
        Self {
            extended_morphology: true,
            stem_morphology: true,
            connective_morphology: true,
            auxiliary_morphology: true,
            kansai_morphology: false,
            // The app profile: the word under the finger comes first (decision 0017).
            forward_span_chars: 2,
            ..Self::variant_c_lexical()
        }
    }

    /// Evaluated context ranking profile; see `JapaneseLookupOptions::contextual`.
    pub fn contextual() -> Self {
        Self {
            ranking: JapaneseRanking::FrequencyGuarded,
            diversify_spans: true,
            // The evaluated context profile keeps the order by span length; the analyzer decides the span.
            forward_span_chars: 0,
            context_ranking: true,
            ..Self::extended()
        }
    }

    /// The reader of the app: [`Self::contextual`] with a context analyzer, [`Self::extended`] without one, guarded
    /// frequency ranking and span diversification when a frequency dictionary is attached, lexical ranking when it is
    /// not, [`READER_LOOKUP_LIMIT`] hits. [`HostSession::reader_options`] picks it for the session.
    pub fn reader(context: bool, frequency: bool) -> Self {
        let mut options = if context {
            Self::contextual()
        } else {
            Self::extended()
        };
        if frequency {
            options.ranking = JapaneseRanking::FrequencyGuarded;
            options.diversify_spans = true;
        } else {
            options.ranking = JapaneseRanking::Lexical;
        }
        options.limit = READER_LOOKUP_LIMIT;
        options
    }

    /// Everything the morphology reaches, for candidate pools where order does not matter: [`Self::extended`] plus
    /// Kansai forms, source order, no span diversification, no context.
    pub fn recall() -> Self {
        Self {
            kansai_morphology: true,
            ranking: JapaneseRanking::SourceOrder,
            diversify_spans: false,
            context_ranking: false,
            ..Self::extended()
        }
    }

    fn to_engine(&self, cancellation: CancellationToken) -> JapaneseLookupOptions {
        let form_of = self.form_of.map(|form_of| FormOfOptions {
            max_depth: form_of.max_depth as usize,
            max_links: form_of.max_links as usize,
            max_targets: form_of.max_targets as usize,
            cancellation: cancellation.clone(),
        });
        JapaneseLookupOptions {
            limit: self.limit as usize,
            max_word_chars: self.max_word_chars as usize,
            max_source_candidates: self.max_source_candidates as usize,
            max_candidates: self.max_candidates as usize,
            max_depth: self.max_depth as usize,
            normalization: self.normalization.clone(),
            form_of,
            ranking: self.ranking,
            diversify_spans: self.diversify_spans,
            extended_morphology: self.extended_morphology,
            stem_morphology: self.stem_morphology,
            connective_morphology: self.connective_morphology,
            auxiliary_morphology: self.auxiliary_morphology,
            kansai_morphology: self.kansai_morphology,
            forward_span_chars: self.forward_span_chars as usize,
            context_ranking: self.context_ranking,
            cancellation,
        }
    }
}

/// Request envelope for whole-query Japanese morphological lookup (`lookup_japanese`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
pub struct JapaneseQueryLookupRequest {
    pub request_id: u64,
    pub query: String,
    pub options: ContractJapaneseLookupOptions,
}

/// Request envelope for Japanese morphological lookup at a UTF-8 or UTF-16 tap position.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
pub struct JapanesePositionLookupRequest {
    pub request_id: u64,
    pub text: String,
    pub position: u32,
    pub unit: CoordinateUnit,
    pub options: ContractJapaneseLookupOptions,
}

/// Response envelope for Japanese morphological lookup (`lookup_japanese` and `lookup_japanese_at`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
pub struct JapaneseLookupResponse {
    pub request_id: u64,
    pub resolved_position: Option<DualOffset>,
    pub text_utf8_len: u32,
    pub text_utf16_len: u32,
    pub hits: Vec<ContractJapaneseLookupHit>,
    pub limits_reached: Vec<JapaneseLookupLimit>,
    pub source_candidates: u32,
    pub candidates_generated: u32,
    pub candidates_searched: u32,
    pub form_of_links_read: u32,
    pub form_of_targets_followed: u32,
    pub truncated: bool,
    /// Present when `context_ranking` was requested.
    #[serde(default)]
    pub context: Option<ContextRanking>,
}

/// A tap in the reader; the session picks the options with [`HostSession::reader_options`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
pub struct ReaderLookupRequest {
    pub request_id: u64,
    pub text: String,
    pub position: u32,
    pub unit: CoordinateUnit,
    /// The ruby of the book inside `text`, which the text itself leaves out.
    #[serde(default)]
    pub ruby: Vec<ContractRuby>,
}

/// One ruby base inside the text of a request, in the request's unit, with the text of its `rt`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
pub struct ContractRuby {
    pub base: ContractSpan,
    pub reading: String,
}

/// One card of a reader tap: the hits of one headword and reading, in the order the engine ranked them. The first hit
/// gives the span and the chain of forms the card shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
pub struct ContractReaderWord {
    pub term: String,
    pub reading: String,
    pub span: DualSpan,
    pub hits: Vec<ContractJapaneseLookupHit>,
}

/// What a reader tap shows: the cards in order and the text to highlight.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
pub struct ReaderLookupResponse {
    pub request_id: u64,
    pub resolved_position: DualOffset,
    /// The span of the first word; `None` when nothing was found.
    pub highlight: Option<DualSpan>,
    pub words: Vec<ContractReaderWord>,
    pub limits_reached: Vec<JapaneseLookupLimit>,
    pub truncated: bool,
    /// Present when the session has a context analyzer.
    pub context: Option<ContextRanking>,
}

impl ReaderLookupResponse {
    fn from_lookup(
        response: JapaneseLookupResponse,
        resolved_position: DualOffset,
        text: &str,
        ruby: &[(DualSpan, &str)],
    ) -> Result<Self, ContractError> {
        let mut words: Vec<ContractReaderWord> = Vec::new();
        for found in response.hits {
            let word = words
                .iter_mut()
                .find(|word| word.term == found.hit.term && word.reading == found.hit.reading);
            match word {
                Some(word) => word.hits.push(found),
                None => words.push(ContractReaderWord {
                    term: found.hit.term.clone(),
                    reading: found.hit.reading.clone(),
                    span: found.span,
                    hits: vec![found],
                }),
            }
        }
        if !ruby.is_empty() {
            words = by_ruby(words, text, ruby, response.request_id)?;
        }
        Ok(Self {
            request_id: response.request_id,
            resolved_position,
            highlight: words.first().map(|word| word.span),
            words,
            limits_reached: response.limits_reached,
            truncated: response.truncated,
            context: response.context,
        })
    }
}

/// One card of a reader tap with what a popup shows: the word, the metadata of its headword and reading, and the
/// articles of its hits grouped by dictionary.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
pub struct ContractReaderCard {
    pub word: ContractReaderWord,
    /// Frequencies (one per dictionary, value and display), pitch accents and IPA of `word.term` and `word.reading`.
    pub meta: ContractTermMeta,
    /// The term tags of every article, each name once, in the order the articles give them.
    pub term_tags: Vec<ContractTag>,
    /// One section per dictionary that has an article for the card, in the session's dictionary order.
    pub sections: Vec<ContractReaderSection>,
}

/// The articles of one dictionary in a [`ContractReaderCard`], in the order of the card's hits.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
pub struct ContractReaderSection {
    pub snapshot_id: String,
    pub dictionary_id: String,
    pub title: String,
    pub articles: Vec<ContractReaderArticle>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
pub struct ContractReaderArticle {
    pub article: ContractArticle,
    /// `article.definition_tags` resolved against the tag bank of the dictionary.
    pub definition_tags: Vec<ContractTag>,
}

/// [`ReaderLookupResponse`] with the cards built: what a reader shows for a tap, in one call.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
pub struct ReaderCardsResponse {
    pub request_id: u64,
    pub resolved_position: DualOffset,
    /// The span of the first card; `None` when nothing was found.
    pub highlight: Option<DualSpan>,
    pub cards: Vec<ContractReaderCard>,
    pub limits_reached: Vec<JapaneseLookupLimit>,
    pub truncated: bool,
    pub context: Option<ContextRanking>,
}

/// Tag names of an article (`definition_tags`, `term_tags`: separated by whitespace) with the definitions of the tag
/// bank; a name the bank lacks keeps empty fields.
fn tag_chips(names: Option<&str>, bank: &[ContractTag]) -> Vec<ContractTag> {
    names
        .unwrap_or_default()
        .split_whitespace()
        .map(|name| {
            bank.iter()
                .find(|tag| tag.name == name)
                .cloned()
                .unwrap_or_else(|| ContractTag {
                    name: name.to_owned(),
                    category: String::new(),
                    order: 0,
                    notes: String::new(),
                    score: 0,
                })
        })
        .collect()
}

/// Words the ruby confirms come before words it contradicts, each taking the place of one of them in turn; words the
/// ruby says nothing about keep their places. A confirmed word covers the okurigana after its ruby (decision 0025).
fn by_ruby(
    mut words: Vec<ContractReaderWord>,
    text: &str,
    ruby: &[(DualSpan, &str)],
    request_id: u64,
) -> Result<Vec<ContractReaderWord>, ContractError> {
    let ruby: Vec<crate::ruby::Ruby> = ruby
        .iter()
        .map(|(base, reading)| crate::ruby::Ruby {
            base: base.utf8.start as usize..base.utf8.end as usize,
            reading,
        })
        .collect();
    let mut places = Vec::new();
    let mut confirmed = Vec::new();
    let mut contradicted = Vec::new();
    for (place, word) in words.iter_mut().enumerate() {
        let first = &word.hits[0];
        let inflected = !first.normalizations.is_empty() || !first.transformations.is_empty();
        let span = word.span.utf8.start as usize..word.span.utf8.end as usize;
        match crate::ruby::agreement(text, span, &word.reading, inflected, &ruby) {
            crate::ruby::Agreement::Agrees { end } => {
                let covered = ContractSpan::new(
                    word.span.utf8.start,
                    checked_u32_span(end, Some(request_id))?,
                );
                word.span = convert_span(text, covered, CoordinateUnit::Utf8Bytes)
                    .map_err(|error| error.for_request(request_id))?;
                places.push(place);
                confirmed.push(place);
            }
            crate::ruby::Agreement::Contradicts => {
                places.push(place);
                contradicted.push(place);
            }
            crate::ruby::Agreement::Unknown => {}
        }
    }
    let mut slots: Vec<Option<ContractReaderWord>> = words.into_iter().map(Some).collect();
    let moved: Vec<ContractReaderWord> = confirmed
        .iter()
        .chain(&contradicted)
        .map(|&place| slots[place].take().expect("each word moves once"))
        .collect();
    for (place, word) in places.into_iter().zip(moved) {
        slots[place] = Some(word);
    }
    Ok(slots
        .into_iter()
        .map(|word| word.expect("every place is filled"))
        .collect())
}

/// Request envelope for explicit `FormOf` resolution from a [`ContractEntryRef`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
pub struct FormOfRequest {
    pub request_id: u64,
    pub entry: ContractEntryRef,
    pub options: ContractFormOfOptions,
}

/// Response envelope for explicit `FormOf` resolution.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
pub struct FormOfResponse {
    pub request_id: u64,
    pub paths: Vec<ContractFormOfPath>,
    pub limits_reached: Vec<FormOfLimit>,
    pub links_read: u32,
    pub targets_followed: u32,
    pub truncated: bool,
}

/// Request envelope for Phase-2 article body loading.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
pub struct ArticleRequest {
    pub request_id: u64,
    pub entry: ContractEntryRef,
}

/// Response envelope for Phase-2 article body loading.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
pub struct ArticleResponse {
    pub request_id: u64,
    pub article: ContractArticle,
}

/// Request envelope for snapshot resource loading (CSS, images, uninterpreted banks).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
pub struct ResourceRequest {
    pub request_id: u64,
    pub snapshot_id: String,
    pub path: String,
}

/// Response envelope for snapshot resource loading.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
pub struct ResourceResponse {
    pub request_id: u64,
    pub snapshot_id: String,
    pub path: String,
    pub bytes: Option<Vec<u8>>,
}

/// Request envelope for snapshot metadata (`index.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
pub struct MetadataRequest {
    pub request_id: u64,
    pub snapshot_id: String,
}

/// Response envelope for snapshot metadata (`index.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
pub struct MetadataResponse {
    pub request_id: u64,
    pub metadata: ContractMetadata,
}

#[derive(Default)]
struct CancellationState {
    in_flight: HashMap<u64, Vec<(u64, CancellationToken)>>,
    pre_cancelled: VecDeque<u64>,
    next_slot_id: u64,
}

#[derive(Default)]
struct CancellationRegistry {
    state: Mutex<CancellationState>,
}

impl CancellationRegistry {
    fn register(self: &Arc<Self>, request_id: u64) -> RequestRegistration {
        let token = CancellationToken::default();
        let mut guard = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(pos) = guard.pre_cancelled.iter().position(|&id| id == request_id) {
            guard.pre_cancelled.remove(pos);
            token.cancel();
        }
        guard.next_slot_id += 1;
        let slot_id = guard.next_slot_id;
        guard
            .in_flight
            .entry(request_id)
            .or_default()
            .push((slot_id, token.clone()));
        RequestRegistration {
            registry: Arc::clone(self),
            request_id,
            slot_id,
            token,
        }
    }

    fn cancel(&self, request_id: u64) -> bool {
        let mut guard = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(tokens) = guard.in_flight.get(&request_id) {
            for (_, token) in tokens {
                token.cancel();
            }
            return true;
        }
        if !guard.pre_cancelled.contains(&request_id) {
            if guard.pre_cancelled.len() >= MAX_PRE_CANCELLED_IDS {
                guard.pre_cancelled.pop_front();
            }
            guard.pre_cancelled.push_back(request_id);
        }
        false
    }

    fn unregister(&self, request_id: u64, slot_id: u64) {
        let mut guard = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(tokens) = guard.in_flight.get_mut(&request_id) {
            tokens.retain(|&(id, _)| id != slot_id);
            if tokens.is_empty() {
                guard.in_flight.remove(&request_id);
            }
        }
    }
}

struct RequestRegistration {
    registry: Arc<CancellationRegistry>,
    request_id: u64,
    slot_id: u64,
    token: CancellationToken,
}

impl Drop for RequestRegistration {
    fn drop(&mut self) {
        self.registry.unregister(self.request_id, self.slot_id);
    }
}

/// Optional components a host attaches when it opens an installation by path.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
pub struct HostEngineConfig {
    /// Yomitan v3 frequency ZIP; required by `Frequency` and `FrequencyGuarded` ranking.
    #[serde(default)]
    pub frequency_dictionary: Option<String>,
    /// Sudachi system dictionary (`system_*.dic`); required by `context_ranking`.
    /// A library built without the `sudachi` feature rejects it with `ContextAnalysis`.
    #[serde(default)]
    pub sudachi_dictionary: Option<String>,
}

/// Thread-safe (`Send + Sync`) host engine handle suitable for UniFFI / KMP / Swift export.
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
    pub fn open(root: impl AsRef<Path>) -> Result<Self, ContractError> {
        Self::open_with(root, &HostEngineConfig::default())
    }

    /// Opens an installation with the frequency prior and context analyzer that
    /// [`ContractJapaneseLookupOptions::contextual`] requires.
    pub fn open_with(
        root: impl AsRef<Path>,
        config: &HostEngineConfig,
    ) -> Result<Self, ContractError> {
        let engine = Engine::open(root).map_err(|err| ContractError::from_engine(None, err))?;
        Self::configured(engine, config)
    }

    /// Opens an installation in a host's file store, such as a SQLite VFS of the browser. The paths of `config` are
    /// files of the host's file system; a browser leaves them empty and selects an installed frequency dictionary.
    pub fn open_store_with(
        store: crate::HostStore,
        config: &HostEngineConfig,
    ) -> Result<Self, ContractError> {
        let engine =
            Engine::open_store(store).map_err(|err| ContractError::from_engine(None, err))?;
        Self::configured(engine, config)
    }

    fn configured(mut engine: Engine, config: &HostEngineConfig) -> Result<Self, ContractError> {
        if let Some(path) = &config.frequency_dictionary {
            let frequency = FrequencyDictionary::open_yomitan(path)
                .map_err(|err| ContractError::from_engine(None, err))?;
            engine = engine.with_frequency_dictionary(Arc::new(frequency));
        }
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

/// Thread-safe (`Send + Sync`) pinned lookup session for KMP and Swift hosts.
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
        let session = self.lock_session();
        ContractJapaneseLookupOptions::reader(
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
        let options = request.options.to_engine(registration.token.clone());

        let mut session = self.lock_session();
        let results = session
            .lookup_japanese_at(&request.text, utf8_offset, &options)
            .map_err(|err| ContractError::from_engine(Some(request.request_id), err))?;
        build_japanese_response(
            request.request_id,
            Some(resolved_position),
            text_utf8_len,
            text_utf16_len,
            &map,
            results,
        )
    }

    /// A tap in the reader with [`Self::reader_options`]: the hits grouped into cards by headword and reading, and the
    /// span of the first card to highlight.
    pub fn lookup_reader_at(
        &self,
        request: &ReaderLookupRequest,
    ) -> Result<ReaderLookupResponse, ContractError> {
        let ruby = request
            .ruby
            .iter()
            .map(|ruby| {
                convert_span(&request.text, ruby.base, request.unit)
                    .map(|base| (base, ruby.reading.as_str()))
                    .map_err(|error| error.for_request(request.request_id))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let response = self.lookup_japanese_at(&JapanesePositionLookupRequest {
            request_id: request.request_id,
            text: request.text.clone(),
            position: request.position,
            unit: request.unit,
            options: self.reader_options(),
        })?;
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
        let found = self.lookup_reader_at(request)?;
        let request_id = request.request_id;
        let references: Vec<ContractEntryRef> = found
            .words
            .iter()
            .flat_map(|word| word.hits.iter().map(|hit| hit.hit.entry.clone()))
            .collect();
        let mut articles: HashMap<ContractEntryRef, ContractArticle> = HashMap::new();
        for article in self.articles(request_id, &references)? {
            articles.insert(article.entry.clone(), article);
        }
        let keys: Vec<TermKey> = found
            .words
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
        let cards = found
            .words
            .into_iter()
            .zip(meta)
            .map(|(word, meta)| self.reader_card(word, meta, &articles, &banks))
            .collect();
        Ok(ReaderCardsResponse {
            request_id: found.request_id,
            resolved_position: found.resolved_position,
            highlight: found.highlight,
            cards,
            limits_reached: found.limits_reached,
            truncated: found.truncated,
            context: found.context,
        })
    }

    fn reader_card(
        &self,
        word: ContractReaderWord,
        mut meta: ContractTermMeta,
        articles: &HashMap<ContractEntryRef, ContractArticle>,
        banks: &HashMap<String, Vec<ContractTag>>,
    ) -> ContractReaderCard {
        // A dictionary may list one rank twice for a spelling; one badge says it.
        let mut frequencies = Vec::new();
        for frequency in meta.frequencies.drain(..) {
            if !frequencies.contains(&frequency) {
                frequencies.push(frequency);
            }
        }
        meta.frequencies = frequencies;
        let bank = |snapshot: &str| banks.get(snapshot).map_or(&[][..], Vec::as_slice);
        let mut term_tags: Vec<ContractTag> = Vec::new();
        for hit in &word.hits {
            let article = &articles[&hit.hit.entry];
            for tag in tag_chips(Some(&article.term_tags), bank(&hit.hit.entry.snapshot_id)) {
                if !term_tags.contains(&tag) {
                    term_tags.push(tag);
                }
            }
        }
        // Dictionaries in the session's order; a snapshot the session does not list (none today) goes last.
        let mut order: Vec<&str> = self
            .dictionaries
            .iter()
            .map(|info| info.snapshot_id.as_str())
            .collect();
        for hit in &word.hits {
            if !order.contains(&hit.hit.entry.snapshot_id.as_str()) {
                order.push(&hit.hit.entry.snapshot_id);
            }
        }
        let sections = order
            .into_iter()
            .filter_map(|snapshot| {
                let articles: Vec<ContractReaderArticle> = word
                    .hits
                    .iter()
                    .filter(|hit| hit.hit.entry.snapshot_id == snapshot)
                    .map(|hit| {
                        let article = articles[&hit.hit.entry].clone();
                        let definition_tags =
                            tag_chips(article.definition_tags.as_deref(), bank(snapshot));
                        ContractReaderArticle {
                            article,
                            definition_tags,
                        }
                    })
                    .collect();
                if articles.is_empty() {
                    return None;
                }
                let info = self
                    .dictionaries
                    .iter()
                    .find(|info| info.snapshot_id == snapshot);
                Some(ContractReaderSection {
                    snapshot_id: snapshot.to_owned(),
                    dictionary_id: info
                        .map(|info| info.dictionary_id.clone())
                        .unwrap_or_default(),
                    title: info.map(|info| info.title.clone()).unwrap_or_default(),
                    articles,
                })
            })
            .collect();
        ContractReaderCard {
            word,
            meta,
            term_tags,
            sections,
        }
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
        let article =
            ContractArticle::from_engine(&request.entry, &entry, Some(request.request_id))?;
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
            articles.push(ContractArticle::from_engine(
                entry,
                &loaded,
                Some(request_id),
            )?);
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

fn resolve_tap_position(
    map: &TextCoordinateMap,
    position: u32,
    unit: CoordinateUnit,
    request_id: Option<u64>,
) -> Result<(Utf8Offset, DualOffset), ContractError> {
    let raw = position as usize;
    let (utf8_offset, utf16_offset) = match unit {
        CoordinateUnit::Utf8Bytes => {
            let utf8 = map
                .validate_utf8(raw)
                .map_err(|err| ContractError::from_engine(request_id, err))?;
            if utf8.get() >= map.utf8_len() {
                return Err(ContractError::from_engine(
                    request_id,
                    Error::InvalidPosition { offset: raw },
                ));
            }
            let utf16 = map
                .utf8_to_utf16(raw)
                .map_err(|err| ContractError::from_engine(request_id, err))?;
            (utf8, utf16)
        }
        CoordinateUnit::Utf16CodeUnits => {
            let utf16 = map
                .validate_utf16(raw)
                .map_err(|err| ContractError::from_engine(request_id, err))?;
            if utf16.get() >= map.utf16_len() {
                return Err(ContractError::from_engine(
                    request_id,
                    Error::InvalidUtf16Position { offset: raw },
                ));
            }
            let utf8 = map
                .utf16_to_utf8(raw)
                .map_err(|err| ContractError::from_engine(request_id, err))?;
            (utf8, utf16)
        }
    };
    let dual = DualOffset {
        utf8: checked_u32_offset(utf8_offset.get(), request_id)?,
        utf16: checked_u32_offset(utf16_offset.get(), request_id)?,
    };
    Ok((utf8_offset, dual))
}

fn map_dual_span(
    map: &TextCoordinateMap,
    span: Utf8Span,
    request_id: Option<u64>,
) -> Result<DualSpan, ContractError> {
    let utf16 = map
        .span_utf8_to_utf16(span)
        .map_err(|err| ContractError::from_engine(request_id, err))?;
    Ok(DualSpan {
        utf8: ContractSpan {
            start: checked_u32_span(span.start().get(), request_id)?,
            end: checked_u32_span(span.end().get(), request_id)?,
        },
        utf16: ContractSpan {
            start: checked_u32_span(utf16.start().get(), request_id)?,
            end: checked_u32_span(utf16.end().get(), request_id)?,
        },
    })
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

fn checked_u32_offset(value: usize, request_id: Option<u64>) -> Result<u32, ContractError> {
    u32::try_from(value).map_err(|_| {
        ContractError::new(
            ContractErrorCode::InvalidPosition,
            format!("text offset exceeds u32::MAX: {value}"),
            request_id,
        )
    })
}

fn checked_u32_span(value: usize, request_id: Option<u64>) -> Result<u32, ContractError> {
    u32::try_from(value).map_err(|_| {
        ContractError::new(
            ContractErrorCode::InvalidSpan,
            format!("text span offset exceeds u32::MAX: {value}"),
            request_id,
        )
    })
}

fn checked_u32_counter(value: usize, request_id: Option<u64>) -> Result<u32, ContractError> {
    u32::try_from(value).map_err(|_| {
        ContractError::new(
            ContractErrorCode::InvalidLimit,
            format!("counter exceeds u32::MAX: {value}"),
            request_id,
        )
    })
}

pub use crate::contract_installer::*;
