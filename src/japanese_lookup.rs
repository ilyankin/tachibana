use crate::{
    CancellationToken, ContextRanking, DeinflectionStep, Error, FormOfLimit, FormOfOptions,
    FormOfPath, Inflection, InflectionClass, LookupHit, LookupSession, MatchKind,
    NormalizationOptions, NormalizationRule, NormalizationStep, TransformationRanking, Utf8Offset,
    Utf8Span, context,
    diagnostics::{Reason, Stage, Trace, TraceEvent},
    form_of,
    language::{cost, deinflect, japanese},
    ranking::RankedHit,
    resolution::Observer,
    storage::filter::{FxHashMap, FxHashSet},
};
use serde::{Deserialize, Serialize};
use std::{cmp::Reverse, collections::VecDeque};

const SQL_BATCH_CANDIDATES: usize = 64;

/// Strategy used to order dictionary hits produced by Japanese lookup.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[non_exhaustive]
pub enum JapaneseRanking {
    /// Original path/installation/row order, retained for reproducible A/B/C evaluation.
    SourceOrder,
    /// Rank articles within each source span by dictionary, spelling, score and path cost.
    #[default]
    Lexical,
    /// Lexical preferences, then an explicitly attached term/reading frequency prior.
    Frequency,
    /// Lexical preferences and auxiliary depth, then a frequency tie-breaker.
    FrequencyGuarded,
}

impl JapaneseRanking {
    fn uses_frequency(self) -> bool {
        matches!(self, Self::Frequency | Self::FrequencyGuarded)
    }
}

/// Optional inflection rule groups of the Japanese lookup. The default turns on the four evaluated groups and leaves
/// the Kansai forms off.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(default)]
#[non_exhaustive]
pub struct MorphologyGroups {
    /// Include bounded -たがる and plain-predicate conjectural constructions.
    #[cfg_attr(feature = "uniffi", uniffi(default = true))]
    pub extended: bool,
    /// Include bare 連用形 stems, adjective -く/-き, -ず, -そう and the short causative -す/-さす.
    #[cfg_attr(feature = "uniffi", uniffi(default = true))]
    pub stem: bool,
    /// Include -ば, -たら, -たり, contracted -ちゃ/-じゃ, -ながら and the auxiliary -すぎる.
    #[cfg_attr(feature = "uniffi", uniffi(default = true))]
    pub connective: bool,
    /// Include -ちまう, -なさい, -ぬ/-ざる/-ねば, -ん, -まい, -さ, -げ, -やがる, -てください,
    /// -てみる, -ていく, -てくる and -てあげる.
    #[cfg_attr(feature = "uniffi", uniffi(default = true))]
    pub auxiliary: bool,
    /// Include Kansai -へん/-ひん and う-onbin te/past forms (買うて, 買うた). Disabled by
    /// default: no evaluated text contains them.
    #[cfg_attr(feature = "uniffi", uniffi(default = false))]
    pub kansai: bool,
}

impl Default for MorphologyGroups {
    fn default() -> Self {
        Self {
            extended: true,
            stem: true,
            connective: true,
            auxiliary: true,
            kansai: false,
        }
    }
}

/// Policies that read surrounding text via `ContextAnalyzer`. All stay disabled by default and require a tap
/// position.
///
/// Context policies preserve candidate recall by only reordering or filtering hits already produced by morphological
/// lookup.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(default)]
#[non_exhaustive]
pub struct ContextPolicies {
    /// Reorder the returned hits by the session's `ContextAnalyzer`. Requires a text
    /// position; successful analysis is cached for repeated taps in the same text. Analyzer failures preserve the
    /// dictionary/frequency order. The other policies of this group except `filter_katakana_names` apply with it.
    #[cfg_attr(feature = "uniffi", uniffi(default = false))]
    pub rerank: bool,
    /// Suppress whole-token KatakanaToHiragana paths for analyzer-confirmed personal names.
    /// Requires an attached analyzer; independent of contextual reordering.
    #[cfg_attr(feature = "uniffi", uniffi(default = false))]
    pub filter_katakana_names: bool,
    /// Prefer primary C nouns and nested A/B components; requires contextual tapped lookup.
    #[cfg_attr(feature = "uniffi", uniffi(default = false))]
    pub nested_units: bool,
    /// Promote the entry whose reading matches the analyzer token under the tap within the lemma's hits, excluding
    /// conjugated tokens.
    ///
    /// Inflected surface forms create spurious reading homonyms (such as `なれ` from `なる` matching noun `慣れ` or
    /// `かさん` matching `加算`), so only uninflected tokens trigger this tier.
    #[cfg_attr(feature = "uniffi", uniffi(default = false))]
    pub reading_ranking: bool,
    /// Experimental. Break ties between whole-token homophones using the analyzer's normalized spelling.
    /// A spelling can be ambiguous even with the right reading (ぶどう can mean 武道 or 葡萄).
    #[cfg(feature = "eval")]
    #[doc(hidden)]
    #[cfg_attr(feature = "uniffi", uniffi(default = false))]
    pub normalized_spelling: bool,
    /// Promote two-character particle-or-auxiliary expressions (`ので`, `のだ`, `だが`, `かも`) that UniDic reads as a
    /// single long unit when tapping their first token.
    ///
    /// Also prefer case-particle `で` over the conjunction entry `では` in clear contexts within a clause.
    /// Enabled in the `contextual` reader profile.
    #[cfg_attr(feature = "uniffi", uniffi(default = false))]
    pub particle_pairs: bool,
    /// Promote a kana-written expression of a kanji headword when tapping its first token, if every analyzer token
    /// spells the next piece of the headword (`なん`→何 + で + も + ない for `何でもない`, `いつ`→何時 + も).
    ///
    /// The analyzer cuts these expressions into short units, so without the policy the tap shows a fragment
    /// (`いつ` for `いつも`). A noun with a lone case particle (`ところ` + `が`, `なに` + `を`) stays split.
    #[cfg_attr(feature = "uniffi", uniffi(default = false))]
    pub kana_expressions: bool,
    /// Put the tapped particle first and the literal pair second when UniDic keeps the pair apart (`か` + `な` for
    /// `かな`, `に` + `は` for `には`), ahead of homophones such as `課`.
    ///
    /// Pairs of `particle_pairs` and pairs at the start of a clause (`では、`) keep the base order. Experimental.
    #[cfg(feature = "eval")]
    #[doc(hidden)]
    #[cfg_attr(feature = "uniffi", uniffi(default = false))]
    pub split_pairs: bool,
    /// Promote exact `かな`, `よね`, `かよ`, and `かね` matches when tapping the first of two adjacent final particles.
    /// Enabled in the contextual reader profile.
    #[cfg_attr(feature = "uniffi", uniffi(default = false))]
    pub final_particle_pairs: bool,
    /// Keep the analyzer's proposal when the lexical first hit is a normalized spelling that takes in a whole particle
    /// token at its start or end (`は` + `いつ` read as `ハイツ`, `ある` + `と` read as `アルト`).
    ///
    /// Without the policy such a hit keeps the lexical order through `UnsupportedNormalizedSpan`. Enabled in the
    /// `contextual` reader profile.
    #[cfg_attr(feature = "uniffi", uniffi(default = false))]
    pub particle_capture: bool,
    /// In reader cards, drop the homophones of a tapped particle or auxiliary that no dictionary lists: the cards of
    /// its span (`蛾` for `が`), and the cards from its start that end inside the next token (`があ` before `ある`)
    /// or take in a word that is not a particle or an auxiliary (`はし` over `は` + `し`).
    ///
    /// If a card spells the token, demote conflicting cards above it. For a polite auxiliary stem, prefer its
    /// dictionary form (ます in 来ました). An expression the context ranking put first stays first.
    /// The response may have no cards. Its `token` still names the particle.
    /// Enabled in the `contextual` reader profile.
    #[cfg_attr(feature = "uniffi", uniffi(default = false))]
    pub drop_particle_homophones: bool,
}

impl ContextPolicies {
    pub(crate) fn normalized_spelling(&self) -> bool {
        #[cfg(feature = "eval")]
        {
            self.normalized_spelling
        }
        #[cfg(not(feature = "eval"))]
        {
            false
        }
    }

    pub(crate) fn split_pairs(&self) -> bool {
        #[cfg(feature = "eval")]
        {
            self.split_pairs
        }
        #[cfg(not(feature = "eval"))]
        {
            false
        }
    }
}

