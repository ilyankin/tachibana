//! Reader cards, dictionary sections, tag chips and ruby preferences.

use super::{
    ContractArticle, ContractDictionaryInfo, ContractEntryRef, ContractError,
    ContractJapaneseLookupHit, ContractSpan, ContractTag, ContractTermMeta, CoordinateUnit,
    DualOffset, DualSpan, JapanesePositionLookupResponse, convert_span,
};
use super::{coordinates::checked_u32_span, ruby};
use crate::{ContextRanking, JapaneseLookupLimit, JapaneseLookupOptions, READER_LOOKUP_LIMIT};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Profile selection for a reader lookup. Explicit context ranking requires an attached analyzer.
/// If an attached analyzer fails, every profile keeps its dictionary results without analyzer annotations.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum ReaderLookupProfile {
    /// Select context ranking when an analyzer is attached, extended morphology otherwise.
    #[default]
    Automatic,
    Extended,
    Contextual,
    /// All supported morphology, source order, without context ranking.
    Recall,
}

/// Client-configurable reader policy. Existing reader methods use this configuration's defaults.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(default)]
#[non_exhaustive]
pub struct ReaderLookupConfig {
    pub profile: ReaderLookupProfile,
    /// Maximum hits before grouping into cards, rather than the number of cards. Unless `word_hits` is 0, every
    /// profile but `Recall` then adds the hits of the dictionaries that have none of a chosen word, so a response can
    /// hold more hits than `limit`; the first `limit` hits are the same either way.
    #[cfg_attr(feature = "uniffi", uniffi(default = 16))]
    pub limit: u32,
    /// Hits of one word at most when those are added; `None` follows the profile (`READER_WORD_HITS`, 0 for `Recall`),
    /// `Some(0)` adds none and `Some(n)` sets the limit for every profile, `Recall` included.
    #[cfg_attr(feature = "uniffi", uniffi(default = None))]
    pub word_hits: Option<u32>,
    /// Name-fold filter; `None` follows the profile. Recall always preserves its original candidates.
    #[cfg_attr(feature = "uniffi", uniffi(default = None))]
    pub filter_katakana_names: Option<bool>,
    /// Order of equal candidates; `None` follows the profile.
    #[cfg_attr(feature = "uniffi", uniffi(default = None))]
    pub transformation_ranking: Option<crate::TransformationRanking>,
    /// Nested A/B/C units; `None` follows the profile.
    #[cfg_attr(feature = "uniffi", uniffi(default = None))]
    pub nested_units: Option<bool>,
    /// Entry with the analyzer token's reading first among the lemma's hits; `None` follows the profile.
    #[cfg_attr(feature = "uniffi", uniffi(default = None))]
    pub reading_ranking: Option<bool>,
    /// Two-character expressions read as one word by UniDic lead their tap. `None` follows the profile (`contextual` enables it).
    #[cfg_attr(feature = "uniffi", uniffi(default = None))]
    pub particle_pairs: Option<bool>,
    /// A kana-written expression whose tokens spell its kanji headword leads its tap (`いつも` for 何時も). `None`
    /// follows the profile.
    #[cfg_attr(feature = "uniffi", uniffi(default = None))]
    pub kana_expressions: Option<bool>,
    /// A normalized first hit that takes in a whole particle token (`ハイツ` over `は` + `いつ`) does not override the
    /// analyzer's word. `None` follows the profile (`contextual` enables it).
    #[cfg_attr(feature = "uniffi", uniffi(default = None))]
    pub particle_capture: Option<bool>,
}

impl Default for ReaderLookupConfig {
    fn default() -> Self {
        Self {
            profile: ReaderLookupProfile::Automatic,
            limit: READER_LOOKUP_LIMIT,
            word_hits: None,
            filter_katakana_names: None,
            transformation_ranking: None,
            nested_units: None,
            reading_ranking: None,
            particle_pairs: None,
            kana_expressions: None,
            particle_capture: None,
        }
    }
}

