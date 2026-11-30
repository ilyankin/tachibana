//! Bounded character-level normalizations that preserve original source spans.

use crate::{Utf8Span, language::kanji_variants::KANJI_VARIANTS, storage::filter::FxHashMap};
use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[non_exhaustive]
pub struct NormalizationOptions {
    pub halfwidth_katakana: bool,
    pub combining_voicing: bool,
    pub katakana_to_hiragana: bool,
    /// Search kana-only input against dictionaries whose readings use katakana.
    #[serde(default)]
    #[cfg_attr(feature = "uniffi", uniffi(default = false))]
    pub hiragana_to_katakana: bool,
    /// Skip `hiragana_to_katakana` for fragments shorter than this character count, or apply to all lengths when 0.
    ///
    /// Candidate sorting ranks span length ahead of conversion rules, so short hiragana captures (`ないん` ->
    /// `ナイン`) can outrank literal shorter hits (`ない`). Leaving `hiragana_to_katakana` on by default preserves
    /// katakana-headed entries while allowing callers to filter short spans (e.g. 4 in evaluation). Disabled by default.
    #[serde(default)]
    #[cfg_attr(feature = "uniffi", uniffi(default = 0))]
    pub hiragana_to_katakana_min_chars: u32,
    pub iteration_marks: bool,
    /// Remove emphatic ー after hiragana or restore its vowel, including え/い and う/お alternatives.
    pub prolonged_sound: bool,
    /// Keep katakana after hiragana in the same span (急いで|タクシー) out of katakana → hiragana.
    #[serde(default)]
    #[cfg_attr(feature = "uniffi", uniffi(default = false))]
    pub kana_script_boundary: bool,
    /// Collapse repeated っ/ッ/ー and read 〜/～/~ after kana as ー (すっっごーーい).
    #[serde(default)]
    #[cfg_attr(feature = "uniffi", uniffi(default = false))]
    pub emphatic_sequences: bool,
    /// NFKC outside half-width katakana and voicing marks: full-width Latin and digits,
    /// compatibility ideographs, Kangxi radicals, squared words (㍿).
    #[serde(default)]
    #[cfg_attr(feature = "uniffi", uniffi(default = false))]
    pub nfkc: bool,
    /// Replace 異体字 by their standard 親字 (萬 → 万, 國 → 国).
    #[serde(default)]
    #[cfg_attr(feature = "uniffi", uniffi(default = false))]
    pub kanji_variants: bool,
    /// Ignore glyph variation selectors U+FE00–FE0F and U+E0100–E01EF when matching dictionary spellings.
    #[serde(default)]
    #[cfg_attr(feature = "uniffi", uniffi(default = false))]
    pub variation_selectors: bool,
}

