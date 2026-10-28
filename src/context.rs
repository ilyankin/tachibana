//! Rule-based contextual reordering of a bounded Japanese lookup pool.
//!
//! Port of the fixed predictor `boundaries_refined.predict(..., "combined")` from
//! `09-experimental/context-retrieval` (see `docs/datasets/context-boundaries-v2`).
//! A morphological analyzer proposes the tapped token's boundaries and lemmas; the
//! rules promote matching hits and restore the lexical/frequency order whenever a
//! guard rejects the proposal. Hits are only permuted, never added or removed.

use crate::{
    DeinflectionStep, EntryRef, Error, InflectionClass, JapaneseLookupHit, NormalizationStep,
    Utf8Offset, Utf8Span,
};
use serde::{Deserialize, Serialize};
use std::{cmp::Reverse, fmt, ops::Range};

/// One analyzer morpheme over the original text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnalyzedToken {
    pub surface: String,
    /// Dictionary form.
    pub lemma: String,
    pub normalized: String,
    /// UniDic six-level part of speech, e.g. `["動詞", "一般", "*", "*", "下一段-バ行", "連用形-一般"]`.
    pub pos: Vec<String>,
    /// Original UTF-8 byte span; analyzer-inserted tokens may be empty.
    pub span: Utf8Span,
    pub oov: bool,
}

/// Morphological analysis of the whole lookup text, tokens in text order.
/// The rules were validated with Sudachi split mode C and SudachiDict small.
pub trait ContextAnalyzer: fmt::Debug + Send + Sync {
    fn analyze(&self, text: &str) -> Result<Vec<AnalyzedToken>, Error>;
}

/// A guard that kept the lexical/frequency order instead of the context proposal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[non_exhaustive]
pub enum ContextFallback {
    /// The tapped token's part of speech contradicts the inflection of a longer first hit (a particle or an
    /// auxiliary under the tap never triggers it).
    InflectionPosConflict,
    /// The tapped analyzer token is out of vocabulary.
    AnalyzerOov,
    /// A normalized first hit would be replaced by another span without analyzer support.
    UnsupportedNormalizedSpan,
    /// The proposal truncates a literal dictionary word at a particle or auxiliary.
    ParticleInsideLiteralWord,
    /// The tap is on a suffix inside a literal dictionary word aligned to lexical tokens.
    SuffixInsideLiteralWord,
    /// The proposal is a fragment of a literal FormOf entry aligned to lexical tokens.
    LiteralFormOfFragment,
    /// The same article through a shorter fragment with the same normalized key.
    SameArticleNormalization,
    /// A tap on the first token of a dictionary expression would show only its first word.
    DictionaryExpressionAtStart,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContextRanking {
    /// The returned order differs from the lexical/frequency order.
    pub reordered: bool,
    pub fallbacks: Vec<ContextFallback>,
}

struct Candidate<'a> {
    span: Range<usize>,
    surface: &'a str,
    term: &'a str,
    /// Hit entry, then every FormOf target, as (term, reading).
    entries: Vec<(&'a str, &'a str)>,
    has_form_of: bool,
    article: &'a EntryRef,
    steps: &'a [DeinflectionStep],
    normalizations: &'a [NormalizationStep],
}

impl<'a> Candidate<'a> {
    fn new(text: &'a str, found: &'a JapaneseLookupHit) -> Self {
        let targets = found.form_of.iter().flat_map(|path| &path.steps);
        Self {
            span: found.span.range(),
            surface: &text[found.span.range()],
            term: &found.hit.term,
            entries: std::iter::once((found.hit.term.as_str(), found.hit.reading.as_str()))
                .chain(
                    targets.map(|step| (step.target.term.as_str(), step.target.reading.as_str())),
                )
                .collect(),
            has_form_of: found.form_of.iter().any(|path| !path.steps.is_empty()),
            article: &found.hit.entry,
            steps: &found.transformations,
            normalizations: &found.normalizations,
        }
    }

    fn literal(&self) -> bool {
        self.steps.is_empty() && self.normalizations.is_empty() && self.term == self.surface
    }

