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
    /// Identifier of the dictionary snapshot owning the entry.
    pub snapshot_id: String,
    /// Row identifier of the entry within its snapshot.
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
    /// One-based `term_bank_<bank>.json` archive file index.
    pub bank: u64,
    /// One-based row number within the bank file.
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
    /// Stable identifier of the installed dictionary.
    pub dictionary_id: String,
    /// Identifier of the pinned snapshot.
    pub snapshot_id: String,
    /// Effective display title for the session (`custom_title` when renamed, otherwise the archive title).
    pub title: String,
    /// Revision string from `index.json`.
    pub revision: String,
    /// Number of term entries in the snapshot.
    pub entry_count: u64,
    /// Number of `FormOf` links indexed in the snapshot.
    pub form_of_count: u64,
    /// Number of stored resource files in the snapshot.
    pub resource_count: u64,
    /// Lowercase hex SHA-256 digest of the imported source archive.
    pub source_sha256: String,
    /// Archive bank filenames stored verbatim without interpretation.
    pub uninterpreted_banks: Vec<String>,
    /// Content kinds present in the snapshot.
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
    /// Stable identifier of the source dictionary.
    pub dictionary_id: String,
    /// Snapshot identifier of the source dictionary.
    pub snapshot_id: String,
    /// Effective display title of the source dictionary.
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

/// Frequency rank or occurrence entry from a metadata dictionary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "typescript", tsify(large_number_types_as_bigints))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[non_exhaustive]
pub struct Frequency {
    /// Dictionary snapshot that provided this frequency entry.
    pub source: MetaSource,
    /// Numeric frequency value when parseable; `None` for display-only labels.
    pub value: Option<i64>,
    /// Formatted frequency label for display.
    pub display: String,
}

/// Single pitch-accent pattern for a reading.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[non_exhaustive]
pub struct PitchAccent {
    /// Mora after which the pitch falls; 0 is heiban. `None` when the dictionary gave a pattern.
    pub downstep: Option<u32>,
    /// `H`/`L` per mora when the dictionary gave a pattern.
    pub pattern: Option<String>,
    /// One-based mora indices with nasal pronunciation.
    pub nasal: Vec<u32>,
    /// One-based mora indices with devoiced vowels.
    pub devoice: Vec<u32>,
    /// Tag names attached to this pitch accent.
    pub tags: Vec<String>,
}

/// Pitch-accent entries for a reading from one metadata dictionary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[non_exhaustive]
pub struct Pitch {
    /// Dictionary snapshot that provided these accents.
    pub source: MetaSource,
    /// Kana reading the accents apply to.
    pub reading: String,
    /// Accent patterns recorded for `reading`.
    pub accents: Vec<PitchAccent>,
}

/// IPA phonetic transcriptions for a reading from one metadata dictionary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[non_exhaustive]
pub struct Ipa {
    /// Dictionary snapshot that provided these transcriptions.
    pub source: MetaSource,
    /// Kana reading the transcriptions apply to.
    pub reading: String,
    /// IPA transcription strings.
    pub transcriptions: Vec<String>,
}

/// Aggregated frequency, pitch accent, and IPA metadata for a term and reading.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "typescript", tsify(large_number_types_as_bigints))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[non_exhaustive]
pub struct TermMeta {
    /// Looked-up headword.
    pub term: String,
    /// Looked-up reading.
    pub reading: String,
    /// Frequency entries across pinned metadata dictionaries.
    pub frequencies: Vec<Frequency>,
    /// Pitch-accent entries across pinned metadata dictionaries.
    pub pitches: Vec<Pitch>,
    /// IPA transcription entries across pinned metadata dictionaries.
    pub ipa: Vec<Ipa>,
}

