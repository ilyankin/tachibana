mod lexical_ranking;
mod retrieval;

use crate::diagnostics::Reason;
use crate::language::cost;
use crate::resolution::Observer;
use crate::{
    CancellationToken, ContextRanking, DeinflectionStep, Error, FormOfOptions, FormOfPath,
    LookupHit, LookupSession, NormalizationOptions, NormalizationStep, TransformationRanking,
    Utf8Offset, Utf8Span, context, form_of,
};
use serde::{Deserialize, Serialize};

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
    /// In position lookup, drop the homophones of a tapped particle or auxiliary that no dictionary lists: words of
    /// its span (`蛾` for `が`), and words from its start that end inside the next token (`があ` before `ある`)
    /// or take in a word that is not a particle or an auxiliary (`はし` over `は` + `し`).
    ///
    /// If a word spells the token, demote conflicting words above it. For a polite auxiliary stem, prefer its
    /// dictionary form (ます in 来ました). An expression the context ranking put first stays first.
    /// The response may have no words. Its `token` still names the particle.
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

/// Hits of one word in a position lookup at most, when the entries of the dictionaries that the limit left out of a
/// word are added to it (`JapaneseLookupOptions::word_hits`), so that one dictionary's homophones do not crowd a
/// word's entries out of the others.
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
    pub fn is_truncated(&self) -> bool {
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
    let (mut result, units) = retrieval::collect(
        session,
        text,
        position,
        options,
        cancellation,
        analysis,
        observer,
    )?;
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
