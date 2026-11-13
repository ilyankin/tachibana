//! Bounded character-level normalizations that preserve original source spans.

use crate::{Utf8Span, language::kanji_variants::KANJI_VARIANTS};
use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[non_exhaustive]
pub struct NormalizationOptions {
    pub halfwidth_katakana: bool,
    pub combining_voicing: bool,
    pub katakana_to_hiragana: bool,
    /// Search kana-only input against dictionaries whose readings use katakana.
    #[serde(default)]
    pub hiragana_to_katakana: bool,
    pub iteration_marks: bool,
    pub prolonged_sound: bool,
    /// Keep katakana after hiragana in the same span (急いで|タクシー) out of katakana → hiragana.
    #[serde(default)]
    pub kana_script_boundary: bool,
    /// Collapse repeated っ/ッ/ー and read 〜/～/~ after kana as ー (すっっごーーい).
    #[serde(default)]
    pub emphatic_sequences: bool,
    /// NFKC outside half-width katakana and voicing marks: full-width Latin and digits,
    /// compatibility ideographs, Kangxi radicals, squared words (㍿).
    #[serde(default)]
    pub nfkc: bool,
    /// Replace 異体字 by their standard 親字 (萬 → 万, 國 → 国).
    #[serde(default)]
    pub kanji_variants: bool,
    /// Ignore glyph variation selectors U+FE00–FE0F and U+E0100–E01EF when matching dictionary spellings.
    #[serde(default)]
    pub variation_selectors: bool,
}

impl NormalizationOptions {
    /// The profile of the saved context-retrieval-v3 pools, before the orthographic
    /// additions of ADR 0014: no script boundary, emphatic, NFKC, kanji-variant or variation-selector steps.
    pub fn context_retrieval_v3() -> Self {
        Self {
            kana_script_boundary: false,
            emphatic_sequences: false,
            nfkc: false,
            kanji_variants: false,
            variation_selectors: false,
            ..Self::default()
        }
    }
}