impl ReaderLookupConfig {
    pub(super) fn options(&self, context: bool, frequency: bool) -> JapaneseLookupOptions {
        let mut options = match self.profile {
            ReaderLookupProfile::Automatic => JapaneseLookupOptions::reader(context, frequency),
            ReaderLookupProfile::Extended => JapaneseLookupOptions::reader(false, frequency),
            ReaderLookupProfile::Contextual => JapaneseLookupOptions::reader(true, frequency),
            ReaderLookupProfile::Recall => JapaneseLookupOptions::recall(),
        };
        options.limit = self.limit;
        if self.profile != ReaderLookupProfile::Recall {
            if let Some(filter) = self.filter_katakana_names {
                options.context.filter_katakana_names = filter;
            }
            if let Some(ranking) = self.transformation_ranking {
                options.transformation_ranking = ranking;
            }
            if let Some(nested) = self.nested_units {
                options.context.nested_units = nested;
            }
            if let Some(reading) = self.reading_ranking {
                options.context.reading_ranking = reading;
            }
            if let Some(pairs) = self.particle_pairs {
                options.context.particle_pairs = pairs;
            }
            if let Some(kana) = self.kana_expressions {
                options.context.kana_expressions = kana;
            }
            if let Some(capture) = self.particle_capture {
                options.context.particle_capture = capture;
            }
        }
        // The size of the response, not a policy: every profile takes it, `Recall` included.
        if let Some(word_hits) = self.word_hits {
            options.word_hits = word_hits;
        }
        options
    }
}

/// A tap in the reader; the session picks the options with [`super::HostSession::reader_options`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct ReaderLookupRequest {
    pub request_id: u64,
    pub text: String,
    pub position: u32,
    pub unit: CoordinateUnit,
    /// The ruby of the book inside `text`, which the text itself leaves out.
    #[serde(default)]
    #[cfg_attr(feature = "uniffi", uniffi(default = []))]
    pub ruby: Vec<ContractRuby>,
}

/// One ruby base inside the text of a request, in the request's unit, with the text of its `rt`.
/// Empty bases are ignored.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct ContractRuby {
    pub base: ContractSpan,
    pub reading: String,
}

/// One card of a reader tap: the hits of one headword and reading, in the order the engine ranked them. The first hit
/// gives the span and the chain of forms the card shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct ContractReaderWord {
    pub term: String,
    pub reading: String,
    pub span: DualSpan,
    pub hits: Vec<ContractJapaneseLookupHit>,
}

/// What a reader tap shows: the cards in order and the text to highlight.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct ReaderLookupResponse {
    pub request_id: u64,
    pub resolved_position: DualOffset,
    /// The span of the first word; `None` when nothing was found.
    pub highlight: Option<DualSpan>,
    pub words: Vec<ContractReaderWord>,
    pub limits_reached: Vec<JapaneseLookupLimit>,
    /// Present when the session has a context analyzer.
    pub context: Option<ContextRanking>,
}

impl ReaderLookupResponse {
    pub(super) fn from_lookup(
        response: JapanesePositionLookupResponse,
        text: &str,
        ruby: &[(DualSpan, &str)],
    ) -> Result<Self, ContractError> {
        let mut words: Vec<ContractReaderWord> = Vec::new();
        for found in response.hits {
            let word = words
                .iter_mut()
                .find(|word| word.term == found.hit.term && word.reading == found.hit.reading);
            match word {
                Some(word) => word.hits.push(found),
                None => words.push(ContractReaderWord {
                    term: found.hit.term.clone(),
                    reading: found.hit.reading.clone(),
                    span: found.span,
                    hits: vec![found],
                }),
            }
        }
        if !ruby.is_empty() {
            words = by_ruby(words, text, ruby, response.request_id)?;
        }
        Ok(Self {
            request_id: response.request_id,
            resolved_position: response.resolved_position,
            highlight: words.first().map(|word| word.span),
            words,
            limits_reached: response.limits_reached,
            context: response.context,
        })
    }
}

/// One card of a reader tap with what a popup shows: the word, the metadata of its headword and reading, and the
/// articles of its hits grouped by dictionary.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct ContractReaderCard {
    pub word: ContractReaderWord,
    /// Frequencies (one per dictionary, value and display), pitch accents and IPA of `word.term` and `word.reading`.
    pub meta: ContractTermMeta,
    /// The term tags of every article, each name and category once, sorted by `order` and then by name as Yomitan does.
    pub term_tags: Vec<ContractTag>,
    /// One section per dictionary that has an article for the card, in the session's dictionary order.
    pub sections: Vec<ContractReaderSection>,
}

