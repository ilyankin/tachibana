//! Owned dictionary, article and metadata values exposed to host runtimes.

use super::{ContractError, DualSpan};
use crate as native;
use crate::GlossaryKind;
use crate::{DeinflectionStep, Entry, EntryId, MatchKind, NormalizationStep, SnapshotId};
use crate::{DictionaryKind, FrequencyMode};
use serde::{Deserialize, Serialize};
use std::str::FromStr;

/// FFI-safe identifier of an entry inside a pinned dictionary snapshot.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "typescript", tsify(large_number_types_as_bigints))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct EntryRef {
    pub snapshot_id: String,
    pub entry_id: i64,
}

impl From<&native::EntryRef> for EntryRef {
    fn from(value: &native::EntryRef) -> Self {
        Self {
            snapshot_id: value.snapshot().to_string(),
            entry_id: value.id().get(),
        }
    }
}

impl EntryRef {
    pub(crate) fn to_engine(
        &self,
        request_id: Option<u64>,
    ) -> Result<native::EntryRef, ContractError> {
        let snapshot = SnapshotId::from_str(&self.snapshot_id)
            .map_err(|err| ContractError::from_engine(request_id, err))?;
        Ok(native::EntryRef {
            snapshot,
            entry: EntryId(self.entry_id),
        })
    }
}

/// Fixed-width archive provenance (`term_bank_<bank>.json`, one-based row).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "typescript", tsify(large_number_types_as_bigints))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[non_exhaustive]
pub struct SourceLocation {
    pub bank: u64,
    pub row: u64,
}

impl From<native::SourceLocation> for SourceLocation {
    fn from(value: native::SourceLocation) -> Self {
        Self {
            bank: value.bank,
            row: value.row,
        }
    }
}

/// Installed dictionary summary pinned by a [`super::HostSession`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "typescript", tsify(large_number_types_as_bigints))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[non_exhaustive]
pub struct DictionaryInfo {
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
    pub kinds: Vec<DictionaryKind>,
    /// The direction the frequency dictionary declared at import. `index.json` may carry any string; anything but the
    /// two Yomitan values (`rank-based`, `occurrence-based`) is `None`, as it is for ranking.
    pub frequency_mode: Option<FrequencyMode>,
}

impl From<&native::DictionaryInfo> for DictionaryInfo {
    fn from(info: &native::DictionaryInfo) -> Self {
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
            kinds: info.kinds.clone(),
            frequency_mode: info.frequency_mode,
        }
    }
}

/// The dictionary snapshot a piece of metadata comes from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[non_exhaustive]
pub struct MetaSource {
    pub dictionary_id: String,
    pub snapshot_id: String,
    pub title: String,
}