/// Options of the Japanese morphological pipeline. The same type is the serialized contract option; a missing field
/// takes its default. Limits are `u32`: lookup text is capped at `MAX_LOOKUP_TEXT_BYTES`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(default)]
#[non_exhaustive]
pub struct JapaneseLookupOptions {
    /// Maximum number of primary hits returned. Must be positive; defaults to 20.
    #[cfg_attr(feature = "uniffi", uniffi(default = 20))]
    pub limit: u32,
    /// Maximum source span length in Unicode scalar values (`1..=256`). Defaults to 32.
    #[cfg_attr(feature = "uniffi", uniffi(default = 32))]
    pub max_word_chars: u32,
    /// Maximum number of source text spans generated around the lookup position (`1..=65536`). Defaults to 1024.
    #[cfg_attr(feature = "uniffi", uniffi(default = 1024))]
    pub max_source_candidates: u32,
    /// Bounds generated language candidates and, independently, lexical ranking headers/hits.
    #[cfg_attr(feature = "uniffi", uniffi(default = 4096))]
    pub max_candidates: u32,
    /// Longest chain of inflection steps; 食べさせられたくなかったです takes six.
    #[cfg_attr(feature = "uniffi", uniffi(default = 6))]
    pub max_depth: u32,
    /// Optional bounded character-level normalization before dictionary lookup.
    #[cfg_attr(feature = "uniffi", uniffi(default = None))]
    pub normalization: Option<NormalizationOptions>,
    /// Optional request-wide FormOf traversal across matched entries.
    #[cfg_attr(feature = "uniffi", uniffi(default = None))]
    pub form_of: Option<FormOfOptions>,
    /// Hit ordering strategy. Defaults to [`JapaneseRanking::Lexical`].
    pub ranking: JapaneseRanking,
    /// Experimental additive path costs. SourceOrder requires PathLength.
    pub transformation_ranking: TransformationRanking,
    /// Select a round-robin pool across source spans, then retain the selected hits' original order.
    /// Keeps the first ranked hit; disabled by default. Requires lexical or frequency ranking.
    #[cfg_attr(feature = "uniffi", uniffi(default = false))]
    pub diversify_spans: bool,
    /// Optional inflection rule groups.
    #[cfg_attr(feature = "uniffi", uniffi(default))]
    pub morphology: MorphologyGroups,
    /// With a tap position: when a span that starts at the tap and has at least this many characters has a hit,
    /// the spans that start at the tap are listed before the spans that start earlier, and the result limit is
    /// spent on them first. A word the reader taps usually starts at the tap; a span that starts earlier
    /// often carries the particle before the word (`ふとうしろ` gives `とうしろ`). Spans that start earlier stay
    /// in the list, so a tap inside a compound still finds it. 0 keeps the order by length only; only the
    /// ranked orders (not `SourceOrder`) use it.
    #[cfg_attr(feature = "uniffi", uniffi(default = 0))]
    pub forward_span_chars: u32,
    /// Policies that need the session's `ContextAnalyzer`.
    #[cfg_attr(feature = "uniffi", uniffi(default))]
    pub context: ContextPolicies,
    /// Dictionaries that have an entry for a word in the result but no hit of it there. After `limit` hits are
    /// chosen, the remaining hits of such dictionaries are added for each word (headword, reading and source span),
    /// by rank within their dictionary (the best hit of each dictionary, then the second best of each, and so on),
    /// until the word has this many hits. So a word keeps the entries of every dictionary when another
    /// dictionary's homophones have used the limit up. The added hits do not count against `limit`, and the order
    /// of the first `limit` hits does not change. 0 adds nothing. When a word has more such hits than its budget,
    /// [`JapaneseLookupLimit::WordHits`] is reached.
    #[cfg_attr(feature = "uniffi", uniffi(default = 0))]
    pub word_hits: u32,
}

/// Hits of one reader tap, over all dictionaries (an article of each term dictionary counts). On UD GSD the right word
/// is among 12 hits for 93.4% of the words, among 16 for 95.8%, among 24 for 96.1%; 16 adds 17% to the page and
/// nothing to the search time.
pub(crate) const READER_LOOKUP_LIMIT: u32 = 16;

/// Hits of one word in a reader tap at most, when the entries of the dictionaries that the limit left out of a word
/// are added to it (`JapaneseLookupOptions::word_hits`), so that one dictionary's homophones do not take the card of a
/// word away from the others.
pub(crate) const READER_WORD_HITS: u32 = 16;

impl JapaneseLookupOptions {
    /// Normalization, FormOf and lexical ranking with the evaluated morphology groups;
    /// Kansai forms stay opt-in as in `JapaneseLookupOptions::default()`.
    pub fn extended() -> Self {
        Self {
            normalization: Some(NormalizationOptions::default()),
            form_of: Some(FormOfOptions::default()),
            ranking: JapaneseRanking::Lexical,
            morphology: MorphologyGroups {
                extended: true,
                stem: true,
                connective: true,
                auxiliary: true,
                kansai: false,
            },
            // Prefer a word starting at the tap while retaining compounds that start earlier.
            forward_span_chars: 2,
            ..Self::default()
        }
    }

    /// Evaluated context ranking profile combining the accepted analyzer policies: katakana-name filtering, nested
    /// A/B/C units, uninflected reading matching, and particle-pair promotion.
    ///
    /// Requires both an attached frequency dictionary and a context analyzer.
    pub fn contextual() -> Self {
        Self {
            ranking: JapaneseRanking::FrequencyGuarded,
            diversify_spans: true,
            // The evaluated context profile keeps the order by span length; the analyzer decides the span.
            forward_span_chars: 0,
            context: ContextPolicies {
                rerank: true,
                filter_katakana_names: true,
                nested_units: true,
                reading_ranking: true,
                #[cfg(feature = "eval")]
                normalized_spelling: false,
                particle_pairs: true,
                kana_expressions: true,
                #[cfg(feature = "eval")]
                split_pairs: false,
                final_particle_pairs: true,
                particle_capture: true,
                drop_particle_homophones: true,
            },
            ..Self::extended()
        }
    }

    /// Reader profile: [`Self::contextual`] with an analyzer, [`Self::extended`] without one, guarded frequency ranking
    /// and span diversification with a frequency prior, lexical ranking without one, `READER_LOOKUP_LIMIT` hits, and
    /// `WeightedTieBreak` for equal candidates. A session picks it with [`crate::LookupSession::reader_options`].
    pub(crate) fn reader(context: bool, frequency: bool) -> Self {
        Self {
            transformation_ranking: TransformationRanking::WeightedTieBreak,
            ..Self::reader_shape(context, frequency)
        }
    }

    /// Common reader shape before applying `WeightedTieBreak` and the promoted contextual policies (`eval::presets::reader_baseline` uses this base).
    pub(crate) fn reader_shape(context: bool, frequency: bool) -> Self {
        let mut options = if context {
            Self::contextual()
        } else {
            Self::extended()
        };
        if frequency {
            options.ranking = JapaneseRanking::FrequencyGuarded;
            options.diversify_spans = true;
        } else {
            options.ranking = JapaneseRanking::Lexical;
        }
        options.limit = READER_LOOKUP_LIMIT;
        options.word_hits = READER_WORD_HITS;
        options
    }

    /// Everything the morphology reaches, for candidate pools where order does not matter: [`Self::extended`] plus
    /// Kansai forms, source order, no span diversification, no context.
    pub fn recall() -> Self {
        Self {
            morphology: MorphologyGroups {
                kansai: true,
                ..Self::extended().morphology
            },
            ranking: JapaneseRanking::SourceOrder,
            diversify_spans: false,
            context: ContextPolicies {
                rerank: false,
                ..Self::extended().context
            },
            ..Self::extended()
        }
    }
}

impl Default for JapaneseLookupOptions {
    fn default() -> Self {
        Self {
            limit: 20,
            max_word_chars: 32,
            max_source_candidates: 1024,
            max_candidates: 4096,
            max_depth: 6,
            normalization: None,
            form_of: None,
            ranking: JapaneseRanking::default(),
            transformation_ranking: TransformationRanking::PathLength,
            diversify_spans: false,
            morphology: MorphologyGroups::default(),
            forward_span_chars: 0,
            context: ContextPolicies::default(),
            word_hits: 0,
        }
    }
}