/// The articles of one dictionary in a [`ContractReaderCard`], in the order of the card's hits.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct ContractReaderSection {
    pub snapshot_id: String,
    pub dictionary_id: String,
    pub title: String,
    /// Unique definitions from this dictionary's tag bank for names in `definition_tags` below, ordered by first use.
    ///
    /// Scoped per section because tag meanings differ across dictionaries. Names missing from the bank carry empty fields.
    pub tags: Vec<ContractTag>,
    pub articles: Vec<ContractArticle>,
}

/// [`ReaderLookupResponse`] with the cards built: what a reader shows for a tap, in one call.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct ReaderCardsResponse {
    pub request_id: u64,
    pub resolved_position: DualOffset,
    /// The span of the first card; with an analyzer and no card, the span of its word; `None` when nothing was found.
    pub highlight: Option<DualSpan>,
    pub cards: Vec<ContractReaderCard>,
    pub limits_reached: Vec<JapaneseLookupLimit>,
    pub context: Option<ContextRanking>,
    /// The analyzer's word under the tap, whether or not a dictionary has it; `None` without an analyzer, on a symbol
    /// and outside every token.
    #[serde(default)]
    #[cfg_attr(feature = "uniffi", uniffi(default = None))]
    pub token: Option<ContractTokenInfo>,
}

/// All analyzer tokens for a sentence furigana pass or card export.
///
/// Kept out of `ReaderCardsResponse` because the token list scales linearly with input text length (~46 JSON bytes per
/// UTF-8 byte, exceeding card payloads around 4 KB). `LookupSession` caches the last analyzed text so calling both RPCs
/// analyzes once.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct AnalyzeTextRequest {
    pub request_id: u64,
    pub text: String,
}

/// Every analyzer token of the request text, in order, each with its reading. Empty without an analyzer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct AnalyzeTextResponse {
    pub request_id: u64,
    pub tokens: Vec<ContractTokenInfo>,
}

/// What the analyzer says of the word under a reader tap. Names are the analyzer's (UniDic); nothing here is needed to
/// show the cards.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct ContractTokenInfo {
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
    pub tags: Vec<ContractTag>,
    /// The analyzer does not know the word.
    pub oov: bool,
}

/// Tag names of an article (`definition_tags`, `term_tags`) with the definitions of the tag
/// bank; a name the bank lacks keeps empty fields. The bank alone gives a tag its category, order, notes and score, as
/// in Yomitan: the tag of a dictionary keeps its name, and the host styles it by category.
fn tag_chips(names: &[String], bank: &[ContractTag]) -> Vec<ContractTag> {
    names
        .iter()
        .map(|name| {
            bank.iter()
                .find(|tag| tag.name == *name)
                .cloned()
                .unwrap_or_else(|| ContractTag {
                    name: name.clone(),
                    category: String::new(),
                    order: 0,
                    notes: String::new(),
                    score: 0,
                })
        })
        .collect()
}

/// Adds `extra` to `tags` and orders the list the way Yomitan groups the tags of a result: a tag with the name and
/// category of one already there is merged into it (the lower `order`, the higher `score`), and the list is sorted by
/// `order`, then by name.
pub(crate) fn merge_tags(
    tags: &mut Vec<ContractTag>,
    extra: impl IntoIterator<Item = ContractTag>,
) {
    for tag in extra {
        match tags
            .iter_mut()
            .find(|known| known.name == tag.name && known.category == tag.category)
        {
            Some(known) => {
                known.order = known.order.min(tag.order);
                known.score = known.score.max(tag.score);
            }
            None => tags.push(tag),
        }
    }
    tags.sort_by(|a, b| a.order.cmp(&b.order).then_with(|| a.name.cmp(&b.name)));
}