    /// The surface is the headword or its reading, with no inflection or normalization in between.
    fn exact(&self) -> bool {
        self.steps.is_empty()
            && self.normalizations.is_empty()
            && (self.term == self.surface
                || self
                    .entries
                    .first()
                    .is_some_and(|&(_, reading)| reading == self.surface))
    }

    /// Final word of a coherent normalization chain starting at the surface.
    fn normalization_target(&self) -> Option<&'a str> {
        let mut word = self.surface;
        for step in self.normalizations {
            if step.from != word {
                return None;
            }
            word = &step.to;
        }
        Some(word)
    }

    fn canonical_normalization(&self) -> Option<&'a str> {
        if !self.steps.is_empty() || self.normalizations.is_empty() {
            return None;
        }
        self.normalization_target()
    }
}

#[derive(Clone)]
struct Context<'t> {
    /// Empty when the tap is outside every token.
    tokens: &'t [AnalyzedToken],
    start: Option<usize>,
    ends: Vec<usize>,
    lemmas: Vec<&'t str>,
}

impl<'t> Context<'t> {
    fn new(position: Utf8Offset, tokens: &'t [AnalyzedToken]) -> Self {
        let tap = position.get();
        let Some(target) = tokens
            .iter()
            .position(|token| token.span.start().get() <= tap && tap < token.span.end().get())
        else {
            return Self {
                tokens: &[],
                start: None,
                ends: Vec::new(),
                lemmas: Vec::new(),
            };
        };
        let token = &tokens[target];
        let mut ends = vec![end(token)];
        for next in &tokens[target + 1..] {
            if pos(next, 0) != "助動詞" && !is_te(next) {
                break;
            }
            ends.push(end(next));
        }
        let mut lemmas = vec![token.lemma.as_str()];
        if token.normalized != token.lemma {
            lemmas.push(&token.normalized);
        }
        Self {
            tokens,
            start: Some(begin(token)),
            ends,
            lemmas,
        }
    }

    /// First token starting at the tapped token's start; may be an empty token.
    fn target(&self) -> Option<&'t AnalyzedToken> {
        let start = self.start?;
        self.tokens.iter().find(|token| begin(token) == start)
    }

    fn target_index(&self) -> Option<usize> {
        let start = self.start?;
        self.tokens.iter().position(|token| begin(token) == start)
    }

    fn with_ends(mut self, ends: impl IntoIterator<Item = usize>) -> Self {
        self.ends.extend(ends);
        self.ends.sort_unstable();
        self.ends.dedup();
        self
    }
}

fn begin(token: &AnalyzedToken) -> usize {
    token.span.start().get()
}

fn end(token: &AnalyzedToken) -> usize {
    token.span.end().get()
}

fn pos(token: &AnalyzedToken, level: usize) -> &str {
    token.pos.get(level).map_or("", String::as_str)
}

fn is_te(token: &AnalyzedToken) -> bool {
    matches!(token.surface.as_str(), "て" | "で")
}

fn is_kana(word: &str) -> bool {
    word.chars()
        .all(|c| matches!(c, 'ぁ'..='ゖ' | 'ァ'..='ヶ' | 'ー'))
}

fn hiragana(word: &str) -> String {
    word.chars()
        .map(|c| match c {
            'ァ'..='ヶ' => char::from_u32(c as u32 - 0x60).unwrap_or(c),
            _ => c,
        })
        .collect()
}

/// (Starts at the token and ends at an accepted boundary, entry matches a lemma).
fn features(candidate: &Candidate, context: &Context) -> (bool, bool) {
    let boundary =
        context.start == Some(candidate.span.start) && context.ends.contains(&candidate.span.end);
    let lemma = context.lemmas.iter().any(|word| {
        let kana = is_kana(word);
        candidate.entries.iter().any(|&(term, reading)| {
            term == *word
                || (kana
                    && hiragana(if reading.is_empty() { term } else { reading }) == hiragana(word))
        })
    });
    (boundary, lemma)
}

