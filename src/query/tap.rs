use crate::{
    CancellationToken, Cards, ContextMode, Error, LookupSession, Resolution, TextPosition,
    Utf8Offset, Utf8Span, Utf16Offset,
    resolution::{TapInput, resolve_tap},
};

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

#[derive(Debug)]
enum Position {
    Checked(TextPosition),
    Byte(usize),
    Unit(usize),
}

/// A reader tap. Resolving the query reads no article bodies.
#[must_use = "call resolve or load_cards to run the lookup"]
#[derive(Debug)]
pub struct TapQuery<'s, 't> {
    session: &'s LookupSession,
    text: &'t str,
    position: Position,
    mode: ContextMode,
    ruby: Vec<Ruby>,
    cancel: CancellationToken,
}

impl LookupSession {
    /// Look up a word at a typed UTF-8 or UTF-16 position.
    pub fn at<'s, 't>(
        &'s self,
        text: &'t str,
        position: impl Into<TextPosition>,
    ) -> TapQuery<'s, 't> {
        TapQuery::new(self, text, Position::Checked(position.into()))
    }
    /// Look up a word at a UTF-8 byte offset.
    pub fn at_utf8<'s, 't>(&'s self, text: &'t str, byte: usize) -> TapQuery<'s, 't> {
        TapQuery::new(self, text, Position::Byte(byte))
    }
    /// Look up a word at a UTF-16 code unit offset.
    pub fn at_utf16<'s, 't>(&'s self, text: &'t str, unit: usize) -> TapQuery<'s, 't> {
        TapQuery::new(self, text, Position::Unit(unit))
    }
}

impl<'s, 't> TapQuery<'s, 't> {
    fn new(session: &'s LookupSession, text: &'t str, position: Position) -> Self {
        Self {
            session,
            text,
            position,
            mode: ContextMode::default(),
            ruby: Vec::new(),
            cancel: CancellationToken::default(),
        }
    }

    /// Choose how to use the optional analyzer.
    pub fn context(mut self, mode: ContextMode) -> Self {
        self.mode = mode;
        self
    }
    /// Replace all reading annotations for this query.
    pub fn with_ruby(mut self, ruby: &[Ruby]) -> Self {
        self.ruby = ruby.to_vec();
        self
    }
    /// Cancel this query, including articles loaded by its own terminal.
    pub fn cancellation(mut self, cancel: &CancellationToken) -> Self {
        self.cancel = cancel.clone();
        self
    }

    /// Select words and retain their evidence without loading article bodies.
    pub fn resolve(self) -> Result<Resolution<'s>, Error> {
        let position = match self.position {
            Position::Checked(position) => position,
            Position::Byte(byte) => Utf8Offset::new(self.text, byte)?.into(),
            Position::Unit(unit) => Utf16Offset::new(self.text, unit)?.into(),
        }
        .to_utf8(self.text)?;
        let ruby = self
            .ruby
            .iter()
            .map(|r| (r.base, r.reading.as_str()))
            .collect::<Vec<_>>();
        let selection = resolve_tap(
            self.session,
            TapInput {
                text: self.text,
                position,
                ruby: &ruby,
                mode: self.mode,
                cancel: &self.cancel,
            },
            &mut (),
        )?;
        Ok(Resolution::new(self.session, selection))
    }

    /// Resolve the tap and load every selected word in the same operation.
    pub fn load_cards(self) -> Result<Cards, Error> {
        let cancel = self.cancel.clone();
        self.resolve()?.load_cards_with_cancellation(&cancel)
    }
}