/// Budget or bound reached during a Japanese lookup.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[non_exhaustive]
pub enum JapaneseLookupLimit {
    /// Source text or candidate span exceeded `max_word_chars`.
    WordLength,
    /// Source span enumeration reached `max_source_candidates`.
    SourceCandidates,
    /// Generated normalized and deinflected candidates reached `max_candidates`.
    Candidates,
    /// Deinflection chain expansion reached `max_depth`.
    Depth,
    /// Matching entries exceeded `limit` and remaining hits were omitted.
    Results,
    /// The bounded pool of lexical ranking headers or paths was exhausted.
    RankingCandidates,
    /// `FormOf` traversal reached `FormOfOptions::max_depth`.
    FormOfDepth,
    /// `FormOf` traversal exhausted `FormOfOptions::max_links`.
    FormOfLinks,
    /// `FormOf` traversal exhausted `FormOfOptions::max_targets`.
    FormOfTargets,
    /// The hits that `word_hits` adds were more than its budget of a word, and some were left out.
    WordHits,
}

impl JapaneseLookupLimit {
    /// Stable identifier shared by serialized results and foreign-language adapters.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::WordLength => "WordLength",
            Self::SourceCandidates => "SourceCandidates",
            Self::Candidates => "Candidates",
            Self::Depth => "Depth",
            Self::Results => "Results",
            Self::RankingCandidates => "RankingCandidates",
            Self::FormOfDepth => "FormOfDepth",
            Self::FormOfLinks => "FormOfLinks",
            Self::FormOfTargets => "FormOfTargets",
            Self::WordHits => "WordHits",
        }
    }
}

/// Dictionary hit paired with its source span, normalization/deinflection trace, and resolved `FormOf` paths.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct JapaneseLookupHit {
    /// Underlying dictionary entry header.
    pub hit: LookupHit,
    /// UTF-8 byte span in the input text that produced this hit.
    pub span: Utf8Span,
    /// Character-level normalization steps applied to the source span.
    pub normalizations: Vec<NormalizationStep>,
    /// Reverse-conjugation steps applied after normalization to reach the matched headword.
    pub transformations: Vec<DeinflectionStep>,
    /// Resolved `FormOf` link paths when `JapaneseLookupOptions::form_of` is enabled; empty otherwise.
    pub form_of: Vec<FormOfPath>,
}

impl JapaneseLookupHit {
    /// Additive experimental cost of the displayed, admissible transformation chain.
    pub fn transformation_cost(&self) -> u32 {
        cost::path(&self.normalizations, &self.transformations)
    }
}

/// What one Japanese lookup spent: candidates at each stage of the pipeline and the `FormOf` budget it read.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[non_exhaustive]
pub struct JapaneseLookupStats {
    /// Number of source text spans selected for candidate generation.
    pub source_candidates: u32,
    /// Total candidates produced by normalization and deinflection before filtering.
    pub candidates_generated: u32,
    /// Candidates dropped by `ContextPolicies::filter_katakana_names`.
    pub katakana_name_candidates_filtered: u32,
    /// Candidates queried against installed dictionaries.
    pub candidates_searched: u32,
    /// Links read for path resolution or one-hop ranking.
    pub form_of_links_read: u32,
    /// Targets followed for path resolution or inspected for one-hop ranking.
    pub form_of_targets_followed: u32,
}

/// Output of a Japanese morphological lookup: ranked hits, reached limits, stats, and optional context metadata.
#[derive(Debug)]
#[non_exhaustive]
pub struct JapaneseLookupResults {
    /// Ranked dictionary hits.
    pub hits: Vec<JapaneseLookupHit>,
    /// Budgets or bounds reached during the lookup.
    pub limits_reached: Vec<JapaneseLookupLimit>,
    /// Candidate and `FormOf` counters recorded for this lookup.
    pub stats: JapaneseLookupStats,
    /// Present when `context.rerank` was requested.
    pub context: Option<ContextRanking>,
}
impl JapaneseLookupResults {
    /// Returns true if any lookup limit in [`Self::limits_reached`] was hit.
    pub fn truncated(&self) -> bool {
        !self.limits_reached.is_empty()
    }
}

pub(crate) fn lookup(
    session: &LookupSession,
    text: &str,
    position: Option<Utf8Offset>,
    options: &JapaneseLookupOptions,
    cancellation: &CancellationToken,
) -> Result<JapaneseLookupResults, Error> {
    validate_options(session, position, options, cancellation)?;
    let analysis = if options.context.rerank || options.context.filter_katakana_names {
        session.analyze_text(text, options.context.nested_units)?
    } else {
        None
    };
    lookup_analyzed(
        session,
        text,
        position,
        options,
        cancellation,
        analysis.as_ref(),
        &mut (),
    )
}

fn validate_options(
    session: &LookupSession,
    position: Option<Utf8Offset>,
    options: &JapaneseLookupOptions,
    cancellation: &CancellationToken,
) -> Result<(), Error> {
    // The limit plus one is the probe row of the ranked search; checked in u32, so that 32-bit targets agree.
    options
        .limit
        .checked_add(1)
        .filter(|_| options.limit > 0)
        .ok_or(Error::InvalidLimit)?;
    if !(1..=256).contains(&options.max_word_chars)
        || !(1..=65536).contains(&options.max_source_candidates)
        || !(1..=65536).contains(&options.max_candidates)
        || options.max_depth > 8
    {
        return Err(Error::InvalidLookupOptions(
            "Japanese lookup requires length 1..=256, candidate budgets 1..=65536, depth 0..=8",
        ));
    }
    if let Some(form_of_options) = &options.form_of {
        form_of::validate_options(form_of_options)?;
        cancellation.check()?;
    }
    if options.diversify_spans && options.ranking == JapaneseRanking::SourceOrder {
        return Err(Error::InvalidLookupOptions(
            "span diversification requires lexical or frequency ranking",
        ));
    }
    if options.transformation_ranking != TransformationRanking::PathLength
        && options.ranking == JapaneseRanking::SourceOrder
    {
        return Err(Error::InvalidLookupOptions(
            "weighted paths require lexical or frequency ranking",
        ));
    }
    cancellation.check()?;
    if options.ranking.uses_frequency() && session.frequency_dictionary().is_none() {
        return Err(Error::InvalidLookupOptions(
            "frequency ranking requires an attached frequency dictionary",
        ));
    }
    if options.context.rerank && position.is_none() {
        return Err(Error::InvalidLookupOptions(
            "context ranking requires a text position",
        ));
    }
    if options.context.nested_units
        && (!options.context.rerank || options.ranking == JapaneseRanking::SourceOrder)
    {
        return Err(Error::InvalidLookupOptions(
            "nested units require contextual lexical or frequency lookup",
        ));
    }
    // Policies that only adjust the context order.
    let rerank_policies = [
        (
            options.context.reading_ranking,
            "reading ranking requires context ranking",
        ),
        (
            options.context.normalized_spelling(),
            "normalized spelling requires context ranking",
        ),
        (
            options.context.particle_pairs,
            "particle pairs require context ranking",
        ),
        (
            options.context.kana_expressions,
            "kana expressions require context ranking",
        ),
        (
            options.context.split_pairs(),
            "split pairs require context ranking",
        ),
        (
            options.context.final_particle_pairs,
            "final particle pairs require context ranking",
        ),
        (
            options.context.particle_capture,
            "particle capture requires context ranking",
        ),
        (
            options.context.drop_particle_homophones,
            "dropping particle homophones requires context ranking",
        ),
    ];
    if !options.context.rerank
        && let Some(&(_, message)) = rerank_policies.iter().find(|(enabled, _)| *enabled)
    {
        return Err(Error::InvalidLookupOptions(message));
    }
    if options.context.rerank && session.context_analyzer().is_none() {
        return Err(Error::InvalidLookupOptions(
            "context ranking requires an attached context analyzer",
        ));
    }
    if options.context.filter_katakana_names && session.context_analyzer().is_none() {
        return Err(Error::InvalidLookupOptions(
            "katakana name filtering requires an attached context analyzer",
        ));
    }
    Ok(())
}