/// Order confirmed words ahead of contradicted ones pairwise, leaving unjudged words in place.
///
/// Confirmed uninflected words extend their span over trailing okurigana that continue the ruby reading.
fn by_ruby(
    mut words: Vec<ContractReaderWord>,
    text: &str,
    ruby: &[(DualSpan, &str)],
    request_id: u64,
) -> Result<Vec<ContractReaderWord>, ContractError> {
    let ruby: Vec<ruby::Ruby> = ruby
        .iter()
        .map(|(base, reading)| ruby::Ruby {
            base: base.utf8.start as usize..base.utf8.end as usize,
            reading,
        })
        .collect();
    let mut places = Vec::new();
    let mut confirmed = Vec::new();
    let mut contradicted = Vec::new();
    for (place, word) in words.iter_mut().enumerate() {
        let first = &word.hits[0];
        let inflected = !first.normalizations.is_empty() || !first.transformations.is_empty();
        let span = word.span.utf8.start as usize..word.span.utf8.end as usize;
        match ruby::agreement(text, span, &word.reading, inflected, &ruby) {
            ruby::Agreement::Agrees { end } => {
                let covered = ContractSpan::new(
                    word.span.utf8.start,
                    checked_u32_span(end, Some(request_id))?,
                );
                word.span = convert_span(text, covered, CoordinateUnit::Utf8Bytes)
                    .map_err(|error| error.for_request(request_id))?;
                places.push(place);
                confirmed.push(place);
            }
            ruby::Agreement::Contradicts => {
                places.push(place);
                contradicted.push(place);
            }
            ruby::Agreement::Unknown => {}
        }
    }
    let mut slots: Vec<Option<ContractReaderWord>> = words.into_iter().map(Some).collect();
    let moved: Vec<ContractReaderWord> = confirmed
        .iter()
        .chain(&contradicted)
        .map(|&place| slots[place].take().expect("each word moves once"))
        .collect();
    for (place, word) in places.into_iter().zip(moved) {
        slots[place] = Some(word);
    }
    Ok(slots
        .into_iter()
        .map(|word| word.expect("every place is filled"))
        .collect())
}

pub(super) fn reader_card(
    dictionaries: &[ContractDictionaryInfo],
    word: ContractReaderWord,
    mut meta: ContractTermMeta,
    articles: &HashMap<ContractEntryRef, ContractArticle>,
    banks: &HashMap<String, Vec<ContractTag>>,
) -> ContractReaderCard {
    // A dictionary may list one rank twice for a spelling; one badge says it.
    let mut frequencies = Vec::new();
    for frequency in meta.frequencies.drain(..) {
        if !frequencies.contains(&frequency) {
            frequencies.push(frequency);
        }
    }
    meta.frequencies = frequencies;
    let bank = |snapshot: &str| banks.get(snapshot).map_or(&[][..], Vec::as_slice);
    let mut term_tags: Vec<ContractTag> = Vec::new();
    for hit in &word.hits {
        let article = &articles[&hit.hit.entry];
        merge_tags(
            &mut term_tags,
            tag_chips(&article.term_tags, bank(&hit.hit.entry.snapshot_id)),
        );
    }
    // Dictionaries in the session's order; a snapshot the session does not list (none today) goes last.
    let mut order: Vec<&str> = dictionaries
        .iter()
        .map(|info| info.snapshot_id.as_str())
        .collect();
    for hit in &word.hits {
        if !order.contains(&hit.hit.entry.snapshot_id.as_str()) {
            order.push(&hit.hit.entry.snapshot_id);
        }
    }
    let sections = order
        .into_iter()
        .filter_map(|snapshot| {
            let articles: Vec<ContractArticle> = word
                .hits
                .iter()
                .filter(|hit| hit.hit.entry.snapshot_id == snapshot)
                .map(|hit| articles[&hit.hit.entry].clone())
                .collect();
            if articles.is_empty() {
                return None;
            }
            let mut tags: Vec<ContractTag> = Vec::new();
            for article in &articles {
                for tag in tag_chips(&article.definition_tags, bank(snapshot)) {
                    if !tags.iter().any(|known| known.name == tag.name) {
                        tags.push(tag);
                    }
                }
            }
            let info = dictionaries
                .iter()
                .find(|info| info.snapshot_id == snapshot);
            Some(ContractReaderSection {
                snapshot_id: snapshot.to_owned(),
                dictionary_id: info
                    .map(|info| info.dictionary_id.clone())
                    .unwrap_or_default(),
                title: info.map(|info| info.title.clone()).unwrap_or_default(),
                tags,
                articles,
            })
        })
        .collect();
    ContractReaderCard {
        word,
        meta,
        term_tags,
        sections,
    }
}
