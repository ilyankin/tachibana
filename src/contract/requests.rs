//! Lookup requests, responses and host profiles.

use super::{
    Article, CoordinateUnit, DualOffset, EntryRef, FormOfPath, JapaneseLookupHit, LookupAtHit,
    LookupHit, Metadata, Tag, TermMeta,
};
use crate::TermKey;
use crate::{
    ContextRanking, FormOfLimit, FormOfOptions, JapaneseLookupLimit, JapaneseLookupOptions,
    JapaneseLookupStats, LookupAtLimit, LookupAtOptions,
};
use serde::{Deserialize, Serialize};

/// Request envelope for exact term/reading lookup.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "typescript", tsify(large_number_types_as_bigints))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[non_exhaustive]
pub struct ExactLookupRequest {
    pub request_id: u64,
    pub query: String,
    pub limit: u32,
}

impl ExactLookupRequest {
    pub fn new(request_id: u64, query: impl Into<String>, limit: u32) -> Self {
        Self {
            request_id,
            query: query.into(),
            limit,
        }
    }
}

/// Response envelope for exact term/reading lookup.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "typescript", tsify(large_number_types_as_bigints))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[non_exhaustive]
pub struct ExactLookupResponse {
    pub request_id: u64,
    pub hits: Vec<LookupHit>,
    pub truncated: bool,
}

/// Request envelope for direct source-text lookup at a UTF-8 or UTF-16 position.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "typescript", tsify(large_number_types_as_bigints))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[non_exhaustive]
pub struct LookupAtRequest {
    pub request_id: u64,
    pub text: String,
    pub position: u32,
    pub unit: CoordinateUnit,
    #[serde(default)]
    #[cfg_attr(feature = "uniffi", uniffi(default))]
    pub options: LookupAtOptions,
}

impl LookupAtRequest {
    pub fn new(
        request_id: u64,
        text: impl Into<String>,
        position: u32,
        unit: CoordinateUnit,
    ) -> Self {
        Self {
            request_id,
            text: text.into(),
            position,
            unit,
            options: Default::default(),
        }
    }

    pub fn with_options(mut self, options: LookupAtOptions) -> Self {
        self.options = options;
        self
    }
}

/// Response envelope for direct source-text lookup.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "typescript", tsify(large_number_types_as_bigints))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[non_exhaustive]
pub struct LookupAtResponse {
    pub request_id: u64,
    pub resolved_position: DualOffset,
    pub text_utf8_len: u32,
    pub text_utf16_len: u32,
    pub hits: Vec<LookupAtHit>,
    pub limits_reached: Vec<LookupAtLimit>,
    pub candidates_searched: u32,
}

/// Request envelope for whole-query Japanese morphological lookup (`lookup_japanese`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "typescript", tsify(large_number_types_as_bigints))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[non_exhaustive]
pub struct JapaneseLookupRequest {
    pub request_id: u64,
    pub query: String,
    /// Required: `JapaneseLookupOptions` has enum fields, so UniFFI can give it no default value.
    pub options: JapaneseLookupOptions,
}

impl JapaneseLookupRequest {
    pub fn new(request_id: u64, query: impl Into<String>) -> Self {
        Self {
            request_id,
            query: query.into(),
            options: Default::default(),
        }
    }

    pub fn with_options(mut self, options: JapaneseLookupOptions) -> Self {
        self.options = options;
        self
    }
}

/// Request envelope for Japanese morphological lookup at a UTF-8 or UTF-16 tap position.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "typescript", tsify(large_number_types_as_bigints))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[non_exhaustive]
pub struct JapaneseLookupAtRequest {
    pub request_id: u64,
    pub text: String,
    pub position: u32,
    pub unit: CoordinateUnit,
    /// Required: `JapaneseLookupOptions` has enum fields, so UniFFI can give it no default value.
    pub options: JapaneseLookupOptions,
}

impl JapaneseLookupAtRequest {
    pub fn new(
        request_id: u64,
        text: impl Into<String>,
        position: u32,
        unit: CoordinateUnit,
    ) -> Self {
        Self {
            request_id,
            text: text.into(),
            position,
            unit,
            options: Default::default(),
        }
    }

    pub fn with_options(mut self, options: JapaneseLookupOptions) -> Self {
        self.options = options;
        self
    }
}

/// Response envelope for whole-query Japanese lookup (`lookup_japanese`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "typescript", tsify(large_number_types_as_bigints))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[non_exhaustive]
pub struct JapaneseLookupResponse {
    pub request_id: u64,
    pub text_utf8_len: u32,
    pub text_utf16_len: u32,
    pub hits: Vec<JapaneseLookupHit>,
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
#[cfg_attr(feature = "typescript", tsify(large_number_types_as_bigints))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[non_exhaustive]
pub struct JapaneseLookupAtResponse {
    pub request_id: u64,
    pub resolved_position: DualOffset,
    pub text_utf8_len: u32,
    pub text_utf16_len: u32,
    pub hits: Vec<JapaneseLookupHit>,
    pub limits_reached: Vec<JapaneseLookupLimit>,
    pub stats: JapaneseLookupStats,
    /// Present when `context.rerank` was requested.
    #[serde(default)]
    #[cfg_attr(feature = "uniffi", uniffi(default = None))]
    pub context: Option<ContextRanking>,
}

/// Request envelope for explicit `FormOf` resolution from a [`EntryRef`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "typescript", tsify(large_number_types_as_bigints))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[non_exhaustive]
pub struct FormOfRequest {
    pub request_id: u64,
    pub entry: EntryRef,
    #[serde(default)]
    #[cfg_attr(feature = "uniffi", uniffi(default))]
    pub options: FormOfOptions,
}

impl FormOfRequest {
    pub fn new(request_id: u64, entry: EntryRef) -> Self {
        Self {
            request_id,
            entry,
            options: Default::default(),
        }
    }