/// Run a validated low-level query or a built-in reader profile with its already resolved analysis.
pub(crate) fn lookup_analyzed(
    session: &LookupSession,
    text: &str,
    position: Option<Utf8Offset>,
    options: &JapaneseLookupOptions,
    cancellation: &CancellationToken,
    analysis: Option<&crate::Analysis>,
    observer: &mut dyn Observer,
) -> Result<JapaneseLookupResults, Error> {
    let limit = options.limit as usize;
    let max_word_chars = options.max_word_chars as usize;
    let max_source_candidates = options.max_source_candidates as usize;
    let max_candidates = options.max_candidates as usize;
    let mut result = JapaneseLookupResults {
        hits: Vec::new(),
        limits_reached: Vec::new(),
        stats: JapaneseLookupStats::default(),
        context: None,
    };
    let mut units = if let (true, Some(position), Some(analysis)) =
        (options.context.nested_units, position, analysis)
    {
        context::unit_spans(position, analysis)
    } else {
        Vec::new()
    };
    // A nested unit must obey the same number boundaries as a generated source span.
    units.retain(|span| {
        !japanese::splits_number(text, span.start().get())
            && !japanese::splits_number(text, span.end().get())
    });
    let mut spans = if let Some(position) = position {
        let found = japanese::candidates(
            text,
            position,
            max_word_chars,
            max_source_candidates,
            options
                .normalization
                .as_ref()
                .is_some_and(|n| n.emphatic_sequences || n.nfkc),
            cancellation,
        )?;
        if found.word_length_limited {
            result.limits_reached.push(JapaneseLookupLimit::WordLength);
        }
        if found.candidate_limited {
            result
                .limits_reached
                .push(JapaneseLookupLimit::SourceCandidates);
        }
        found.spans
    } else if text.is_empty() {
        Vec::new()
    } else if text.chars().take(max_word_chars + 1).count() > max_word_chars {
        result.limits_reached.push(JapaneseLookupLimit::WordLength);
        Vec::new()
    } else {
        vec![Utf8Span::new(text, 0..text.len())?]
    };
    for &span in units.iter().rev() {
        if text[span.range()].chars().count() > max_word_chars {
            continue;
        }
        if let Some(index) = spans.iter().position(|item| *item == span) {
            spans.remove(index);
        } else if spans.len() == max_source_candidates {
            spans.pop();
        }
        spans.insert(0, span);
    }
    result.stats.source_candidates = u32::try_from(spans.len()).unwrap_or(u32::MAX);
    let generated = deinflect::generate(
        text,
        spans,
        options.normalization.as_ref(),
        deinflect::RuleSet {
            extended: options.morphology.extended,
            stem: options.morphology.stem,
            connective: options.morphology.connective,
            auxiliary: options.morphology.auxiliary,
            kansai: options.morphology.kansai,
            weighted: options.transformation_ranking != TransformationRanking::PathLength,
        },
        options.max_depth as usize,
        max_candidates,
        cancellation,
    )?;
    if generated.candidate_limited {
        result.limits_reached.push(JapaneseLookupLimit::Candidates);
    }
    if generated.depth_limited {
        result.limits_reached.push(JapaneseLookupLimit::Depth);
    }
    let mut candidates = generated.items;
    result.stats.candidates_generated = u32::try_from(candidates.len()).unwrap_or(u32::MAX);
    if options.context.filter_katakana_names {
        cancellation.check()?;
        if let Some(analysis) = analysis {
            let names = context::katakana_name_spans(analysis);
            candidates.retain(|candidate| {
                let keep = !names.contains(&candidate.span)
                    || !candidate
                        .normalizations
                        .iter()
                        .any(|step| step.rule == crate::NormalizationRule::KatakanaToHiragana);
                if !keep && let Some(trace) = observer.trace() {
                    let mut event = TraceEvent::new(Stage::Filtering, Reason::RejectedKatakanaName);
                    event.old_span = Some(candidate.span);
                    event.term = Some(candidate.word.clone());
                    trace.create(event);
                }
                keep
            });
            result.stats.katakana_name_candidates_filtered = result
                .stats
                .candidates_generated
                .saturating_sub(u32::try_from(candidates.len()).unwrap_or(u32::MAX));
        }
    }
    // Stable sorting leaves rule/BFS order as the tie-breaker before installation
    // and row order. This is an explicit heuristic, not contextual ranking.
    if options.transformation_ranking != TransformationRanking::PathLength {
        candidates.sort_by_key(|candidate| {
            (
                Reverse(candidate.source_chars),
                candidate
                    .normalizations
                    .iter()
                    .any(|s| s.rule == crate::NormalizationRule::HiraganaToKatakana),
                cost::path(&candidate.normalizations, &candidate.steps),
                candidate.span.start(),
            )
        });
    } else {
        candidates.sort_by_key(|candidate| {
            (
                Reverse(candidate.source_chars),
                candidate
                    .normalizations
                    .iter()
                    .any(|s| s.rule == crate::NormalizationRule::HiraganaToKatakana),
                !candidate.steps.is_empty(),
                candidate.steps.len(),
                !candidate.normalizations.is_empty(),
                candidate.normalizations.len(),
                candidate.span.start(),
            )
        });
    }
    if !units.is_empty() {
        candidates.sort_by_key(|candidate| {
            units
                .iter()
                .position(|span| *span == candidate.span)
                .unwrap_or(usize::MAX)
        });
    }
    let mut form_of_budget = form_of::FormOfBudget::default();
    if options.ranking != JapaneseRanking::SourceOrder {
        lookup_ranked(
            session,
            text,
            position,
            &candidates,
            options,
            &units,
            cancellation,
            &mut form_of_budget,
            &mut result,
            observer.trace(),
        )?;
    } else {
        let mut cached: FxHashMap<(&str, Option<InflectionClass>), Vec<LookupHit>> =
            FxHashMap::default();
        'batches: for batch in candidates.chunks(SQL_BATCH_CANDIDATES) {
            cancellation.check()?;
            let initial_remaining = (limit - result.hits.len()).max(1);
            let mut new_keys = Vec::new();
            for candidate in batch {
                let key = (candidate.word.as_str(), candidate.class);
                if !cached.contains_key(&key) && !new_keys.contains(&key) {
                    new_keys.push(key);
                }
            }
            if !new_keys.is_empty() {
                for (key, found) in new_keys
                    .iter()
                    .copied()
                    .zip(session.lookup_conditioned_batch(&new_keys, initial_remaining)?)
                {
                    cached.insert(key, found);
                }
            }
            for candidate in batch {
                cancellation.check()?;
                let remaining = limit - result.hits.len();
                let found = &cached[&(candidate.word.as_str(), candidate.class)];
                result.stats.candidates_searched += 1;
                let overflow = found.len() > remaining;
                result
                    .hits
                    .extend(
                        found
                            .iter()
                            .take(remaining)
                            .cloned()
                            .map(|hit| JapaneseLookupHit {
                                hit,
                                span: candidate.span,
                                normalizations: candidate.normalizations.clone(),
                                transformations: candidate.steps.clone(),
                                form_of: Vec::new(),
                            }),
                    );
                if overflow {
                    if let Some(trace) = observer.trace() {
                        for (rank, hit) in found.iter().enumerate().skip(remaining) {
                            let omitted = JapaneseLookupHit {
                                hit: hit.clone(),
                                span: candidate.span,
                                normalizations: candidate.normalizations.clone(),
                                transformations: candidate.steps.clone(),
                                form_of: Vec::new(),
                            };
                            trace.omitted(
                                &omitted,
                                Some(limit - remaining + rank),
                                crate::LimitReason::Lookup(JapaneseLookupLimit::Results),
                            );
                        }
                    }
                    result.limits_reached.push(JapaneseLookupLimit::Results);
                    break 'batches;
                }
            }
        }
    }
    if let Some(form_of_options) = &options.form_of {
        for found in &mut result.hits {
            if !found.hit.has_form_of {
                cancellation.check()?;
                found.form_of = vec![FormOfPath {
                    steps: Vec::new(),
                    outcome: crate::FormOfOutcome::Terminal,
                }];
                continue;
            }
            found.form_of = form_of::resolve_with_budget(
                session,
                &found.hit.entry,
                form_of_options,
                cancellation,
                &mut form_of_budget,
            )?;
        }
        result.stats.form_of_links_read = form_of_budget.links_read;
        result.stats.form_of_targets_followed = form_of_budget.targets_followed;
        for limit in form_of_budget.limits_reached {
            result.limits_reached.push(match limit {
                FormOfLimit::Depth => JapaneseLookupLimit::FormOfDepth,
                FormOfLimit::Links => JapaneseLookupLimit::FormOfLinks,
                FormOfLimit::Targets => JapaneseLookupLimit::FormOfTargets,
            });
        }
    }
    if let Some(trace) = observer.trace() {
        trace.direct(&result.hits);
        for &limit in &result.limits_reached {
            trace.limit(Stage::Retrieval, crate::LimitReason::Lookup(limit));
        }
    }
    if let (true, Some(position)) = (options.context.rerank, position) {
        cancellation.check()?;
        if let (Some(analysis), Some(analyzer)) = (analysis, session.context_analyzer()) {
            let before: Vec<_> = result
                .hits
                .iter()
                .map(|hit| (hit.hit.entry.clone(), hit.span))
                .collect();
            let mut ranking = context::rerank(
                text,
                position,
                analysis.tokens(),
                &mut result.hits,
                &options.context,
                &mut context::SpellingProbe {
                    analyzer,
                    cancellation,
                    observer,
                },
            )?;
            if !units.is_empty() {
                let mut trace_order = observer.trace().map(|_| {
                    let remaining = (0..result.hits.len()).collect::<Vec<_>>();
                    (remaining, Vec::new())
                });
                let snapshot = trace_order.as_ref().map(|_| result.hits.clone());
                if promote_units(&units, Some(position), &mut result.hits, |index| {
                    if let Some((remaining, front)) = trace_order.as_mut() {
                        front.push(remaining.remove(index));
                    }
                }) {
                    ranking
                        .promotions
                        .push(crate::ContextPromotion::NestedUnitsAtTap);
                }
                if let (Some(trace), Some((remaining, mut order)), Some(snapshot)) =
                    (observer.trace(), trace_order, snapshot)
                {
                    order.extend(remaining);
                    let identity = (0..order.len()).collect::<Vec<_>>();
                    trace.order(
                        &snapshot,
                        &identity,
                        &order,
                        Reason::ContextPromotion(crate::ContextPromotion::NestedUnitsAtTap),
                    );
                    trace.commit_order(&order);
                }
                ranking.reordered = before
                    .iter()
                    .zip(&result.hits)
                    .any(|((entry, span), hit)| *entry != hit.hit.entry || *span != hit.span);
            }
            result.context = Some(ranking);
        }
    }
    cancellation.check()?;
    Ok(result)
}

