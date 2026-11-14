//! Owned dictionary, article and metadata values exposed to host runtimes.

use super::coordinates::checked_u32_counter;
use super::{ContractError, ContractErrorCode, DualSpan};
use crate::DictionaryKind;
use crate::model::{GlossaryKind, SourceLocation};
use crate::{
    DeinflectionStep, DictionaryInfo, Entry, EntryId, EntryRef, FormOfLink, FormOfOutcome,
    FormOfPath, FormOfStep, LookupHit, MatchKind, Metadata, NormalizationStep, SnapshotId,
};
use serde::{Deserialize, Serialize};
use std::str::FromStr;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
pub enum ContractDictionaryKind {
    Terms,
    Frequency,
    Pitch,
    Ipa,
    Kanji,
}

impl From<&DictionaryKind> for ContractDictionaryKind {
    fn from(kind: &DictionaryKind) -> Self {
        match kind {
            DictionaryKind::Terms => Self::Terms,
            DictionaryKind::Frequency => Self::Frequency,
            DictionaryKind::Pitch => Self::Pitch,
            DictionaryKind::Ipa => Self::Ipa,
            DictionaryKind::Kanji => Self::Kanji,
        }
    }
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

/// Installed dictionary summary pinned by a [`super::HostSession`].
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
    pub(super) fn from_engine(key: &TermKey, meta: crate::meta::TermMeta) -> Self {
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
    pub(super) fn from_engine(snapshot_id: &SnapshotId, metadata: &Metadata) -> Self {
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
    pub(super) fn from_engine(
        path: &FormOfPath,
        request_id: Option<u64>,
    ) -> Result<Self, ContractError> {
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
    pub raw_json: String,
}

impl ContractArticle {
    pub(super) fn from_engine(
        reference: &ContractEntryRef,
        entry: &Entry,
        request_id: Option<u64>,
    ) -> Result<Self, ContractError> {
        let record = entry.record();
        let raw_json = match entry.raw_json() {
            Some(raw) => raw.to_owned(),
            None => serde_json::to_string(record).map_err(|err| {
                ContractError::new(
                    ContractErrorCode::CorruptData,
                    format!("cannot serialize term record: {err}"),
                    request_id,
                )
            })?,
        };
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
            raw_json,
        })
    }
}