/// Adds the boundary after て/で inside ては/では/ても/でも following a 連用形 predicate.
fn repair_particle_boundary<'t>(text: &str, context: &Context<'t>) -> Context<'t> {
    let mut added = None;
    if let Some(target) = context.target_index() {
        for pair in context.tokens[target..].windows(2) {
            let (previous, token) = (&pair[0], &pair[1]);
            if end(previous) != begin(token) {
                break;
            }
            if matches!(token.surface.as_str(), "ては" | "では" | "ても" | "でも")
                && pos(token, 0) == "助詞"
                && pos(token, 1) == "接続助詞"
                && matches!(pos(previous, 0), "動詞" | "形容詞" | "助動詞")
                && pos(previous, 5).starts_with("連用形")
            {
                let first = text[begin(token)..]
                    .chars()
                    .next()
                    .map_or(0, char::len_utf8);
                added = Some(begin(token) + first);
                break;
            }
            if pos(token, 0) != "助動詞" && !is_te(token) {
                break;
            }
        }
    }
    context.clone().with_ends(added)
}

/// Continues a predicate chain across a negative adjective ない after a 連用形 auxiliary
/// and across the あり of the polite negative 高くありません, 食べたくありません.
fn extend_negative<'t>(context: &Context<'t>) -> Context<'t> {
    let mut added = Vec::new();
    if let Some(target) = context.target_index()
        && matches!(
            pos(&context.tokens[target], 0),
            "動詞" | "形容詞" | "助動詞"
        )
    {
        for pair in context.tokens[target..].windows(2) {
            let (before, token) = (&pair[0], &pair[1]);
            if end(before) != begin(token) {
                break;
            }
            let negative_adjective = pos(token, 0) == "形容詞"
                && matches!(token.lemma.as_str(), "ない" | "無い")
                && matches!(pos(before, 0), "助動詞" | "形容詞")
                && pos(before, 5).starts_with("連用形");
            let polite_negative = pos(token, 0) == "動詞"
                && matches!(token.lemma.as_str(), "ある" | "有る")
                && pos(token, 1) == "非自立可能"
                && matches!(pos(before, 0), "形容詞" | "助動詞")
                && before.surface.ends_with('く');
            if !(negative_adjective || polite_negative || pos(token, 0) == "助動詞" || is_te(token))
            {
                break;
            }
            added.push(end(token));
        }
    }
    context.clone().with_ends(added)
}

/// Inflections of ADR 0011-0013 whose surface tail Sudachi splits into separate
/// grammatical tokens (書け|ば, 浴び|さす, 食べ|て|みる).
fn explains_tail(step: &DeinflectionStep) -> bool {
    use crate::Inflection::*;
    matches!(
        step.inflection,
        Appearance
            | Conditional
            | PastConditional
            | Representative
            | ContractedTeWa
            | Simultaneous
            | Excessive
            | ShortCausative
            | PoliteImperative
            | ClassicalNegative
            | NegativeVolitional
            | Nominalized
            | Seeming
            | Contemptuous
            | PoliteRequest
            | NegativeRequest
            | Attempt
            | DirectionalAway
            | DirectionalToward
            | Benefactive
            | Progressive
            | Completion
            | Preparation
            | KansaiNegative
    )
}

/// A grammatical token that can close an inflected word: auxiliary, conjunctive particle,
/// たり, non-independent verb or adjective, nominal suffix or the stem of そう.
fn tail_token(token: &AnalyzedToken) -> bool {
    match pos(token, 0) {
        "助動詞" => true,
        "助詞" => {
            pos(token, 1) == "接続助詞"
                || (pos(token, 1) == "副助詞" && matches!(token.surface.as_str(), "たり" | "だり"))
        }
        "動詞" | "形容詞" => pos(token, 1) == "非自立可能",
        "接尾辞" => matches!(pos(token, 1), "名詞的" | "形状詞的"),
        "形状詞" => pos(token, 1) == "助動詞語幹",
        _ => false,
    }
}