// The token is a separate parameter of every pipeline stage, which takes this one over the lint's limit.
#[allow(clippy::too_many_arguments)]
fn lookup_ranked(
    session: &LookupSession,
    text: &str,
    position: Option<Utf8Offset>,
    candidates: &[deinflect::Candidate],
    options: &JapaneseLookupOptions,
    units: &[Utf8Span],
    cancellation: &CancellationToken,
    form_of_budget: &mut form_of::FormOfBudget,
    result: &mut JapaneseLookupResults,
    mut trace: Option<&mut Trace>,
) -> Result<(), Error> {
    let limit = options.limit as usize;
    let max_candidates = options.max_candidates as usize;
    let mut cached: FxHashMap<(&str, Option<InflectionClass>), Vec<RankedHit>> =
        FxHashMap::default();
    let mut header_budget = max_candidates;
    let mut pool = Vec::new();
    'batches: for batch in candidates.chunks(SQL_BATCH_CANDIDATES) {
        cancellation.check()?;
        let mut keys = Vec::new();
        for candidate in batch {
            let key = (candidate.word.as_str(), candidate.class);
            if !cached.contains_key(&key) && !keys.contains(&key) {
                keys.push(key);
            }
        }
        let mut exhausted = false;
        if !keys.is_empty() {
            let (found, truncated) = session.lookup_ranked_batch(
                &keys,
                header_budget,
                options.ranking.uses_frequency(),
            )?;
            exhausted = truncated;
            for (key, hits) in keys.into_iter().zip(found) {
                header_budget -= hits.len();
                cached.insert(key, hits);
            }
        }
        for candidate in batch {
            cancellation.check()?;
            result.stats.candidates_searched += 1;
            for found in &cached[&(candidate.word.as_str(), candidate.class)] {
                cancellation.check()?;
                if pool.len() == max_candidates {
                    result
                        .limits_reached
                        .push(JapaneseLookupLimit::RankingCandidates);
                    break 'batches;
                }
                pool.push((
                    JapaneseLookupHit {
                        hit: found.hit.clone(),
                        span: candidate.span,
                        normalizations: candidate.normalizations.clone(),
                        transformations: candidate.steps.clone(),
                        form_of: Vec::new(),
                    },
                    found.score.clone(),
                    found.dictionary_order,
                    found.frequency,
                ));
            }
        }
        if exhausted {
            result
                .limits_reached
                .push(JapaneseLookupLimit::RankingCandidates);
            break;
        }
    }
    // Keep the original span slots: lexical preferences must not promote a
    // different, equally long fragment across a particle or normalization boundary.
    let mut positions: Vec<_> = pool
        .iter()
        .map(|(h, _, _, _)| (h.span.start(), h.span.end()))
        .collect();
    if let Some(tap) = position.filter(|_| options.forward_span_chars > 0) {
        let tap = tap.get();
        let long_forward = positions.iter().any(|&(start, end)| {
            start.get() == tap
                && text[start.get()..end.get()].chars().count()
                    >= options.forward_span_chars as usize
        });
        if long_forward {
            // Stable: the order inside the forward spans and inside the earlier spans does not change.
            positions.sort_by_key(|&(start, _)| start.get() != tap);
        }
    }
    if !units.is_empty() {
        positions.sort_by_key(|&(start, end)| {
            units
                .iter()
                .position(|span| span.start() == start && span.end() == end)
                .unwrap_or(usize::MAX)
        });
    }
    let mut groups: FxHashMap<_, Vec<_>> = FxHashMap::default();
    for item in pool {
        groups
            .entry((item.0.span.start(), item.0.span.end()))
            .or_default()
            .push(item);
    }
    if let Some(form_of_options) = options.form_of.as_ref().filter(|fo| fo.max_depth > 0) {
        // Spend the shared FormOf budget in candidate order, independent of the span map's iteration order.
        let mut seen = FxHashSet::default();
        for span in positions.iter().filter(|&&span| seen.insert(span)) {
            let group = groups.get_mut(span).expect("span has a group");
            if group.len() > 1
                && group
                    .iter()
                    .skip(1)
                    .any(|item| item.0.hit.entry != group[0].0.hit.entry)
            {
                for (hit, score, _, frequency) in
                    group.iter_mut().filter(|item| item.0.hit.has_form_of)
                {
                    cancellation.check()?;
                    let (target_score, target_frequency) = form_of_budget.rank_one_hop(
                        session,
                        &hit.hit.entry,
                        form_of_options,
                        options.ranking.uses_frequency(),
                        cancellation,
                    )?;
                    if let Some(target_score) = target_score
                        && target_score > *score
                    {
                        *score = target_score;
                    }
                    if let Some(target_frequency) = target_frequency
                        && frequency.is_none_or(|current| target_frequency < current)
                    {
                        *frequency = Some(target_frequency);
                    }
                }
            }
        }
    }
    for group in groups.values_mut() {
        cancellation.check()?;
        group.sort_by(
            |(a, score_a, dict_a, freq_a), (b, score_b, dict_b, freq_b)| {
                dict_a
                    .cmp(dict_b)
                    .then_with(|| reverse_kana(a).cmp(&reverse_kana(b)))
                    .then_with(|| polite_prefix(a).cmp(&polite_prefix(b)))
                    .then_with(|| colloquial_spelling(a).cmp(&colloquial_spelling(b)))
                    .then_with(|| middle_dot(a).cmp(&middle_dot(b)))
                    .then_with(|| iteration_marks(a).cmp(&iteration_marks(b)))
                    .then_with(|| {
                        (a.hit.matched_as == MatchKind::Reading)
                            .cmp(&(b.hit.matched_as == MatchKind::Reading))
                    })
                    .then_with(|| score_b.cmp(score_a))
                    .then_with(|| {
                        if options.ranking == JapaneseRanking::FrequencyGuarded {
                            auxiliary_depth(a).cmp(&auxiliary_depth(b))
                        } else {
                            std::cmp::Ordering::Equal
                        }
                    })
                    .then_with(|| freq_a.is_none().cmp(&freq_b.is_none()))
                    .then_with(|| freq_a.cmp(freq_b))
                    .then_with(|| {
                        if options.transformation_ranking == TransformationRanking::WeightedTieBreak
                        {
                            a.transformation_cost().cmp(&b.transformation_cost())
                        } else {
                            std::cmp::Ordering::Equal
                        }
                    })
                    .then_with(|| a.transformations.len().cmp(&b.transformations.len()))
                    .then_with(|| a.normalizations.len().cmp(&b.normalizations.len()))
            },
        );
        prefer_desire_trace(text, group);
        // Morphological states must stay distinct during generation because their admissible inner rules differ.
        // Once resolved, keep the best ranked trace of each article in this source span before spending the limit.
        // Stable sorting preserves rule order when alternative traces have equal rank.
        let mut seen = FxHashSet::default();
        let mut rank = 0;
        group.retain(|item| {
            let retained =
                seen.insert((item.0.hit.entry.snapshot().clone(), item.0.hit.entry.id()));
            if let Some(trace) = trace.as_deref_mut() {
                let reason = if options.ranking.uses_frequency() {
                    Reason::FrequencyRanking
                } else {
                    Reason::LexicalRanking
                };
                trace.ranked(&item.0, rank, reason, retained);
            }
            rank += 1;
            retained
        });
        preserve_auxiliary_alternative(group);
        group.reverse();
    }
    let mut remaining: FxHashMap<_, _> = groups
        .iter()
        .map(|(span, hits)| (*span, hits.len()))
        .collect();
    positions.retain(|span| {
        let count = remaining.get_mut(span).expect("span has a group");
        let keep = *count > 0;
        *count = count.saturating_sub(1);
        keep
    });
    if options.morphology.auxiliary {
        demote_polite_prefix(text, position, &groups, &mut positions);
    }
    let hit_limit = positions.len() > limit;
    if hit_limit {
        result.limits_reached.push(JapaneseLookupLimit::Results);
    }
    // Reserve one hit per supported unit before homophones spend the hit limit. A word that starts at the tap and is
    // longer than the primary token (日本語教育 when the analyzer splits it) is reserved before the units.
    let mut reserved = Vec::new();
    let mut longer: Vec<_> = groups
        .keys()
        .filter(|&&(start, end)| outranks_units(units, position, start, end))
        .copied()
        .collect();
    longer.sort_by_key(|&(_, end)| Reverse(end));
    for key in longer {
        if reserved.len() == limit {
            break;
        }
        if let Some((hit, _, _, _)) = groups.get_mut(&key).and_then(Vec::pop) {
            reserved.push(hit);
            if let Some(index) = positions.iter().position(|span| *span == key) {
                positions.remove(index);
            }
        }
    }
    for unit in units {
        if reserved.len() == limit {
            break;
        }
        let key = (unit.start(), unit.end());
        if let Some((hit, _, _, _)) = groups.get_mut(&key).and_then(Vec::pop) {
            reserved.push(hit);
            if let Some(index) = positions.iter().position(|span| *span == key) {
                positions.remove(index);
            }
        }
    }
    let remaining_limit = limit - reserved.len();
    result.hits.extend(reserved);
    if options.diversify_spans {
        let mut seen = FxHashSet::default();
        let spans: Vec<_> = positions
            .iter()
            .copied()
            .filter(|span| seen.insert(*span))
            .collect();
        let mut selected: FxHashMap<_, VecDeque<_>> = FxHashMap::default();
        let mut count = 0;
        while count < remaining_limit {
            let before = count;
            for span in &spans {
                cancellation.check()?;
                if let Some((hit, _, _, _)) = groups.get_mut(span).and_then(Vec::pop) {
                    selected.entry(*span).or_default().push_back(hit);
                    count += 1;
                    if count == remaining_limit {
                        break;
                    }
                }
            }
            if count == before {
                break;
            }
        }
        for position in positions {
            if let Some(hit) = selected.get_mut(&position).and_then(VecDeque::pop_front) {
                result.hits.push(hit);
            }
        }
    } else {
        for position in positions.into_iter().take(remaining_limit) {
            if let Some((hit, _, _, _)) = groups.get_mut(&position).and_then(Vec::pop) {
                result.hits.push(hit);
            }
        }
    }
    if !options.context.rerank
        && options.forward_span_chars > 0
        && let Some(position) = position
    {
        promote_over_particle_capture(text, position.get(), &mut result.hits);
        promote_nested_compound_word(&mut result.hits);
        promote_final_particle_tail(text, position.get(), &mut result.hits);
    }
    if options.word_hits > 0
        && add_word_hits(
            &mut result.hits,
            &mut groups,
            options.word_hits as usize,
            trace.as_deref_mut(),
        )
    {
        result.limits_reached.push(JapaneseLookupLimit::WordHits);
    }
    if hit_limit && let Some(trace) = trace {
        let mut leftover = groups.into_iter().collect::<Vec<_>>();
        leftover.sort_unstable_by_key(|(span, _)| *span);
        for (_, group) in leftover {
            for (hit, ..) in group.into_iter().rev() {
                trace.omitted(
                    &hit,
                    None,
                    crate::LimitReason::Lookup(JapaneseLookupLimit::Results),
                );
            }
        }
    }
    Ok(())
}