    pub fn with_options(mut self, options: FormOfOptions) -> Self {
        self.options = options;
        self
    }
}

/// Response envelope for explicit `FormOf` resolution.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "typescript", tsify(large_number_types_as_bigints))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[non_exhaustive]
pub struct FormOfResponse {
    pub request_id: u64,
    pub paths: Vec<FormOfPath>,
    pub limits_reached: Vec<FormOfLimit>,
    pub links_read: u32,
    pub targets_followed: u32,
}

/// Request envelope for Phase-2 article body loading.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "typescript", tsify(large_number_types_as_bigints))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[non_exhaustive]
pub struct ArticleRequest {
    pub request_id: u64,
    pub entry: EntryRef,
}

impl ArticleRequest {
    pub fn new(request_id: u64, entry: EntryRef) -> Self {
        Self { request_id, entry }
    }
}

/// Response envelope for Phase-2 article body loading.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "typescript", tsify(large_number_types_as_bigints))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[non_exhaustive]
pub struct ArticleResponse {
    pub request_id: u64,
    pub article: Article,
}

/// Request envelope for snapshot resource loading (CSS, images, uninterpreted banks).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "typescript", tsify(large_number_types_as_bigints))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[non_exhaustive]
pub struct ResourceRequest {
    pub request_id: u64,
    pub snapshot_id: String,
    pub path: String,
}

impl ResourceRequest {
    pub fn new(request_id: u64, snapshot_id: impl Into<String>, path: impl Into<String>) -> Self {
        Self {
            request_id,
            snapshot_id: snapshot_id.into(),
            path: path.into(),
        }
    }
}

/// Response envelope for snapshot resource loading.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "typescript", tsify(large_number_types_as_bigints))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[non_exhaustive]
pub struct ResourceResponse {
    pub request_id: u64,
    pub snapshot_id: String,
    pub path: String,
    pub bytes: Option<Vec<u8>>,
}

/// Request envelope for snapshot metadata (`index.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "typescript", tsify(large_number_types_as_bigints))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[non_exhaustive]
pub struct MetadataRequest {
    pub request_id: u64,
    pub snapshot_id: String,
}

impl MetadataRequest {
    pub fn new(request_id: u64, snapshot_id: impl Into<String>) -> Self {
        Self {
            request_id,
            snapshot_id: snapshot_id.into(),
        }
    }
}

/// Response envelope for snapshot metadata (`index.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "typescript", tsify(large_number_types_as_bigints))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[non_exhaustive]
pub struct MetadataResponse {
    pub request_id: u64,
    pub metadata: Metadata,
}

/// Request envelope for frequency, pitch and IPA data of terms.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "typescript", tsify(large_number_types_as_bigints))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[non_exhaustive]
pub struct TermMetaRequest {
    pub request_id: u64,
    pub keys: Vec<TermKey>,
}

impl TermMetaRequest {
    pub fn new(request_id: u64, keys: Vec<TermKey>) -> Self {
        Self { request_id, keys }
    }
}

/// Metadata of each requested key, in key order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "typescript", tsify(large_number_types_as_bigints))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[non_exhaustive]
pub struct TermMetaResponse {
    pub request_id: u64,
    pub items: Vec<TermMeta>,
}

/// Request envelope for the tag definitions of one pinned snapshot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "typescript", tsify(large_number_types_as_bigints))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[non_exhaustive]
pub struct TagsRequest {
    pub request_id: u64,
    pub snapshot_id: String,
}

impl TagsRequest {
    pub fn new(request_id: u64, snapshot_id: impl Into<String>) -> Self {
        Self {
            request_id,
            snapshot_id: snapshot_id.into(),
        }
    }
}

/// Tag definitions of a snapshot; empty when the dictionary had no `tag_bank`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "typescript", tsify(large_number_types_as_bigints))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[non_exhaustive]
pub struct TagsResponse {
    pub request_id: u64,
    pub tags: Vec<Tag>,
}

/// Request envelope for several articles at once.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "typescript", tsify(large_number_types_as_bigints))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[non_exhaustive]
pub struct ArticlesRequest {
    pub request_id: u64,
    pub entries: Vec<EntryRef>,
}

impl ArticlesRequest {
    pub fn new(request_id: u64, entries: Vec<EntryRef>) -> Self {
        Self {
            request_id,
            entries,
        }
    }
}

/// The requested articles, in request order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "typescript", tsify(large_number_types_as_bigints))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[non_exhaustive]
pub struct ArticlesResponse {
    pub request_id: u64,
    pub articles: Vec<Article>,
}