impl From<crate::meta::MetaSource> for MetaSource {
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
#[cfg_attr(feature = "typescript", tsify(large_number_types_as_bigints))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[non_exhaustive]
pub struct Frequency {
    pub source: MetaSource,
    pub value: Option<i64>,
    pub display: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[non_exhaustive]
pub struct PitchAccent {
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
#[non_exhaustive]
pub struct Pitch {
    pub source: MetaSource,
    pub reading: String,
    pub accents: Vec<PitchAccent>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[non_exhaustive]
pub struct Ipa {
    pub source: MetaSource,
    pub reading: String,
    pub transcriptions: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "typescript", tsify(large_number_types_as_bigints))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[non_exhaustive]
pub struct TermMeta {
    pub term: String,
    pub reading: String,
    pub frequencies: Vec<Frequency>,
    pub pitches: Vec<Pitch>,
    pub ipa: Vec<Ipa>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "typescript", tsify(large_number_types_as_bigints))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[non_exhaustive]
pub struct Tag {
    pub name: String,
    pub category: String,
    pub order: i64,
    pub notes: String,
    pub score: i64,
}

impl TermMeta {
    pub(super) fn from_engine(key: &native::TermKey, meta: crate::meta::TermMeta) -> Self {
        use crate::meta::PitchPosition;
        Self {
            term: key.term.clone(),
            reading: key.reading.clone(),
            frequencies: meta
                .frequencies
                .into_iter()
                .map(|item| Frequency {
                    source: item.source.into(),
                    value: item.value.value,
                    display: item.value.display,
                })
                .collect(),
            pitches: meta
                .pitches
                .into_iter()
                .map(|item| Pitch {
                    source: item.source.into(),
                    reading: item.pitch.reading,
                    accents: item
                        .pitch
                        .accents
                        .into_iter()
                        .map(|accent| {
                            let (downstep, pattern) = match accent.position {
                                PitchPosition::Downstep(value) => (Some(value), None),
                                PitchPosition::Pattern(text) => (None, Some(text)),
                            };
                            PitchAccent {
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
                .map(|item| Ipa {
                    source: item.source.into(),
                    reading: item.reading,
                    transcriptions: item.transcriptions,
                })
                .collect(),
        }
    }
}

impl From<crate::meta::Tag> for Tag {
    fn from(row: crate::meta::Tag) -> Self {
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
#[non_exhaustive]
pub struct Metadata {
    pub snapshot_id: String,
    pub title: String,
    pub revision: String,
    pub format: u32,
    pub attribution: String,
    pub description: String,
    pub raw_json: String,
}

impl Metadata {
    pub(super) fn from_engine(snapshot_id: &SnapshotId, metadata: &native::Metadata) -> Self {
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
#[cfg_attr(feature = "typescript", tsify(large_number_types_as_bigints))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[non_exhaustive]
pub struct LookupHit {
    pub entry: EntryRef,
    pub term: String,
    pub reading: String,
    pub source: SourceLocation,
    pub matched_as: MatchKind,
}

impl From<&native::LookupHit> for LookupHit {
    fn from(hit: &native::LookupHit) -> Self {
        Self {
            entry: EntryRef::from(&hit.entry),
            term: hit.term.clone(),
            reading: hit.reading.clone(),
            source: SourceLocation::from(hit.source),
            matched_as: hit.matched_as,
        }
    }
}

/// Phase-1 direct text-position lookup hit with both UTF-8 and UTF-16 source spans.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "typescript", tsify(large_number_types_as_bigints))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[non_exhaustive]
pub struct LookupAtHit {
    pub hit: LookupHit,
    pub span: DualSpan,
}

/// Outgoing `FormOf` link header with fixed-width link ordinal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "typescript", tsify(large_number_types_as_bigints))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[non_exhaustive]
pub struct FormOfLink {
    pub source: EntryRef,
    pub position: u32,
    pub term: String,
    pub rules: Vec<String>,
}

impl FormOfLink {
    fn from_engine(link: &native::FormOfLink) -> Self {
        Self {
            source: EntryRef::from(&link.source),
            position: link.position,
            term: link.form.term.clone(),
            rules: link.form.rules.clone(),
        }
    }
}

/// One traversed `FormOf` edge from a source entry to a matching target header.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "typescript", tsify(large_number_types_as_bigints))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[non_exhaustive]
pub struct FormOfStep {
    pub link: FormOfLink,
    pub target: LookupHit,
}

impl FormOfStep {
    fn from_engine(step: &native::FormOfStep) -> Self {
        Self {
            link: FormOfLink::from_engine(&step.link),
            target: LookupHit::from(&step.target),
        }
    }
}

/// Explicit termination status of a `FormOf` traversal path.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "typescript", tsify(large_number_types_as_bigints))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(tag = "type")]
#[non_exhaustive]
pub enum FormOfOutcome {
    Terminal,
    MissingTarget { link: FormOfLink },
    Cycle,
    DepthLimit { link: FormOfLink },
    LinkLimit { source: EntryRef },
    TargetLimit { link: FormOfLink },
}

impl FormOfOutcome {
    fn from_engine(outcome: &native::FormOfOutcome) -> Self {
        match outcome {
            native::FormOfOutcome::Terminal => Self::Terminal,
            native::FormOfOutcome::MissingTarget(link) => Self::MissingTarget {
                link: FormOfLink::from_engine(link),
            },
            native::FormOfOutcome::Cycle => Self::Cycle,
            native::FormOfOutcome::DepthLimit(link) => Self::DepthLimit {
                link: FormOfLink::from_engine(link),
            },
            native::FormOfOutcome::LinkLimit(source) => Self::LinkLimit {
                source: EntryRef::from(source),
            },
            native::FormOfOutcome::TargetLimit(link) => Self::TargetLimit {
                link: FormOfLink::from_engine(link),
            },
        }
    }
}

/// Complete `FormOf` path from an entry to its terminal or budget-bounded outcome.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "typescript", tsify(large_number_types_as_bigints))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[non_exhaustive]
pub struct FormOfPath {
    pub steps: Vec<FormOfStep>,
    pub outcome: FormOfOutcome,
}

impl FormOfPath {
    pub(super) fn from_engine(path: &native::FormOfPath) -> Self {
        Self {
            steps: path.steps.iter().map(FormOfStep::from_engine).collect(),
            outcome: FormOfOutcome::from_engine(&path.outcome),
        }
    }
}

/// Phase-1 Japanese morphological + normalization lookup hit with dual coordinates
/// and full transformation provenance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "typescript", tsify(large_number_types_as_bigints))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[non_exhaustive]
pub struct JapaneseLookupHit {
    pub hit: LookupHit,
    pub span: DualSpan,
    pub normalizations: Vec<NormalizationStep>,
    pub transformations: Vec<DeinflectionStep>,
    pub form_of: Vec<FormOfPath>,
}

/// Owned glossary item DTO for Phase-2 article loading.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(tag = "type")]
#[non_exhaustive]
pub enum GlossaryItem {
    Text { text: String },
    StructuredContent { raw_json: String },
    Image { path: String, raw_json: String },
    FormOf { term: String, rules: Vec<String> },
    Unknown { raw_json: String },
}

/// Phase-2 full dictionary article DTO loaded by [`EntryRef`].
///
/// Omits raw source JSON because `glossary` already preserves structured term data, cutting reader card payloads by ~47%.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "typescript", tsify(large_number_types_as_bigints))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[non_exhaustive]
pub struct Article {
    pub entry: EntryRef,
    pub source: SourceLocation,
    pub term: String,
    pub reading: String,
    pub effective_reading: String,
    /// Tag names of the definition, split on whitespace; empty when the row has none.
    pub definition_tags: Vec<String>,
    /// Deinflection rule names of the entry, split on whitespace.
    pub rules: Vec<String>,
    pub score: String,
    pub score_f64: Option<f64>,
    pub glossary: Vec<GlossaryItem>,
    pub sequence: i64,
    /// Tag names of the term, split on whitespace.
    pub term_tags: Vec<String>,
}

impl Article {
    pub(super) fn from_engine(reference: &EntryRef, entry: &Entry) -> Self {
        let record = entry.record();
        let glossary = record
            .glossary
            .iter()
            .map(|item| {
                let raw = item.raw_json().get().to_owned();
                match item.kind() {
                    GlossaryKind::Text(text) => GlossaryItem::Text { text: text.clone() },
                    GlossaryKind::StructuredContent => {
                        GlossaryItem::StructuredContent { raw_json: raw }
                    }
                    GlossaryKind::Image { path } => GlossaryItem::Image {
                        path: path.clone(),
                        raw_json: raw,
                    },
                    GlossaryKind::FormOf(form) => GlossaryItem::FormOf {
                        term: form.term.clone(),
                        rules: form.rules.clone(),
                    },
                    GlossaryKind::Unknown => GlossaryItem::Unknown { raw_json: raw },
                }
            })
            .collect();
        Self {
            entry: reference.clone(),
            source: SourceLocation::from(entry.source()),
            term: record.term.clone(),
            reading: record.reading.clone(),
            effective_reading: record.effective_reading().to_owned(),
            definition_tags: split_names(record.definition_tags.as_deref()),
            rules: split_names(Some(&record.rules)),
            score: record.score.get().to_owned(),
            score_f64: record
                .score
                .get()
                .parse::<f64>()
                .ok()
                .filter(|score| score.is_finite()),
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