impl Default for NormalizationOptions {
    fn default() -> Self {
        Self {
            halfwidth_katakana: true,
            combining_voicing: true,
            katakana_to_hiragana: true,
            hiragana_to_katakana: true,
            iteration_marks: true,
            prolonged_sound: true,
            kana_script_boundary: true,
            emphatic_sequences: true,
            nfkc: true,
            kanji_variants: true,
            variation_selectors: true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[non_exhaustive]
pub enum NormalizationRule {
    #[serde(rename = "HalfwidthKatakana")]
    HalfwidthKatakana,
    #[serde(rename = "CombiningVoicing")]
    CombiningVoicing,
    #[serde(rename = "KatakanaToHiragana")]
    KatakanaToHiragana,
    #[serde(rename = "HiraganaToKatakana")]
    HiraganaToKatakana,
    #[serde(rename = "IterationMarks")]
    IterationMarks,
    #[serde(rename = "ProlongedSound")]
    ProlongedSound,
    #[serde(rename = "EmphaticSequence")]
    EmphaticSequence,
    #[serde(rename = "Nfkc")]
    Nfkc,
    #[serde(rename = "KanjiVariant")]
    KanjiVariant,
    /// Ignore the glyph variation of a source character while retaining its full source span.
    #[serde(rename = "VariationSelector")]
    VariationSelector,
    /// 連濁: a voiced first kana of a compound's later element read back as unvoiced (ガニ → カニ).
    #[serde(rename = "Rendaku")]
    Rendaku,
}

impl NormalizationRule {
    /// Stable identifier shared by serialized results and foreign-language adapters.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::HalfwidthKatakana => "HalfwidthKatakana",
            Self::CombiningVoicing => "CombiningVoicing",
            Self::KatakanaToHiragana => "KatakanaToHiragana",
            Self::HiraganaToKatakana => "HiraganaToKatakana",
            Self::IterationMarks => "IterationMarks",
            Self::ProlongedSound => "ProlongedSound",
            Self::EmphaticSequence => "EmphaticSequence",
            Self::Nfkc => "Nfkc",
            Self::KanjiVariant => "KanjiVariant",
            Self::VariationSelector => "VariationSelector",
            Self::Rendaku => "Rendaku",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
pub struct NormalizationStep {
    pub from: String,
    pub to: String,
    pub rule: NormalizationRule,
}

pub(crate) struct NormalizedVariant {
    pub word: String,
    pub steps: Vec<NormalizationStep>,
}

/// Rejects spans that start on an attached mark or split a base character from its following mark in `text`.
pub(crate) fn has_valid_cluster_boundaries(text: &str, span: Utf8Span) -> bool {
    let slice = &text[span.range()];
    if slice.chars().next().is_some_and(is_attached_mark) {
        return false;
    }
    !text[span.end().get()..]
        .chars()
        .next()
        .is_some_and(is_attached_mark)
}

fn is_attached_mark(ch: char) -> bool {
    is_variation_selector(ch)
        || matches!(
            ch,
            '\u{0300}'..='\u{036f}' | '\u{3099}'..='\u{309a}' | '\u{ff9e}'..='\u{ff9f}'
        )
}

pub(crate) fn is_variation_selector(ch: char) -> bool {
    matches!(ch, '\u{fe00}'..='\u{fe0f}' | '\u{e0100}'..='\u{e01ef}')
}

/// 連濁 read back: the unvoiced spelling of `span` when it is the later element of a compound.
///
/// The span must have two or more kana, start with a voiced kana, and follow a kanji or katakana in `text`.
/// A hiragana before it is usually a particle (の before ガニ), and one voiced kana is usually a particle too
/// (本が), so neither is voiced back. The unvoiced word is also expanded with the other enabled
/// normalizations, so ガニ reaches かに through カニ.
pub(crate) fn rendaku_variants(
    text: &str,
    span: Utf8Span,
    options: Option<&NormalizationOptions>,
    weighted: bool,
) -> Vec<NormalizedVariant> {
    let source = &text[span.range()];
    let mut chars = source.chars();
    let Some(unvoiced) = chars.next().and_then(unvoice) else {
        return Vec::new();
    };
    if chars.clone().count() == 0 || !source.chars().all(is_kana) {
        return Vec::new();
    }
    if !text[..span.start().get()]
        .chars()
        .next_back()
        .is_some_and(|before| is_kanji(before) || is_katakana(before) || before == 'ー')
    {
        return Vec::new();
    }
    let word: String = std::iter::once(unvoiced).chain(chars).collect();
    let step = NormalizationStep {
        from: source.to_owned(),
        to: word.clone(),
        rule: NormalizationRule::Rendaku,
    };
    let mut variants = vec![NormalizedVariant {
        word: word.clone(),
        steps: vec![step.clone()],
    }];
    if let Some(options) = options {
        for variant in expand(&word, options, weighted) {
            let mut steps = vec![step.clone()];
            steps.extend(variant.steps);
            variants.push(NormalizedVariant {
                word: variant.word,
                steps,
            });
        }
    }
    variants
}

fn unvoice(ch: char) -> Option<char> {
    const VOICED: &str = "がぎぐげござじずぜぞだぢづでどばびぶべぼ";
    const UNVOICED: &str = "かきくけこさしすせそたちつてとはひふへほ";
    let hiragana = if is_katakana(ch) {
        char::from_u32(ch as u32 - 0x60)?
    } else {
        ch
    };
    let index = VOICED.chars().position(|voiced| voiced == hiragana)?;
    let unvoiced = UNVOICED.chars().nth(index)?;
    Some(if is_katakana(ch) {
        char::from_u32(unvoiced as u32 + 0x60)?
    } else {
        unvoiced
    })
}

fn is_kana(ch: char) -> bool {
    is_hiragana(ch) || is_katakana(ch) || ch == 'ー'
}

type Seed = (String, Vec<NormalizationStep>);

/// Adds `convert` of every seed as a variant and as a further seed.
fn stage(
    source: &str,
    seeds: &mut Vec<Seed>,
    variants: &mut Vec<NormalizedVariant>,
    rule: NormalizationRule,
    weighted: bool,
    convert: impl Fn(&str) -> Option<String>,
) {
    // Only visit seeds present at the start; appended seeds belong to later stages.
    for index in 0..seeds.len() {
        let (current, steps) = &seeds[index];
        if let Some(converted) = convert(current) {
            let mut next_steps = steps.clone();
            next_steps.push(NormalizationStep {
                from: current.clone(),
                to: converted.clone(),
                rule,
            });
            push_variant(
                source,
                variants,
                converted.clone(),
                next_steps.clone(),
                weighted,
            );
            seeds.push((converted, next_steps));
        }
    }
}

fn push_variant(
    source: &str,
    list: &mut Vec<NormalizedVariant>,
    word: String,
    steps: Vec<NormalizationStep>,
    weighted: bool,
) {
    if word == source || word.is_empty() {
        return;
    }
    if let Some(existing) = list.iter_mut().find(|item| item.word == word) {
        if weighted
            && super::cost::normalizations(&steps) < super::cost::normalizations(&existing.steps)
        {
            existing.steps = steps;
        }
    } else {
        list.push(NormalizedVariant { word, steps });
    }
}

pub(crate) fn expand(
    source: &str,
    options: &NormalizationOptions,
    weighted: bool,
) -> Vec<NormalizedVariant> {
    let mut variants: Vec<NormalizedVariant> = Vec::new();
    let push_unique =
        |list: &mut Vec<NormalizedVariant>, word: String, steps: Vec<NormalizationStep>| {
            push_variant(source, list, word, steps, weighted);
        };

    let mut seeds = vec![(source.to_owned(), Vec::<NormalizationStep>::new())];

    if options.variation_selectors {
        stage(
            source,
            &mut seeds,
            &mut variants,
            NormalizationRule::VariationSelector,
            weighted,
            |current| {
                current.chars().any(is_variation_selector).then(|| {
                    current
                        .chars()
                        .filter(|&ch| !is_variation_selector(ch))
                        .collect()
                })
            },
        );
    }

    if options.nfkc {
        stage(
            source,
            &mut seeds,
            &mut variants,
            NormalizationRule::Nfkc,
            weighted,
            convert_nfkc,
        );
    }
    if options.kanji_variants {
        stage(
            source,
            &mut seeds,
            &mut variants,
            NormalizationRule::KanjiVariant,
            weighted,
            convert_kanji_variants,
        );
    }

    if options.halfwidth_katakana {
        stage(
            source,
            &mut seeds,
            &mut variants,
            NormalizationRule::HalfwidthKatakana,
            weighted,
            convert_halfwidth_katakana,
        );
    }

    if options.combining_voicing {
        stage(
            source,
            &mut seeds,
            &mut variants,
            NormalizationRule::CombiningVoicing,
            weighted,
            convert_combining_voicing,
        );
    }

    if options.katakana_to_hiragana {
        stage(
            source,
            &mut seeds,
            &mut variants,
            NormalizationRule::KatakanaToHiragana,
            weighted,
            |current| convert_katakana_to_hiragana(current, options.kana_script_boundary),
        );
    }

    if options.iteration_marks {
        stage(
            source,
            &mut seeds,
            &mut variants,
            NormalizationRule::IterationMarks,
            weighted,
            convert_iteration_marks,
        );
    }

    if options.emphatic_sequences {
        stage(
            source,
            &mut seeds,
            &mut variants,
            NormalizationRule::EmphaticSequence,
            weighted,
            convert_emphatic_sequences,
        );
    }

    if options.prolonged_sound {
        for (current, steps) in &seeds {
            for converted in convert_prolonged_sound(current) {
                let mut next_steps = steps.clone();
                next_steps.push(NormalizationStep {
                    from: current.clone(),
                    to: converted.clone(),
                    rule: NormalizationRule::ProlongedSound,
                });
                push_unique(&mut variants, converted, next_steps);
            }
        }
    }

    // Append the reverse spelling after the existing variants so their trace order stays stable.
    if options.hiragana_to_katakana {
        for (current, steps) in &seeds {
            if steps
                .iter()
                .any(|s| s.rule == NormalizationRule::KatakanaToHiragana)
            {
                continue;
            }
            if let Some(converted) = convert_hiragana_to_katakana(current) {
                let mut next_steps = steps.clone();
                next_steps.push(NormalizationStep {
                    from: current.clone(),
                    to: converted.clone(),
                    rule: NormalizationRule::HiraganaToKatakana,
                });
                push_unique(&mut variants, converted, next_steps);
            }
        }
    }

    variants
}

fn convert_hiragana_to_katakana(input: &str) -> Option<String> {
    if !input
        .chars()
        .all(|ch| matches!(ch, 'ぁ'..='ゖ' | 'ゝ'..='ゞ' | 'ー'))
        || !input
            .chars()
            .any(|ch| matches!(ch, 'ぁ'..='ゖ' | 'ゝ'..='ゞ'))
    {
        return None;
    }
    let mut output = String::with_capacity(input.len());
    for ch in input.chars() {
        let converted = match ch {
            'ぁ'..='ゖ' | 'ゝ'..='ゞ' => char::from_u32(ch as u32 + 0x60)?,
            'ー' => ch,
            _ => return None,
        };
        output.push(converted);
    }
    Some(output)
}

fn convert_halfwidth_katakana(input: &str) -> Option<String> {
    if !input.chars().any(|ch| halfwidth_base(ch).is_some()) {
        return None;
    }
    let mut chars = input.chars().peekable();
    let mut output = String::with_capacity(input.len());
    let mut changed = false;
    while let Some(ch) = chars.next() {
        if let Some(base) = halfwidth_base(ch) {
            changed = true;
            let resolved = match chars.peek().copied() {
                Some('\u{ff9e}') => {
                    if let Some(voiced) = apply_dakuten(base) {
                        chars.next();
                        voiced
                    } else {
                        base
                    }
                }
                Some('\u{ff9f}') => {
                    if let Some(semi) = apply_handakuten(base) {
                        chars.next();
                        semi
                    } else {
                        base
                    }
                }
                _ => base,
            };
            output.push(resolved);
        } else {
            output.push(ch);
        }
    }
    changed.then_some(output)
}

fn halfwidth_base(ch: char) -> Option<char> {
    Some(match ch {
        '\u{ff66}' => 'ヲ',
        '\u{ff67}' => 'ァ',
        '\u{ff68}' => 'ィ',
        '\u{ff69}' => 'ゥ',
        '\u{ff6a}' => 'ェ',
        '\u{ff6b}' => 'ォ',
        '\u{ff6c}' => 'ャ',
        '\u{ff6d}' => 'ュ',
        '\u{ff6e}' => 'ョ',
        '\u{ff6f}' => 'ッ',
        '\u{ff70}' => 'ー',
        '\u{ff71}' => 'ア',
        '\u{ff72}' => 'イ',
        '\u{ff73}' => 'ウ',
        '\u{ff74}' => 'エ',
        '\u{ff75}' => 'オ',
        '\u{ff76}' => 'カ',
        '\u{ff77}' => 'キ',
        '\u{ff78}' => 'ク',
        '\u{ff79}' => 'ケ',
        '\u{ff7a}' => 'コ',
        '\u{ff7b}' => 'サ',
        '\u{ff7c}' => 'シ',
        '\u{ff7d}' => 'ス',
        '\u{ff7e}' => 'セ',
        '\u{ff7f}' => 'ソ',
        '\u{ff80}' => 'タ',
        '\u{ff81}' => 'チ',
        '\u{ff82}' => 'ツ',
        '\u{ff83}' => 'テ',
        '\u{ff84}' => 'ト',
        '\u{ff85}' => 'ナ',
        '\u{ff86}' => 'ニ',
        '\u{ff87}' => 'ヌ',
        '\u{ff88}' => 'ネ',
        '\u{ff89}' => 'ノ',
        '\u{ff8a}' => 'ハ',
        '\u{ff8b}' => 'ヒ',
        '\u{ff8c}' => 'フ',
        '\u{ff8d}' => 'ヘ',
        '\u{ff8e}' => 'ホ',
        '\u{ff8f}' => 'マ',
        '\u{ff90}' => 'ミ',
        '\u{ff91}' => 'ム',
        '\u{ff92}' => 'メ',
        '\u{ff93}' => 'モ',
        '\u{ff94}' => 'ヤ',
        '\u{ff95}' => 'ユ',
        '\u{ff96}' => 'ヨ',
        '\u{ff97}' => 'ラ',
        '\u{ff98}' => 'リ',
        '\u{ff99}' => 'ル',
        '\u{ff9a}' => 'レ',
        '\u{ff9b}' => 'ロ',
        '\u{ff9c}' => 'ワ',
        '\u{ff9d}' => 'ン',
        _ => return None,
    })
}

fn convert_combining_voicing(input: &str) -> Option<String> {
    if !input
        .chars()
        .any(|ch| matches!(ch, '\u{3099}'..='\u{309a}' | '\u{ff9e}'..='\u{ff9f}'))
    {
        return None;
    }
    let mut chars = input.chars().peekable();
    let mut output = String::with_capacity(input.len());
    let mut changed = false;
    while let Some(ch) = chars.next() {
        let combined = match chars.peek().copied() {
            Some('\u{3099}' | '\u{ff9e}') => apply_dakuten(ch),
            Some('\u{309a}' | '\u{ff9f}') => apply_handakuten(ch),
            _ => None,
        };
        if let Some(voiced) = combined {
            chars.next();
            changed = true;
            output.push(voiced);
        } else {
            output.push(ch);
        }
    }
    changed.then_some(output)
}

fn convert_katakana_to_hiragana(input: &str, keep_script_boundary: bool) -> Option<String> {
    if !input
        .chars()
        .any(|ch| matches!(ch, '\u{30a1}'..='\u{30f6}' | 'ヽ' | 'ヾ'))
    {
        return None;
    }
    // Hiragana followed by katakana is a word boundary (急いで|タクシー); converting
    // it would let an inflection rule read the katakana word as an ending.
    let mut output = String::with_capacity(input.len());
    let mut changed = false;
    let mut previous = None;
    for ch in input.chars() {
        if keep_script_boundary && previous.is_some_and(is_hiragana) && is_katakana(ch) {
            return None;
        }
        previous = Some(ch);
        let converted = match ch {
            '\u{30a1}'..='\u{30f6}' => char::from_u32(ch as u32 - 0x60).unwrap_or(ch),
            'ヽ' => 'ゝ',
            'ヾ' => 'ゞ',
            _ => ch,
        };
        if converted != ch {
            changed = true;
        }
        output.push(converted);
    }
    changed.then_some(output)
}

/// Half-width katakana and voicing marks keep their own rules and traces.
fn convert_nfkc(input: &str) -> Option<String> {
    if input.chars().all(|ch| {
        matches!(ch, '\u{ff61}'..='\u{ff9f}' | '\u{3099}'..='\u{309a}')
            || unicode_normalization::is_nfkc_quick(std::iter::once(ch))
                == unicode_normalization::IsNormalized::Yes
    }) {
        return None;
    }
    let mut output = String::with_capacity(input.len());
    for ch in input.chars() {
        if matches!(ch, '\u{ff61}'..='\u{ff9f}' | '\u{3099}'..='\u{309a}') {
            output.push(ch);
        } else {
            output.extend(std::iter::once(ch).nfkc());
        }
    }
    (output != input).then_some(output)
}

fn convert_kanji_variants(input: &str) -> Option<String> {
    if !input.chars().any(|ch| {
        KANJI_VARIANTS
            .binary_search_by_key(&ch, |&(variant, _)| variant)
            .is_ok()
    }) {
        return None;
    }
    let output: String = input
        .chars()
        .map(|ch| {
            KANJI_VARIANTS
                .binary_search_by_key(&ch, |&(variant, _)| variant)
                .map_or(ch, |index| KANJI_VARIANTS[index].1)
        })
        .collect();
    (output != input).then_some(output)
}

/// Collapses runs of the same っ/ッ/ー; 〜/～/~ right after kana count as ー.
fn convert_emphatic_sequences(input: &str) -> Option<String> {
    if !input
        .chars()
        .any(|ch| matches!(ch, 'っ' | 'ッ' | 'ー' | '〜' | '～' | '~'))
    {
        return None;
    }
    let mut output = String::with_capacity(input.len());
    let mut prev: Option<char> = None;
    for ch in input.chars() {
        let ch = match ch {
            '〜' | '～' | '~'
                if prev.is_some_and(|p| is_hiragana(p) || is_katakana(p) || p == 'ー') =>
            {
                'ー'
            }
            _ => ch,
        };
        if matches!(ch, 'っ' | 'ッ' | 'ー') && prev == Some(ch) {
            continue;
        }
        output.push(ch);
        prev = Some(ch);
    }
    (output != input).then_some(output)
}

fn convert_iteration_marks(input: &str) -> Option<String> {
    if !input
        .chars()
        .any(|ch| matches!(ch, 'ゝ' | 'ゞ' | 'ヽ' | 'ヾ' | '々'))
    {
        return None;
    }
    let mut output = String::with_capacity(input.len());
    let mut prev: Option<char> = None;
    let mut changed = false;
    for ch in input.chars() {
        let replacement = match (ch, prev) {
            ('ゝ', Some(p)) if is_hiragana(p) => Some(strip_voicing(p)),
            ('ゞ', Some(p)) if is_hiragana(p) => {
                let base = strip_voicing(p);
                Some(apply_dakuten(base).unwrap_or(base))
            }
            ('ヽ', Some(p)) if is_katakana(p) => Some(strip_voicing(p)),
            ('ヾ', Some(p)) if is_katakana(p) => {
                let base = strip_voicing(p);
                Some(apply_dakuten(base).unwrap_or(base))
            }
            ('々', Some(p)) if is_kanji(p) => Some(p),
            _ => None,
        };
        if let Some(rep) = replacement {
            changed = true;
            output.push(rep);
            prev = Some(rep);
        } else {
            output.push(ch);
            prev = Some(ch);
        }
    }
    changed.then_some(output)
}

fn convert_prolonged_sound(input: &str) -> Vec<String> {
    if !input.contains('ー') {
        return Vec::new();
    }
    let mut results = Vec::new();
    // 1. Emphatic lengthening removal after hiragana (e.g. すごーい -> すごい, あかーん -> あかん).
    let mut stripped = String::with_capacity(input.len());
    let mut prev_hiragana = false;
    let mut changed_strip = false;
    for ch in input.chars() {
        if ch == 'ー' && prev_hiragana {
            changed_strip = true;
        } else {
            prev_hiragana = is_hiragana(ch);
            stripped.push(ch);
        }
    }
    if changed_strip && !stripped.is_empty() && stripped != input {
        results.push(stripped);
    }

    // 2. Vowel replacement after hiragana (e.g. たべよー -> たべよう, ねー -> ねえ).
    let mut vocalized = String::with_capacity(input.len());
    let mut last_vowel: Option<char> = None;
    let mut changed_vowel = false;
    for ch in input.chars() {
        if ch == 'ー' {
            if let Some(vowel) = last_vowel {
                changed_vowel = true;
                vocalized.push(vowel);
            } else {
                vocalized.push(ch);
            }
        } else {
            last_vowel = hiragana_prolonged_vowel(ch);
            vocalized.push(ch);
        }
    }
    if changed_vowel && vocalized != input && !results.contains(&vocalized) {
        results.push(vocalized);
    }
    results
}

fn is_hiragana(ch: char) -> bool {
    matches!(ch, '\u{3041}'..='\u{3096}')
}

fn is_katakana(ch: char) -> bool {
    matches!(ch, '\u{30a1}'..='\u{30fa}')
}

fn is_kanji(ch: char) -> bool {
    matches!(
        ch,
        '\u{3400}'..='\u{4dbf}'
            | '\u{4e00}'..='\u{9fff}'
            | '\u{f900}'..='\u{faff}'
            | '\u{20000}'..='\u{323af}'
    )
}

fn apply_dakuten(ch: char) -> Option<char> {
    Some(match ch {
        'か' | 'き' | 'く' | 'け' | 'こ' | 'さ' | 'し' | 'す' | 'せ' | 'そ' | 'た' | 'ち'
        | 'つ' | 'て' | 'と' | 'は' | 'ひ' | 'ふ' | 'へ' | 'ほ' | 'カ' | 'キ' | 'ク' | 'ケ'
        | 'コ' | 'サ' | 'シ' | 'ス' | 'セ' | 'ソ' | 'タ' | 'チ' | 'ツ' | 'テ' | 'ト' | 'ハ'
        | 'ヒ' | 'フ' | 'ヘ' | 'ホ' => char::from_u32(ch as u32 + 1)?,
        'う' => 'ゔ',
        'ウ' => 'ヴ',
        'ワ' => 'ヷ',
        'ヰ' => 'ヸ',
        'ヱ' => 'ヹ',
        'ヲ' => 'ヺ',
        'ゝ' => 'ゞ',
        'ヽ' => 'ヾ',
        _ => return None,
    })
}

fn apply_handakuten(ch: char) -> Option<char> {
    Some(match ch {
        'は' | 'ひ' | 'ふ' | 'へ' | 'ほ' | 'ハ' | 'ヒ' | 'フ' | 'ヘ' | 'ホ' => {
            char::from_u32(ch as u32 + 2)?
        }
        _ => return None,
    })
}

fn strip_voicing(ch: char) -> char {
    match ch {
        'が' | 'ぎ' | 'ぐ' | 'げ' | 'ご' | 'ざ' | 'じ' | 'ず' | 'ぜ' | 'ぞ' | 'だ' | 'ぢ'
        | 'づ' | 'で' | 'ど' | 'ば' | 'び' | 'ぶ' | 'べ' | 'ぼ' | 'ガ' | 'ギ' | 'グ' | 'ゲ'
        | 'ゴ' | 'ザ' | 'ジ' | 'ズ' | 'ゼ' | 'ゾ' | 'ダ' | 'ヂ' | 'ヅ' | 'デ' | 'ド' | 'バ'
        | 'ビ' | 'ブ' | 'ベ' | 'ボ' => char::from_u32(ch as u32 - 1).unwrap_or(ch),
        'ぱ' | 'ぴ' | 'ぷ' | 'ぺ' | 'ぽ' | 'パ' | 'ピ' | 'プ' | 'ペ' | 'ポ' => {
            char::from_u32(ch as u32 - 2).unwrap_or(ch)
        }
        'ゔ' => 'う',
        'ヴ' => 'ウ',
        _ => ch,
    }
}

fn hiragana_prolonged_vowel(ch: char) -> Option<char> {
    Some(match ch {
        'ぁ' | 'あ' | 'か' | 'が' | 'さ' | 'ざ' | 'た' | 'だ' | 'な' | 'は' | 'ば' | 'ぱ'
        | 'ま' | 'ゃ' | 'や' | 'ら' | 'ゎ' | 'わ' => 'あ',
        'ぃ' | 'い' | 'き' | 'ぎ' | 'し' | 'じ' | 'ち' | 'ぢ' | 'に' | 'ひ' | 'び' | 'ぴ'
        | 'み' | 'り' | 'ゐ' => 'い',
        'ぅ' | 'う' | 'ゔ' | 'く' | 'ぐ' | 'す' | 'ず' | 'つ' | 'づ' | 'ぬ' | 'ふ' | 'ぶ'
        | 'ぷ' | 'む' | 'ゅ' | 'ゆ' | 'る' => 'う',
        'ぇ' | 'え' | 'け' | 'げ' | 'せ' | 'ぜ' | 'て' | 'で' | 'ね' | 'へ' | 'べ' | 'ぺ'
        | 'め' | 'れ' | 'ゑ' => 'え',
        'ぉ' | 'お' | 'こ' | 'ご' | 'そ' | 'ぞ' | 'と' | 'ど' | 'の' | 'ほ' | 'ぼ' | 'ぽ'
        | 'も' | 'ょ' | 'よ' | 'ろ' | 'を' => 'う',
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cheaper_late_normalization_path_propagates_through_subsequent_stages() {
        let mut seeds = vec![("source".into(), Vec::new())];
        let mut variants = Vec::new();
        stage(
            "source",
            &mut seeds,
            &mut variants,
            NormalizationRule::ProlongedSound,
            true,
            |word| (word == "source").then(|| "same".into()),
        );
        stage(
            "source",
            &mut seeds,
            &mut variants,
            NormalizationRule::Nfkc,
            true,
            |word| (word == "source").then(|| "same".into()),
        );
        stage(
            "source",
            &mut seeds,
            &mut variants,
            NormalizationRule::IterationMarks,
            true,
            |word| (word == "same").then(|| "end".into()),
        );
        assert_eq!(
            variants.iter().map(|v| v.word.as_str()).collect::<Vec<_>>(),
            ["same", "end"]
        );
        let cheapest = &variants[1];
        assert_eq!(
            cheapest.steps.iter().map(|s| s.rule).collect::<Vec<_>>(),
            [NormalizationRule::Nfkc, NormalizationRule::IterationMarks]
        );
        assert_eq!(super::super::cost::normalizations(&cheapest.steps), 6);
        assert_eq!(cheapest.steps[0].from, "source");
        assert_eq!(cheapest.steps[0].to, cheapest.steps[1].from);
    }

    #[test]
    fn combined_stages_preserve_variant_order_and_contiguous_traces() {
        use NormalizationRule::*;

        let source = "ｶ\u{3099}ヽ";
        let options = NormalizationOptions {
            hiragana_to_katakana: false,
            ..NormalizationOptions::default()
        };
        let variants = expand(source, &options, false);
        let found: Vec<_> = variants
            .iter()
            .map(|variant| {
                (
                    variant.word.as_str(),
                    variant
                        .steps
                        .iter()
                        .map(|step| step.rule)
                        .collect::<Vec<_>>(),
                )
            })
            .collect();
        assert_eq!(
            found,
            [
                ("カ\u{3099}ヽ", vec![HalfwidthKatakana]),
                ("ガヽ", vec![HalfwidthKatakana, CombiningVoicing]),
                ("ｶ\u{3099}ゝ", vec![KatakanaToHiragana]),
                ("か\u{3099}ゝ", vec![HalfwidthKatakana, KatakanaToHiragana]),
                (
                    "がゝ",
                    vec![HalfwidthKatakana, CombiningVoicing, KatakanaToHiragana],
                ),
                (
                    "ガカ",
                    vec![HalfwidthKatakana, CombiningVoicing, IterationMarks],
                ),
                (
                    "がか",
                    vec![
                        HalfwidthKatakana,
                        CombiningVoicing,
                        KatakanaToHiragana,
                        IterationMarks,
                    ],
                ),
            ]
        );
        for variant in variants {
            assert_eq!(variant.steps.first().unwrap().from, source);
            assert_eq!(variant.steps.last().unwrap().to, variant.word);
            for pair in variant.steps.windows(2) {
                assert_eq!(pair[0].to, pair[1].from);
            }
        }
    }

    #[test]
    fn kana_boundary_uses_the_original_script_of_adjacent_characters() {
        assert_eq!(
            convert_katakana_to_hiragana("カタカナ", true).as_deref(),
            Some("かたかな")
        );
        assert_eq!(convert_katakana_to_hiragana("急いでタクシー", true), None);
        assert_eq!(
            convert_katakana_to_hiragana("急いでタクシー", false).as_deref(),
            Some("急いでたくしー")
        );
        assert_eq!(convert_katakana_to_hiragana("かヷ", true), None);
    }
}
