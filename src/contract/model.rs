//! Owned dictionary, article and metadata values exposed to host runtimes.

use super::{ContractError, DualSpan};
use crate::model::{GlossaryKind, SourceLocation};
use crate::{
    DeinflectionStep, DictionaryInfo, Entry, EntryId, EntryRef, FormOfLink, FormOfOutcome,
    FormOfPath, FormOfStep, LookupHit, MatchKind, Metadata, NormalizationStep, SnapshotId,
};
use crate::{DictionaryKind, FrequencyDictionary, FrequencyMode};
use serde::{Deserialize, Serialize};
use std::str::FromStr;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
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
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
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
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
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
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct ContractDictionaryInfo {
    pub dictionary_id: String,
    pub snapshot_id: String,
    /// Effective display title for the session (`custom_title` when renamed, otherwise the archive title).
    pub title: String,
    pub revision: String,
    pub entry_count: u64,
    pub form_of_count: u64,
    pub resource_count: u64,
    pub source_sha256: String,
    pub uninterpreted_banks: Vec<String>,
    pub kinds: Vec<ContractDictionaryKind>,
    /// The direction the frequency dictionary declared at import. `index.json` may carry any string; anything but the
    /// two Yomitan values (`rank-based`, `occurrence-based`) is `None`, as it is for ranking.
    pub frequency_mode: Option<FrequencyMode>,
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
            frequency_mode: FrequencyDictionary::declared_mode(info),
        }
    }
}

/// A term and reading to look up metadata for. An empty reading matches only rows without a reading.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct TermKey {
    pub term: String,
    pub reading: String,
}

/// The dictionary snapshot a piece of metadata comes from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct ContractMetaSource {
    pub dictionary_id: String,
    pub snapshot_id: String,
    pub title: String,
}

