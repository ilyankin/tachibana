//! Context policy and validated analysis shared by native reader queries.

mod tap;
pub use tap::{Ruby, TapQuery};

use crate::{AnalyzedToken, AnalyzedUnit, ContextAnalysis, Error, Utf8Offset};
use std::sync::Arc;

/// How a reader tap uses the session's morphological analyzer.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum ContextMode {
    /// Use context when available. Otherwise use the full dictionary-only profile.
    #[default]
    Automatic,
    /// Skip the analyzer, including any cached analysis.
    Disabled,
    /// Fail if the analyzer is absent or cannot analyze the original text.
    Required,
}

/// Outcome of primary analysis, independent of dictionary matches and changes in rank.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ContextStatus {
    /// The caller disabled context.
    Disabled,
    /// The session has no analyzer.
    Unavailable,
    /// Analysis succeeded, even if the tap covers a symbol or an unknown word.
    Applied,
    /// The analyzer reported a recoverable failure on the original text.
    Failed,
}

/// A validated snapshot of the analyzer's output for the original text.
/// Clones share the same token storage and remain valid after subsequent lookups.
#[derive(Debug, Clone)]
pub struct Analysis(Arc<ContextAnalysis>);

impl Analysis {
    pub(crate) fn checked(text: &str, output: ContextAnalysis) -> Result<Self, Error> {
        crate::context::validate_analysis(text, &output)?;
        Ok(Self(Arc::new(output)))
    }

    /// Primary tokens in source order, including any zero-width insertions.
    pub fn tokens(&self) -> &[AnalyzedToken] {
        &self.0.tokens
    }

    /// Optional finer splits of the primary tokens.
    pub fn units(&self) -> &[AnalyzedUnit] {
        &self.0.units
    }

    /// The primary token covering a UTF-8 position in the analyzed text.
    /// Returns None in gaps, inside a scalar and at the end. Inserted tokens cover no positions.
    pub fn token_at(&self, position: Utf8Offset) -> Option<&AnalyzedToken> {
        let tokens = self.tokens();
        let index = tokens.partition_point(|token| token.span.end() <= position);
        let token = tokens.get(index)?;
        let offset = position.get().checked_sub(token.span.start().get())?;
        token.surface.is_char_boundary(offset).then_some(token)
    }
}

#[derive(Debug)]
pub(crate) enum ReaderContext {
    Disabled,
    Unavailable,
    Applied(Analysis),
    Failed,
}

impl ReaderContext {
    pub(crate) fn status(&self) -> ContextStatus {
        match self {
            Self::Disabled => ContextStatus::Disabled,
            Self::Unavailable => ContextStatus::Unavailable,
            Self::Applied(_) => ContextStatus::Applied,
            Self::Failed => ContextStatus::Failed,
        }
    }

    pub(crate) fn analysis(&self) -> Option<&Analysis> {
        match self {
            Self::Applied(analysis) => Some(analysis),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AnalysisEvent {
    SpellingFailed,
}