/// Tag definition from a dictionary's `tag_bank`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "typescript", tsify(large_number_types_as_bigints))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[non_exhaustive]
pub struct Tag {
    /// Short tag identifier used in entry tag lists.
    pub name: String,
    /// Visual or semantic category (such as `partOfSpeech`, `name`, or `archaism`).
    pub category: String,
    /// Sort priority; lower values appear first.
    pub order: i64,
    /// Human-readable description of the tag.
    pub notes: String,
    /// Score contribution associated with the tag.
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
pub struct DictionaryMetadata {
    /// Identifier of the snapshot these metadata belong to.
    pub snapshot_id: String,
    /// Dictionary title from `index.json`.
    pub title: String,
    /// Dictionary revision string from `index.json`.
    pub revision: String,
    /// Yomitan format version from `index.json`.
    pub format: u32,
    /// Attribution text from `index.json`.
    pub attribution: String,
    /// Description text from `index.json`.
    pub description: String,
    /// Verbatim `index.json` payload.
    pub raw_json: String,
}

impl DictionaryMetadata {
    pub(super) fn from_engine(
        snapshot_id: &SnapshotId,
        metadata: &native::DictionaryMetadata,
    ) -> Self {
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
    /// Reference used to load the full article body.
    pub entry: EntryRef,
    /// Entry headword.
    pub term: String,
    /// Entry reading; may be empty for kana-only headwords.
    pub reading: String,
    /// Archive bank and row provenance.
    pub source: SourceLocation,
    /// Whether the query matched the term, reading, or both.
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
    /// Matched dictionary entry header.
    pub hit: LookupHit,
    /// Matched substring range in the input text.
    pub span: DualSpan,
}

/// Outgoing `FormOf` link header with fixed-width link ordinal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "typescript", tsify(large_number_types_as_bigints))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[non_exhaustive]
pub struct FormOfLink {
    /// Entry containing this outgoing `FormOf` link.
    pub source: EntryRef,
    /// Zero-based ordinal among the source entry's `FormOf` items.
    pub position: u32,
    /// Target headword referenced by the link.
    pub term: String,
    /// Inflection or relation labels attached to the link.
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
    /// Outgoing link followed at this step.
    pub link: FormOfLink,
    /// Matched target entry header.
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
    /// Final entry has no outgoing `FormOf` links.
    Terminal,
    /// Outgoing link matched no entry in the pinned snapshots.
    MissingTarget {
        /// Unresolved outgoing link.
        link: FormOfLink,
    },
    /// Last step returned to an ancestor entry already on this path.
    Cycle,
    /// Traversal stopped because `max_depth` was reached.
    DepthLimit {
        /// Link that would have exceeded the depth limit.
        link: FormOfLink,
    },
    /// Traversal stopped because the global `max_links` budget was exhausted.
    LinkLimit {
        /// Entry with unread outgoing links remaining.
        source: EntryRef,
    },
    /// Traversal stopped because the global `max_targets` budget was exhausted.
    TargetLimit {
        /// Link with additional unfollowed target entries.
        link: FormOfLink,
    },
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
    /// Ordered `FormOf` edges traversed along this path.
    pub steps: Vec<FormOfStep>,
    /// Reason traversal ended on this path.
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
    /// Matched dictionary entry header.
    pub hit: LookupHit,
    /// Matched surface range in the input text.
    pub span: DualSpan,
    /// Orthographic normalization steps applied to the surface text.
    pub normalizations: Vec<NormalizationStep>,
    /// Morphological deinflection steps from surface form to headword.
    pub transformations: Vec<DeinflectionStep>,
    /// Resolved `FormOf` paths when `FormOf` expansion was enabled.
    pub form_of: Vec<FormOfPath>,
}

/// Owned glossary item DTO for Phase-2 article loading.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(tag = "type")]
#[non_exhaustive]
pub enum GlossaryItem {
    /// Plain text glossary string.
    Text {
        /// Definition text.
        text: String,
    },
    /// Yomitan structured-content node encoded as JSON.
    StructuredContent {
        /// Raw JSON object for the structured-content item.
        raw_json: String,
    },
    /// Reference to an image resource stored in the snapshot.
    Image {
        /// Resource path within the dictionary snapshot.
        path: String,
        /// Raw JSON object for the image item.
        raw_json: String,
    },
    /// Inflection or redirect link to another headword.
    FormOf {
        /// Target headword.
        term: String,
        /// Inflection or relation labels.
        rules: Vec<String>,
    },
    /// Unrecognized glossary item preserved verbatim.
    Unknown {
        /// Raw JSON value for the unrecognized item.
        raw_json: String,
    },
}

/// Phase-2 full dictionary article DTO loaded by [`EntryRef`].
///
/// Omits raw source JSON because `glossary` already preserves structured term data, cutting loaded word payloads by ~47%.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "typescript", tsify(large_number_types_as_bigints))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[non_exhaustive]
pub struct Article {
    /// Identifier of this entry.
    pub entry: EntryRef,
    /// Archive bank and row provenance.
    pub source: SourceLocation,
    /// Entry headword.
    pub term: String,
    /// Explicit reading field from the archive row; may be empty.
    pub reading: String,
    /// `reading` when non-empty, otherwise `term`.
    pub effective_reading: String,
    /// Tag names of the definition, split on whitespace; empty when the row has none.
    pub definition_tags: Vec<String>,
    /// Deinflection rule names of the entry, split on whitespace.
    pub rules: Vec<String>,
    /// Exact numeric score string from the archive row.
    pub score: String,
    /// Parsed finite `f64` value of `score`, if representable.
    pub score_f64: Option<f64>,
    /// Owned glossary items defining the entry.
    pub glossary: Vec<GlossaryItem>,
    /// Dictionary sequence number grouping related entries.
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