/// Accepts the end of a hit at the tapped token whose own deinflection explains the
/// grammatical tokens after it, so the proposal does not cut 書けば at 書け or 支えておいた at 支えて:
/// the chain て + a subsidiary verb (ている, ておく, てしまう, てみる) is one word with several steps.
fn extend_explained_tail<'t>(candidates: &[Candidate], context: &Context<'t>) -> Context<'t> {
    let mut added = Vec::new();
    if let (Some(start), Some(target)) = (context.start, context.target_index()) {
        for candidate in candidates.iter().filter(|candidate| {
            candidate.span.start == start && candidate.steps.iter().any(explains_tail)
        }) {
            let mut reached = end(&context.tokens[target]);
            for token in &context.tokens[target + 1..] {
                if begin(token) != reached || !tail_token(token) || reached >= candidate.span.end {
                    break;
                }
                reached = end(token);
            }
            if reached == candidate.span.end {
                added.push(reached);
            }
        }
    }
    context.clone().with_ends(added)
}

/// Boundary tier, lemma tier, then the original rank.
fn proposal(candidates: &[Candidate], context: &Context) -> Vec<usize> {
    let tiers: Vec<_> = candidates.iter().map(|c| features(c, context)).collect();
    let mut order: Vec<usize> = (0..candidates.len()).collect();
    order.sort_by_key(|&i| (Reverse(tiers[i].0), Reverse(tiers[i].1)));
    order
}

fn conflicting_shortening(candidates: &[Candidate], order: &[usize], context: &Context) -> bool {
    let Some(&first) = order.first() else {
        return false;
    };
    let (baseline, proposed) = (&candidates[0], &candidates[first]);
    let Some(last) = baseline.steps.last() else {
        return false;
    };
    if first == 0
        || context.start != Some(baseline.span.start)
        || baseline.span.start != proposed.span.start
        || !(baseline.span.start < proposed.span.end && proposed.span.end < baseline.span.end)
    {
        return false;
    }
    let expected = match last.required_class {
        InflectionClass::Godan
        | InflectionClass::Ichidan
        | InflectionClass::Suru
        | InflectionClass::Kuru => "動詞",
        InflectionClass::IAdjective => "形容詞",
    };
    // The guard distrusts the analyzer on open-class words (かさんできた: Sudachi reads かさん as an adverb). It does not
    // second-guess a particle or an auxiliary: a verb form that starts inside one (薙いでください inside the ない of
    // 食べないでください) is a homophone.
    context.target().is_some_and(|target| {
        pos(target, 0) != expected && !matches!(pos(target, 0), "助動詞" | "助詞")
    })
}

/// The proposal keeps at least the common stem of the inflected surface and its lemma.
fn reaches_stem(baseline: &Candidate, proposed: &Candidate) -> bool {
    let (Some(first), Some(last)) = (baseline.steps.first(), baseline.steps.last()) else {
        return false;
    };
    if !baseline.normalizations.is_empty() || first.from != baseline.surface {
        return false;
    }
    let common: usize = baseline
        .surface
        .chars()
        .zip(last.to.chars())
        .take_while(|(a, b)| a == b)
        .map(|(a, _)| a.len_utf8())
        .sum();
    common > 0 && proposed.span.end >= baseline.span.start + common
}

/// Context order with the particle repair; `true` when the POS guard vetoed it.
fn stem_guarded(text: &str, candidates: &[Candidate], context: &Context) -> (Vec<usize>, bool) {
    let repaired = repair_particle_boundary(text, context);
    let order = proposal(candidates, &repaired);
    if conflicting_shortening(candidates, &order, &repaired)
        && reaches_stem(&candidates[0], &candidates[order[0]])
    {
        return ((0..candidates.len()).collect(), true);
    }
    (order, false)
}

/// The analyzer confirms a normalized proposal at a repaired boundary with a literal lemma.
fn supported(text: &str, candidate: &Candidate, context: &Context) -> bool {
    if context.target().is_none_or(|target| target.oov) || candidate.normalizations.is_empty() {
        return false;
    }
    let Some(word) = candidate.normalization_target() else {
        return false;
    };
    if candidate
        .steps
        .first()
        .is_some_and(|step| step.from != word)
    {
        return false;
    }
    let repaired = repair_particle_boundary(text, context);
    features(candidate, &repaired).0
        && candidate
            .entries
            .iter()
            .any(|(term, _)| repaired.lemmas.contains(term))
}