impl From<crate::meta::MetaSource> for ContractMetaSource {
    fn from(source: crate::meta::MetaSource) -> Self {
        Self {
            dictionary_id: source.dictionary_id.to_string(),
            snapshot_id: source.snapshot_id.to_string(),
            title: source.title,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct ContractFrequency {
    pub source: ContractMetaSource,
    pub value: Option<i64>,
    pub display: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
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
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct ContractPitch {
    pub source: ContractMetaSource,
    pub reading: String,
    pub accents: Vec<ContractPitchAccent>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct ContractIpa {
    pub source: ContractMetaSource,
    pub reading: String,
    pub transcriptions: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct ContractTermMeta {
    pub term: String,
    pub reading: String,
    pub frequencies: Vec<ContractFrequency>,
    pub pitches: Vec<ContractPitch>,
    pub ipa: Vec<ContractIpa>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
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
                    source: item.source.into(),
                    value: item.value.value,
                    display: item.value.display,
                })
                .collect(),
            pitches: meta
                .pitches
                .into_iter()
                .map(|item| ContractPitch {
                    source: item.source.into(),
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
                    source: item.source.into(),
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
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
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
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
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
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct ContractTextLookupHit {
    pub hit: ContractLookupHit,
    pub span: DualSpan,
}

/// Outgoing `FormOf` link header with fixed-width link ordinal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct ContractFormOfLink {
    pub source: ContractEntryRef,
    pub position: u32,
    pub term: String,
    pub rules: Vec<String>,
}

impl ContractFormOfLink {
    fn from_engine(link: &FormOfLink) -> Self {
        Self {
            source: ContractEntryRef::from(&link.source),
            position: link.position,
            term: link.form.term.clone(),
            rules: link.form.rules.clone(),
        }
    }
}

/// One traversed `FormOf` edge from a source entry to a matching target header.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct ContractFormOfStep {
    pub link: ContractFormOfLink,
    pub target: ContractLookupHit,
}

impl ContractFormOfStep {
    fn from_engine(step: &FormOfStep) -> Self {
        Self {
            link: ContractFormOfLink::from_engine(&step.link),
            target: ContractLookupHit::from(&step.target),
        }
    }
}

/// Explicit termination status of a `FormOf` traversal path.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(tag = "type")]
pub enum ContractFormOfOutcome {
    Terminal,
    MissingTarget { link: ContractFormOfLink },
    Cycle,
    DepthLimit { link: ContractFormOfLink },
    LinkLimit { source: ContractEntryRef },
    TargetLimit { link: ContractFormOfLink },
}

impl ContractFormOfOutcome {
    fn from_engine(outcome: &FormOfOutcome) -> Self {
        match outcome {
            FormOfOutcome::Terminal => Self::Terminal,
            FormOfOutcome::MissingTarget(link) => Self::MissingTarget {
                link: ContractFormOfLink::from_engine(link),
            },
            FormOfOutcome::Cycle => Self::Cycle,
            FormOfOutcome::DepthLimit(link) => Self::DepthLimit {
                link: ContractFormOfLink::from_engine(link),
            },
            FormOfOutcome::LinkLimit(source) => Self::LinkLimit {
                source: ContractEntryRef::from(source),
            },
            FormOfOutcome::TargetLimit(link) => Self::TargetLimit {
                link: ContractFormOfLink::from_engine(link),
            },
        }
    }
}

/// Complete `FormOf` path from an entry to its terminal or budget-bounded outcome.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct ContractFormOfPath {
    pub steps: Vec<ContractFormOfStep>,
    pub outcome: ContractFormOfOutcome,
}

impl ContractFormOfPath {
    pub(super) fn from_engine(path: &FormOfPath) -> Self {
        Self {
            steps: path
                .steps
                .iter()
                .map(ContractFormOfStep::from_engine)
                .collect(),
            outcome: ContractFormOfOutcome::from_engine(&path.outcome),
        }
    }
}

/// Phase-1 Japanese morphological + normalization lookup hit with dual coordinates
/// and full transformation provenance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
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
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(tag = "type")]
pub enum ContractGlossaryItem {
    Text { text: String },
    StructuredContent { raw_json: String },
    Image { path: String, raw_json: String },
    FormOf { term: String, rules: Vec<String> },
    Unknown { raw_json: String },
}

/// Phase-2 full dictionary article DTO loaded by [`ContractEntryRef`].
///
/// Omits raw source JSON because `glossary` already preserves structured term data, cutting reader card payloads by ~47%.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct ContractArticle {
    pub entry: ContractEntryRef,
    pub source: ContractSourceLocation,
    pub term: String,
    pub reading: String,
    pub effective_reading: String,
    /// Tag names of the definition, split on whitespace; empty when the row has none.
    pub definition_tags: Vec<String>,
    /// Deinflection rule names of the entry, split on whitespace.
    pub rules: Vec<String>,
    pub score: String,
    pub score_f64: Option<f64>,
    pub glossary: Vec<ContractGlossaryItem>,
    pub sequence: i64,
    /// Tag names of the term, split on whitespace.
    pub term_tags: Vec<String>,
}

impl ContractArticle {
    pub(super) fn from_engine(reference: &ContractEntryRef, entry: &Entry) -> Self {
        let record = entry.record();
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
        Self {
            entry: reference.clone(),
            source: ContractSourceLocation::from(entry.source()),
            term: record.term.clone(),
            reading: record.reading.clone(),
            effective_reading: record.effective_reading().to_owned(),
            definition_tags: split_names(record.definition_tags.as_deref()),
            rules: split_names(Some(&record.rules)),
            score: record.score.to_string(),
            score_f64: record.score.as_f64(),
            glossary,
            sequence: record.sequence,
            term_tags: split_names(Some(&record.term_tags)),
        }
    }
}

/// Whitespace-separated names of a Yomitan row (`rules`, `termTags`, `definitionTags`) as a list.
fn split_names(names: Option<&str>) -> Vec<String> {
    names
        .unwrap_or_default()
        .split_whitespace()
        .map(str::to_owned)
        .collect()
}
