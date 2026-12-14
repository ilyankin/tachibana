//! Reader cards, dictionary sections, tag chips and ruby preferences.

use super::{
    Article, ContractError, CoordinateUnit, DictionaryInfo, DualOffset, DualSpan, EntryRef,
    JapaneseLookupAtResponse, JapaneseLookupHit, Span, Tag, TermMeta, convert_span,
};
use super::{coordinates::checked_u32_span, ruby};
use crate::japanese_lookup::READER_LOOKUP_LIMIT;
use crate::{ContextRanking, JapaneseLookupLimit, JapaneseLookupOptions};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Profile selection for a reader lookup. Explicit context ranking requires an attached analyzer.
/// If an attached analyzer fails, every profile keeps its dictionary results without analyzer annotations.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[non_exhaustive]
pub enum ReaderLookupProfile {
    /// Select context ranking when an analyzer is attached, extended morphology otherwise.
    /// Without an analyzer, ignore overrides that require one.
    #[default]
    Automatic,
    /// Extended Japanese morphology and frequency ranking without context analysis.
    Extended,
    /// Extended Japanese morphology ranked with the attached context analyzer.
    Contextual,
    /// All supported morphology, source order, without context ranking.
    Recall,
}

/// The reader policy a client chooses: a profile and the policies it overrides. The default follows the session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(default)]
#[non_exhaustive]
pub struct ReaderLookupOptions {
    /// Base lookup profile; defaults to [`ReaderLookupProfile::Automatic`].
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
    /// Experimental normalized spelling tie-breaker for uninflected homophones. No profile enables it.
    #[cfg_attr(feature = "uniffi", uniffi(default = None))]
    pub normalized_spelling: Option<bool>,
    /// Two-character expressions read as one word by UniDic lead their tap. Case-particle `で` can lead its tap over
    /// `では` within a clause. `None` follows the profile (`contextual` enables it).
    #[cfg_attr(feature = "uniffi", uniffi(default = None))]
    pub particle_pairs: Option<bool>,
    /// A kana-written expression whose tokens spell its kanji headword leads its tap (`いつも` for 何時も). `None`
    /// follows the profile.
    #[cfg_attr(feature = "uniffi", uniffi(default = None))]
    pub kana_expressions: Option<bool>,
    /// The tapped particle leads and the pair UniDic keeps apart (`かな` after `か`) comes second. `None` follows the
    /// profile (no profile enables it).
    #[cfg_attr(feature = "uniffi", uniffi(default = None))]
    pub split_pairs: Option<bool>,
    /// Exact `かな`, `よね`, `かよ`, and `かね` matches lead taps on their first final particle. `None` follows the profile
    /// (`contextual` enables it).
    #[cfg_attr(feature = "uniffi", uniffi(default = None))]
    pub final_particle_pairs: Option<bool>,
    /// A normalized first hit that takes in a whole particle token (`ハイツ` over `は` + `いつ`) does not override the
    /// analyzer's word. `None` follows the profile (`contextual` enables it).
    #[cfg_attr(feature = "uniffi", uniffi(default = None))]
    pub particle_capture: Option<bool>,
    /// A tapped particle or auxiliary that no dictionary lists shows no homophones (`蛾` for `が`, `があ` before
    /// `ある`). `None` follows the profile (`contextual` enables it).
    #[cfg_attr(feature = "uniffi", uniffi(default = None))]
    pub drop_particle_homophones: Option<bool>,
}

impl Default for ReaderLookupOptions {
    fn default() -> Self {
        Self {
            profile: ReaderLookupProfile::Automatic,
            limit: READER_LOOKUP_LIMIT,
            word_hits: None,
            filter_katakana_names: None,
            transformation_ranking: None,
            nested_units: None,
            reading_ranking: None,
            normalized_spelling: None,
            particle_pairs: None,
            kana_expressions: None,
            split_pairs: None,
            final_particle_pairs: None,
            particle_capture: None,
            drop_particle_homophones: None,
        }
    }
}