fn confidence_guarded(
    text: &str,
    candidates: &[Candidate],
    context: &Context,
    fallbacks: &mut Vec<ContextFallback>,
) -> Vec<usize> {
    let (order, vetoed) = stem_guarded(text, candidates, context);
    if vetoed {
        fallbacks.push(ContextFallback::InflectionPosConflict);
    }
    let Some(&first) = order.first() else {
        return order;
    };
    let oov = context.target().is_some_and(|target| target.oov);
    let normalized_span_changed =
        !candidates[0].normalizations.is_empty() && candidates[first].span != candidates[0].span;
    if !oov && (!normalized_span_changed || supported(text, &candidates[first], context)) {
        return order;
    }
    if oov {
        fallbacks.push(ContextFallback::AnalyzerOov);
    }
    if normalized_span_changed {
        fallbacks.push(ContextFallback::UnsupportedNormalizedSpan);
    }
    (0..candidates.len()).collect()
}

fn particle_inside_literal_word(
    candidates: &[Candidate],
    order: &[usize],
    context: &Context,
) -> bool {
    let Some(&first) = order.first().filter(|&&first| first != 0) else {
        return false;
    };
    let (baseline, proposed) = (&candidates[0], &candidates[first]);
    baseline.literal()
        && baseline.span.start == proposed.span.start
        && proposed.span.end < baseline.span.end
        && context
            .target()
            .is_some_and(|target| matches!(pos(target, 0), "助詞" | "助動詞"))
}

/// Non-empty tokens exactly covering `span`, contiguous and free of grammatical tokens.
fn literal_token_group(context: &Context, span: &Range<usize>) -> bool {
    let group: Vec<_> = context
        .tokens
        .iter()
        .filter(|token| begin(token) < end(token) && span.contains(&begin(token)))
        .collect();
    let (Some(first), Some(last)) = (group.first(), group.last()) else {
        return false;
    };
    begin(first) == span.start
        && end(last) == span.end
        && group.windows(2).all(|pair| end(pair[0]) == begin(pair[1]))
        && group
            .iter()
            .all(|token| !matches!(pos(token, 0), "助詞" | "助動詞" | "補助記号" | "空白"))
}

fn whole_entry_protection(
    candidates: &[Candidate],
    order: &[usize],
    context: &Context,
) -> Vec<ContextFallback> {
    let mut reasons = Vec::new();
    let Some(&first) = order.first().filter(|&&first| first != 0) else {
        return reasons;
    };
    let (baseline, proposed) = (&candidates[0], &candidates[first]);
    let (span, inner) = (&baseline.span, &proposed.span);
    if !(span.start <= inner.start
        && inner.start < inner.end
        && inner.end <= span.end
        && span != inner)
    {
        return reasons;
    }
    let literal = baseline.literal();
    if literal
        && context
            .target()
            .is_some_and(|target| pos(target, 0) == "接尾辞")
        && context
            .start
            .is_some_and(|start| span.start < start && start == inner.start)
        && literal_token_group(context, span)
    {
        reasons.push(ContextFallback::SuffixInsideLiteralWord);
    }
    if literal && baseline.has_form_of && literal_token_group(context, span) {
        reasons.push(ContextFallback::LiteralFormOfFragment);
    }
    if inner.start == span.start
        && baseline
            .canonical_normalization()
            .is_some_and(|key| proposed.canonical_normalization() == Some(key))
        && baseline.article == proposed.article
    {
        reasons.push(ContextFallback::SameArticleNormalization);
    }
    reasons
}

