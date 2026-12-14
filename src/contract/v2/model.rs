//! V2 wire records. Keep input values closed and new outcome, status and limit codes open.
use super::super::{
    CONTRACT_SCHEMA_VERSION, CoordinateUnit, DualOffset, DualSpan, ReaderCard, ReaderWord, Ruby,
    TokenInfo,
};
use crate::ContextMode;
use serde::{Deserialize, Serialize};

/// Opaque handle. Pass both fields back unchanged.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "typescript", tsify(large_number_types_as_bigints))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[non_exhaustive]
#[serde(deny_unknown_fields)]
pub struct ResolutionId {
    /// Unique session generation.
    pub generation: String,
    /// Non-reused sequence within that generation.
    pub sequence: u64,
}

/// Word in one live selection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "typescript", tsify(large_number_types_as_bigints))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[non_exhaustive]
#[serde(deny_unknown_fields)]
pub struct SelectedWordId {
    /// Handle issued by the owning session.
    pub resolution_id: ResolutionId,
    /// Zero-based selection index.
    pub index: u32,
}

/// Reader tap for resolution or eager loading.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "typescript", tsify(large_number_types_as_bigints))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[non_exhaustive]
#[serde(deny_unknown_fields)]
pub struct ResolveRequest {
    /// Host schema version, required even when other options use defaults.
    pub schema_version: u32,
    /// Caller correlation ID. Reusing it does not share cancellation.
    pub request_id: u64,
    /// Original source text.
    pub text: String,
    /// Tap in the declared unit.
    pub position: u32,
    /// Unit of both the tap and ruby bases.
    pub unit: CoordinateUnit,
    /// Absent selects Automatic.
    #[serde(default)]
    #[cfg_attr(feature = "uniffi", uniffi(default = None))]
    pub context: Option<ContextMode>,
    /// Positive display cap after selection.
    #[serde(default)]
    #[cfg_attr(feature = "uniffi", uniffi(default = None))]
    pub max_words: Option<u32>,
    /// Reading annotations in source order.
    #[serde(default)]
    #[cfg_attr(feature = "uniffi", uniffi(default = []))]
    pub ruby: Vec<Ruby>,
}

/// Subset of a previous selection. Empty loads no articles.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "typescript", tsify(large_number_types_as_bigints))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[non_exhaustive]
#[serde(deny_unknown_fields)]
pub struct LoadSelectedRequest {
    /// Host schema version, required even when other options use defaults.
    pub schema_version: u32,
    /// Caller correlation ID. Reusing it does not share cancellation.
    pub request_id: u64,
    /// Handle issued by the owning session.
    pub resolution_id: ResolutionId,
    /// Duplicates collapse in original selection order.
    pub word_ids: Vec<SelectedWordId>,
}

/// Reader outcome shared by eager, resolved and subset responses.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "typescript", tsify(large_number_types_as_bigints))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[non_exhaustive]
pub struct ReaderDecision {
    /// Original tap.
    pub resolved_position: DualOffset,
    /// Leading word or token bounds.
    pub highlight: Option<DualSpan>,
    /// Tapped token when available.
    pub token: Option<TokenInfo>,
    /// Disabled, Unavailable, Applied, Failed or a future code.
    pub context_status: String,
    /// Found, TokenOnly, NoMatch or a future code.
    pub outcome: String,
    /// Retrieval, recovery and display limit codes.
    pub limits_reached: Vec<String>,
}

/// Word before article loading.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "typescript", tsify(large_number_types_as_bigints))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[non_exhaustive]
pub struct SelectedWord {
    /// Identity within the original selection.
    pub id: SelectedWordId,
    /// Grouped evidence with original hit bounds.
    pub word: ReaderWord,
    /// Origin code for each hit in matching order.
    pub origins: Vec<String>,
}

/// Release the handle when the reader no longer needs the selection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "typescript", tsify(large_number_types_as_bigints))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[non_exhaustive]
pub struct ResolveResponse {
    /// Host schema version, required even when other options use defaults.
    pub schema_version: u32,
    /// Caller correlation ID. Reusing it does not share cancellation.
    pub request_id: u64,
    /// Handle issued by the owning session.
    pub resolution_id: ResolutionId,
    /// Original decision, including the highlight even for an empty subset.
    pub decision: ReaderDecision,
    /// Selected words in display order.
    pub words: Vec<SelectedWord>,
}

/// One selected word with loaded sections.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "typescript", tsify(large_number_types_as_bigints))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[non_exhaustive]
pub struct LoadedCard {
    /// Identity within the original selection.
    pub id: SelectedWordId,
    /// Card with unique articles per dictionary.
    pub card: ReaderCard,
}

/// Subset loaded from a pinned selection.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "typescript", tsify(large_number_types_as_bigints))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[non_exhaustive]
pub struct LoadedCardsResponse {
    /// Host schema version, required even when other options use defaults.
    pub schema_version: u32,
    /// Caller correlation ID. Reusing it does not share cancellation.
    pub request_id: u64,
    /// Handle issued by the owning session.
    pub resolution_id: ResolutionId,
    /// Original decision, including the highlight even for an empty subset.
    pub decision: ReaderDecision,
    /// Requested cards in selection order.
    pub cards: Vec<LoadedCard>,
}

/// One-call lookup. No handle is retained.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "typescript", tsify(large_number_types_as_bigints))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[non_exhaustive]
pub struct CardsResponse {
    /// Host schema version, required even when other options use defaults.
    pub schema_version: u32,
    /// Caller correlation ID. Reusing it does not share cancellation.
    pub request_id: u64,
    /// Original decision, including the highlight even for an empty subset.
    pub decision: ReaderDecision,
    /// Complete cards in display order.
    pub cards: Vec<ReaderCard>,
}

impl ResolveRequest {
    /// A tap with automatic context and no display cap.
    pub fn new(
        request_id: u64,
        text: impl Into<String>,
        position: u32,
        unit: CoordinateUnit,
    ) -> Self {
        Self {
            schema_version: CONTRACT_SCHEMA_VERSION,
            request_id,
            text: text.into(),
            position,
            unit,
            context: None,
            max_words: None,
            ruby: vec![],
        }
    }
}
impl LoadSelectedRequest {
    /// Request a subset without resubmitting text or evidence.
    pub fn new(
        request_id: u64,
        resolution_id: ResolutionId,
        word_ids: Vec<SelectedWordId>,
    ) -> Self {
        Self {
            schema_version: CONTRACT_SCHEMA_VERSION,
            request_id,
            resolution_id,
            word_ids,
        }
    }
}
