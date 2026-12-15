use std::cell::OnceCell;

use crate::{
    Analysis, AnalyzedToken, CancellationToken, Error, LookupSession, TextCoordinateMap,
    TextPosition,
};

use super::{PositionQuery, limits, position::Position};

/// Text prepared for repeated reader taps in the same session.
///
/// It borrows the original text, indexes its UTF-8 and UTF-16 coordinates, and retains successful
/// analyzer output for the lifetime of this document. Position options belong to each query.
#[derive(Debug)]
pub struct PreparedText<'s, 't> {
    pub(super) session: &'s LookupSession,
    pub(super) text: &'t str,
    pub(super) coordinates: TextCoordinateMap,
    pub(super) analysis: PreparedAnalysis,
}

impl LookupSession {
    /// Index a document's coordinates for repeated reader taps.
    ///
    /// This checks the lookup text size and performs no dictionary lookup or morphological analysis.
    pub fn prepare<'s, 't>(&'s self, text: &'t str) -> Result<PreparedText<'s, 't>, Error> {
        limits::text(text)?;
        Ok(PreparedText {
            session: self,
            text,
            coordinates: TextCoordinateMap::new(text),
            analysis: PreparedAnalysis::default(),
        })
    }
}

impl<'s> PreparedText<'s, '_> {
    /// Build a query at a typed UTF-8 or UTF-16 position.
    /// The terminal checks that the position starts a scalar in this document.
    pub fn at(&self, position: impl Into<TextPosition>) -> PositionQuery<'s, '_> {
        PositionQuery::prepared(self, Position::Checked(position.into()))
    }

    /// Build a query at a UTF-8 byte offset. The terminal validates the offset.
    pub fn at_utf8(&self, byte: usize) -> PositionQuery<'s, '_> {
        PositionQuery::prepared(self, Position::Byte(byte))
    }

    /// Build a query at a UTF-16 code-unit offset. The terminal validates the offset.
    pub fn at_utf16(&self, unit: usize) -> PositionQuery<'s, '_> {
        PositionQuery::prepared(self, Position::Unit(unit))
    }

    /// Borrow the validated primary tokens in source order.
    ///
    /// Uses retained tokens when available and analyzes the text on demand. Context-enabled taps
    /// may request finer splits through a separate analyzer call. Without an analyzer this
    /// returns [`Error::ContextUnavailable`]. Failed analysis can be retried.
    pub fn tokens(&self) -> Result<&[AnalyzedToken], Error> {
        Ok(self.analysis.primary(self.session, self.text)?.tokens())
    }
}

#[derive(Debug, Default)]
pub(crate) struct PreparedAnalysis {
    primary: OnceCell<Analysis>,
    with_units: OnceCell<Analysis>,
}

impl PreparedAnalysis {
    fn primary(&self, session: &LookupSession, text: &str) -> Result<&Analysis, Error> {
        if let Some(analysis) = self.with_units.get() {
            return Ok(analysis);
        }
        if let Some(analysis) = self.primary.get() {
            return Ok(analysis);
        }
        let analysis = session.analyze_original(text, false, None, None)?;
        Ok(self.primary.get_or_init(|| analysis))
    }

    pub(crate) fn with_units(
        &self,
        session: &LookupSession,
        text: &str,
        cancel: &CancellationToken,
    ) -> Result<&Analysis, Error> {
        if let Some(analysis) = self.with_units.get() {
            return Ok(analysis);
        }
        // The existing analyzer interface may compute the primary tokens again when asked for splits.
        // Verify them against any already published tokens and keep sharing that allocation.
        let analysis = session.analyze_original(text, true, Some(cancel), self.primary.get())?;
        Ok(self.with_units.get_or_init(|| analysis))
    }
}