/// An exact dictionary key spanning complete analyzer tokens, with a predicate at
/// the end, or an exact key that starts on a word with meaning of its own. The unchanged prefix and a lemma in the inflection chain must agree
/// with the analyzer; a longer substring alone is not evidence of an expression.
fn dictionary_expression(text: &str, candidate: &Candidate, tokens: &[AnalyzedToken]) -> bool {
    if !candidate.normalizations.is_empty() {
        return false;
    }
    let mut key = candidate.surface;
    for step in candidate.steps {
        if step.from != key {
            return false;
        }
        key = &step.to;
    }
    // A kana surface of a kanji headword (あまりにも for 余りにも) is an exact key too, but only the final clause below
    // may confirm it: the predicate rule compares the written form of the key.
    let written = key == candidate.term;
    // An inflected expression typed in kana whose headword is in kanji: the end of the chain is the headword's reading
    // (ことができます → ことができる for ことが出来る).
    let by_reading = !written
        && !candidate.steps.is_empty()
        && candidate
            .entries
            .first()
            .is_some_and(|&(_, reading)| hiragana(reading) == hiragana(key));
    if !written && !candidate.exact() && !by_reading {
        return false;
    }
    let group: Vec<_> = tokens
        .iter()
        .filter(|t| begin(t) < candidate.span.end && candidate.span.start < end(t))
        .collect();
    let (Some(first), Some(last)) = (group.first(), group.last()) else {
        return false;
    };
    if begin(first) != candidate.span.start
        || end(last) != candidate.span.end
        || group.iter().any(|t| t.oov || begin(t) == end(t))
        || group.windows(2).any(|pair| end(pair[0]) != begin(pair[1]))
    {
        return false;
    }
    // A phrase of three characters or more may start on a particle or an auxiliary (とはいえ, ざるを得ない, じゃないか): a
    // tap there asks for the grammar. Two characters (には, では) stay out, because a tap on the particle itself is the
    // usual request. ない at the start (ないと, ないといけない) works as an auxiliary.
    let first_pos = pos(first, 0);
    let long = candidate.surface.chars().count() >= 3;
    let grammatical = matches!(first_pos, "助詞" | "助動詞")
        || (first_pos == "形容詞" && matches!(first.lemma.as_str(), "ない" | "無い"));
    let formal_noun = first_pos == "名詞"
        && pos(first, 1) == "普通名詞"
        && pos(first, 2) == "一般"
        && group.len() >= 3;
    // A kana spelling of a kanji headword (との事, かも知れない, ことが出来る) counts when the headword keeps the kana of
    // the text, a phrase that starts on a particle keeps that particle in kana (賀する for がする starts on a kanji; but
    // 無くては… starts on the 無 that the analyzer writes for なく), and
    // the first token is a particle, an auxiliary or a formal noun of three tokens or more; ことに for 殊に has two, and
    // とき is 副詞可能, so 時には ("sometimes") never matches ときには after たとき.
    // The analyzer may write the first token in kanji (無い) or not; ない is 無 in 無くてはいけません either way.
    let initial = candidate.term.chars().next();
    let same_start = initial == key.chars().next()
        || [&first.lemma, &first.normalized]
            .into_iter()
            .any(|form| form.chars().next() == initial)
        || (initial == Some('無') && matches!(first.lemma.as_str(), "ない" | "無い"));
    let spelled_in_kana = long
        && kana_spelling_of(candidate.term, key)
        && ((grammatical && same_start) || formal_noun);
    let grammatical_start = long && grammatical && (written || spelled_in_kana);
    // An inflected expression: the tokens up to a predicate agree with the headword, and what follows the predicate
    // (て, います, なかった) is grammatical. The predicate is typed in its own form (ことになっています has なっ).
    let mut content = grammatical_start;
    let predicate_scan = if written || spelled_in_kana {
        group.len()
    } else {
        0
    };
    for (index, token) in group.iter().enumerate().take(predicate_scan) {
        if content && matches!(pos(token, 0), "動詞" | "形容詞") {
            let prefix = &text[candidate.span.start..begin(token)];
            let typed = format!("{prefix}{}", token.surface);
            let agrees = key.starts_with(&typed)
                || [&token.lemma, &token.normalized].into_iter().any(|lemma| {
                    let joined = format!("{prefix}{lemma}");
                    key == joined || candidate.steps.iter().any(|s| s.to == joined)
                });
            if (candidate.literal() || agrees) && group[index + 1..].iter().all(|t| tail_token(t)) {
                return true;
            }
        }
        match pos(token, 0) {
            "名詞" | "動詞" | "形容詞" | "副詞" | "形状詞" | "連体詞" | "代名詞" =>
            {
                content = true;
            }
            "助詞"
                if content
                    && (grammatical_start
                        || matches!(
                            pos(token, 1),
                            "格助詞" | "係助詞" | "副助詞" | "接続助詞"
                        )) => {}
            "助動詞" if grammatical_start => {}
            "接頭辞" | "接尾辞" => {}
            _ => break,
        }
    }
    // An exact key made of complete analyzer tokens needs no predicate: 一言二言 is `一言` + `二言`, 机上の空論 has の
    // inside. A tap on the first token asks for the headword.
    // A kana surface of a kanji headword is accepted for adverbs: あまりにも (余りにも), わずかに, はるかに are
    // the same word in kana, while ときには after たとき is plain grammar, not 時には.
    candidate.exact()
        && group.len() >= 2
        && if written {
            matches!(
                first_pos,
                "名詞" | "代名詞" | "副詞" | "形状詞" | "連体詞" | "接続詞" | "感動詞" | "接頭辞"
            ) || (long && grammatical)
        } else {
            matches!(first_pos, "副詞" | "形状詞") || spelled_in_kana
        }
}