/// Adds the hits left in `groups` for the words already in `hits`, but only from dictionaries that have no hit of the
/// word yet, by rank within their dictionary, until a word has `per_word` hits. A word is a headword and a reading at
/// one source span; its added hits follow all the chosen ones, in the order of the words' first hits. Returns whether
/// some word had more such hits than its budget.
fn add_word_hits<S, D, F>(
    hits: &mut Vec<JapaneseLookupHit>,
    groups: &mut SpanGroups<S, D, F>,
    per_word: usize,
    mut trace: Option<&mut Trace>,
) -> bool {
    struct Word {
        first: usize,
        span: (Utf8Offset, Utf8Offset),
        term: String,
        reading: String,
        /// Snapshots with a hit of the word in the result.
        dictionaries: Vec<String>,
        count: usize,
    }
    let mut words: Vec<Word> = Vec::new();
    for (first, hit) in hits.iter().enumerate() {
        let span = (hit.span.start(), hit.span.end());
        let snapshot = hit.hit.entry.snapshot().as_str();
        let word = words.iter_mut().find(|word| {
            word.span == span && word.term == hit.hit.term && word.reading == hit.hit.reading
        });
        match word {
            Some(word) => {
                word.count += 1;
                if !word.dictionaries.iter().any(|known| known == snapshot) {
                    word.dictionaries.push(snapshot.to_owned());
                }
            }
            None => words.push(Word {
                first,
                span,
                term: hit.hit.term.clone(),
                reading: hit.hit.reading.clone(),
                dictionaries: vec![snapshot.to_owned()],
                count: 1,
            }),
        }
    }
    let mut added = Vec::new();
    // Some word had more candidates than the budget left it.
    let mut left_out = false;
    for word in &mut words {
        let Some(group) = groups.get_mut(&word.span) else {
            continue;
        };
        // The best hit is last, so the group is walked backwards. The candidates are the hits of the word from the
        // dictionaries that have none of it in the result, each ranked within its dictionary; taking them by rank
        // gives every dictionary its best hit before any gets a second, so one dictionary's homophones cannot use the
        // whole budget.
        let mut candidates: Vec<(usize, usize)> = Vec::new();
        {
            let mut seen: Vec<(&str, usize)> = Vec::new();
            for (index, item) in group.iter().enumerate().rev() {
                let hit = &item.0.hit;
                let snapshot = hit.entry.snapshot().as_str();
                if hit.term != word.term
                    || hit.reading != word.reading
                    || word.dictionaries.iter().any(|known| known == snapshot)
                {
                    continue;
                }
                let rank = match seen.iter_mut().find(|(known, _)| *known == snapshot) {
                    Some((_, count)) => {
                        *count += 1;
                        *count - 1
                    }
                    None => {
                        seen.push((snapshot, 1));
                        0
                    }
                };
                candidates.push((rank, index));
            }
        }
        // Stable: within a rank the hits keep their order, best first.
        candidates.sort_by_key(|&(rank, _)| rank);
        let room = per_word.saturating_sub(word.count);
        left_out |= candidates.len() > room;
        if let Some(trace) = trace.as_deref_mut() {
            for &(_, index) in candidates.iter().skip(room) {
                trace.omitted(
                    &group[index].0,
                    None,
                    crate::LimitReason::Lookup(JapaneseLookupLimit::WordHits),
                );
            }
        }
        candidates.truncate(room);
        // The chosen hits join the result best first; what is not taken keeps its place.
        let mut chosen: Vec<usize> = candidates.into_iter().map(|(_, index)| index).collect();
        chosen.sort_unstable_by(|a, b| b.cmp(a));
        for index in chosen {
            let hit = group.remove(index).0;
            if let Some(trace) = trace.as_deref_mut() {
                trace.expands(&hit, &hits[word.first], hits.len() + added.len());
            }
            added.push(hit);
            word.count += 1;
        }
    }
    hits.extend(added);
    left_out
}

