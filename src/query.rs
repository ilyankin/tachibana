//! Native queries borrow their input only until a terminal runs.
//!
//! Use a typed position with `at`, or name the unit with `at_utf8` or `at_utf16`.
//!
//! ```compile_fail,E0277
//! # fn lookup(session: &tachibana::LookupSession) {
//! let _ = session.at("生", 0);
//! # }
//! ```
//!
//! Whole-text search has no tapped token or ruby annotations.
//!
//! ```compile_fail,E0599
//! # fn lookup(session: &tachibana::LookupSession) {
//! let _ = session.search("生").context(tachibana::ContextMode::Required);
//! # }
//! ```
//!
//! ```compile_fail,E0599
//! # fn lookup(session: &tachibana::LookupSession) {
//! let _ = session.search("生").ruby(&[]);
//! # }
//! ```
//!
//! A ruby base always uses UTF-8 byte offsets, even for a UTF-16 tap.
//!
//! ```compile_fail,E0308
//! let base = tachibana::Utf16Span::new("生", 0..1).unwrap();
//! let _ = tachibana::Ruby::new(base, "なま");
//! ```
//!
//! Keep the session alive for lazy loading, or detach with `into_owned()`.
//!
//! ```compile_fail,E0515
//! fn lookup(engine: &tachibana::Engine) -> tachibana::Resolution<'_> {
//!     let session = engine.session().unwrap();
//!     session.search("生").resolve().unwrap()
//! }
//! ```
//!
//! Both query builders must be used.
//!
//! ```compile_fail
//! #![deny(unused_must_use)]
//! # fn lookup(session: &tachibana::LookupSession) {
//! session.search("生");
//! # }
//! ```
//!
//! ```compile_fail
//! #![deny(unused_must_use)]
//! # fn lookup(session: &tachibana::LookupSession) {
//! session.at_utf8("生", 0);
//! # }
//! ```

pub(crate) mod limits;
mod position;
mod prepared;
mod text;
pub use position::{PositionQuery, Ruby};
pub(crate) use prepared::PreparedAnalysis;
pub use prepared::PreparedText;
pub use text::{MatchMode, TextQuery};

use crate::{AnalyzedToken, AnalyzedUnit, ContextAnalysis, Error, Utf8Offset};
use std::sync::Arc;

fn validate_max_words(max_words: Option<u32>) -> Result<(), Error> {
    match max_words {
        Some(0) => Err(Error::InvalidLimit),
        _ => Ok(()),
    }
}

/// How a reader tap uses the session's morphological analyzer.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[non_exhaustive]
#[derive(serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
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
#[cfg_attr(feature = "eval", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "eval", serde(rename_all = "snake_case"))]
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
pub struct Analysis {
    tokens: Arc<Vec<AnalyzedToken>>,
    units: Option<Arc<Vec<AnalyzedUnit>>>,
}

impl Analysis {
    pub(crate) fn checked(
        text: &str,
        output: ContextAnalysis,
        primary: Option<&Self>,
    ) -> Result<Self, Error> {
        crate::context::validate_analysis(text, &output)?;
        let tokens = if let Some(primary) = primary {
            if primary.tokens() != output.tokens {
                return Err(Error::InvalidLookupOptions(
                    "nested analysis must retain the prepared primary tokens",
                ));
            }
            primary.tokens.clone()
        } else {
            Arc::new(output.tokens)
        };
        Ok(Self {
            tokens,
            units: (!output.units.is_empty()).then(|| Arc::new(output.units)),
        })
    }

    /// Primary tokens in source order, including any zero-width insertions.
    pub fn tokens(&self) -> &[AnalyzedToken] {
        &self.tokens
    }

    /// Optional finer splits of the primary tokens.
    pub fn units(&self) -> &[AnalyzedUnit] {
        self.units.as_deref().map_or(&[], Vec::as_slice)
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
