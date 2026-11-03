//! Lookup requests, responses and host profiles.

use super::{
    ContractArticle, ContractEntryRef, ContractFormOfPath, ContractJapaneseLookupHit,
    ContractLookupHit, ContractMetadata, ContractTextLookupHit, CoordinateUnit, DualOffset,
};
use crate::{
    CancellationToken, ContextRanking, FormOfLimit, FormOfOptions, JapaneseLookupLimit,
    JapaneseLookupOptions, JapaneseRanking, LookupAtLimit, LookupAtOptions, NormalizationOptions,
};
use serde::{Deserialize, Serialize};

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
    pub transformation_ranking: crate::TransformationRanking,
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
    /// Experimental whole-token personal-name fold filter; requires an attached analyzer.
    #[serde(default)]
    pub filter_katakana_names: bool,
    #[serde(default)]
    pub nested_context: bool,
    #[serde(default)]
    pub boundary_ranking: bool,
    /// Experimental 連濁 spelling search; see `JapaneseLookupOptions::rendaku`.
    #[serde(default)]
    pub rendaku: bool,
    /// Entry with the token's reading first among the lemma's hits; see `JapaneseLookupOptions::reading_ranking`.
    #[serde(default)]
    pub reading_ranking: bool,
    /// Two-character expressions that UniDic reads as one word lead their tap; see
    /// `JapaneseLookupOptions::particle_pairs`. On in `contextual` (decision 0044).
    #[serde(default)]
    pub particle_pairs: bool,
    /// See `JapaneseLookupOptions::word_hits`; 0 adds no hits beyond `limit`.
    #[serde(default)]
    pub word_hits: u32,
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
            transformation_ranking: defaults.transformation_ranking,
            diversify_spans: defaults.diversify_spans,
            extended_morphology: defaults.extended_morphology,
            stem_morphology: defaults.stem_morphology,
            connective_morphology: defaults.connective_morphology,
            auxiliary_morphology: defaults.auxiliary_morphology,
            kansai_morphology: defaults.kansai_morphology,
            forward_span_chars: defaults.forward_span_chars as u32,
            context_ranking: defaults.context_ranking,
            filter_katakana_names: defaults.filter_katakana_names,
            nested_context: defaults.nested_context,
            boundary_ranking: defaults.boundary_ranking,
            rendaku: defaults.rendaku,
            reading_ranking: defaults.reading_ranking,
            particle_pairs: defaults.particle_pairs,
            word_hits: defaults.word_hits as u32,
        }
    }
}

/// Hits of one reader tap, over all dictionaries (an article of each term dictionary counts). On UD GSD the right word
/// is among 12 hits for 93.4% of the words, among 16 for 95.8%, among 24 for 96.1%; 16 adds 17% to the page and
/// nothing to the search time.
pub const READER_LOOKUP_LIMIT: u32 = 16;

/// Hits of one word in a reader tap at most, when the entries of the dictionaries that the limit left out of a word
/// are added to it (`JapaneseLookupOptions::word_hits`), so that one dictionary's homophones do not take the card of a
/// word away from the others.
pub const READER_WORD_HITS: u32 = 16;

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
            // Prefer a word starting at the tap while retaining compounds that start earlier.
            forward_span_chars: 2,
            ..Self::variant_c_lexical()
        }
    }

    /// Evaluated context ranking profile (see `JapaneseLookupOptions::contextual`) with the policies that passed
    /// acceptance and need the analyzer: the katakana-name filter and nested A/B/C units (decision 0039), the
    /// reading tier (decision 0041) and the particle pairs (decision 0044).
    pub fn contextual() -> Self {
        Self {
            ranking: JapaneseRanking::FrequencyGuarded,
            diversify_spans: true,
            // The evaluated context profile keeps the order by span length; the analyzer decides the span.
            forward_span_chars: 0,
            context_ranking: true,
            filter_katakana_names: true,
            nested_context: true,
            reading_ranking: true,
            particle_pairs: true,
            ..Self::extended()
        }
    }

    /// Default reader policy: [`Self::contextual`] with a context analyzer, [`Self::extended`] without one, guarded
    /// frequency ranking and span diversification when a frequency dictionary is attached, lexical ranking when it is
    /// not, [`READER_LOOKUP_LIMIT`] hits, and WeightedTieBreak for equal candidates (decision 0039).
    /// [`super::HostSession::reader_options`] picks it for the session.
    pub fn reader(context: bool, frequency: bool) -> Self {
        Self {
            transformation_ranking: crate::TransformationRanking::WeightedTieBreak,
            ..Self::reader_shape(context, frequency)
        }
    }

    /// The reader policy before decisions 0039, 0041 and 0044: [`Self::reader`] without the name filter, nested
    /// units, the reading tier, the particle pairs and WeightedTieBreak. Evaluation reports compare it with the current profile.
    pub fn reader_baseline(context: bool, frequency: bool) -> Self {
        Self {
            filter_katakana_names: false,
            nested_context: false,
            reading_ranking: false,
            particle_pairs: false,
            transformation_ranking: crate::TransformationRanking::PathLength,
            ..Self::reader_shape(context, frequency)
        }
    }

    fn reader_shape(context: bool, frequency: bool) -> Self {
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
        options.word_hits = READER_WORD_HITS;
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

    pub(crate) fn to_engine(&self, cancellation: CancellationToken) -> JapaneseLookupOptions {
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
            transformation_ranking: self.transformation_ranking,
            diversify_spans: self.diversify_spans,
            extended_morphology: self.extended_morphology,
            stem_morphology: self.stem_morphology,
            connective_morphology: self.connective_morphology,
            auxiliary_morphology: self.auxiliary_morphology,
            kansai_morphology: self.kansai_morphology,
            forward_span_chars: self.forward_span_chars as usize,
            context_ranking: self.context_ranking,
            filter_katakana_names: self.filter_katakana_names,
            nested_context: self.nested_context,
            reading_ranking: self.reading_ranking,
            particle_pairs: self.particle_pairs,
            boundary_ranking: self.boundary_ranking,
            rendaku: self.rendaku,
            word_hits: self.word_hits as usize,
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
    #[serde(default)]
    pub katakana_name_candidates_filtered: u32,
    pub candidates_searched: u32,
    pub form_of_links_read: u32,
    pub form_of_targets_followed: u32,
    pub truncated: bool,
    /// Present when `context_ranking` was requested.
    #[serde(default)]
    pub context: Option<ContextRanking>,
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
