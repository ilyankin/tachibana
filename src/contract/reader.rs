//! Reader cards, dictionary sections, ruby annotations, and token metadata.

use super::{Article, DualSpan, JapaneseLookupHit, Span, Tag, TermMeta};
use serde::{Deserialize, Serialize};

/// One ruby base inside the text of a request, in the request's unit, with the text of its `rt`.
/// Empty bases are ignored.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct Ruby {
    /// Span of the annotated base text in the request's coordinate unit.
    pub base: Span,
    /// Ruby text (`rt`) giving the reading of `base`.
    pub reading: String,
}

/// One word of a reader tap: the hits of one headword and reading, in the order the engine ranked them. The first hit
/// gives the span and the chain of forms the card shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "typescript", tsify(large_number_types_as_bigints))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[non_exhaustive]
pub struct ReaderWord {
    /// Grouped headword.
    pub term: String,
    /// Grouped reading.
    pub reading: String,
    /// Matched text span taken from the highest-ranked hit or ruby extension.
    pub span: DualSpan,
    /// Ranked hits sharing `term` and `reading`.
    pub hits: Vec<JapaneseLookupHit>,
}

/// One card of a reader tap with what a popup shows: the word, the metadata of its headword and reading, and the
/// articles of its hits grouped by dictionary.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "typescript", tsify(large_number_types_as_bigints))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[non_exhaustive]
pub struct ReaderCard {
    /// Grouped headword, reading, span, and ranked hits.
    pub word: ReaderWord,
    /// Frequencies (one per dictionary, value and display), pitch accents and IPA of `word.term` and `word.reading`.
    pub meta: TermMeta,
    /// The term tags of every article, each name and category once, sorted by `order` and then by name as Yomitan does.
    pub term_tags: Vec<Tag>,
    /// One section per dictionary that has an article for the card, in the session's dictionary order.
    pub sections: Vec<ReaderSection>,
}

/// The articles of one dictionary in a [`ReaderCard`], in the order of the card's hits.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "typescript", tsify(large_number_types_as_bigints))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[non_exhaustive]
pub struct ReaderSection {
    /// Snapshot identifier of this dictionary section.
    pub snapshot_id: String,
    /// Stable dictionary identifier of this section.
    pub dictionary_id: String,
    /// Effective display title of the dictionary.
    pub title: String,
    /// Unique definitions from this dictionary's tag bank for names in `definition_tags` below, ordered by first use.
    ///
    /// Scoped per section because tag meanings differ across dictionaries. Names missing from the bank carry empty fields.
    pub tags: Vec<Tag>,
    /// Loaded articles from this dictionary, in hit order.
    pub articles: Vec<Article>,
}

/// All analyzer tokens for a sentence furigana pass or card export.
///
/// Kept out of reader card responses because the token list scales linearly with input text length (~46 JSON bytes per
/// UTF-8 byte, exceeding card payloads around 4 KB). `LookupSession` caches the last analyzed text so calling both RPCs
/// analyzes once.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "typescript", tsify(large_number_types_as_bigints))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[non_exhaustive]
pub struct AnalyzeTextRequest {
    /// Caller-assigned identifier echoed in responses and used for cancellation.
    pub request_id: u64,
    /// Input text to segment with the attached context analyzer.
    pub text: String,
}

impl AnalyzeTextRequest {
    /// Creates a text analysis request for `text`.
    pub fn new(request_id: u64, text: impl Into<String>) -> Self {
        Self {
            request_id,
            text: text.into(),
        }
    }
}

/// Every analyzer token of the request text, in order, each with its reading. Empty without an analyzer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "typescript", tsify(large_number_types_as_bigints))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[non_exhaustive]
pub struct AnalyzeTextResponse {
    /// Request identifier echoed from [`AnalyzeTextRequest::request_id`].
    pub request_id: u64,
    /// Analyzer tokens covering the input text in source order.
    pub tokens: Vec<TokenInfo>,
}

/// What the analyzer says of the word under a reader tap. Names are the analyzer's (UniDic); nothing here is needed to
/// show the cards.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "typescript", tsify(large_number_types_as_bigints))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[non_exhaustive]
pub struct TokenInfo {
    /// The token in the text of the request.
    pub span: DualSpan,
    /// The analyzer's dictionary form, which a dictionary may spell otherwise.
    pub lemma: String,
    /// The analyzer's reading of the surface form in hiragana; empty when the analyzer gives none.
    #[serde(default)]
    #[cfg_attr(feature = "uniffi", uniffi(default = ""))]
    pub reading: String,
    /// The part of speech (`partOfSpeech`), the subtype of a proper noun (`name`) and, for an inflected word, the
    /// conjugation class (`partOfSpeech`) and form (`rule`), sorted by `order`.
    pub tags: Vec<Tag>,
    /// The analyzer does not know the word.
    pub oov: bool,
}
