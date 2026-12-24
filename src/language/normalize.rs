//! Bounded character-level normalizations that preserve original source spans.

use crate::{Utf8Span, language::kanji_variants::KANJI_VARIANTS, storage::filter::FxHashMap};
use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;

/// Per-rule toggles controlling bounded character-level normalization before dictionary lookup.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[non_exhaustive]
pub struct NormalizationOptions {
    /// Convert half-width katakana (including voiced marks) to full-width katakana. Defaults to true.
    pub halfwidth_katakana: bool,
    /// Compose kana with following combining or standalone dakuten/handakuten marks. Defaults to true.
    pub combining_voicing: bool,
    /// Convert katakana (preserving small ヵ/ヶ) to hiragana. Defaults to true.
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
    #[cfg(feature = "eval")]
    #[doc(hidden)]
    #[serde(default)]
    #[cfg_attr(feature = "uniffi", uniffi(default = 0))]
    pub hiragana_to_katakana_min_chars: u32,
    /// Expand kana and kanji iteration marks (`ゝ`, `ゞ`, `ヽ`, `ヾ`, `々`). Defaults to true.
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
            #[cfg(feature = "eval")]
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

impl NormalizationOptions {
    pub(crate) fn hiragana_to_katakana_min_chars(&self) -> u32 {
        #[cfg(feature = "eval")]
        {
            self.hiragana_to_katakana_min_chars
        }
        #[cfg(not(feature = "eval"))]
        {
            0
        }
    }
}

/// Single character-level normalization rule applied to a source span.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[non_exhaustive]
pub enum NormalizationRule {
    /// Half-width katakana converted to full-width katakana.
    HalfwidthKatakana,
    /// Kana combined with a following dakuten or handakuten mark.
    CombiningVoicing,
    /// Katakana converted to hiragana.
    KatakanaToHiragana,
    /// Hiragana converted to katakana.
    HiraganaToKatakana,
    /// Iteration marks (`ゝ`, `ゞ`, `ヽ`, `ヾ`, `々`) expanded from the preceding character.
    IterationMarks,
    /// Prolonged sound mark `ー` removed after hiragana or expanded to its vowel.
    ProlongedSound,
    /// Repeated emphatic `っ`/`ッ`/`ー`, tildes, or stretched vowels reduced.
    EmphaticSequence,
    /// Unicode NFKC normalization outside half-width katakana and voicing marks.
    Nfkc,
    /// Variant kanji (異体字) mapped to their standard form (親字).
    KanjiVariant,
    /// Ignore the glyph variation of a source character while retaining its full source span.
    VariationSelector,
    /// Polite/honorific prefix お, ご or 御 stripped before a kanji stem (ご家族 → 家族, お忙しい → 忙しい).
    PolitePrefix,
    /// Half-width ASCII alphanumerics mapped to full-width (Tシャツ → Ｔシャツ, 3D → ３Ｄ, NHK → ＮＨＫ).
    FullwidthAlphanumeric,
    /// Mid-word separator ・ or ゠ removed from a compound (コカ・コーラ → コカコーラ).
    MiddleDot,
    /// Arabic digits mapped to kanji numerals and counter variants ヶ/ヵ/か/箇 unified (2人 → 二人, 1ヵ月 → 一ヶ月).
    KanjiNumeral,
    /// Contracted auxiliary spelling (みてぇ → みたい). Verb endings use the separate SoundChange inflection.
    ColloquialAuxiliary,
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
            Self::PolitePrefix => "PolitePrefix",
            Self::FullwidthAlphanumeric => "FullwidthAlphanumeric",
            Self::MiddleDot => "MiddleDot",
            Self::KanjiNumeral => "KanjiNumeral",
            Self::ColloquialAuxiliary => "ColloquialAuxiliary",
        }
    }
}

/// Record of one normalization rule application in a candidate's transformation trace.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[non_exhaustive]
pub struct NormalizationStep {
    /// Text before this normalization rule ran.
    pub from: String,
    /// Resulting text after this normalization rule ran.
    pub to: String,
    /// Normalization rule that produced `to` from `from`.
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
            '\u{0300}'..='\u{036f}' | '\u{3099}'..='\u{309c}' | '\u{ff9e}'..='\u{ff9f}'
        )
}

pub(crate) fn is_variation_selector(ch: char) -> bool {
    matches!(ch, '\u{fe00}'..='\u{fe0f}' | '\u{e0100}'..='\u{e01ef}')
}

/// Only the uninflected dictionary spelling, never a verb derived from it, represents the auxiliary.
pub(crate) fn is_auxiliary_spelling(steps: &[NormalizationStep], term: &str) -> bool {
    matches!(steps, [step] if step.rule == NormalizationRule::ColloquialAuxiliary && step.to == term)
}

/// The similative auxiliary is a headword with no verb or i-adjective conjugation tag. Generate that
/// reading alongside the ordinary みる + たい analysis, only for the complete auxiliary.
pub(crate) fn colloquial_auxiliary(source: &str) -> Option<NormalizedVariant> {
    let word = match source {
        "みてー" | "みてぇ" | "みてえ" => "みたい",
        _ => return None,
    };
    Some(NormalizedVariant {
        word: word.to_owned(),
        steps: vec![NormalizationStep {
            from: source.to_owned(),
            to: word.to_owned(),
            rule: NormalizationRule::ColloquialAuxiliary,
        }],
    })
}

