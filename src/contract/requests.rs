//! Lookup requests, responses and host profiles.

use super::{
    ContractArticle, ContractEntryRef, ContractFormOfPath, ContractJapaneseLookupHit,
    ContractLookupHit, ContractMetadata, ContractTag, ContractTermMeta, ContractTextLookupHit,
    CoordinateUnit, DualOffset, TermKey,
};
use crate::{
    ContextRanking, FormOfLimit, FormOfOptions, JapaneseLookupLimit, JapaneseLookupOptions,
    JapaneseLookupStats, LookupAtLimit, LookupAtOptions,
};
use serde::{Deserialize, Serialize};

/// Request envelope for exact term/reading lookup.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct ExactLookupRequest {
    pub request_id: u64,
    pub query: String,
    pub limit: u32,
}

/// Response envelope for exact term/reading lookup.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct ExactLookupResponse {
    pub request_id: u64,
    pub hits: Vec<ContractLookupHit>,
    pub truncated: bool,
}

/// Request envelope for direct source-text lookup at a UTF-8 or UTF-16 position.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct TextPositionLookupRequest {
    pub request_id: u64,
    pub text: String,
    pub position: u32,
    pub unit: CoordinateUnit,
    pub options: LookupAtOptions,
}

/// Response envelope for direct source-text lookup.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct TextPositionLookupResponse {
    pub request_id: u64,
    pub resolved_position: DualOffset,
    pub text_utf8_len: u32,
    pub text_utf16_len: u32,
    pub hits: Vec<ContractTextLookupHit>,
    pub limits_reached: Vec<LookupAtLimit>,
    pub candidates_searched: u32,
}

/// Request envelope for whole-query Japanese morphological lookup (`lookup_japanese`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct JapaneseQueryLookupRequest {
    pub request_id: u64,
    pub query: String,
    pub options: JapaneseLookupOptions,
}

/// Request envelope for Japanese morphological lookup at a UTF-8 or UTF-16 tap position.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct JapanesePositionLookupRequest {
    pub request_id: u64,
    pub text: String,
    pub position: u32,
    pub unit: CoordinateUnit,
    pub options: JapaneseLookupOptions,
}

/// Response envelope for whole-query Japanese lookup (`lookup_japanese`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct JapaneseQueryLookupResponse {
    pub request_id: u64,
    pub text_utf8_len: u32,
    pub text_utf16_len: u32,
    pub hits: Vec<ContractJapaneseLookupHit>,
    pub limits_reached: Vec<JapaneseLookupLimit>,
    pub stats: JapaneseLookupStats,
    /// Present when `context.rerank` was requested.
    #[serde(default)]
    #[cfg_attr(feature = "uniffi", uniffi(default = None))]
    pub context: Option<ContextRanking>,
}

/// Response envelope for Japanese lookup at a tap position (`lookup_japanese_at`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct JapanesePositionLookupResponse {
    pub request_id: u64,
    pub resolved_position: DualOffset,
    pub text_utf8_len: u32,
    pub text_utf16_len: u32,
    pub hits: Vec<ContractJapaneseLookupHit>,
    pub limits_reached: Vec<JapaneseLookupLimit>,
    pub stats: JapaneseLookupStats,
    /// Present when `context.rerank` was requested.
    #[serde(default)]
    #[cfg_attr(feature = "uniffi", uniffi(default = None))]
    pub context: Option<ContextRanking>,
}

/// Request envelope for explicit `FormOf` resolution from a [`ContractEntryRef`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct FormOfRequest {
    pub request_id: u64,
    pub entry: ContractEntryRef,
    pub options: FormOfOptions,
}

/// Response envelope for explicit `FormOf` resolution.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct FormOfResponse {
    pub request_id: u64,
    pub paths: Vec<ContractFormOfPath>,
    pub limits_reached: Vec<FormOfLimit>,
    pub links_read: u32,
    pub targets_followed: u32,
}

/// Request envelope for Phase-2 article body loading.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct ArticleRequest {
    pub request_id: u64,
    pub entry: ContractEntryRef,
}

/// Response envelope for Phase-2 article body loading.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct ArticleResponse {
    pub request_id: u64,
    pub article: ContractArticle,
}

/// Request envelope for snapshot resource loading (CSS, images, uninterpreted banks).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct ResourceRequest {
    pub request_id: u64,
    pub snapshot_id: String,
    pub path: String,
}

/// Response envelope for snapshot resource loading.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct ResourceResponse {
    pub request_id: u64,
    pub snapshot_id: String,
    pub path: String,
    pub bytes: Option<Vec<u8>>,
}

/// Request envelope for snapshot metadata (`index.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct MetadataRequest {
    pub request_id: u64,
    pub snapshot_id: String,
}

/// Response envelope for snapshot metadata (`index.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct MetadataResponse {
    pub request_id: u64,
    pub metadata: ContractMetadata,
}

/// Request envelope for frequency, pitch and IPA data of terms.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct TermMetaRequest {
    pub request_id: u64,
    pub keys: Vec<TermKey>,
}

/// Metadata of each requested key, in key order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct TermMetaResponse {
    pub request_id: u64,
    pub items: Vec<ContractTermMeta>,
}

/// Request envelope for the tag definitions of one pinned snapshot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct TagsRequest {
    pub request_id: u64,
    pub snapshot_id: String,
}

/// Tag definitions of a snapshot; empty when the dictionary had no `tag_bank`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct TagsResponse {
    pub request_id: u64,
    pub tags: Vec<ContractTag>,
}

/// Request envelope for several articles at once.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct ArticlesRequest {
    pub request_id: u64,
    pub entries: Vec<ContractEntryRef>,
}

/// The requested articles, in request order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct ArticlesResponse {
    pub request_id: u64,
    pub articles: Vec<ContractArticle>,
}