/// Ranked hits of one lookup keyed by their source span, with the score, dictionary order and frequency of each.
type SpanGroups<S, D, F> = FxHashMap<(Utf8Offset, Utf8Offset), Vec<(JapaneseLookupHit, S, D, F)>>;

/// Stripping a polite prefix (お/ご/御) supplies words missing with the prefix (ご家族, お忙しい, お薬) without
/// displacing lexicalized entries starting at the same position (お茶, お名前, ご連絡) or a tapped base word
/// (ご［家］族, お［薬］).
fn demote_polite_prefix<S, D, F>(
    text: &str,
    position: Option<Utf8Offset>,
    groups: &SpanGroups<S, D, F>,
    positions: &mut Vec<(Utf8Offset, Utf8Offset)>,
) {
    let mut long_starts: FxHashSet<Utf8Offset> = FxHashSet::default();
    let mut has_at_tap = false;
    for (&(start, end), group) in groups {
        if !group.iter().any(|item| !polite_prefix(&item.0)) {
            continue;
        }
        if text[start.get()..end.get()].chars().count() >= 2 {
            long_starts.insert(start);
        }
        if position == Some(start) {
            has_at_tap = true;
        }
    }
    let demoted: FxHashMap<_, usize> = groups
        .iter()
        .filter_map(|(&span, group)| {
            let count = group.iter().filter(|item| polite_prefix(&item.0)).count();
            if count == 0 {
                return None;
            }
            let overshadowed = long_starts.contains(&span.0)
                || (has_at_tap && position.is_some_and(|tap| span.0 < tap));
            overshadowed.then_some((span, count))
        })
        .collect();
    if demoted.is_empty() {
        return;
    }
    let mut left: FxHashMap<_, usize> = FxHashMap::default();
    for span in positions.iter() {
        *left.entry(*span).or_default() += 1;
    }
    let (mut front, mut back) = (Vec::new(), Vec::new());
    for &span in positions.iter() {
        let remaining = left.get_mut(&span).expect("counted");
        *remaining -= 1;
        if demoted.get(&span).is_some_and(|&count| *remaining < count) {
            back.push(span);
        } else {
            front.push(span);
        }
    }
    front.extend(back);
    *positions = front;
}

/// Keep dictionary compounds longer than the analyzer's widest unit ahead of nested units at compound start.
///
/// Sudachi Core omits rare full compounds (`日本語教育`) and emits their primary splits (`日本語`, `教育`), so a
/// dictionary entry starting at the tap and exceeding the widest unit must stay above its parts. Under the same start
/// offset, components still run long-to-short (`神奈川県` before `神奈川`) while mid-compound taps stay short-first.
fn outranks_units(
    units: &[Utf8Span],
    tap: Option<Utf8Offset>,
    start: Utf8Offset,
    end: Utf8Offset,
) -> bool {
    let Some(tap) = tap else {
        return false;
    };
    units
        .iter()
        .max_by_key(|unit| unit.end().get() - unit.start().get())
        .is_some_and(|widest| widest.start() == tap && start == tap && end > widest.end())
}

fn promote_units(
    units: &[Utf8Span],
    tap: Option<Utf8Offset>,
    hits: &mut Vec<JapaneseLookupHit>,
    mut remove: impl FnMut(usize),
) -> bool {
    let mut front = Vec::new();
    let mut moved = false;
    let mut index = 0;
    while index < hits.len() {
        if outranks_units(units, tap, hits[index].span.start(), hits[index].span.end()) {
            moved |= index != front.len();
            remove(index);
            front.push(hits.remove(index));
        } else {
            index += 1;
        }
    }
    for span in units {
        if let Some(index) = hits.iter().position(|hit| hit.span == *span) {
            moved |= index > 0;
            remove(index);
            front.push(hits.remove(index));
        }
    }
    front.append(hits);
    *hits = front;
    moved
}

/// Give both readings of a contracted auxiliary a chance to reach reranking before duplicate verb
/// articles spend the limit. Keep the leading hit, dictionary priority and all literal headwords intact.
fn preserve_auxiliary_alternative<S, D: Eq, F>(group: &mut [(JapaneseLookupHit, S, D, F)]) {
    if group.len() < 3 {
        return;
    }
    let Some(aux) = group.iter().position(|(hit, ..)| {
        hit.transformations.is_empty()
            && crate::language::normalize::is_auxiliary_spelling(&hit.normalizations, &hit.hit.term)
    }) else {
        return;
    };
    let slot = group[..aux]
        .iter()
        .rposition(|(hit, _, dict, _)| {
            *dict != group[aux].2
                || (hit.normalizations.is_empty() && hit.transformations.is_empty())
        })
        .map_or(1, |index| index + 1);
    if slot < aux {
        group[slot..=aux].rotate_right(1);
    }
}

/// A cheaper て trace can mask a contracted たい. Move the preferred trace into the same article's
/// slot before deduplication, preserving the article order and keeping both lookup paths analyzer-independent.
fn prefer_desire_trace<S, D, F>(text: &str, group: &mut [(JapaneseLookupHit, S, D, F)]) {
    if !group
        .first()
        .is_some_and(|(hit, ..)| deinflect::desire_before_final_na(text, hit.span))
    {
        return;
    }
    let mut te = FxHashMap::default();
    for index in 0..group.len() {
        let hit = &group[index].0;
        let key = (hit.hit.entry.snapshot().clone(), hit.hit.entry.id());
        match hit.transformations.as_slice() {
            [first, ..] if first.inflection == Inflection::Te => {
                te.entry(key).or_insert(index);
            }
            [first, second, ..]
                if first.inflection == Inflection::SoundChange
                    && second.inflection == Inflection::Desiderative =>
            {
                if let Some(slot) = te.remove(&key) {
                    group.swap(slot, index);
                }
            }
            _ => {}
        }
    }
}

/// A hit reached by stripping お/ご/御 never outranks a literal hit of the same span.
fn polite_prefix(hit: &JapaneseLookupHit) -> bool {
    hit.normalizations
        .iter()
        .any(|s| s.rule == crate::NormalizationRule::PolitePrefix)
}

/// An emphatic spelling reduction (dropping っ/ッ or stretching) never outranks a direct hit of the same span.
fn colloquial_spelling(hit: &JapaneseLookupHit) -> bool {
    hit.normalizations.iter().any(|s| {
        matches!(
            s.rule,
            NormalizationRule::EmphaticSequence | NormalizationRule::ColloquialAuxiliary
        )
    })
}

/// Stripping ・/゠ never outranks a headword that keeps the separator in the same span.
fn middle_dot(hit: &JapaneseLookupHit) -> bool {
    hit.normalizations
        .iter()
        .any(|s| s.rule == crate::NormalizationRule::MiddleDot)
}

/// Expanding 々/ゝ/ゞ/ヽ/ヾ never outranks a headword that keeps the iteration mark in the same span.
fn iteration_marks(hit: &JapaneseLookupHit) -> bool {
    hit.normalizations
        .iter()
        .any(|s| s.rule == crate::NormalizationRule::IterationMarks)
}

fn reverse_kana(hit: &JapaneseLookupHit) -> bool {
    hit.normalizations
        .iter()
        .any(|s| s.rule == crate::NormalizationRule::HiraganaToKatakana)
}

/// Surface tense, polarity and politeness do not change the lexical predicate.
/// An additional auxiliary interpretation needs stronger evidence than frequency.
fn auxiliary_depth(hit: &JapaneseLookupHit) -> usize {
    use crate::Inflection::*;
    hit.transformations
        .iter()
        .filter(|step| {
            matches!(
                step.inflection,
                Potential
                    | Passive
                    | Causative
                    | CausativePassive
                    | Desiderative
                    | ApparentDesire
                    | Progressive
                    | Completion
                    | Preparation
                    | Excessive
                    | ShortCausative
                    | Contemptuous
                    | Attempt
                    | DirectionalAway
                    | DirectionalToward
                    | Benefactive
                    | FavorReceived
                    | FavorAsked
                    | Resultative
                    | Easy
                    | Hard
                    | Obligation
                    | Degree
                    | Tendency
                    | LeftAsIs
                    | Honorific
                    | Humble
            )
        })
        .count()
}

const PARTICLE_CAPTURE_SUFFIXES: &str = "はがをにでともねよのて";

