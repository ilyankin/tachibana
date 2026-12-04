use crate::{
    CancellationToken, ContextRanking, DeinflectionStep, Error, FormOfLimit, FormOfOptions,
    FormOfPath, InflectionClass, LookupHit, LookupSession, MatchKind, NormalizationOptions,
    NormalizationStep, TransformationRanking, Utf8Offset, Utf8Span, context, form_of,
    language::{cost, deinflect, japanese},
    ranking::RankedHit,
    storage::filter::{FxHashMap, FxHashSet},
};
use serde::{Deserialize, Serialize};
use std::{cmp::Reverse, collections::VecDeque};

const SQL_BATCH_CANDIDATES: usize = 64;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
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
pub struct MorphologyGroups {
    /// Include bounded -たがる and plain-predicate conjectural constructions.
    pub extended: bool,
    /// Include bare 連用形 stems, adjective -く/-き, -ず, -そう and the short causative -す/-さす.
    pub stem: bool,
    /// Include -ば, -たら, -たり, contracted -ちゃ/-じゃ, -ながら and the auxiliary -すぎる.
    pub connective: bool,
    /// Include -ちまう, -なさい, -ぬ/-ざる/-ねば, -ん, -まい, -さ, -げ, -やがる, -てください,
    /// -てみる, -ていく, -てくる and -てあげる.
    pub auxiliary: bool,
    /// Include Kansai -へん/-ひん and う-onbin te/past forms (買うて, 買うた). Disabled by
    /// default: no evaluated text contains them.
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
pub struct ContextPolicies {
    /// Reorder the returned hits by the session's `ContextAnalyzer`. Requires a text
    /// position; successful analysis is cached for repeated taps in the same text. Analyzer failures preserve the
    /// dictionary/frequency order. The other policies of this group except `filter_katakana_names` apply with it.
    pub rerank: bool,
    /// Suppress whole-token KatakanaToHiragana paths for analyzer-confirmed personal names.
    /// Requires an attached analyzer; independent of contextual reordering.
    pub filter_katakana_names: bool,
    /// Prefer primary C nouns and nested A/B components; requires contextual tapped lookup.
    pub nested_units: bool,
    /// Promote the entry whose reading matches the analyzer token under the tap within the lemma's hits, excluding
    /// conjugated tokens.
    ///
    /// Inflected surface forms create spurious reading homonyms (such as `なれ` from `なる` matching noun `慣れ` or
    /// `かさん` matching `加算`), so only uninflected tokens trigger this tier.
    pub reading_ranking: bool,
    /// Promote two-character particle-or-auxiliary expressions (`ので`, `のだ`, `だが`, `かも`) that UniDic reads as a
    /// single long unit when tapping their first token.
    ///
    /// Pairs that usually occur split in corpus data (`には`, `では`) stay out so tapping `に` or `で` still surfaces
    /// the particle first. Enabled in the `contextual` reader profile.
    pub particle_pairs: bool,
    /// Promote a kana-written expression of a kanji headword when tapping its first token, if every analyzer token
    /// spells the next piece of the headword (`なん`→何 + で + も + ない for `何でもない`, `いつ`→何時 + も).
    ///
    /// The analyzer cuts these expressions into short units, so without the policy the tap shows a fragment
    /// (`いつ` for `いつも`). A noun with a lone case particle (`ところ` + `が`, `なに` + `を`) stays split.
    pub kana_expressions: bool,
}

/// Experimental policies kept disabled by default without stability guarantees.
///
/// A policy graduates into a reader profile only after out-of-sample evaluation confirms net gains without regressions.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(default)]
pub struct ExperimentalPolicies {
    /// Particle-capture preferences between found spans; never removes candidates.
    pub boundary_ranking: bool,
    /// 連濁: when tapping a non-initial element that starts with a voiced kana, also look up its unvoiced spelling
    /// (`ガニ` -> `カニ`).
    ///
    /// Stays opt-in because validation covered only 12 positive tokens without native-speaker annotation, and voiced
    /// hiragana onsets (`お|ばあさん`) are excluded to limit false positives.
    pub rendaku: bool,
}

/// Options of the Japanese morphological pipeline. The same type is the serialized contract option; a missing field
/// takes its default. Limits are `u32`: lookup text is capped at `MAX_LOOKUP_TEXT_BYTES`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(default)]
pub struct JapaneseLookupOptions {
    pub limit: u32,
    pub max_word_chars: u32,
    pub max_source_candidates: u32,
    /// Bounds generated language candidates and, independently, lexical ranking headers/hits.
    pub max_candidates: u32,
    /// Longest chain of inflection steps; 食べさせられたくなかったです takes six.
    pub max_depth: u32,
    /// Optional bounded character-level normalization (Variant C in EVALUATION.md).
    pub normalization: Option<NormalizationOptions>,
    /// Optional request-wide FormOf traversal across matched entries.
    pub form_of: Option<FormOfOptions>,
    pub ranking: JapaneseRanking,
    /// Experimental additive path costs. SourceOrder requires PathLength.
    pub transformation_ranking: TransformationRanking,
    /// Select a round-robin pool across source spans, then retain the selected hits' original order.
    /// Keeps the first ranked hit; disabled by default. Requires lexical or frequency ranking.
    pub diversify_spans: bool,
    /// Optional inflection rule groups.
    pub morphology: MorphologyGroups,
    /// With a tap position: when a span that starts at the tap and has at least this many characters has a hit,
    /// the spans that start at the tap are listed before the spans that start earlier, and the result limit is
    /// spent on them first. A word the reader taps usually starts at the tap; a span that starts earlier
    /// often carries the particle before the word (`ふとうしろ` gives `とうしろ`). Spans that start earlier stay
    /// in the list, so a tap inside a compound still finds it. 0 keeps the order by length only; only the
    /// ranked orders (not `SourceOrder`) use it.
    pub forward_span_chars: u32,
    /// Policies that need the session's `ContextAnalyzer`.
    pub context: ContextPolicies,
    /// Experiments; see [`ExperimentalPolicies`].
    pub experimental: ExperimentalPolicies,
    /// Dictionaries that have an entry for a word in the result but no hit of it there. After `limit` hits are
    /// chosen, the remaining hits of such dictionaries are added for each word (headword, reading and source span),
    /// by rank within their dictionary (the best hit of each dictionary, then the second best of each, and so on),
    /// until the word has this many hits. So a word keeps the entries of every dictionary when another
    /// dictionary's homophones have used the limit up. The added hits do not count against `limit`, and the order
    /// of the first `limit` hits does not change. 0 adds nothing. When a word has more such hits than its budget,
    /// [`JapaneseLookupLimit::WordHits`] is reached.
    pub word_hits: u32,
}

/// Hits of one reader tap, over all dictionaries (an article of each term dictionary counts). On UD GSD the right word
/// is among 12 hits for 93.4% of the words, among 16 for 95.8%, among 24 for 96.1%; 16 adds 17% to the page and
/// nothing to the search time.
pub const READER_LOOKUP_LIMIT: u32 = 16;

/// Hits of one word in a reader tap at most, when the entries of the dictionaries that the limit left out of a word
/// are added to it (`JapaneseLookupOptions::word_hits`), so that one dictionary's homophones do not take the card of a
/// word away from the others.
pub const READER_WORD_HITS: u32 = 16;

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
                particle_pairs: true,
                kana_expressions: false,
            },
            ..Self::extended()
        }
    }

    /// Default reader profile: [`Self::contextual`] when an analyzer is attached, [`Self::extended`] otherwise,
    /// guarded frequency ranking and span diversification with a frequency prior, lexical ranking without one,
    /// [`READER_LOOKUP_LIMIT`] hits, and `WeightedTieBreak` for equal candidates.
    ///
    /// Selected for sessions via [`crate::contract::HostSession::reader_options`].
    pub fn reader(context: bool, frequency: bool) -> Self {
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
            experimental: ExperimentalPolicies::default(),
            word_hits: 0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[non_exhaustive]
pub enum JapaneseLookupLimit {
    WordLength,
    SourceCandidates,
    Candidates,
    Depth,
    Results,
    /// The bounded pool of lexical ranking headers or paths was exhausted.
    RankingCandidates,
    FormOfDepth,
    FormOfLinks,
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

#[derive(Debug, Clone)]
pub struct JapaneseLookupHit {
    pub hit: LookupHit,
    pub span: Utf8Span,
    pub normalizations: Vec<NormalizationStep>,
    pub transformations: Vec<DeinflectionStep>,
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
pub struct JapaneseLookupStats {
    pub source_candidates: u32,
    pub candidates_generated: u32,
    pub katakana_name_candidates_filtered: u32,
    pub candidates_searched: u32,
    pub form_of_links_read: u32,
    pub form_of_targets_followed: u32,
}

#[derive(Debug)]
pub struct JapaneseLookupResults {
    pub hits: Vec<JapaneseLookupHit>,
    pub limits_reached: Vec<JapaneseLookupLimit>,
    pub stats: JapaneseLookupStats,
    /// Present when `context.rerank` was requested.
    pub context: Option<ContextRanking>,
}
impl JapaneseLookupResults {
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
    // The limit plus one is the probe row of the ranked search; checked in u32, so that 32-bit targets agree.
    options
        .limit
        .checked_add(1)
        .filter(|_| options.limit > 0)
        .ok_or(Error::InvalidLimit)?;
    let limit = options.limit as usize;
    let max_word_chars = options.max_word_chars as usize;
    let max_source_candidates = options.max_source_candidates as usize;
    let max_candidates = options.max_candidates as usize;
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
    if options.context.reading_ranking && !options.context.rerank {
        return Err(Error::InvalidLookupOptions(
            "reading ranking requires context ranking",
        ));
    }
    if options.context.particle_pairs && !options.context.rerank {
        return Err(Error::InvalidLookupOptions(
            "particle pairs require context ranking",
        ));
    }
    if options.context.kana_expressions && !options.context.rerank {
        return Err(Error::InvalidLookupOptions(
            "kana expressions require context ranking",
        ));
    }
    if options.experimental.boundary_ranking
        && (position.is_none() || options.ranking == JapaneseRanking::SourceOrder)
    {
        return Err(Error::InvalidLookupOptions(
            "boundary preferences require ranked tapped lookup",
        ));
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
    let mut result = JapaneseLookupResults {
        hits: Vec::new(),
        limits_reached: Vec::new(),
        stats: JapaneseLookupStats::default(),
        context: None,
    };
    let analysis = if options.context.rerank || options.context.filter_katakana_names {
        session.analyze_text(text, options.context.nested_units)?
    } else {
        None
    };
    let units = if let (true, Some(position), Some(analysis)) =
        (options.context.nested_units, position, analysis.as_ref())
    {
        context::unit_spans(text, position, analysis)?
    } else {
        Vec::new()
    };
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
            rendaku: options.experimental.rendaku,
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
        if let Some(analysis) = &analysis {
            let names = context::katakana_name_spans(text, &analysis.tokens)?;
            candidates.retain(|candidate| {
                !names.contains(&candidate.span)
                    || !candidate
                        .normalizations
                        .iter()
                        .any(|step| step.rule == crate::NormalizationRule::KatakanaToHiragana)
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
    if options.ranking != JapaneseRanking::SourceOrder {
        lookup_ranked(
            session,
            text,
            position,
            &candidates,
            options,
            &units,
            cancellation,
            &mut result,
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
                    result.limits_reached.push(JapaneseLookupLimit::Results);
                    break 'batches;
                }
            }
        }
    }
    if let Some(form_of_options) = &options.form_of {
        let mut budget = form_of::FormOfBudget::default();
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
                &mut budget,
            )?;
        }
        result.stats.form_of_links_read = budget.links_read;
        result.stats.form_of_targets_followed = budget.targets_followed;
        for limit in budget.limits_reached {
            result.limits_reached.push(match limit {
                FormOfLimit::Depth => JapaneseLookupLimit::FormOfDepth,
                FormOfLimit::Links => JapaneseLookupLimit::FormOfLinks,
                FormOfLimit::Targets => JapaneseLookupLimit::FormOfTargets,
            });
        }
    }
    if let (true, Some(position)) = (options.context.rerank, position) {
        cancellation.check()?;
        if let Some(analysis) = &analysis {
            let before: Vec<_> = result
                .hits
                .iter()
                .map(|hit| (hit.hit.entry.clone(), hit.span))
                .collect();
            let mut ranking = context::rerank(
                text,
                position,
                &analysis.tokens,
                &mut result.hits,
                options.context.reading_ranking,
                options.context.particle_pairs,
                options.context.kana_expressions,
            )?;
            if !units.is_empty() {
                if promote_units(&units, Some(position), &mut result.hits) {
                    ranking
                        .promotions
                        .push(crate::ContextPromotion::NestedUnitsAtTap);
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
    result: &mut JapaneseLookupResults,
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
    if options.experimental.boundary_ranking
        && let Some(position) = position
    {
        let penalties =
            crate::language::boundary::penalties(text, position, pool.iter().map(|item| &item.0));
        positions.sort_by_key(|span| penalties.contains(span));
    }
    if options.experimental.rendaku {
        // 連濁 supplies a missing word or another reading of a matched span. A span that only 連濁 reaches goes
        // after every span with a hit as written when one of those has two or more characters: ビラ + に voiced
        // back is ひらに, which must not take the tap from ビラ. Nothing is removed from the list.
        let mut as_written: FxHashSet<(Utf8Offset, Utf8Offset)> = FxHashSet::default();
        let mut longest: FxHashMap<Utf8Offset, usize> = FxHashMap::default();
        for (hit, ..) in pool.iter().filter(|item| !voiced_back(&item.0)) {
            as_written.insert((hit.span.start(), hit.span.end()));
            let chars = text[hit.span.range()].chars().count();
            let entry = longest.entry(hit.span.start()).or_default();
            *entry = (*entry).max(chars);
        }
        positions.sort_by_key(|span| {
            !as_written.contains(span) && longest.get(&span.0).is_some_and(|&chars| chars >= 2)
        });
    }
    let mut groups: FxHashMap<_, Vec<_>> = FxHashMap::default();
    for item in pool {
        groups
            .entry((item.0.span.start(), item.0.span.end()))
            .or_default()
            .push(item);
    }
    for group in groups.values_mut() {
        cancellation.check()?;
        group.sort_by(
            |(a, score_a, dict_a, freq_a), (b, score_b, dict_b, freq_b)| {
                dict_a
                    .cmp(dict_b)
                    .then_with(|| reverse_kana(a).cmp(&reverse_kana(b)))
                    .then_with(|| voiced_back(a).cmp(&voiced_back(b)))
                    .then_with(|| polite_prefix(a).cmp(&polite_prefix(b)))
                    .then_with(|| emphatic_sequence(a).cmp(&emphatic_sequence(b)))
                    .then_with(|| middle_dot(a).cmp(&middle_dot(b)))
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
        // Morphological states must stay distinct during generation because their admissible inner rules differ.
        // Once resolved, keep the best ranked trace of each article in this source span before spending the limit.
        // Stable sorting preserves rule order when alternative traces have equal rank.
        let mut seen = FxHashSet::default();
        group.retain(|item| {
            seen.insert((item.0.hit.entry.snapshot().clone(), item.0.hit.entry.id()))
        });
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
    if options.experimental.rendaku {
        demote_voiced_back(text, &groups, &mut positions);
    }
    if options.morphology.auxiliary {
        demote_polite_prefix(text, position, &groups, &mut positions);
    }
    if positions.len() > limit {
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
    if options.word_hits > 0
        && add_word_hits(&mut result.hits, &mut groups, options.word_hits as usize)
    {
        result.limits_reached.push(JapaneseLookupLimit::WordHits);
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
) -> bool {
    struct Word {
        span: (Utf8Offset, Utf8Offset),
        term: String,
        reading: String,
        /// Snapshots with a hit of the word in the result.
        dictionaries: Vec<String>,
        count: usize,
    }
    let mut words: Vec<Word> = Vec::new();
    for hit in hits.iter() {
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
        candidates.truncate(room);
        // The chosen hits join the result best first; what is not taken keeps its place.
        let mut chosen: Vec<usize> = candidates.into_iter().map(|(_, index)| index).collect();
        chosen.sort_unstable_by(|a, b| b.cmp(a));
        for index in chosen {
            added.push(group.remove(index).0);
            word.count += 1;
        }
    }
    hits.extend(added);
    left_out
}

/// Ranked hits of one lookup keyed by their source span, with the score, dictionary order and frequency of each.
type SpanGroups<S, D, F> = FxHashMap<(Utf8Offset, Utf8Offset), Vec<(JapaneseLookupHit, S, D, F)>>;

/// 連濁 supplies a missing word or another reading of a span; it never precedes a word as written. When a hit as
/// written of two or more characters contains the tap, every hit reached through 連濁 moves to the end of the list:
/// ビラ + に voiced back is ひらに, ごとに gives ことに, コールドビール gives トビール, but ビラ, 毎 and ビール stay
/// first. A tap with only one-character hits as written (ガ in ガニ) keeps the order by span length, so ガニ voiced
/// back leads. `positions` has one slot per hit, and a span's slots hand out its hits in order: those as written first.
fn demote_voiced_back<S, D, F>(
    text: &str,
    groups: &SpanGroups<S, D, F>,
    positions: &mut Vec<(Utf8Offset, Utf8Offset)>,
) {
    let word_as_written = groups
        .values()
        .flatten()
        .filter(|item| !voiced_back(&item.0))
        .any(|item| text[item.0.span.range()].chars().count() >= 2);
    if !word_as_written {
        return;
    }
    let voiced: FxHashMap<_, usize> = groups
        .iter()
        .map(|(&span, group)| {
            (
                span,
                group.iter().filter(|item| voiced_back(&item.0)).count(),
            )
        })
        .filter(|&(_, count)| count > 0)
        .collect();
    if voiced.is_empty() {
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
        if voiced.get(&span).is_some_and(|&count| *remaining < count) {
            back.push(span);
        } else {
            front.push(span);
        }
    }
    front.extend(back);
    *positions = front;
}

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
) -> bool {
    let mut front = Vec::new();
    let mut moved = false;
    let mut index = 0;
    while index < hits.len() {
        if outranks_units(units, tap, hits[index].span.start(), hits[index].span.end()) {
            moved |= index != front.len();
            front.push(hits.remove(index));
        } else {
            index += 1;
        }
    }
    for span in units {
        if let Some(index) = hits.iter().position(|hit| hit.span == *span) {
            moved |= index > 0;
            front.push(hits.remove(index));
        }
    }
    front.append(hits);
    *hits = front;
    moved
}

/// A hit reached through 連濁 never outranks a hit of the same span that is spelled as written.
fn voiced_back(hit: &JapaneseLookupHit) -> bool {
    hit.normalizations
        .iter()
        .any(|s| s.rule == crate::NormalizationRule::Rendaku)
}

/// A hit reached by stripping お/ご/御 never outranks a literal hit of the same span.
fn polite_prefix(hit: &JapaneseLookupHit) -> bool {
    hit.normalizations
        .iter()
        .any(|s| s.rule == crate::NormalizationRule::PolitePrefix)
}

/// An emphatic spelling reduction (dropping っ/ッ or stretching) never outranks a direct hit of the same span.
fn emphatic_sequence(hit: &JapaneseLookupHit) -> bool {
    hit.normalizations
        .iter()
        .any(|s| s.rule == crate::NormalizationRule::EmphaticSequence)
}

/// Stripping ・/゠ never outranks a headword that keeps the separator in the same span.
fn middle_dot(hit: &JapaneseLookupHit) -> bool {
    hit.normalizations
        .iter()
        .any(|s| s.rule == crate::NormalizationRule::MiddleDot)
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
