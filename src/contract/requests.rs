//! Lookup requests, responses and host profiles.

use super::{
    Article, CoordinateUnit, DictionaryMetadata, DualOffset, EntryRef, FormOfPath,
    JapaneseLookupHit, LookupAtHit, LookupHit, Tag, TermMeta,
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
    /// Caller-assigned identifier echoed in responses and used for cancellation.
    pub request_id: u64,
    /// Exact term or reading string to look up.
    pub query: String,
    /// Maximum number of hits to return.
    pub limit: u32,
}

impl ExactLookupRequest {
    /// Creates an exact lookup request.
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
    /// Request identifier echoed from [`ExactLookupRequest::request_id`].
    pub request_id: u64,
    /// Matching entry headers in dictionary order.
    pub hits: Vec<LookupHit>,
    /// `true` when additional matches existed beyond `limit`.
    pub truncated: bool,
}

/// Request envelope for direct source-text lookup at a UTF-8 or UTF-16 position.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "typescript", tsify(large_number_types_as_bigints))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[non_exhaustive]
pub struct LookupAtRequest {
    /// Caller-assigned identifier echoed in responses and used for cancellation.
    pub request_id: u64,
    /// Source text to scan starting at `position`.
    pub text: String,
    /// Start offset in `text`, measured in `unit`.
    pub position: u32,
    /// Coordinate system for `position`.
    pub unit: CoordinateUnit,
    /// Scan limits and matching options; defaults to [`LookupAtOptions::default`].
    #[serde(default)]
    #[cfg_attr(feature = "uniffi", uniffi(default))]
    pub options: LookupAtOptions,
}

impl LookupAtRequest {
    /// Creates a direct position lookup request with default options.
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

    /// Replaces the lookup options on this request.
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
    /// Request identifier echoed from [`LookupAtRequest::request_id`].
    pub request_id: u64,
    /// Validated start offset in both UTF-8 and UTF-16 coordinates.
    pub resolved_position: DualOffset,
    /// Total byte length of the request text in UTF-8.
    pub text_utf8_len: u32,
    /// Total code-unit length of the request text in UTF-16.
    pub text_utf16_len: u32,
    /// Matching entry headers paired with their source spans.
    pub hits: Vec<LookupAtHit>,
    /// Search budgets hit during scanning, if any.
    pub limits_reached: Vec<LookupAtLimit>,
    /// Number of prefix substrings queried against the dictionaries.
    pub candidates_searched: u32,
}

/// Request envelope for whole-query Japanese morphological lookup (`lookup_japanese`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "typescript", tsify(large_number_types_as_bigints))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[non_exhaustive]
pub struct JapaneseLookupRequest {
    /// Caller-assigned identifier echoed in responses and used for cancellation.
    pub request_id: u64,
    /// Whole Japanese query string to normalize, deinflect, and look up.
    pub query: String,
    /// Required: `JapaneseLookupOptions` has enum fields, so UniFFI can give it no default value.
    pub options: JapaneseLookupOptions,
}

impl JapaneseLookupRequest {
    /// Creates a whole-query Japanese lookup request with default options.
    pub fn new(request_id: u64, query: impl Into<String>) -> Self {
        Self {
            request_id,
            query: query.into(),
            options: Default::default(),
        }
    }

    /// Replaces the lookup options on this request.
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
    /// Caller-assigned identifier echoed in responses and used for cancellation.
    pub request_id: u64,
    /// Source text containing the tapped word.
    pub text: String,
    /// Tap offset in `text`, measured in `unit`.
    pub position: u32,
    /// Coordinate system for `position`.
    pub unit: CoordinateUnit,
    /// Required: `JapaneseLookupOptions` has enum fields, so UniFFI can give it no default value.
    pub options: JapaneseLookupOptions,
}

impl JapaneseLookupAtRequest {
    /// Creates a position-based Japanese lookup request with default options.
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

    /// Replaces the lookup options on this request.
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
    /// Request identifier echoed from [`JapaneseLookupRequest::request_id`].
    pub request_id: u64,
    /// Total byte length of `query` in UTF-8.
    pub text_utf8_len: u32,
    /// Total code-unit length of `query` in UTF-16.
    pub text_utf16_len: u32,
    /// Ranked Japanese lookup hits with spans and transformation provenance.
    pub hits: Vec<JapaneseLookupHit>,
    /// Search budgets hit during lookup, if any.
    pub limits_reached: Vec<JapaneseLookupLimit>,
    /// Candidate and query counters from the lookup.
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
    /// Request identifier echoed from [`JapaneseLookupAtRequest::request_id`].
    pub request_id: u64,
    /// Validated tap offset in both UTF-8 and UTF-16 coordinates.
    pub resolved_position: DualOffset,
    /// Total byte length of `text` in UTF-8.
    pub text_utf8_len: u32,
    /// Total code-unit length of `text` in UTF-16.
    pub text_utf16_len: u32,
    /// Ranked Japanese lookup hits with spans and transformation provenance.
    pub hits: Vec<JapaneseLookupHit>,
    /// Search budgets hit during lookup, if any.
    pub limits_reached: Vec<JapaneseLookupLimit>,
    /// Candidate and query counters from the lookup.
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
    /// Caller-assigned identifier echoed in responses and used for cancellation.
    pub request_id: u64,
    /// Starting entry whose outgoing `FormOf` links are traversed.
    pub entry: EntryRef,
    /// Traversal depth and budget limits; defaults to [`FormOfOptions::default`].
    #[serde(default)]
    #[cfg_attr(feature = "uniffi", uniffi(default))]
    pub options: FormOfOptions,
}