impl Default for NormalizationOptions {
    fn default() -> Self {
        Self {
            halfwidth_katakana: true,
            combining_voicing: true,
            katakana_to_hiragana: true,
            hiragana_to_katakana: true,
            hiragana_to_katakana_min_chars: 0,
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
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[non_exhaustive]
pub enum NormalizationRule {
    HalfwidthKatakana,
    CombiningVoicing,
    KatakanaToHiragana,
    HiraganaToKatakana,
    IterationMarks,
    ProlongedSound,
    EmphaticSequence,
    Nfkc,
    KanjiVariant,
    /// Ignore the glyph variation of a source character while retaining its full source span.
    VariationSelector,
    /// 連濁: a voiced first kana of a compound's later element read back as unvoiced (ガニ → カニ).
    Rendaku,
    /// Polite/honorific prefix お, ご or 御 stripped before a kanji stem (ご家族 → 家族, お忙しい → 忙しい).
    PolitePrefix,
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
            Self::PolitePrefix => "PolitePrefix",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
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
    max_variants: usize,
) -> Vec<NormalizedVariant> {
    if max_variants == 0 {
        return Vec::new();
    }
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
        for variant in expand(&word, options, weighted, max_variants - 1) {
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

/// Strip a polite prefix (お, ご, 御) before a kanji stem so productive forms missing from the dictionary
/// (ご家族, ご住所, お薬, お忙しい, 御理解) still resolve to their base word and its inflections.
pub(crate) fn polite_prefix_variants(
    source: &str,
    options: Option<&NormalizationOptions>,
    weighted: bool,
    max_variants: usize,
) -> Vec<NormalizedVariant> {
    if max_variants == 0 {
        return Vec::new();
    }
    let Some(rest) = source
        .strip_prefix('お')
        .or_else(|| source.strip_prefix('ご'))
        .or_else(|| source.strip_prefix('御'))
    else {
        return Vec::new();
    };
    if !rest.chars().next().is_some_and(is_kanji) {
        return Vec::new();
    }
    let word = rest.to_owned();
    let step = NormalizationStep {
        from: source.to_owned(),
        to: word.clone(),
        rule: NormalizationRule::PolitePrefix,
    };
    let mut variants = vec![NormalizedVariant {
        word: word.clone(),
        steps: vec![step.clone()],
    }];
    if let Some(options) = options {
        for variant in expand(&word, options, weighted, max_variants - 1) {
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
                None,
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
    indices: Option<&mut FxHashMap<String, usize>>,
) {
    if word == source || word.is_empty() {
        return;
    }
    let existing = match &indices {
        Some(indices) => indices.get(&word).copied(),
        None => list.iter().position(|item| item.word == word),
    };
    if let Some(index) = existing {
        let existing = &mut list[index];
        if weighted
            && super::cost::normalizations(&steps) < super::cost::normalizations(&existing.steps)
        {
            existing.steps = steps;
        }
    } else {
        if let Some(indices) = indices {
            indices.insert(word.clone(), list.len());
        }
        list.push(NormalizedVariant { word, steps });
    }
}

pub(crate) fn expand(
    source: &str,
    options: &NormalizationOptions,
    weighted: bool,
    max_variants: usize,
) -> Vec<NormalizedVariant> {
    if max_variants == 0 {
        return Vec::new();
    }
    let mut variants: Vec<NormalizedVariant> = Vec::new();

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

    if variants.len() >= max_variants {
        variants.truncate(max_variants);
        return variants;
    }
    // Unlike the fixed stages, long-vowel alternatives can fill the request budget. Index them to avoid scanning
    // all previous spellings for every new one, while retaining cheaper traces of repeated spellings.
    let mut indices = variants
        .iter()
        .enumerate()
        .map(|(index, variant)| (variant.word.clone(), index))
        .collect();
    let mut push_unique =
        |list: &mut Vec<NormalizedVariant>, word: String, steps: Vec<NormalizationStep>| {
            push_variant(source, list, word, steps, weighted, Some(&mut indices));
        };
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
                if variants.len() == max_variants {
                    return variants;
                }
            }
        }
    }

    // Append the reverse spelling after the existing variants so their trace order stays stable.
    if options.hiragana_to_katakana {
        for (current, steps) in &seeds {
            if steps
                .iter()
                .any(|s| s.rule == NormalizationRule::KatakanaToHiragana)
                || current.chars().count() < options.hiragana_to_katakana_min_chars as usize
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
                if variants.len() == max_variants {
                    return variants;
                }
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

/// Collapses runs of the same っ/ッ/ー; 〜/～/~ after kana and repeated small vowels (すごぉい, うれしぃ) count as ー.
fn convert_emphatic_sequences(input: &str) -> Option<String> {
    if !input.chars().any(|ch| {
        matches!(
            ch,
            'っ' | 'ッ' | 'ー' | '〜' | '～' | '~' | 'ぁ' | 'ぃ' | 'ぅ' | 'ぇ' | 'ぉ'
        )
    }) {
        return None;
    }
    let mut output = String::with_capacity(input.len());
    let mut prev: Option<char> = None;
    let mut last_vowel: Option<char> = None;
    for ch in input.chars() {
        let ch = match ch {
            '〜' | '～' | '~'
                if prev.is_some_and(|p| is_hiragana(p) || is_katakana(p) || p == 'ー') =>
            {
                'ー'
            }
            'ぁ' | 'ぃ' | 'ぅ' | 'ぇ' | 'ぉ'
                if prev.is_some_and(|p| is_hiragana(p) || p == 'ー')
                    && last_vowel == hiragana_vowel(ch) =>
            {
                'ー'
            }
            _ => ch,
        };
        if matches!(ch, 'っ' | 'ッ' | 'ー') && prev == Some(ch) {
            continue;
        }
        if ch != 'ー' {
            last_vowel = hiragana_vowel(ch);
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

fn convert_prolonged_sound(input: &str) -> impl Iterator<Item = String> {
    input
        .contains('ー')
        .then_some(input)
        .into_iter()
        .flat_map(prolonged_sound_variants)
}

fn prolonged_sound_variants(input: &str) -> impl Iterator<Item = String> {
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
    let stripped = (changed_strip && !stripped.is_empty()).then_some(stripped);

    // 2. Restore vowels independently at each ー: きれー -> きれえ/きれい, おーどーぐ -> おおどうぐ.
    // Enumerate lazily: N ambiguous marks have 2^N spellings, but the caller only needs the candidate budget.
    let mut vocalized = Vec::with_capacity(input.chars().count());
    let mut alternatives = Vec::new();
    let mut last_vowel: Option<char> = None;
    let mut changed_vowel = false;
    for ch in input.chars() {
        if ch == 'ー' {
            if let Some(vowel) = last_vowel {
                changed_vowel = true;
                let primary = if vowel == 'お' { 'う' } else { vowel };
                let alternative = match vowel {
                    'え' => Some('い'),
                    'お' => Some('お'),
                    _ => None,
                };
                if let Some(alternative) = alternative {
                    alternatives.push((vocalized.len(), primary, alternative, false));
                }
                vocalized.push(primary);
            } else {
                vocalized.push(ch);
            }
        } else {
            last_vowel = hiragana_vowel(ch);
            vocalized.push(ch);
        }
    }
    let replacements = std::iter::from_fn(move || {
        if !changed_vowel {
            return None;
        }
        let word = vocalized.iter().collect();
        if let Some(index) = alternatives.iter().rposition(|item| !item.3) {
            let (at, _, alternative, selected) = &mut alternatives[index];
            vocalized[*at] = *alternative;
            *selected = true;
            for (at, primary, _, selected) in &mut alternatives[index + 1..] {
                vocalized[*at] = *primary;
                *selected = false;
            }
        } else {
            changed_vowel = false;
        }
        Some(word)
    });
    stripped.into_iter().chain(replacements)
}

fn is_hiragana(ch: char) -> bool {
    matches!(ch, '\u{3041}'..='\u{3096}')
}

fn is_katakana(ch: char) -> bool {
    matches!(ch, '\u{30a1}'..='\u{30fa}')
}

pub(crate) fn is_kanji(ch: char) -> bool {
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

fn hiragana_vowel(ch: char) -> Option<char> {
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
        | 'も' | 'ょ' | 'よ' | 'ろ' | 'を' => 'お',
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prolonged_vowels_preserve_existing_readings_and_combine_alternatives_per_mark() {
        for (input, expected) in [
            ("きれー", vec!["きれ", "きれえ", "きれい"]),
            ("おーきい", vec!["おきい", "おうきい", "おおきい"]),
            ("ねー", vec!["ね", "ねえ", "ねい"]),
            ("かー", vec!["か", "かあ"]),
            ("きー", vec!["き", "きい"]),
            ("くー", vec!["く", "くう"]),
            ("きゅー", vec!["きゅ", "きゅう"]),
            ("きょー", vec!["きょ", "きょう", "きょお"]),
            (
                "おーどーぐ",
                vec![
                    "おどぐ",
                    "おうどうぐ",
                    "おうどおぐ",
                    "おおどうぐ",
                    "おおどおぐ",
                ],
            ),
            ("かーAー", vec!["かAー", "かあAー"]),
            ("ー", vec![]),
            ("カーナー", vec![]),
        ] {
            assert_eq!(
                convert_prolonged_sound(input).collect::<Vec<_>>(),
                expected,
                "{input}"
            );
        }
    }

    #[test]
    fn prolonged_vowel_expansion_only_collects_the_requested_variants() {
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let source = "おー".repeat(128);
            for weighted in [false, true] {
                let variants = expand(&source, &NormalizationOptions::default(), weighted, 8);
                assert_eq!(variants.len(), 8);
                assert!(variants.iter().all(|variant| {
                    variant.steps.first().unwrap().from == source
                        && variant.steps.last().unwrap().to == variant.word
                }));
            }
            sender.send(()).unwrap();
        });
        receiver
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("128 ambiguous long vowels must not expand into 2^128 strings");
    }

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
        let variants = expand(source, &options, false, usize::MAX);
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