/// A headword with kana (との事, かも知れない), not a plain noun such as 内海 for ないかい, whose kana appear in the
/// surface in the same order, so that 似つく is not taken for につけ.
fn kana_spelling_of(headword: &str, surface: &str) -> bool {
    let mut rest = surface.chars();
    let mut kana = headword
        .chars()
        .filter(|c| matches!(c, 'ぁ'..='ゖ'))
        .peekable();
    kana.peek().is_some() && kana.all(|c| rest.any(|s| s == c))
}

/// The first token requests the whole expression; a tap on a later token keeps
/// the analyzer's local word. Move only the confirmed span, retaining the order
/// within it and among all other hits, including unrelated longer candidates.
fn prefer_expression_at_start(
    text: &str,
    candidates: &[Candidate],
    context: &Context,
    order: &mut [usize],
) -> bool {
    let Some(&first) = order.first() else {
        return false;
    };
    let inner = &candidates[first].span;
    let expression = candidates.iter().position(|c| {
        context.start == Some(c.span.start)
            && c.span.start == inner.start
            && inner.end < c.span.end
            && dictionary_expression(text, c, context.tokens)
    });
    let Some(expression) = expression else {
        return false;
    };
    // The confirmed card leads the cards of its span, so an inflected homophone of the same span does not come first.
    let span = &candidates[expression].span;
    order.sort_by_key(|&i| {
        if i == expression {
            0
        } else if candidates[i].span == *span {
            1
        } else {
            2
        }
    });
    true
}

/// Reorders `hits` in place by analyzer context. `tokens` must analyze `text`.
pub(crate) fn rerank(
    text: &str,
    position: Utf8Offset,
    tokens: &[AnalyzedToken],
    hits: &mut Vec<JapaneseLookupHit>,
) -> Result<ContextRanking, Error> {
    for token in tokens {
        let range = token.span.range();
        if range.end > text.len()
            || !text.is_char_boundary(range.start)
            || !text.is_char_boundary(range.end)
        {
            return Err(Error::InvalidSpan {
                start: range.start,
                end: range.end,
            });
        }
    }
    let candidates: Vec<_> = hits
        .iter()
        .map(|found| Candidate::new(text, found))
        .collect();
    let context = extend_explained_tail(
        &candidates,
        &extend_negative(&Context::new(position, tokens)),
    );
    let mut fallbacks = Vec::new();
    let mut order = confidence_guarded(text, &candidates, &context, &mut fallbacks);
    if particle_inside_literal_word(&candidates, &order, &context) {
        fallbacks.push(ContextFallback::ParticleInsideLiteralWord);
        order = (0..candidates.len()).collect();
    }
    let protection = whole_entry_protection(&candidates, &order, &context);
    if !protection.is_empty() {
        fallbacks.extend(protection);
        order = (0..candidates.len()).collect();
    }
    if prefer_expression_at_start(text, &candidates, &context, &mut order) {
        fallbacks.push(ContextFallback::DictionaryExpressionAtStart);
    }
    let reordered = order.iter().enumerate().any(|(slot, &index)| slot != index);
    if reordered {
        let mut slots: Vec<_> = hits.drain(..).map(Some).collect();
        hits.extend(order.into_iter().filter_map(|index| slots[index].take()));
    }
    Ok(ContextRanking {
        reordered,
        fallbacks,
    })
}