impl FormOfRequest {
    /// Creates a `FormOf` resolution request with default traversal limits.
    pub fn new(request_id: u64, entry: EntryRef) -> Self {
        Self {
            request_id,
            entry,
            options: Default::default(),
        }
    }

    /// Replaces the `FormOf` traversal options on this request.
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
    /// Request identifier echoed from [`FormOfRequest::request_id`].
    pub request_id: u64,
    /// Resolved `FormOf` paths originating from the requested entry.
    pub paths: Vec<FormOfPath>,
    /// Traversal budgets hit during resolution, if any.
    pub limits_reached: Vec<FormOfLimit>,
    /// Total outgoing `FormOf` links read across visited entries.
    pub links_read: u32,
    /// Total target entries followed across all paths.
    pub targets_followed: u32,
}

/// Request envelope for Phase-2 article body loading.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "typescript", tsify(large_number_types_as_bigints))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[non_exhaustive]
pub struct ArticleRequest {
    /// Caller-assigned identifier echoed in responses and used for cancellation.
    pub request_id: u64,
    /// Entry reference from a Phase-1 lookup hit.
    pub entry: EntryRef,
}

impl ArticleRequest {
    /// Creates a single-article load request.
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
    /// Request identifier echoed from [`ArticleRequest::request_id`].
    pub request_id: u64,
    /// Loaded dictionary article.
    pub article: Article,
}

/// Request envelope for snapshot resource loading (CSS, images, uninterpreted banks).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "typescript", tsify(large_number_types_as_bigints))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[non_exhaustive]
pub struct ResourceRequest {
    /// Caller-assigned identifier echoed in responses and used for cancellation.
    pub request_id: u64,
    /// Pinned snapshot identifier owning the resource.
    pub snapshot_id: String,
    /// Archive-relative path of the resource (for example, `styles.css`).
    pub path: String,
}

impl ResourceRequest {
    /// Creates a snapshot resource load request.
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
    /// Request identifier echoed from [`ResourceRequest::request_id`].
    pub request_id: u64,
    /// Snapshot identifier echoed from the request.
    pub snapshot_id: String,
    /// Resource path echoed from the request.
    pub path: String,
    /// Raw resource bytes, or `None` if no resource exists at `path`.
    pub bytes: Option<Vec<u8>>,
}

/// Request envelope for snapshot metadata (`index.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "typescript", tsify(large_number_types_as_bigints))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[non_exhaustive]
pub struct MetadataRequest {
    /// Caller-assigned identifier echoed in responses and used for cancellation.
    pub request_id: u64,
    /// Pinned snapshot identifier to inspect.
    pub snapshot_id: String,
}

impl MetadataRequest {
    /// Creates a snapshot metadata request.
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
    /// Request identifier echoed from [`MetadataRequest::request_id`].
    pub request_id: u64,
    /// Snapshot `index.json` metadata.
    pub metadata: DictionaryMetadata,
}

/// Request envelope for frequency, pitch and IPA data of terms.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "typescript", tsify(large_number_types_as_bigints))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[non_exhaustive]
pub struct TermMetaRequest {
    /// Caller-assigned identifier echoed in responses and used for cancellation.
    pub request_id: u64,
    /// Term and reading pairs to fetch metadata for.
    pub keys: Vec<TermKey>,
}

impl TermMetaRequest {
    /// Creates a term metadata request.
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
    /// Request identifier echoed from [`TermMetaRequest::request_id`].
    pub request_id: u64,
    /// Aggregated metadata for each requested key, in request order.
    pub items: Vec<TermMeta>,
}

/// Request envelope for the tag definitions of one pinned snapshot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "typescript", tsify(large_number_types_as_bigints))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[non_exhaustive]
pub struct TagsRequest {
    /// Caller-assigned identifier echoed in responses and used for cancellation.
    pub request_id: u64,
    /// Pinned snapshot identifier whose tag bank is requested.
    pub snapshot_id: String,
}

impl TagsRequest {
    /// Creates a tag-bank request for `snapshot_id`.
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
    /// Request identifier echoed from [`TagsRequest::request_id`].
    pub request_id: u64,
    /// Tag definitions from the snapshot's `tag_bank`.
    pub tags: Vec<Tag>,
}

/// Request envelope for several articles at once.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "typescript", tsify(large_number_types_as_bigints))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[non_exhaustive]
pub struct ArticlesRequest {
    /// Caller-assigned identifier echoed in responses and used for cancellation.
    pub request_id: u64,
    /// Entry references to load in a single batch.
    pub entries: Vec<EntryRef>,
}

impl ArticlesRequest {
    /// Creates a batch article load request.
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
    /// Request identifier echoed from [`ArticlesRequest::request_id`].
    pub request_id: u64,
    /// Loaded articles in request order.
    pub articles: Vec<Article>,
}