fn is_kana_folded_hit(hit: &JapaneseLookupHit) -> bool {
    hit.normalizations.iter().any(|step| {
        matches!(
            step.rule,
            NormalizationRule::HiraganaToKatakana | NormalizationRule::KatakanaToHiragana
        )
    })
}

fn promote_word_hits(
    hits: &mut [JapaneseLookupHit],
    term: &str,
    reading: &str,
    preferred_span: Utf8Span,
) {
    let mut next_front = 0;
    for index in 0..hits.len() {
        if hits[index].hit.term == term
            && hits[index].hit.reading == reading
            && hits[index].span == preferred_span
        {
            if index != next_front {
                hits[next_front..=index].rotate_right(1);
            }
            next_front += 1;
        }
    }
    let tail_start = next_front;
    for index in tail_start..hits.len() {
        if hits[index].hit.term == term && hits[index].hit.reading == reading {
            if index != next_front {
                hits[next_front..=index].rotate_right(1);
            }
            next_front += 1;
        }
    }
}

/// When a kana-folded forward hit swallows a trailing particle (`ランが` → `蘭画`, `あると` → `アルト`), promote the
/// exact full katakana word when the tap sits inside continuous katakana (`プラン`), or otherwise the literal word
/// before the particle (`有る`), without extra dictionary queries.
fn promote_over_particle_capture(text: &str, tap: usize, hits: &mut [JapaneseLookupHit]) {
    let Some(first) = hits.first() else {
        return;
    };
    let start = first.span.start().get();
    let end = first.span.end().get();
    if start != tap {
        return;
    }
    let lead_is_kana_folded = hits
        .iter()
        .filter(|hit| hit.hit.term == first.hit.term && hit.hit.reading == first.hit.reading)
        .all(is_kana_folded_hit);
    if !lead_is_kana_folded {
        return;
    }
    let Some(fragment) = text.get(start..end) else {
        return;
    };
    let Some((edge, suffix)) = fragment.char_indices().next_back() else {
        return;
    };
    if !PARTICLE_CAPTURE_SUFFIXES.contains(suffix) || fragment[..edge].chars().count() < 2 {
        return;
    }
    let literal = &fragment[..edge];
    let short_end = start + edge;
    let full_katakana = text
        .get(..short_end)
        .and_then(|prefix| {
            prefix
                .char_indices()
                .rev()
                .take_while(
                    |&(_, ch)| matches!(ch, '\u{30a1}'..='\u{30fa}' | '\u{30fc}'..='\u{30fe}'),
                )
                .last()
        })
        .map(|(index, _)| index)
        .filter(|&run_start| run_start < tap)
        .and_then(|run_start| {
            let surface = text.get(run_start..short_end)?;
            hits.iter().find_map(|hit| {
                let is_exact = hit.span.start().get() == run_start
                    && hit.span.end().get() == short_end
                    && hit.hit.term == surface
                    && hit.normalizations.is_empty()
                    && hit.transformations.is_empty();
                is_exact.then(|| (hit.hit.term.clone(), hit.hit.reading.clone(), hit.span))
            })
        });
    let target = full_katakana.or_else(|| {
        hits.iter().skip(1).find_map(|hit| {
            let is_exact = hit.span.start().get() == tap
                && hit.span.end().get() == short_end
                && hit.normalizations.is_empty()
                && hit.transformations.is_empty()
                && (hit.hit.term == literal || hit.hit.reading == literal);
            is_exact.then(|| (hit.hit.term.clone(), hit.hit.reading.clone(), hit.span))
        })
    });
    if let Some((term, reading, span)) = target {
        promote_word_hits(hits, &term, &reading, span);
    }
}

fn is_compound_auxiliary(inflection: Inflection) -> bool {
    matches!(
        inflection,
        Inflection::Excessive
            | Inflection::Attempt
            | Inflection::DirectionalAway
            | Inflection::DirectionalToward
            | Inflection::Benefactive
            | Inflection::FavorReceived
            | Inflection::FavorAsked
            | Inflection::Resultative
            | Inflection::Easy
            | Inflection::Hard
            | Inflection::Tendency
            | Inflection::LeftAsIs
            | Inflection::Completion
            | Inflection::Preparation
    )
}

fn is_suppletive_dekiru(step: &DeinflectionStep) -> bool {
    step.inflection == Inflection::Potential && step.from == "できる" && step.to == "する"
}

fn is_nested_compound_step(step: &DeinflectionStep) -> bool {
    is_compound_auxiliary(step.inflection) || is_suppletive_dekiru(step)
}

fn deinflection_steps_match(left: &[DeinflectionStep], right: &[DeinflectionStep]) -> bool {
    left.len() == right.len()
        && left.iter().zip(right.iter()).all(|(a, b)| {
            a.from == b.from
                && a.to == b.to
                && a.inflection == b.inflection
                && a.required_class == b.required_class
        })
}

/// When the leading deinflected hit passes through a lexicalized compound expression of the exact same span via
/// compound/auxiliary steps (`出て来ていた`: `出て来る` before `出る`), promote that expression while preserving the
/// relative order of all other hits.
fn promote_nested_compound_word(hits: &mut [JapaneseLookupHit]) {
    let Some(lead) = hits.first() else {
        return;
    };
    if lead.transformations.is_empty() {
        return;
    }
    let span = lead.span;
    let mut best: Option<(usize, usize)> = None;
    for (index, hit) in hits.iter().enumerate().skip(1) {
        if hit.span != span {
            continue;
        }
        if hit.hit.term == lead.hit.term && hit.hit.reading == lead.hit.reading {
            continue;
        }
        let prefix_len = hit.transformations.len();
        if prefix_len >= lead.transformations.len() {
            continue;
        }
        if hit.normalizations != lead.normalizations && !hit.normalizations.is_empty() {
            continue;
        }
        if !deinflection_steps_match(&lead.transformations[..prefix_len], &hit.transformations) {
            continue;
        }
        let extra = &lead.transformations[prefix_len..];
        if !extra.iter().all(is_nested_compound_step) {
            continue;
        }
        let pivot = &extra[0].from;
        let matches_pivot = if prefix_len == 0 && !is_suppletive_dekiru(&extra[0]) {
            // Literal surface matches require exact headword spelling to avoid kanji homophones (e.g. 気安い).
            hit.hit.term == *pivot
        } else {
            hit.hit.term == *pivot || hit.hit.reading == *pivot
        };
        if !matches_pivot {
            continue;
        }
        if best.is_none_or(|(_, best_len)| prefix_len < best_len) {
            best = Some((index, prefix_len));
        }
    }
    if let Some((index, _)) = best {
        let term = hits[index].hit.term.clone();
        let reading = hits[index].hit.reading.clone();
        promote_word_hits(hits, &term, &reading, span);
    }
}

/// When a tap lands on the second particle of a sentence-final or quoted particle pair (`かな？`, `よね。`, `だよね。`,
/// `かなと思っ`), promote the literal local particle (`な`, `ね`, `よ`) over the enclosing pair.
fn promote_final_particle_tail(text: &str, tap: usize, hits: &mut [JapaneseLookupHit]) {
    let Some(first) = hits.first() else {
        return;
    };
    let start = first.span.start().get();
    let end = first.span.end().get();
    if start >= tap || end <= tap {
        return;
    }
    let Some(tail) = text.get(tap..end) else {
        return;
    };
    if tail.chars().count() != 1 {
        return;
    }
    let Some(fragment) = text.get(start..end) else {
        return;
    };
    if !matches!(fragment, "かな" | "よね" | "かよ" | "かね" | "だよね")
        || first.hit.term != fragment
        || !first.normalizations.is_empty()
        || !first.transformations.is_empty()
    {
        return;
    }
    let after = text.get(end..).unwrap_or("");
    let at_clause_end = after.is_empty()
        || ["と思", "とおも"]
            .iter()
            .any(|quote| after.starts_with(quote))
        || after.starts_with("って")
        || after
            .chars()
            .next()
            .is_some_and(|ch| "。！？…「」』）\n、".contains(ch));
    if !at_clause_end {
        return;
    }
    let target = hits.iter().skip(1).find_map(|hit| {
        let is_exact = hit.span.start().get() == tap
            && hit.span.end().get() == end
            && hit.normalizations.is_empty()
            && hit.transformations.is_empty()
            && hit.hit.term == tail;
        is_exact.then(|| (hit.hit.term.clone(), hit.hit.reading.clone(), hit.span))
    });
    if let Some((term, reading, span)) = target {
        promote_word_hits(hits, &term, &reading, span);
    }
}