/// Removes trailing emphatic っ/ッ at a word boundary (行くっ！ → 行く, すごいっ → すごい) or a single medial
/// emphatic っ/ッ in a short word (すっごい → すごい, あっつい → あつい, 大っ好き → 大好き, スッゴイ → スゴイ).
pub(crate) fn emphatic_sokuon_variants(
    text: &str,
    span: Utf8Span,
    options: &NormalizationOptions,
    weighted: bool,
    max_variants: usize,
) -> Vec<NormalizedVariant> {
    if !options.emphatic_sequences || max_variants == 0 {
        return Vec::new();
    }
    let source = &text[span.range()];
    if !source.chars().any(|ch| matches!(ch, 'っ' | 'ッ'))
        || source.chars().any(|ch| matches!(ch, '・' | '･' | '゠'))
    {
        return Vec::new();
    }
    let chars: Vec<char> = source.chars().collect();
    if chars.len() < 2 || chars.len() > 10 {
        return Vec::new();
    }
    let at_word_end = is_word_end(text, span);
    let raw = sokuon_reductions(&chars, at_word_end);
    let mut variants = Vec::new();
    for reduced in raw {
        if variants.len() == max_variants {
            break;
        }
        let step = NormalizationStep {
            from: source.to_owned(),
            to: reduced.clone(),
            rule: NormalizationRule::EmphaticSequence,
        };
        variants.push(NormalizedVariant {
            word: reduced.clone(),
            steps: vec![step.clone()],
        });
        for nested in expand(&reduced, options, weighted, max_variants - variants.len()) {
            let mut steps = vec![step.clone()];
            steps.extend(nested.steps);
            variants.push(NormalizedVariant {
                word: nested.word,
                steps,
            });
            if variants.len() == max_variants {
                break;
            }
        }
    }
    variants
}