impl ReaderLookupOptions {
    pub(super) fn resolve(&self, context: bool, frequency: bool) -> JapaneseLookupOptions {
        let mut options = match self.profile {
            ReaderLookupProfile::Automatic => JapaneseLookupOptions::reader(context, frequency),
            ReaderLookupProfile::Extended => JapaneseLookupOptions::reader(false, frequency),
            ReaderLookupProfile::Contextual => JapaneseLookupOptions::reader(true, frequency),
            ReaderLookupProfile::Recall => JapaneseLookupOptions::recall(),
        };
        options.limit = self.limit;
        if self.profile != ReaderLookupProfile::Recall
            && let Some(ranking) = self.transformation_ranking
        {
            options.transformation_ranking = ranking;
        }
        if self.profile != ReaderLookupProfile::Recall
            && (self.profile != ReaderLookupProfile::Automatic || context)
        {
            if let Some(filter) = self.filter_katakana_names {
                options.context.filter_katakana_names = filter;
            }
            if let Some(nested) = self.nested_units {
                options.context.nested_units = nested;
            }
            if let Some(reading) = self.reading_ranking {
                options.context.reading_ranking = reading;
            }
            if let Some(prefer) = self.normalized_spelling {
                options.context.normalized_spelling = prefer;
            }
            if let Some(pairs) = self.particle_pairs {
                options.context.particle_pairs = pairs;
            }
            if let Some(kana) = self.kana_expressions {
                options.context.kana_expressions = kana;
            }
            if let Some(split) = self.split_pairs {
                options.context.split_pairs = split;
            }
            if let Some(pairs) = self.final_particle_pairs {
                options.context.final_particle_pairs = pairs;
            }
            if let Some(capture) = self.particle_capture {
                options.context.particle_capture = capture;
            }
            if let Some(drop) = self.drop_particle_homophones {
                options.context.drop_particle_homophones = drop;
            }
        }
        // The size of the response, not a policy: every profile takes it, `Recall` included.
        if let Some(word_hits) = self.word_hits {
            options.word_hits = word_hits;
        }
        options
    }
}

/// A tap in the reader. The session resolves `options` against its analyzer and frequency dictionary
/// ([`super::HostSession::reader_options`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "typescript", tsify(large_number_types_as_bigints))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[non_exhaustive]
pub struct ReaderLookupRequest {
    /// Caller-assigned identifier echoed in responses and used for cancellation.
    pub request_id: u64,
    /// Source text surrounding the tap position.
    pub text: String,
    /// Tap offset in `text`, measured in `unit`.
    pub position: u32,
    /// Coordinate system for `position` and `ruby` base spans.
    pub unit: CoordinateUnit,
    /// The ruby of the book inside `text`, which the text itself leaves out.
    #[serde(default)]
    #[cfg_attr(feature = "uniffi", uniffi(default = []))]
    pub ruby: Vec<Ruby>,
    /// The profile and limits of the tap; `None` takes [`ReaderLookupOptions::default`]. An option rather than a
    /// default value, because `ReaderLookupOptions` has an enum field and UniFFI can give it no default.
    #[serde(default)]
    #[cfg_attr(feature = "uniffi", uniffi(default = None))]
    pub options: Option<ReaderLookupOptions>,
}

impl ReaderLookupRequest {
    /// Creates a reader lookup request with default options and no ruby annotations.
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
            ruby: Default::default(),
            options: Default::default(),
        }
    }

    /// Attaches book ruby annotations used to prefer agreeing readings.
    pub fn with_ruby(mut self, ruby: Vec<Ruby>) -> Self {
        self.ruby = ruby;
        self
    }

    /// Overrides the lookup profile and ranking options.
    pub fn with_options(mut self, options: ReaderLookupOptions) -> Self {
        self.options = Some(options);
        self
    }
}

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

/// One card of a reader tap: the hits of one headword and reading, in the order the engine ranked them. The first hit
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
    /// Matched text span taken from the highest-ranked hit.
    pub span: DualSpan,
    /// Ranked hits sharing `term` and `reading`.
    pub hits: Vec<JapaneseLookupHit>,
}

/// What a reader tap shows: the cards in order and the text to highlight.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "typescript", tsify(large_number_types_as_bigints))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[non_exhaustive]
pub struct ReaderLookupResponse {
    /// Request identifier echoed from [`ReaderLookupRequest::request_id`].
    pub request_id: u64,
    /// Validated tap offset in both UTF-8 and UTF-16 coordinates.
    pub resolved_position: DualOffset,
    /// The span of the first word; `None` when nothing was found.
    pub highlight: Option<DualSpan>,
    /// Ranked word cards grouped by headword and reading.
    pub words: Vec<ReaderWord>,
    /// Search budgets hit during lookup, if any.
    pub limits_reached: Vec<JapaneseLookupLimit>,
    /// Present when the session has a context analyzer.
    pub context: Option<ContextRanking>,
}

