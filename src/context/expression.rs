//! A tap on the first token of a dictionary expression asks for the whole expression. Two recognizers confirm one: an
//! inflected expression that ends on a predicate, and an exact key made of whole analyzer tokens.

use std::ops::Range;

use crate::{Error, NormalizationRule, Utf8Offset};

use super::{
    AnalyzedToken, ContextAnalyzer, ContextPromotion,
    boundaries::Context,
    boundaries::tail_token,
    candidate::Candidate,
    hiragana,
    pos::{Particle, Word},
    validate_tokens,
};

/// Reanalyze a spelling for confirmation only. The original spans and the candidate pool stay unchanged.
fn analyze_spelling(
    text: &str,
    span: Range<usize>,
    spelling: &str,
    analyzer: &dyn ContextAnalyzer,
) -> Result<Vec<AnalyzedToken>, Error> {
    let normalized = format!("{}{spelling}{}", &text[..span.start], &text[span.end..]);
    let tokens = match analyzer.analyze(&normalized) {
        Ok(tokens) => tokens,
        Err(Error::ContextAnalysis(_)) => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    validate_tokens(&normalized, &tokens)?;
    Ok(tokens)
}

/// A noun before the split and a copula after it distinguish 素人みてーな顔 from 映画をみてーな.
/// Only reanalyze when the stem or the copula may have merged with a neighbor (夢み + てー, なこ + と).
pub(super) fn prefer_split_comparison(
    text: &str,
    candidates: &[Candidate],
    context: &Context,
    order: &mut [usize],
    analyzer: &dyn ContextAnalyzer,
) -> Result<bool, Error> {
    let Some(index) = context.target_index() else {
        return Ok(false);
    };
    let tokens = context.tokens;
    let start = if tokens[index].is_te() {
        index.saturating_sub(1)
    } else {
        index
    };
    let Some([stem, te, right]) = tokens.get(start..start + 3) else {
        return Ok(false);
    };
    let copula = |t: &AnalyzedToken| t.word() == Word::Auxiliary && t.lemma == "だ";
    if stem.word() != Word::Verb
        || !te.is_te()
        || stem.end() != te.begin()
        || te.end() != right.begin()
        || [stem, te, right].iter().any(|t| t.oov)
        || !(copula(right)
            || (right.surface.starts_with('な') && right.surface.len() > 'な'.len_utf8()))
    {
        return Ok(false);
    }
    let Some(slot) = order.iter().position(|&i| {
        let c = &candidates[i];
        c.span.end == te.end()
            && stem.span.range().contains(&c.span.start)
            && c.steps.is_empty()
            && crate::language::normalize::is_auxiliary_spelling(c.normalizations, c.term)
    }) else {
        return Ok(false);
    };
    let candidate = &candidates[order[slot]];
    let noun_before =
        |t: &AnalyzedToken| !t.oov && t.word() == Word::Noun && t.end() == candidate.span.start;
    if candidate.span.start == stem.begin() && copula(right) {
        if !start
            .checked_sub(1)
            .is_some_and(|i| noun_before(&tokens[i]))
        {
            return Ok(false);
        }
    } else {
        let repaired = analyze_spelling(text, candidate.span.clone(), candidate.term, analyzer)?;
        let end = candidate.span.start + candidate.term.len();
        if !repaired.windows(3).any(|group| {
            let (left, aux, after) = (&group[0], &group[1], &group[2]);
            noun_before(left)
                && !aux.oov
                && aux.is_auxiliary_stem()
                && aux.span.range() == (candidate.span.start..end)
                && aux.surface == candidate.term
                && !after.oov
                && after.begin() == end
                && copula(after)
        }) {
            return Ok(false);
        }
    }
    order[..=slot].rotate_right(1);
    Ok(true)
}

/// If a literal interjection crosses the tap from the left (はは in 新幹線ははやーい), offer the literal
/// adjective at the tap second. Retokenizing its ordinary spelling can confirm the alternative particle
/// boundary, but the original interjection can also be valid in unpunctuated dialogue.
pub(super) fn prefer_tapped_adjective(
    text: &str,
    position: Utf8Offset,
    candidates: &[Candidate<'_>],
    context: &Context<'_>,
    order: &mut [usize],
    analyzer: &dyn ContextAnalyzer,
) -> Result<(), Error> {
    let tap = position.get();
    let (Some(&first @ 1..), Some(token)) = (order.first(), context.target()) else {
        return Ok(());
    };
    let (baseline, proposed) = (&candidates[0], &candidates[first]);
    if token.oov
        || token.word() != Word::Interjection
        || !proposed.literal()
        || proposed.span != token.span.range()
        || !baseline.literal()
        || !baseline.has_form_of
        || baseline.term == proposed.term
        || baseline.span.start != tap
        || !(proposed.span.start < tap
            && tap < proposed.span.end
            && proposed.span.end < baseline.span.end)
    {
        return Ok(());
    }
    let Some(slot @ 2..) = order.iter().position(|&index| index == 0) else {
        return Ok(());
    };
    let Some(spelling) = candidates.iter().find_map(|candidate| {
        if candidate.span != baseline.span
            || candidate
                .normalizations
                .iter()
                .any(|step| step.rule != NormalizationRule::ProlongedSound)
        {
            return None;
        }
        let spelling = candidate.canonical_normalization()?;
        baseline.entries[1..]
            .contains(&(candidate.term, spelling))
            .then_some(spelling)
    }) else {
        return Ok(());
    };

    let tokens = analyze_spelling(text, baseline.span.clone(), spelling, analyzer)?;
    let particle_start = proposed.span.start;
    let adjective_end = tap + spelling.len();
    let confirmed = tokens.windows(2).any(|pair| {
        let (particle, adjective) = (&pair[0], &pair[1]);
        !particle.oov
            && particle.word() == Word::Particle
            && particle.span.range() == (particle_start..tap)
            && particle.surface == text[particle_start..tap]
            && !adjective.oov
            && adjective.word() == Word::Adjective
            && adjective.span.range() == (tap..adjective_end)
            && adjective.surface == spelling
    });
    if confirmed {
        order[1..=slot].rotate_right(1);
    }
    Ok(())
}

/// Two-character expressions starting on a particle or auxiliary that UniDic reads as one long unit, so tapping
/// their first token targets the full expression.
///
/// Derived from UD Japanese GSD training pairs with at least 10 adjacent occurrences next to a dictionary headword
/// where at least half form a single long unit (`docs/evaluation/horizon-3/particle-pair-v1/protocol.json`), plus the
/// colloquial `んだ`/`んで` counterparts of `のだ`/`ので` (100% joined in GSD train, below the news-corpus count cutoff).
/// `には` and `では` appear mostly split there. A separate check in `prefer_particle_pair` handles case-particle `で`.
const PARTICLE_PAIRS: [&str; 6] = ["かも", "だが", "のだ", "ので", "んだ", "んで"];

/// An exact dictionary key spanning complete analyzer tokens. The unchanged prefix and a lemma in the inflection chain
/// must agree with the analyzer; a longer substring alone is not evidence of an expression.
struct Expression<'a> {
    candidate: &'a Candidate<'a>,
    /// The surface after the inflection chain.
    key: &'a str,
    /// The key is the headword as written.
    written: bool,
    /// The analyzer tokens of the span, contiguous, non-empty and in vocabulary.
    group: Vec<&'a AnalyzedToken>,
    first: &'a AnalyzedToken,
    long: bool,
    /// The first token is a particle, an auxiliary or the negative ない.
    grammatical: bool,
    /// No non-empty word token precedes the expression (start of text, or after punctuation/whitespace).
    clause_start: bool,
    spelled_in_kana: bool,
    grammatical_start: bool,
}

impl<'a> Expression<'a> {
    fn new(
        candidate: &'a Candidate<'a>,
        tokens: &'a [AnalyzedToken],
        particle_pairs: bool,
        kana_expressions: bool,
        loose: bool,
    ) -> Option<Self> {
        if !candidate.normalizations.is_empty() {
            return None;
        }
        let mut key = candidate.surface;
        for step in candidate.steps {
            if step.from != key {
                return None;
            }
            key = &step.to;
        }
        // A kana surface of a kanji headword (あまりにも for 余りにも) is an exact key too, but only the whole-token
        // recognizer may confirm it: the predicate rule compares the written form of the key.
        let written = key == candidate.term;
        // An inflected expression typed in kana whose headword is in kanji: the end of the chain is the headword's
        // reading (ことができます → ことができる for ことが出来る).
        let by_reading = !written
            && !candidate.steps.is_empty()
            && candidate
                .entries
                .first()
                .is_some_and(|&(_, reading)| hiragana(reading) == hiragana(key));
        if !written && !candidate.exact() && !by_reading {
            return None;
        }
        let group: Vec<_> = tokens
            .iter()
            .filter(|t| t.begin() < candidate.span.end && candidate.span.start < t.end())
            .collect();
        let (&first, &last) = (group.first()?, group.last()?);
        if first.begin() != candidate.span.start
            || last.end() != candidate.span.end
            || group
                .iter()
                .any(|t| (t.oov && !t.is_numeral()) || t.begin() == t.end())
            || group
                .windows(2)
                .any(|pair| pair[0].end() != pair[1].begin())
        {
            return None;
        }
        // A phrase of three characters or more may start on a particle or an auxiliary (とはいえ, ざるを得ない,
        // じゃないか): a tap there asks for the grammar. Two characters (には, では) are not promoted, because a tap on
        // the particle itself is the usual request. ない at the start (ないと, ないといけない) works as an auxiliary.
        // Colloquial んだ/んで only match the nominalizer particle ん (の), not the negative auxiliary ん (ぬ/ず) in 行かんで.
        let particle_pair = particle_pairs
            && PARTICLE_PAIRS.contains(&candidate.surface)
            && !(matches!(candidate.surface, "んだ" | "んで") && first.word() != Word::Particle);
        let long = candidate.surface.chars().count() >= 3 || particle_pair;
        let grammatical = first.is_grammatical() || first.is_negative_adjective();
        let clause_start = clause_start(tokens, first);
        let formal_noun = first.is_general_common_noun() && group.len() >= 3;
        // A kana spelling of a kanji headword (との事, かも知れない, ことが出来る) counts when the headword keeps the kana
        // of the text, a phrase that starts on a particle keeps that particle in kana (賀する for がする starts on a
        // kanji; but 無くては… starts on the 無 that the analyzer writes for なく), and the first token is a particle,
        // an auxiliary or a formal noun of three tokens or more; ことに for 殊に has two, and とき is 副詞可能, so 時には
        // ("sometimes") never matches ときには after たとき.
        // The analyzer may write the first token in kanji (無い) or not; ない is 無 in 無くてはいけません either way.
        let initial = candidate.term.chars().next();
        let same_start = initial == key.chars().next()
            || [&first.lemma, &first.normalized]
                .into_iter()
                .any(|form| form.chars().next() == initial)
            || (initial == Some('無') && first.has_negative_lemma());
        let normalized_agrees = first.normalized == first.lemma || same_start;
        let verb_phrase = first.word() == Word::Verb && group.len() >= 3;
        let kana_compound = normalized_agrees
            && (matches!(first.word(), Word::Conjunction | Word::Prefix)
                || (matches!(first.word(), Word::Noun | Word::Pronoun | Word::Verb)
                    && group.get(1).is_some_and(|t| t.word() == Word::Suffix))
                || (clause_start
                    && first.word() == Word::Noun
                    && group.len() >= 2
                    && group[1..].iter().all(|t| t.is_grammatical())));
        // A kana adverb/adjectival noun matches a kanji headword (余りにも, 良くする), not an unrelated homophone
        // whose kanji contradicts the analyzer's normalized form (浴する for よく/良く + する).
        let kana_adverb =
            matches!(first.word(), Word::Adverb | Word::AdjectivalNoun) && normalized_agrees;
        // A kana phrase whose tokens spell the headword piece by piece, by surface or by the analyzer's normalized
        // form: いつ→何時 + も, その + まま→儘, なん→何 + で + も + ない. A case particle right after a noun keeps the noun
        // reading when it is the whole tail (なに+を, ところ+が, ため+に), when the noun is one a clause modifies
        // (…たとき+に+は is "when", not 時には "sometimes"), or when a formal noun is followed by a predicate
        // (欲しいもの+が+あれば). A content noun before a case particle and a predicate is an idiom (れんらく+を+とる for
        // 連絡を取る, じかん+を+かせぐ for 時間を稼ぐ).
        // A kana noun + に/で is an adverb of its own (しだいに for 次第に, あとで, ひとりで), optionally with も
        // (いまにも, いまでも). A formal noun keeps the noun reading (ため+に), and so does a 副詞可能 noun after a word
        // that modifies it: なか+に in 箱のなかに is "inside", とき+に after たとき is "when", neither 中に nor 時に.
        // So 途端に after 見た stays 途端: UniDic gives とたん the same 副詞可能 as とき.
        let previous = tokens
            .iter()
            .rev()
            .find(|t| t.end() <= first.begin() && t.begin() < t.end());
        let modified = previous.is_some_and(|prev| {
            prev.is_predicate()
                || prev.word() == Word::Adnominal
                || (prev.word() == Word::Particle && prev.surface == "の")
        });
        // In 受けなく + なる + ように + なる the first verb completes the preceding predicate. Check this
        // before both the exact-key and inflected-expression paths. Standalone なるようになる remains an idiom.
        if first.is_naru()
            && previous.is_some_and(|p| p.end() == first.begin() && p.is_predicate())
            && group.get(1).is_some_and(|t| t.is_auxiliary_stem())
            && group.get(2).is_some_and(|t| t.is_adverbial_copula())
            && group.get(3).is_some_and(|t| t.is_naru())
        {
            return None;
        }
        // After a suffix the noun continues a compound: ここ+ら+へん+に is ここら辺に, not 変に.
        let after_suffix = previous.is_some_and(|prev| prev.word() == Word::Suffix);
        let noun_particle_adverb = loose
            && first.word() == Word::Noun
            && (group.len() == 2
                || (group.len() == 3 && group[2].particle() == Some(Particle::Binding)))
            && group[1].particle() == Some(Particle::Case)
            && matches!(group[1].surface.as_str(), "に" | "で")
            && !first.is_formal_noun()
            && !after_suffix
            && !(first.is_adverbial_noun() && modified);
        let token_spelled = kana_expressions
            && group.len() >= 2
            && matches!(
                first.word(),
                Word::Noun
                    | Word::Pronoun
                    | Word::Adnominal
                    | Word::Adverb
                    | Word::AdjectivalNoun
                    | Word::Interjection
            )
            && (noun_particle_adverb
                || !(group[1].particle() == Some(Particle::Case)
                    && (group.len() == 2
                        || (first.is_adverbial_noun() && modified)
                        || (first.is_formal_noun()
                            && matches!(group[2].word(), Word::Verb | Word::Adjective)))))
            && spells_headword(candidate.term, &group, loose);
        let spelled_in_kana = long
            && kana_spelling_of(candidate.term, key)
            && ((grammatical && same_start)
                || formal_noun
                || verb_phrase
                || kana_compound
                || kana_adverb
                || token_spelled);
        let grammatical_start = long && grammatical && (written || spelled_in_kana);
        Some(Self {
            candidate,
            key,
            written,
            group,
            first,
            long,
            grammatical,
            clause_start,
            spelled_in_kana,
            grammatical_start,
        })
    }

    /// An inflected expression: the tokens up to a predicate agree with the headword, and what follows the predicate
    /// (て, います, なかった) is grammatical. The predicate is typed in its own form (ことになっています has なっ).
    fn ends_on_predicate(&self, text: &str) -> bool {
        let candidate = self.candidate;
        let mut content = self.grammatical_start;
        let scan = if self.written || self.spelled_in_kana {
            self.group.len()
        } else {
            0
        };
        for (index, token) in self.group.iter().enumerate().take(scan) {
            if content
                && (matches!(token.word(), Word::Verb | Word::Adjective)
                    || token.is_adjectival_suffix())
            {
                let prefix = &text[candidate.span.start..token.begin()];
                let typed = format!("{prefix}{}", token.surface);
                let agrees = self.key.starts_with(&typed)
                    || [&token.lemma, &token.normalized].into_iter().any(|lemma| {
                        let joined = format!("{prefix}{lemma}");
                        self.key == joined || candidate.steps.iter().any(|s| s.to == joined)
                    });
                if (candidate.literal() || agrees)
                    && self.group[index + 1..].iter().all(|t| tail_token(t))
                {
                    return true;
                }
            }
            match token.word() {
                _ if token.is_content_word() => content = true,
                Word::Particle
                    if content && (self.grammatical_start || token.particle().is_some()) => {}
                Word::Auxiliary if self.grammatical_start => {}
                // 明らか+に+した, 馬鹿+に+された: UniDic reads this に as the copula, where a noun would take the
                // particle. After the stem よう the copula is the grammar ようになる, so it joins only an expression
                // that starts on the stem (様になる), not one that merely spells it (なる+よう+に+なる is not
                // なるようになる).
                Word::Auxiliary
                    if content
                        && token.is_adverbial_copula()
                        && index > 0
                        && (self.group[index - 1].word() == Word::AdjectivalNoun
                            || self.group[index - 1].is_adjectival_common_noun())
                        && (index == 1 || !self.group[index - 1].is_auxiliary_stem()) => {}
                Word::Prefix | Word::Suffix => {}
                _ => break,
            }
        }
        false
    }

    /// Exact predicate-initial expressions without a second predicate: verb phrases of 3+ tokens (言うなれば,
    /// あるがまま), a clause-initial verb + grammatical tail (すると at sentence start, leaving 勉強すると as する),
    /// a lexicalized verb + noun/suffix (見る目, 見やすい) or adjective + noun idiom (いい気味, 早い話が, 青い鳥),
    /// or an adjective + grammatical tail of 3+ chars (少なくとも).
    /// When the top card already deinflects the exact same span (`same_span`), a verb followed solely by
    /// auxiliaries/particles (表立って, 食べられる, 忘れられない) is an inflected entry of that verb, not a
    /// multi-word expression to promote over its lemma.
    fn predicate_whole_tokens(&self, same_span: bool) -> bool {
        match self.first.word() {
            Word::Verb => {
                if matches!(self.group[1].word(), Word::Noun | Word::Suffix) {
                    return true;
                }
                let pure_inflection = self.group[1..]
                    .iter()
                    .all(|t| matches!(t.word(), Word::Auxiliary | Word::Particle));
                if same_span && pure_inflection {
                    return false;
                }
                self.group.len() >= 3
                    || (self.clause_start
                        && self.group[1..]
                            .iter()
                            .all(|t| tail_token(t) || t.is_grammatical()))
            }
            Word::Adjective => {
                self.group[1].word() == Word::Noun
                    || (self.long && self.group[1..].iter().all(|t| t.is_grammatical()))
            }
            _ => false,
        }
    }

    /// An exact key made of complete analyzer tokens needs no predicate: 一言二言 is `一言` + `二言`, 机上の空論 has
    /// の inside. A tap on the first token asks for the headword.
    /// A kana surface of a kanji headword is accepted for adverbs: あまりにも (余りにも), わずかに, はるかに are the
    /// same word in kana, while ときには after たとき is plain grammar, not 時には.
    fn whole_tokens(&self, same_span: bool) -> bool {
        self.candidate.exact()
            && self.group.len() >= 2
            && if self.written {
                matches!(
                    self.first.word(),
                    Word::Noun
                        | Word::Pronoun
                        | Word::Adverb
                        | Word::AdjectivalNoun
                        | Word::Adnominal
                        | Word::Conjunction
                        | Word::Interjection
                        | Word::Prefix
                ) || (self.long && self.grammatical)
                    || self.predicate_whole_tokens(same_span)
            } else {
                self.spelled_in_kana
            }
    }
}

/// No non-empty word token precedes `first`: the start of text, or after punctuation or whitespace.
fn clause_start(tokens: &[AnalyzedToken], first: &AnalyzedToken) -> bool {
    let mut before = tokens
        .iter()
        .rev()
        .filter(|t| t.end() <= first.begin() && t.begin() < t.end());
    match before.next() {
        None => true,
        Some(prev) if prev.is_closing_bracket() => {
            // `「行く。」すると` starts a new sentence; `「結婚」すると` and `「封じ込める」ため` do not.
            before.next().is_none_or(AnalyzedToken::is_clause_separator)
        }
        Some(prev) => prev.is_clause_separator(),
    }
}

fn dictionary_expression(
    text: &str,
    candidate: &Candidate,
    tokens: &[AnalyzedToken],
    particle_pairs: bool,
    kana_expressions: bool,
    loose: bool,
    same_span: bool,
) -> bool {
    Expression::new(candidate, tokens, particle_pairs, kana_expressions, loose).is_some_and(
        |expression| expression.ends_on_predicate(text) || expression.whole_tokens(same_span),
    )
}

/// Adverbial particles that dictionaries also write in kanji (それ程, 此処迄, どれ位, 此れ丈), while UniDic keeps them in
/// kana as both the lemma and the normalized form.
const PARTICLE_KANJI: [(&str, &str); 5] = [
    ("ほど", "程"),
    ("まで", "迄"),
    ("くらい", "位"),
    ("ぐらい", "位"),
    ("だけ", "丈"),
];

/// Each token, in order, starts the rest of the headword with its surface, normalized form or lemma; an inflected token
/// may use its normalized stem with the typed ending (なく for 無く). With `loose`, an adverbial particle may also use its
/// kanji (ほど for 程) and a kana content word the kanji it leaves out (かえる for 返る).
fn spells_headword(headword: &str, group: &[&AnalyzedToken], loose: bool) -> bool {
    let Some((token, tail)) = group.split_first() else {
        return headword.is_empty();
    };
    token_rests(headword, token, loose)
        .into_iter()
        .any(|rest| spells_headword(rest, tail, loose))
}

/// What may remain of the headword after one token spells its start, the longest spelling first. A kana content word
/// gives several: いま in いままでにない takes 今, and the ま it ends with may belong to it or to the まで after it.
fn token_rests<'h>(rest: &'h str, token: &AnalyzedToken, loose: bool) -> Vec<&'h str> {
    let mut forms = vec![
        token.surface.clone(),
        token.normalized.clone(),
        token.lemma.clone(),
    ];
    if loose
        && token.particle() == Some(Particle::Adverbial)
        && let Some(&(_, kanji)) = PARTICLE_KANJI
            .iter()
            .find(|(kana, _)| *kana == token.surface)
    {
        forms.push(kanji.to_owned());
    }
    // UniDic normalizes the polite prefix to 御 inside a noun (おかげ is 御陰); dictionaries write お陰.
    if loose
        && let Some(rest_of_noun) = token.normalized.strip_prefix('御')
        && let Some(prefix) = token.surface.chars().next()
        && matches!(prefix, 'お' | 'ご')
    {
        forms.push(format!("{prefix}{rest_of_noun}"));
    }
    let mut stem = token.normalized.chars();
    if let (Some(_), Some(end)) = (stem.next_back(), token.surface.chars().last()) {
        forms.push(format!("{}{end}", stem.as_str()));
    }
    forms.sort_by_key(|form| std::cmp::Reverse(form.len()));
    if let Some(form) = forms
        .iter()
        .find(|form| !form.is_empty() && rest.starts_with(form.as_str()))
    {
        return vec![&rest[form.len()..]];
    }
    // Interrogative and demonstrative pronouns have ateji spellings that SudachiDict small leaves in kana: いつ
    // for 何時, どこ for 何処, いずれ for 何れ. Their run of kanji stands for the token. A noun, verb or adjective
    // that the analyzer leaves in kana because its kanji are ambiguous (かえる for 帰る/返る, いま) takes the run
    // too, with the kana after it that end the token (かえる for 返る); the exact key already matched the
    // headword's reading.
    let ateji = matches!(token.word(), Word::Pronoun | Word::Adnominal)
        && super::is_kana(&token.normalized);
    let kana_content = loose
            && (matches!(token.word(), Word::Noun | Word::Verb | Word::Adjective)
                || token.is_auxiliary_stem())
            // ばか+に and ばか+な are the copula after an adjectival noun: 馬鹿に ("terribly") and そんな馬鹿な
            // ("absurd!") are other words.
            && !token.is_adjectival_common_noun()
            && super::is_kana(&token.surface)
            && super::is_kana(&token.normalized);
    let kanji = rest
        .find(crate::language::kana::is_kana)
        .unwrap_or(rest.len());
    if !(ateji || kana_content) || kanji == 0 {
        return Vec::new();
    }
    let rest = &rest[kanji..];
    if !kana_content {
        return vec![rest];
    }
    let tail = rest
        .find(|c: char| !crate::language::kana::is_kana(c))
        .unwrap_or(rest.len());
    let mut rests: Vec<&str> = (1..=tail)
        .rev()
        .filter(|&end| rest.is_char_boundary(end))
        .filter(|&end| token.surface.ends_with(&rest[..end]) && token.surface.len() > end)
        .map(|end| &rest[end..])
        .collect();
    rests.push(rest);
    rests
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
/// An expression of the first card's own span comes before it too when it needs fewer
/// deinflection steps, because the dictionary spells out part of the first card's chain:
/// 出て来る (Past, Progressive) before 出る (Past, Progressive, DirectionalToward) for 出て来ていた.
pub(super) fn prefer_expression_at_start(
    text: &str,
    candidates: &[Candidate],
    context: &Context,
    order: &mut [usize],
    particle_pairs: bool,
    kana_expressions: bool,
) -> bool {
    let Some(&first) = order.first() else {
        return false;
    };
    let inner = &candidates[first].span;
    let confirms = |index: usize, loose: bool| {
        let c = &candidates[index];
        let same_span = inner.end == c.span.end;
        index != first
            && context.start == Some(c.span.start)
            && c.span.start == inner.start
            && (inner.end < c.span.end
                || (same_span && c.steps.len() < candidates[first].steps.len()))
            && dictionary_expression(
                text,
                c,
                context.tokens,
                particle_pairs,
                kana_expressions,
                loose,
                same_span,
            )
    };
    // The loose spelling picks the expression (どの位 for どのくらい, 我に返る for われにかえる). A headword of the same
    // span that the tokens spell as they are (其れだけ, こと無く) is closer to the text than one that needs kanji the
    // analyzer did not give (其れ丈, 事なく), so it comes first when there is one.
    let expression = (0..candidates.len())
        .find(|&index| confirms(index, kana_expressions))
        .map(|found| {
            (0..candidates.len())
                .find(|&index| {
                    candidates[index].span == candidates[found].span && confirms(index, false)
                })
                .unwrap_or(found)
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

/// Order literal hits on the first of two adjacent grammatical tokens. Keep longer hits in front and skip clause
/// starts, where Sudachi also splits the conjunction では. A confirmed final-particle construction leads its tap.
pub(super) fn prefer_particle_pair(
    candidates: &[Candidate],
    context: &Context,
    order: &mut [usize],
    policies: &crate::ContextPolicies,
) -> Option<ContextPromotion> {
    if !(policies.particle_pairs || policies.final_particle_pairs || policies.split_pairs) {
        return None;
    }
    let index = context.target_index()?;
    let token = context.target()?;
    let next = context.tokens.get(index + 1)?;
    let &first = order.first()?;
    let pair = token.begin()..next.end();
    let lead = &candidates[first].span;
    if !token.is_grammatical()
        || !next.is_grammatical()
        || next.begin() != token.end()
        || next.begin() == next.end()
        || lead.start != pair.start
        || lead.end > pair.end
        || clause_start(context.tokens, token)
    {
        return None;
    }
    let literal = |span: Range<usize>| {
        order
            .iter()
            .copied()
            .find(|&i| candidates[i].span == span && candidates[i].literal())
    };
    let joined = literal(pair)?;
    let word = literal(token.begin()..token.end());
    let surface = candidates[joined].surface;
    let (lead, second, promotion) = if policies.final_particle_pairs
        && matches!(surface, "かな" | "よね" | "かよ" | "かね")
        && [token, next]
            .into_iter()
            .all(|t| !t.oov && t.is_final_particle())
    {
        (joined, word, ContextPromotion::DictionaryExpressionAtStart)
    } else if (policies.particle_pairs
        && surface == "では"
        && joined == first
        && is_case_particle_de(context.tokens, index))
        || (policies.split_pairs && !PARTICLE_PAIRS.contains(&surface))
    {
        (
            word?,
            Some(joined),
            ContextPromotion::ParticleBeforeSplitPair,
        )
    } else {
        return None;
    };
    if first == lead && second.is_none_or(|index| order.get(1) == Some(&index)) {
        return None;
    }
    order.sort_by_key(|&i| {
        if i == lead {
            0
        } else if Some(i) == second {
            1
        } else {
            2
        }
    });
    Some(promotion)
}

fn is_case_particle_de(tokens: &[AnalyzedToken], index: usize) -> bool {
    let Some(previous) = index.checked_sub(1).and_then(|i| tokens.get(i)) else {
        return false;
    };
    let de = &tokens[index];
    let wa = &tokens[index + 1];
    if previous.end() != de.begin()
        || !matches!(previous.word(), Word::Noun | Word::Pronoun | Word::Suffix)
        || previous.surface == "それ"
        || de.particle() != Some(Particle::Case)
        || wa.particle() != Some(Particle::Binding)
        || de.oov
        || wa.oov
    {
        return false;
    }
    // Sudachi also tags the copula as a case particle in forms such as 学生ではありません.
    tokens[index + 2..]
        .iter()
        .find(|token| token.has_word() && token.begin() != token.end())
        .is_some_and(|token| !token.has_negative_lemma() && !token.is_aru())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{EntryId, EntryRef, SnapshotId, Utf8Span};
    use std::str::FromStr;

    #[test]
    fn a_noun_of_one_token_is_no_expression() {
        // お呼ばれ: the tap on 呼 has 呼ばれる over the single noun token 呼ばれ, and the rule for a noun with に or で
        // must not read a second token that the group does not have.
        let text = "呼ばれ";
        let pos = ["名詞", "普通名詞", "一般", "*", "*", "*"]
            .map(String::from)
            .to_vec();
        let tokens =
            [AnalyzedToken::new(text, Utf8Span::new(text, 0..text.len()).unwrap()).with_pos(pos)];
        let article = EntryRef {
            snapshot: SnapshotId::from_str("00000000-0000-0000-0000-000000000000").unwrap(),
            entry: EntryId(1),
        };
        let candidate = Candidate {
            span: 0..text.len(),
            surface: text,
            term: text,
            entries: vec![(text, "よばれ")],
            has_form_of: false,
            article: &article,
            steps: &[],
            normalizations: &[],
        };
        assert!(!dictionary_expression(
            text, &candidate, &tokens, true, true, true, false
        ));
    }
}
