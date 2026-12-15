use crate::{
    CancellationToken, CandidateSet, ContextMode, Error, JapaneseLookupOptions, LoadedResolution,
    LookupSession, PreparedText, Resolution, TextCoordinateMap, TextPosition, Utf8Offset, Utf8Span,
    diagnostics::{Explanation, Observer, Trace},
    resolution::{TapInput, resolve_tap},
};

use super::{limits, validate_max_words};

/// A reading annotation over a checked UTF-8 span in the original text.
#[derive(Debug, Clone)]
pub struct Ruby {
    base: Utf8Span,
    reading: String,
}

impl Ruby {
    /// The terminal checks the base span against the query text.
    pub fn new(base: Utf8Span, reading: impl Into<String>) -> Self {
        Self {
            base,
            reading: reading.into(),
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub(super) enum Position {
    Checked(TextPosition),
    Byte(usize),
    Unit(usize),
}

impl Position {
    fn resolve(self, text: &str, map: Option<&TextCoordinateMap>) -> Result<Utf8Offset, Error> {
        match self {
            Self::Checked(TextPosition::Utf16(offset)) => {
                TextPosition::tap_utf16(text, offset.get(), map)
            }
            Self::Checked(position) => position.to_utf8(text),
            Self::Byte(byte) => TextPosition::tap_utf8(text, byte),
            Self::Unit(unit) => TextPosition::tap_utf16(text, unit, map),
        }
    }
}

/// A position-based lookup query. Resolving the query reads no article bodies.
#[must_use = "call candidates, resolve, load or explain to run the lookup"]
#[derive(Debug)]
pub struct PositionQuery<'s, 't> {
    session: &'s LookupSession,
    text: &'t str,
    prepared: Option<&'t PreparedText<'s, 't>>,
    position: Position,
    mode: ContextMode,
    ruby: Result<Vec<Ruby>, limits::InputLimit>,
    max_words: Option<u32>,
    cancel: CancellationToken,
}

impl LookupSession {
    /// Look up a word at a typed UTF-8 or UTF-16 position.
    pub fn at<'s, 't>(
        &'s self,
        text: &'t str,
        position: impl Into<TextPosition>,
    ) -> PositionQuery<'s, 't> {
        PositionQuery::new(self, text, Position::Checked(position.into()))
    }
    /// Look up a word at a UTF-8 byte offset.
    pub fn at_utf8<'s, 't>(&'s self, text: &'t str, byte: usize) -> PositionQuery<'s, 't> {
        PositionQuery::new(self, text, Position::Byte(byte))
    }
    /// Look up a word at a UTF-16 code unit offset.
    pub fn at_utf16<'s, 't>(&'s self, text: &'t str, unit: usize) -> PositionQuery<'s, 't> {
        PositionQuery::new(self, text, Position::Unit(unit))
    }
}

impl<'s, 't> PositionQuery<'s, 't> {
    fn new(session: &'s LookupSession, text: &'t str, position: Position) -> Self {
        Self {
            session,
            text,
            prepared: None,
            position,
            mode: ContextMode::default(),
            ruby: Ok(Vec::new()),
            max_words: None,
            cancel: CancellationToken::default(),
        }
    }

    pub(super) fn prepared(document: &'t PreparedText<'s, 't>, position: Position) -> Self {
        Self {
            prepared: Some(document),
            ..Self::new(document.session, document.text, position)
        }
    }

    /// Choose how to use the optional analyzer.
    pub fn context(mut self, mode: ContextMode) -> Self {
        self.mode = mode;
        self
    }
    /// Replace all reading annotations for this query.
    pub fn ruby(mut self, ruby: &[Ruby]) -> Self {
        self.ruby =
            limits::ruby(ruby.len(), ruby.iter().map(|r| r.reading.len())).map(|()| ruby.to_vec());
        self
    }
    /// Cap the number of displayed words after recovery and grouping. Terminals reject zero.
    ///
    /// By default, all words found within the retrieval budgets are kept.
    pub fn max_words(mut self, max_words: u32) -> Self {
        self.max_words = Some(max_words);
        self
    }
    /// Cancel this query, including articles loaded by its own terminal.
    pub fn cancellation(mut self, cancel: &CancellationToken) -> Self {
        self.cancel = cancel.clone();
        self
    }

    fn run<T>(&self, query: impl FnOnce(TapInput<'_>) -> Result<T, Error>) -> Result<T, Error> {
        limits::text(self.text)?;
        let position = self
            .position
            .resolve(self.text, self.prepared.map(|doc| &doc.coordinates))?;
        validate_max_words(self.max_words)?;
        self.cancel.check()?;
        let ruby = self
            .ruby
            .as_ref()
            .map_err(|&bound| Error::from(bound))?
            .iter()
            .map(|r| (r.base, r.reading.as_str()))
            .collect::<Vec<_>>();
        query(TapInput {
            text: self.text,
            position,
            prepared: self.prepared.map(|doc| &doc.analysis),
            ruby: &ruby,
            mode: self.mode,
            cancel: &self.cancel,
        })
    }

    /// Retrieve ranked hits before grouping, ruby adjustment or reader filtering.
    ///
    /// The terminal validates ruby spans and leaves the hit pool independent of the display cap.
    pub fn candidates(self) -> Result<CandidateSet, Error> {
        self.run(|input| {
            let (_, context, crate::japanese_lookup::RankedLookup { result: lookup, .. }, _) =
                input.retrieve(self.session, None, &mut ())?;
            Ok(CandidateSet::new(
                lookup.hits,
                lookup.limits_reached,
                context.status(),
            ))
        })
    }

    /// Select words and retain their evidence without loading article bodies.
    pub fn resolve(self) -> Result<Resolution<'s>, Error> {
        self.resolve_observed(None, &mut ())
    }

    fn resolve_observed(
        self,
        options: Option<&JapaneseLookupOptions>,
        observer: &mut dyn Observer,
    ) -> Result<Resolution<'s>, Error> {
        let mut selection =
            self.run(|input| resolve_tap(self.session, input, options, observer))?;
        selection.limit_words(self.max_words, observer);
        self.cancel.check()?;
        selection.observe_highlight(observer);
        Ok(Resolution::new(self.session, selection))
    }

    /// Resolve the tap once and return the decision with its trace.
    pub fn explain(self) -> Result<Explanation, Error> {
        self.explain_observed(None)
    }

    fn explain_observed(
        self,
        options: Option<&JapaneseLookupOptions>,
    ) -> Result<Explanation, Error> {
        let mut trace = Trace::default();
        let selection = self.resolve_observed(options, &mut trace)?.into_owned();
        Ok(Explanation::new(selection, trace))
    }

    #[cfg(feature = "eval")]
    pub(crate) fn explain_with_options(
        self,
        options: &JapaneseLookupOptions,
    ) -> Result<Explanation, Error> {
        self.explain_observed(Some(options))
    }

    pub(crate) fn resolve_with_options(
        self,
        options: &JapaneseLookupOptions,
    ) -> Result<Resolution<'s>, Error> {
        self.resolve_observed(Some(options), &mut ())
    }

    /// Resolve the lookup and load every selected word in the same operation.
    pub fn load(self) -> Result<LoadedResolution, Error> {
        let cancel = self.cancel.clone();
        self.resolve()?.load_with_cancellation(&cancel)
    }
}