impl ReaderLookupResponse {
    pub(super) fn from_lookup(
        response: JapaneseLookupAtResponse,
        text: &str,
        ruby: &[(DualSpan, &str)],
    ) -> Result<Self, ContractError> {
        let mut words: Vec<ReaderWord> = Vec::new();
        for found in response.hits {
            let word = words
                .iter_mut()
                .find(|word| word.term == found.hit.term && word.reading == found.hit.reading);
            match word {
                Some(word) => word.hits.push(found),
                None => words.push(ReaderWord {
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
#[cfg_attr(feature = "typescript", tsify(large_number_types_as_bigints))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[non_exhaustive]
pub struct ReaderCard {
    /// Grouped headword, reading, span, and Phase-1 hits.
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

/// [`ReaderLookupResponse`] with the cards built: what a reader shows for a tap, in one call.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "typescript", tsify(large_number_types_as_bigints))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[non_exhaustive]
pub struct ReaderCardsResponse {
    /// Request identifier echoed from [`ReaderLookupRequest::request_id`].
    pub request_id: u64,
    /// Validated tap offset in both UTF-8 and UTF-16 coordinates.
    pub resolved_position: DualOffset,
    /// The span of the first card; with an analyzer and no card, the span of its word; `None` when nothing was found.
    pub highlight: Option<DualSpan>,
    /// Fully hydrated reader cards in ranked order. Empty with `token` set when no dictionary has the word, for
    /// example a particle that `drop_particle_homophones` left without its homophones; show the token then.
    pub cards: Vec<ReaderCard>,
    /// Search budgets hit during lookup, if any.
    pub limits_reached: Vec<JapaneseLookupLimit>,
    /// Context-ranking details when contextual ranking ran.
    pub context: Option<ContextRanking>,
    /// The analyzer's word under the tap, whether or not a dictionary has it; `None` without an analyzer, on a symbol
    /// and outside every token.
    #[serde(default)]
    #[cfg_attr(feature = "uniffi", uniffi(default = None))]
    pub token: Option<TokenInfo>,
}

/// All analyzer tokens for a sentence furigana pass or card export.
///
/// Kept out of `ReaderCardsResponse` because the token list scales linearly with input text length (~46 JSON bytes per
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

/// Tag names of an article (`definition_tags`, `term_tags`) with the definitions of the tag
/// bank; a name the bank lacks keeps empty fields. The bank alone gives a tag its category, order, notes and score, as
/// in Yomitan: the tag of a dictionary keeps its name, and the host styles it by category.
fn tag_chips(names: &[String], bank: &[Tag]) -> Vec<Tag> {
    names
        .iter()
        .map(|name| {
            bank.iter()
                .find(|tag| tag.name == *name)
                .cloned()
                .unwrap_or_else(|| Tag {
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
pub(crate) fn merge_tags(tags: &mut Vec<Tag>, extra: impl IntoIterator<Item = Tag>) {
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
    mut words: Vec<ReaderWord>,
    text: &str,
    ruby: &[(DualSpan, &str)],
    request_id: u64,
) -> Result<Vec<ReaderWord>, ContractError> {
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
                let covered = Span::new(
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
    let mut slots: Vec<Option<ReaderWord>> = words.into_iter().map(Some).collect();
    let moved: Vec<ReaderWord> = confirmed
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
    dictionaries: &[DictionaryInfo],
    word: ReaderWord,
    mut meta: TermMeta,
    articles: &HashMap<EntryRef, Article>,
    banks: &HashMap<String, Vec<Tag>>,
) -> ReaderCard {
    // A dictionary may list one rank twice for a spelling; one badge says it.
    let mut frequencies = Vec::new();
    for frequency in meta.frequencies.drain(..) {
        if !frequencies.contains(&frequency) {
            frequencies.push(frequency);
        }
    }
    meta.frequencies = frequencies;
    let bank = |snapshot: &str| banks.get(snapshot).map_or(&[][..], Vec::as_slice);
    let mut term_tags: Vec<Tag> = Vec::new();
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
            let articles: Vec<Article> = word
                .hits
                .iter()
                .filter(|hit| hit.hit.entry.snapshot_id == snapshot)
                .map(|hit| articles[&hit.hit.entry].clone())
                .collect();
            if articles.is_empty() {
                return None;
            }
            let mut tags: Vec<Tag> = Vec::new();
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
            Some(ReaderSection {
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
    ReaderCard {
        word,
        meta,
        term_tags,
        sections,
    }
}