fn sokuon_reductions(chars: &[char], at_word_end: bool) -> Vec<String> {
    let is_sokuon = |ch: char| matches!(ch, 'っ' | 'ッ');
    let mut out = Vec::new();
    let mut trailing_start = chars.len();
    if at_word_end {
        while trailing_start > 0 && is_sokuon(chars[trailing_start - 1]) {
            trailing_start -= 1;
        }
    }
    let has_trailing = trailing_start < chars.len() && trailing_start > 0;
    if has_trailing {
        out.push(chars[..trailing_start].iter().collect());
    }
    let medial_end = if has_trailing {
        trailing_start
    } else {
        chars.len()
    };
    if medial_end >= 3 {
        let mut runs: Vec<(usize, usize)> = Vec::new();
        let mut i = 1;
        while i + 1 < medial_end {
            if is_sokuon(chars[i]) {
                let start = i;
                while i + 1 < medial_end && is_sokuon(chars[i]) {
                    i += 1;
                }
                runs.push((start, i));
            } else {
                i += 1;
            }
        }
        if runs.len() == 1 && !is_sokuon(chars[0]) && !is_sokuon(chars[medial_end - 1]) {
            let (start, end) = runs[0];
            out.push(chars[..start].iter().chain(&chars[end..]).collect());
            if has_trailing {
                out.push(
                    chars[..start]
                        .iter()
                        .chain(&chars[end..medial_end])
                        .collect(),
                );
            }
        }
    }
    out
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

fn is_kana(ch: char) -> bool {
    is_hiragana(ch) || is_katakana(ch) || ch == 'ー'
}

struct Seed {
    word: String,
    steps: Vec<NormalizationStep>,
    triggers: Triggers,
}

/// Adds `convert` of every seed that has the `trigger` as a variant and as a further seed.
fn stage(
    source: &str,
    seeds: &mut Vec<Seed>,
    variants: &mut Vec<NormalizedVariant>,
    (rule, trigger): (NormalizationRule, Triggers),
    triggers_of: fn(&str) -> Triggers,
    weighted: bool,
    convert: impl Fn(&str) -> Option<String>,
) {
    // Only visit seeds present at the start; appended seeds belong to later stages.
    for index in 0..seeds.len() {
        let seed = &seeds[index];
        if !seed.triggers.has(trigger) {
            continue;
        }
        if let Some(word) = convert(&seed.word) {
            let steps = seed.steps_to(&word, rule);
            push_variant(
                source,
                variants,
                word.clone(),
                steps.clone(),
                weighted,
                None,
            );
            seeds.push(Seed {
                triggers: triggers_of(&word),
                word,
                steps,
            });
        }
    }
}

impl Seed {
    fn steps_to(&self, word: &str, rule: NormalizationRule) -> Vec<NormalizationStep> {
        let mut steps = Vec::with_capacity(self.steps.len() + 1);
        steps.extend_from_slice(&self.steps);
        steps.push(NormalizationStep {
            from: self.word.clone(),
            to: word.to_owned(),
            rule,
        });
        steps
    }

    fn is_converted_katakana(&self) -> bool {
        self.steps
            .iter()
            .any(|step| step.rule == NormalizationRule::KatakanaToHiragana)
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
    expand_known(
        source,
        Triggers::of(source),
        options,
        weighted,
        max_variants,
    )
}

/// [`expand`] of a fragment whose triggers the caller has already read from a [`TriggerMap`].
pub(crate) fn expand_known(
    source: &str,
    triggers: Triggers,
    options: &NormalizationOptions,
    weighted: bool,
    max_variants: usize,
) -> Vec<NormalizedVariant> {
    if max_variants == 0 {
        return Vec::new();
    }
    if triggers.has(Triggers::ALL.without(Triggers::HIRAGANA)) {
        return expand_full(
            source,
            triggers,
            Triggers::of,
            options,
            weighted,
            max_variants,
        );
    }
    // Only the reverse kana spelling is left, the case for most Japanese fragments.
    if !triggers.has(Triggers::HIRAGANA)
        || !options.hiragana_to_katakana
        || source.chars().count() < options.hiragana_to_katakana_min_chars() as usize
    {
        return Vec::new();
    }
    convert_hiragana_to_katakana(source, options.kana_script_boundary)
        .map(|word| NormalizedVariant {
            steps: vec![NormalizationStep {
                from: source.to_owned(),
                to: word.clone(),
                rule: NormalizationRule::HiraganaToKatakana,
            }],
            word,
        })
        .into_iter()
        .collect()
}

/// The converters that can change a text, each found from the characters its rule needs. One pass over the text replaces
/// a scan per converter. A missing trigger loses variants, which `triggers_match_the_full_pipeline` checks; an extra one
/// only runs a converter that changes nothing.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Triggers(u16);

impl Triggers {
    const NONE: Self = Self(0);
    const ALL: Self = Self(u16::MAX);
    const VARIATION_SELECTOR: Self = Self(1 << 0);
    const NFKC: Self = Self(1 << 1);
    const KANJI_VARIANT: Self = Self(1 << 2);
    const HALFWIDTH: Self = Self(1 << 3);
    const VOICING: Self = Self(1 << 4);
    const KATAKANA: Self = Self(1 << 5);
    const ITERATION: Self = Self(1 << 6);
    const EMPHATIC: Self = Self(1 << 7);
    const ALPHANUMERIC: Self = Self(1 << 8);
    const MIDDLE_DOT: Self = Self(1 << 9);
    const COUNTER: Self = Self(1 << 10);
    const PROLONGED: Self = Self(1 << 11);
    const HIRAGANA: Self = Self(1 << 12);

    fn of(text: &str) -> Self {
        let mut found = Self::NONE;
        let mut previous = None;
        for ch in text.chars() {
            found = found.with(Self::alone(ch));
            if let Some(previous) = previous.replace(ch) {
                found = found.with(Self::after(previous, ch));
            }
        }
        found
    }

    fn has(self, other: Self) -> bool {
        self.0 & other.0 != 0
    }

    const fn with(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    const fn without(self, other: Self) -> Self {
        Self(self.0 & !other.0)
    }

    /// What `ch` triggers wherever it stands.
    fn alone(ch: char) -> Self {
        match ch {
            'ぁ' | 'ぃ' | 'ぅ' | 'ぇ' | 'ぉ' => Self::HIRAGANA.with(Self::EMPHATIC),
            'ぁ'..='ゖ' => Self::HIRAGANA,
            '\u{4e00}'..='\u{9fff}' => Self::kanji_variant(ch),
            'ゝ' | 'ゞ' => Self::HIRAGANA.with(Self::ITERATION),
            'ヽ' | 'ヾ' => Self::KATAKANA.with(Self::ITERATION),
            'ァ' | 'ィ' | 'ゥ' | 'ェ' | 'ォ' => Self::KATAKANA.with(Self::EMPHATIC),
            '\u{30a1}'..='\u{30f4}' => Self::KATAKANA,
            'ー' => Self::EMPHATIC.with(Self::PROLONGED),
            '々' => Self::ITERATION,
            '・' | '゠' => Self::MIDDLE_DOT,
            '\u{3099}' | '\u{309a}' => Self::VOICING,
            '\u{309b}' => Self::VOICING.with(Self::EMPHATIC),
            '\u{309c}' => Self::VOICING,
            '〜' | '~' => Self::EMPHATIC,
            '～' => Self::EMPHATIC.with(Self::NFKC),
            '0'..='9' | 'a'..='z' | 'A'..='Z' => Self::ALPHANUMERIC,
            '\u{ff65}'..='\u{ff9d}' => Self::HALFWIDTH,
            '\u{ff9e}' | '\u{ff9f}' => Self::VOICING,
            _ if is_variation_selector(ch) => Self::VARIATION_SELECTOR,
            _ if is_nfkc_stable(ch) => Self::NONE,
            _ => {
                let nfkc = if unicode_normalization::is_nfkc_quick(std::iter::once(ch))
                    == unicode_normalization::IsNormalized::Yes
                {
                    Self::NONE
                } else {
                    Self::NFKC
                };
                nfkc.with(Self::kanji_variant(ch))
            }
        }
    }

    fn kanji_variant(ch: char) -> Self {
        if KANJI_VARIANTS
            .binary_search_by_key(&ch, |&(variant, _)| variant)
            .is_ok()
        {
            Self::KANJI_VARIANT
        } else {
            Self::NONE
        }
    }

    /// What `ch` triggers only right after `previous`.
    fn after(previous: char, ch: char) -> Self {
        match ch {
            // A repeated っ or full vowel is an emphatic sequence.
            'っ' | 'ッ' | 'あ' | 'い' | 'う' | 'え' | 'お' | 'ア' | 'イ' | 'ウ' | 'エ' | 'オ'
                if previous == ch =>
            {
                Self::EMPHATIC
            }
            // Counter spellings need a number before them; か alone is ordinary text.
            'ヶ' | 'ヵ' | 'か' | 'カ' | '箇' if is_quantifier_head(previous) => Self::COUNTER,
            _ => Self::NONE,
        }
    }
}

/// The triggers of every character of the text around a tap. The fragments of one tap overlap, so reading each of them
/// anew would classify a character hundreds of times.
pub(crate) struct TriggerMap {
    start: usize,
    /// By byte offset from `start`; the inner bytes of a character hold nothing.
    alone: Vec<Triggers>,
    after: Vec<Triggers>,
}

impl TriggerMap {
    pub(crate) fn new(text: &str, spans: &[Utf8Span]) -> Self {
        let start = spans
            .iter()
            .map(|span| span.start().get())
            .min()
            .unwrap_or(0);
        let end = spans.iter().map(|span| span.end().get()).max().unwrap_or(0);
        let mut alone = vec![Triggers::NONE; end - start];
        let mut after = vec![Triggers::NONE; end - start];
        let mut previous = None;
        for (at, ch) in text[start..end].char_indices() {
            alone[at] = Triggers::alone(ch);
            if let Some(previous) = previous.replace(ch) {
                after[at] = Triggers::after(previous, ch);
            }
        }
        Self {
            start,
            alone,
            after,
        }
    }

    /// The same as [`Triggers::of`] of the text of `span`.
    pub(crate) fn of(&self, span: Utf8Span) -> Triggers {
        let start = span.start().get() - self.start;
        let end = span.end().get() - self.start;
        // The character before the span is not part of the fragment.
        let after = self.after.get(start + 1..end).unwrap_or_default();
        self.alone[start..end]
            .iter()
            .chain(after)
            .fold(Triggers::NONE, |found, &next| found.with(next))
    }
}

/// The conversions of `source` in a fixed order. `triggers_of` classifies the texts the stages produce; a test passes one
/// that runs every converter.
fn expand_full(
    source: &str,
    triggers: Triggers,
    triggers_of: fn(&str) -> Triggers,
    options: &NormalizationOptions,
    weighted: bool,
    max_variants: usize,
) -> Vec<NormalizedVariant> {
    let mut variants: Vec<NormalizedVariant> = Vec::new();
    let mut seeds = vec![Seed {
        word: source.to_owned(),
        steps: Vec::new(),
        triggers,
    }];
    let run = |seeds: &mut Vec<Seed>,
               variants: &mut Vec<NormalizedVariant>,
               rule,
               trigger,
               convert: &dyn Fn(&str) -> Option<String>| {
        stage(
            source,
            seeds,
            variants,
            (rule, trigger),
            triggers_of,
            weighted,
            convert,
        );
    };

    if options.variation_selectors {
        run(
            &mut seeds,
            &mut variants,
            NormalizationRule::VariationSelector,
            Triggers::VARIATION_SELECTOR,
            &|current| {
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
        run(
            &mut seeds,
            &mut variants,
            NormalizationRule::Nfkc,
            Triggers::NFKC,
            &convert_nfkc,
        );
    }
    if options.kanji_variants {
        run(
            &mut seeds,
            &mut variants,
            NormalizationRule::KanjiVariant,
            Triggers::KANJI_VARIANT,
            &convert_kanji_variants,
        );
    }
    if options.halfwidth_katakana {
        run(
            &mut seeds,
            &mut variants,
            NormalizationRule::HalfwidthKatakana,
            Triggers::HALFWIDTH,
            &convert_halfwidth_katakana,
        );
    }
    if options.combining_voicing {
        run(
            &mut seeds,
            &mut variants,
            NormalizationRule::CombiningVoicing,
            Triggers::VOICING,
            &convert_combining_voicing,
        );
    }
    if options.katakana_to_hiragana {
        run(
            &mut seeds,
            &mut variants,
            NormalizationRule::KatakanaToHiragana,
            Triggers::KATAKANA,
            &|current| convert_katakana_to_hiragana(current, options.kana_script_boundary),
        );
    }
    if options.iteration_marks {
        run(
            &mut seeds,
            &mut variants,
            NormalizationRule::IterationMarks,
            Triggers::ITERATION,
            &convert_iteration_marks,
        );
    }
    if options.emphatic_sequences {
        run(
            &mut seeds,
            &mut variants,
            NormalizationRule::EmphaticSequence,
            Triggers::EMPHATIC,
            &convert_emphatic_sequences,
        );
    }

    if variants.len() >= max_variants {
        variants.truncate(max_variants);
        return variants;
    }
    // Unlike the fixed stages, width, middle-dot, numeral and long-vowel variants are emitted directly without
    // multiplying every downstream seed stage. Index a long list to avoid scanning all previous spellings while
    // retaining cheaper traces of repeated spellings.
    let mut indices: Option<FxHashMap<String, usize>> = None;
    let mut push = |list: &mut Vec<NormalizedVariant>, seed: &Seed, word: String, rule| {
        if indices.is_none() && list.len() >= INDEXED_VARIANTS {
            indices = Some(
                list.iter()
                    .enumerate()
                    .map(|(index, variant)| (variant.word.clone(), index))
                    .collect(),
            );
        }
        let steps = seed.steps_to(&word, rule);
        push_variant(source, list, word, steps, weighted, indices.as_mut());
        list.len() == max_variants
    };
    if options.nfkc {
        for seed in &seeds {
            if seed.triggers.has(Triggers::ALPHANUMERIC)
                && !seed.is_converted_katakana()
                && !seed
                    .steps
                    .iter()
                    .any(|step| step.rule == NormalizationRule::Nfkc)
                && let Some(word) = convert_fullwidth_alphanumeric(&seed.word)
                && push(
                    &mut variants,
                    seed,
                    word,
                    NormalizationRule::FullwidthAlphanumeric,
                )
            {
                return variants;
            }
            if seed.triggers.has(Triggers::MIDDLE_DOT)
                && let Some(word) = convert_middle_dots(&seed.word)
                && push(&mut variants, seed, word, NormalizationRule::MiddleDot)
            {
                return variants;
            }
        }
    }
    if options.kanji_variants {
        for seed in &seeds {
            if !seed
                .triggers
                .has(Triggers::ALPHANUMERIC.with(Triggers::COUNTER))
                || seed.is_converted_katakana()
            {
                continue;
            }
            for word in convert_kanji_numerals(&seed.word) {
                if push(&mut variants, seed, word, NormalizationRule::KanjiNumeral) {
                    return variants;
                }
            }
        }
    }
    if options.prolonged_sound {
        for seed in &seeds {
            if !seed.triggers.has(Triggers::PROLONGED) {
                continue;
            }
            for word in convert_prolonged_sound(&seed.word) {
                if push(&mut variants, seed, word, NormalizationRule::ProlongedSound) {
                    return variants;
                }
            }
        }
    }

    // Append the reverse spelling after the existing variants so their trace order stays stable.
    if options.hiragana_to_katakana {
        for seed in &seeds {
            if !seed.triggers.has(Triggers::HIRAGANA)
                || seed.is_converted_katakana()
                || seed.word.chars().count() < options.hiragana_to_katakana_min_chars() as usize
            {
                continue;
            }
            if let Some(word) =
                convert_hiragana_to_katakana(&seed.word, options.kana_script_boundary)
                && push(
                    &mut variants,
                    seed,
                    word,
                    NormalizationRule::HiraganaToKatakana,
                )
            {
                return variants;
            }
        }
    }

    variants
}

/// Variants a linear search still finds faster than a hash index with a copy of every spelling.
const INDEXED_VARIANTS: usize = 32;

fn convert_hiragana_to_katakana(input: &str, keep_script_boundary: bool) -> Option<String> {
    if !input
        .chars()
        .any(|ch| matches!(ch, 'ぁ'..='ゖ' | 'ゝ'..='ゞ'))
    {
        return None;
    }
    let mut output = String::with_capacity(input.len());
    let mut previous = None;
    for ch in input.chars() {
        // Hiragana followed by katakana is a word boundary (で|カンタ, 急いで|タクシー).
        if keep_script_boundary && previous.is_some_and(is_hiragana) && is_katakana(ch) {
            return None;
        }
        previous = Some(ch);
        let converted = match ch {
            'ぁ'..='ゖ' | 'ゝ'..='ゞ' => char::from_u32(ch as u32 + 0x60)?,
            _ => ch,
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
        '\u{ff65}' => '・',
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
        .any(|ch| matches!(ch, '\u{3099}'..='\u{309c}' | '\u{ff9e}'..='\u{ff9f}'))
    {
        return None;
    }
    let mut chars = input.chars().peekable();
    let mut output = String::with_capacity(input.len());
    let mut changed = false;
    while let Some(ch) = chars.next() {
        let combined = match chars.peek().copied() {
            Some('\u{3099}' | '\u{309b}' | '\u{ff9e}') => apply_dakuten(ch),
            Some('\u{309a}' | '\u{309c}' | '\u{ff9f}') => apply_handakuten(ch),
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
        .any(|ch| matches!(ch, '\u{30a1}'..='\u{30f4}' | 'ヽ' | 'ヾ'))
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
            // Keep small ヵ/ヶ (U+30F5..=U+30F6) as katakana: dictionaries almost never store ゕ/ゖ.
            '\u{30a1}'..='\u{30f4}' => char::from_u32(ch as u32 - 0x60).unwrap_or(ch),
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
        matches!(ch, '\u{ff61}'..='\u{ff9f}' | '\u{3099}'..='\u{309c}')
            || is_nfkc_stable(ch)
            || unicode_normalization::is_nfkc_quick(std::iter::once(ch))
                == unicode_normalization::IsNormalized::Yes
    }) {
        return None;
    }
    let mut output = String::with_capacity(input.len());
    for ch in input.chars() {
        if matches!(ch, '\u{ff61}'..='\u{ff9f}' | '\u{3099}'..='\u{309c}') {
            output.push(ch);
        } else {
            output.extend(std::iter::once(ch).nfkc());
        }
    }
    (output != input).then_some(output)
}

/// Maps half-width ASCII alphanumerics to full-width so modern text matches JMdict/EDICT headwords
/// (Tシャツ → Ｔシャツ, 3D → ３Ｄ, NHK → ＮＨＫ, 3人 → ３人). Skips single-char ASCII (q → ｑ) and
/// pure ASCII digits (12345 → １２) so plain letters and numbers do not match alphabet/digit entries.
/// ASCII, hiragana, katakana and CJK unified ideographs, which NFKC leaves as they are. Japanese text is almost all of
/// these, and the range check spares the Unicode table lookup of `is_nfkc_quick` for each character.
fn is_nfkc_stable(ch: char) -> bool {
    ch.is_ascii()
        || matches!(ch, '\u{3041}'..='\u{3096}' | '\u{30a1}'..='\u{30fa}' | 'ー' | '\u{4e00}'..='\u{9fff}')
}

fn convert_fullwidth_alphanumeric(input: &str) -> Option<String> {
    let len = input.chars().count();
    if !(2..=12).contains(&len)
        || !input.chars().any(|ch| ch.is_ascii_alphanumeric())
        || input.chars().all(|ch| ch.is_ascii_digit())
    {
        return None;
    }
    let output: String = input
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() {
                char::from_u32(ch as u32 + 0xFEE0).unwrap_or(ch)
            } else {
                ch
            }
        })
        .collect();
    (output != input).then_some(output)
}

/// Removes internal ・ or ゠ separators (コカ・コーラ → コカコーラ, イラン゠イラク → イランイラク).
fn convert_middle_dots(input: &str) -> Option<String> {
    let mut chars = input.chars();
    let first = chars.next()?;
    let last = chars.next_back().unwrap_or(first);
    if matches!(first, '・' | '゠') || matches!(last, '・' | '゠') || input.chars().count() > 16
    {
        return None;
    }
    if !input.chars().any(|ch| matches!(ch, '・' | '゠')) {
        return None;
    }
    let output: String = input
        .chars()
        .filter(|&ch| !matches!(ch, '・' | '゠'))
        .collect();
    (!output.is_empty() && output != input).then_some(output)
}

/// Maps Arabic numerals in Japanese compounds to positional kanji numerals (2人 → 二人, 20歳 → 二十歳, 100円 → 百円)
/// and expands ヶ/ヵ/か/カ/箇 counter spellings (1ヵ月 → 一ヶ月, 一か月, 一箇月).
fn convert_kanji_numerals(input: &str) -> Vec<String> {
    if input.chars().count() > 10 {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut push = |candidate: String| {
        if candidate != input && !out.contains(&candidate) {
            out.push(candidate);
        }
    };
    if let Some(kanji) = convert_arabic_to_kanji_numeral(input) {
        for variant in convert_counter_markers(&kanji) {
            push(variant);
        }
        push(kanji);
    }
    for variant in convert_counter_markers(input) {
        push(variant);
    }
    out
}

fn convert_arabic_to_kanji_numeral(input: &str) -> Option<String> {
    if !input.chars().any(|ch| ch.is_ascii_digit())
        || !input
            .chars()
            .any(|ch| is_kanji(ch) || is_hiragana(ch) || is_katakana(ch))
    {
        return None;
    }
    let mut output = String::with_capacity(input.len() + 6);
    let mut chars = input.chars().peekable();
    let mut changed = false;
    while let Some(ch) = chars.next() {
        if ch.is_ascii_digit() {
            let mut digits = String::new();
            digits.push(ch);
            while chars.peek().is_some_and(char::is_ascii_digit) {
                digits.push(chars.next().unwrap());
            }
            if !digits.starts_with('0')
                && digits.len() <= 4
                && let Ok(value) = digits.parse::<u16>()
                && (1..=9999).contains(&value)
            {
                push_kanji_number(&mut output, value);
                changed = true;
            } else {
                output.push_str(&digits);
            }
        } else {
            output.push(ch);
        }
    }
    changed.then_some(output)
}

fn push_kanji_number(out: &mut String, mut value: u16) {
    const DIGITS: [char; 10] = ['〇', '一', '二', '三', '四', '五', '六', '七', '八', '九'];
    for (unit, mark) in [(1000, '千'), (100, '百'), (10, '十')] {
        let q = value / unit;
        value %= unit;
        if q > 0 {
            if q > 1 {
                out.push(DIGITS[q as usize]);
            }
            out.push(mark);
        }
    }
    if value > 0 {
        out.push(DIGITS[value as usize]);
    }
}

fn convert_counter_markers(input: &str) -> Vec<String> {
    if !input
        .chars()
        .any(|ch| matches!(ch, 'ヶ' | 'ヵ' | 'か' | 'カ' | '箇'))
    {
        return Vec::new();
    }
    let chars: Vec<char> = input.chars().collect();
    if chars.len() < 3 {
        return Vec::new();
    }
    let Some(pos) = (1..chars.len() - 1).find(|&i| {
        matches!(chars[i], 'ヶ' | 'ヵ' | 'か' | 'カ' | '箇')
            && is_quantifier_head(chars[i - 1])
            && matches!(chars[i + 1], '月' | '所' | '国' | '國' | '年' | '条' | '條')
    }) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for replacement in ['ヶ', 'か', '箇'] {
        if replacement != chars[pos] {
            let mut variant = chars.clone();
            variant[pos] = replacement;
            out.push(variant.into_iter().collect());
        }
    }
    out
}

fn is_quantifier_head(ch: char) -> bool {
    ch.is_ascii_digit()
        || matches!(
            ch,
            '〇' | '一'
                | '二'
                | '三'
                | '四'
                | '五'
                | '六'
                | '七'
                | '八'
                | '九'
                | '十'
                | '百'
                | '千'
                | '万'
                | '数'
                | '何'
                | '幾'
        )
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

/// Explicit vowel stretch marks. A small っ is an emphatic consonant and can occur inside an expression (いっつも).
pub(crate) fn is_vowel_stretch(ch: char) -> bool {
    matches!(
        ch,
        'ー' | '〜'
            | '～'
            | '~'
            | 'ぁ'
            | 'ぃ'
            | 'ぅ'
            | 'ぇ'
            | 'ぉ'
            | 'ァ'
            | 'ィ'
            | 'ゥ'
            | 'ェ'
            | 'ォ'
    )
}

/// Collapses runs of the same っ/ッ/ー, uncombined ゛ after kana, 〜/～/~ after kana, small vowels (すごぉい, スゴォイ),
/// and runs of 2+ matching full vowels (すごおおおい, おおおおきい, ヤバアアイ) into ー.
fn convert_emphatic_sequences(input: &str) -> Option<String> {
    if !input.chars().any(|ch| {
        is_vowel_stretch(ch)
            || matches!(
                ch,
                'っ' | 'ッ'
                    | '\u{309b}'
                    | 'あ'
                    | 'い'
                    | 'う'
                    | 'え'
                    | 'お'
                    | 'ア'
                    | 'イ'
                    | 'ウ'
                    | 'エ'
                    | 'オ'
            )
    }) {
        return None;
    }
    let chars: Vec<char> = input.chars().collect();
    let mut output = String::with_capacity(input.len());
    let mut prev: Option<char> = None;
    let mut last_vowel: Option<char> = None;
    let mut index = 0;
    while index < chars.len() {
        let raw = chars[index];
        if raw == '\u{309b}' && prev.is_some_and(is_kana) {
            index += 1;
            continue;
        }
        let is_full_hira_vowel = matches!(raw, 'あ' | 'い' | 'う' | 'え' | 'お');
        let is_full_kata_vowel = matches!(raw, 'ア' | 'イ' | 'ウ' | 'エ' | 'オ');
        if (is_full_hira_vowel || is_full_kata_vowel)
            && prev.is_some_and(|p| {
                p == 'ー'
                    || (is_full_hira_vowel && is_hiragana(p))
                    || (is_full_kata_vowel && is_katakana(p))
            })
            && last_vowel == kana_vowel(raw)
            && chars.get(index + 1) == Some(&raw)
        {
            while chars.get(index) == Some(&raw) {
                index += 1;
            }
            if prev != Some('ー') {
                output.push('ー');
                prev = Some('ー');
            }
            continue;
        }
        let ch = match raw {
            '〜' | '～' | '~' if prev.is_some_and(is_kana) => 'ー',
            'ぁ' | 'ぃ' | 'ぅ' | 'ぇ' | 'ぉ'
                if prev.is_some_and(|p| is_hiragana(p) || p == 'ー')
                    && last_vowel == kana_vowel(raw) =>
            {
                'ー'
            }
            'ァ' | 'ィ' | 'ゥ' | 'ェ' | 'ォ'
                if prev.is_some_and(|p| is_katakana(p) || p == 'ー')
                    && last_vowel == kana_vowel(raw) =>
            {
                'ー'
            }
            _ => raw,
        };
        index += 1;
        if matches!(ch, 'っ' | 'ッ' | 'ー') && prev == Some(ch) {
            continue;
        }
        if ch != 'ー' {
            last_vowel = kana_vowel(ch);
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

pub(crate) fn is_katakana(ch: char) -> bool {
    matches!(ch, '\u{30a1}'..='\u{30fa}')
}

/// True when `span` ends at EOF, punctuation, or whitespace rather than before another kana/kanji character.
pub(crate) fn is_word_end(text: &str, span: Utf8Span) -> bool {
    !text[span.end().get()..]
        .chars()
        .next()
        .is_some_and(|ch| is_hiragana(ch) || is_katakana(ch) || is_kanji(ch))
}

/// True when `span` does not split an ASCII alphanumeric token on either edge (e.g. `q` or `am` inside `qzxvw`/`america`).
pub(crate) fn has_ascii_word_boundaries(text: &str, span: Utf8Span) -> bool {
    let source = &text[span.range()];
    let left_split = source
        .chars()
        .next()
        .is_some_and(|ch| ch.is_ascii_alphanumeric())
        && text[..span.start().get()]
            .chars()
            .next_back()
            .is_some_and(|ch| ch.is_ascii_alphanumeric());
    let right_split = source
        .chars()
        .next_back()
        .is_some_and(|ch| ch.is_ascii_alphanumeric())
        && text[span.end().get()..]
            .chars()
            .next()
            .is_some_and(|ch| ch.is_ascii_alphanumeric());
    !left_split && !right_split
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

fn kana_vowel(ch: char) -> Option<char> {
    let hira = if is_katakana(ch) && ('\u{30a1}'..='\u{30f6}').contains(&ch) {
        char::from_u32(ch as u32 - 0x60)?
    } else {
        ch
    };
    hiragana_vowel(hira)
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
    /// The triggers must not lose or reorder a single variant of a pipeline that runs every converter.
    #[test]
    fn triggers_match_the_full_pipeline() {
        use super::{NormalizationOptions, NormalizedVariant, Triggers, expand, expand_full};
        let options = NormalizationOptions::default();
        let plain = |found: Vec<NormalizedVariant>| {
            found
                .into_iter()
                .map(|v| (v.word, v.steps))
                .collect::<Vec<_>>()
        };
        let check = |source: &str| {
            for weighted in [false, true] {
                assert_eq!(
                    plain(expand(source, &options, weighted, 64)),
                    plain(expand_full(
                        source,
                        Triggers::ALL,
                        |_| Triggers::ALL,
                        &options,
                        weighted,
                        64
                    )),
                    "{source:?}"
                );
            }
        };
        // Each scalar alone and beside the neighbours that context-dependent rules look at, over the BMP and the
        // supplementary blocks with compatibility mappings or variation selectors.
        let scalars = [
            0..=0xFFFF,
            0x1D400..=0x1F2FF,
            0x2F800..=0x2FA1F,
            0xE0100..=0xE01EF,
        ];
        for ch in scalars.into_iter().flatten().filter_map(char::from_u32) {
            for before in ["", "あ", "一"] {
                check(&format!("{before}{ch}"));
                check(&format!("{before}{ch}{ch}月"));
            }
        }
        // Every short combination of the characters that trigger or gate a rule, mixed with ordinary text.
        let alphabet: Vec<char> = "あいうえおかきっつゝゞぁぇアイウカッァヶヵ箇ーー〜～~゛\u{3099}ﾞｶ・゠々一二数月年国國萬万日本aZ3\u{fe00}。"
            .chars()
            .collect();
        for &a in &alphabet {
            for &b in &alphabet {
                for &c in &alphabet {
                    check(&[a, b, c].iter().collect::<String>());
                }
            }
        }
    }

    use super::*;

    #[test]
    fn the_trigger_map_gives_each_fragment_its_own_triggers() {
        let text = "数か月、すごおおいッッ1ヶ所ｶﾞ〜々國";
        let bounds: Vec<usize> = text
            .char_indices()
            .map(|(at, _)| at)
            .chain([text.len()])
            .collect();
        let spans: Vec<Utf8Span> = bounds[2..]
            .iter()
            .flat_map(|&end| bounds[2..].iter().map(move |&start| (start, end)))
            .filter(|(start, end)| start < end)
            .map(|(start, end)| Utf8Span::new(text, start..end).unwrap())
            .collect();
        let map = TriggerMap::new(text, &spans);
        for span in spans {
            let fragment = &text[span.range()];
            assert!(map.of(span) == Triggers::of(fragment), "{fragment}");
        }
    }

    #[test]
    fn the_nfkc_stable_ranges_agree_with_the_unicode_table() {
        let stable = (0..=0x10ffff)
            .filter_map(char::from_u32)
            .filter(|&ch| is_nfkc_stable(ch));
        for ch in stable {
            assert_eq!(
                unicode_normalization::is_nfkc_quick(std::iter::once(ch)),
                unicode_normalization::IsNormalized::Yes,
                "{ch:?}"
            );
        }
    }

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
        let mut seeds = vec![Seed {
            word: "source".into(),
            steps: Vec::new(),
            triggers: Triggers::ALL,
        }];
        let mut variants = Vec::new();
        stage(
            "source",
            &mut seeds,
            &mut variants,
            (NormalizationRule::ProlongedSound, Triggers::ALL),
            |_| Triggers::ALL,
            true,
            |word| (word == "source").then(|| "same".into()),
        );
        stage(
            "source",
            &mut seeds,
            &mut variants,
            (NormalizationRule::Nfkc, Triggers::ALL),
            |_| Triggers::ALL,
            true,
            |word| (word == "source").then(|| "same".into()),
        );
        stage(
            "source",
            &mut seeds,
            &mut variants,
            (NormalizationRule::IterationMarks, Triggers::ALL),
            |_| Triggers::ALL,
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
        assert_eq!(convert_katakana_to_hiragana("一ヶ月", true), None);
        assert_eq!(convert_katakana_to_hiragana("数ヵ月", true), None);
        assert_eq!(
            convert_katakana_to_hiragana("カタカナヶ", true).as_deref(),
            Some("かたかなヶ")
        );
        assert_eq!(
            convert_hiragana_to_katakana("大ばか", true).as_deref(),
            Some("大バカ")
        );
        assert_eq!(
            convert_hiragana_to_katakana("ゴミばこ", true).as_deref(),
            Some("ゴミバコ")
        );
        assert_eq!(convert_hiragana_to_katakana("でカンタ", true), None);
    }

    #[test]
    fn emphatic_sokuon_respects_word_boundaries_and_length_caps() {
        let options = NormalizationOptions::default();
        let sentence = "手段はうっている";
        let span = Utf8Span::new(sentence, 6..15).unwrap(); // "はうっ" before "ている"
        let words: Vec<_> = emphatic_sokuon_variants(sentence, span, &options, false, 16)
            .into_iter()
            .map(|v| v.word)
            .collect();
        assert!(
            !words.contains(&"はう".to_owned()),
            "mid-word っ before て must not strip as trailing glottal stop: {words:?}"
        );

        let exclaim = "行くっ！";
        let span = Utf8Span::new(exclaim, 0..9).unwrap();
        let words: Vec<_> = emphatic_sokuon_variants(exclaim, span, &options, false, 16)
            .into_iter()
            .map(|v| v.word)
            .collect();
        assert!(words.contains(&"行く".to_owned()), "{words:?}");

        let stretched = "すっごーい";
        let span = Utf8Span::new(stretched, 0..stretched.len()).unwrap();
        let words: Vec<_> = emphatic_sokuon_variants(stretched, span, &options, false, 16)
            .into_iter()
            .map(|v| v.word)
            .collect();
        assert!(words.contains(&"すごい".to_owned()), "{words:?}");
    }

    #[test]
    fn kanji_numerals_convert_japanese_counters_and_skip_plain_or_latin_numbers() {
        assert_eq!(convert_kanji_numerals("2人"), vec!["二人"]);
        assert_eq!(convert_kanji_numerals("20歳"), vec!["二十歳"]);
        assert_eq!(convert_kanji_numerals("1000円"), vec!["千円"]);
        assert_eq!(convert_kanji_numerals("1万円"), vec!["一万円"]);
        assert!(convert_kanji_numerals("1ヵ月").contains(&"一ヶ月".to_owned()));
        assert!(convert_kanji_numerals("1ヵ月").contains(&"一か月".to_owned()));
        assert!(convert_kanji_numerals("1ヵ月").contains(&"一箇月".to_owned()));
        assert!(convert_kanji_numerals("3D").is_empty());
        assert!(convert_kanji_numerals("2026").is_empty());
        assert!(convert_kanji_numerals("05人").is_empty());
    }

    #[test]
    fn fullwidth_alphanumeric_skips_pure_ascii_digits_and_long_spans() {
        assert_eq!(
            convert_fullwidth_alphanumeric("Tシャツ").as_deref(),
            Some("Ｔシャツ")
        );
        assert_eq!(
            convert_fullwidth_alphanumeric("3D").as_deref(),
            Some("３Ｄ")
        );
        assert_eq!(
            convert_fullwidth_alphanumeric("3人").as_deref(),
            Some("３人")
        );
        assert_eq!(convert_fullwidth_alphanumeric("12"), None);
        assert_eq!(convert_fullwidth_alphanumeric("12345"), None);
        assert_eq!(convert_fullwidth_alphanumeric("9"), None);
        assert_eq!(convert_fullwidth_alphanumeric("q"), None);
        assert_eq!(convert_fullwidth_alphanumeric("1234567890123人"), None);
        let latin = "qzxvwを読む";
        assert!(!has_ascii_word_boundaries(
            latin,
            Utf8Span::new(latin, 0..2).unwrap()
        ));
        assert!(has_ascii_word_boundaries(
            latin,
            Utf8Span::new(latin, 0..5).unwrap()
        ));
    }
}
