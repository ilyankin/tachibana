//! Conjugation rules, applicability guards and cached optional rule groups.

use super::{Inflection, InflectionClass, Inflections, Node, RuleSet};
use crate::language::inflection::{MASU, NASAL_ENDINGS, PAST, SOKUON_ENDINGS, TE, VOICED_I_ENDING};
use crate::language::normalize::{is_kanji, is_katakana};
use std::sync::OnceLock;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Prefix {
    None,
    /// Polite prefix お or 御 before a kanji-headed verb 連用形 (お読みになる, 御待ちください).
    PoliteO,
    /// Polite prefix ご, 御 or お before an all-kanji suru-noun (ご確認ください, 御説明いたす, お電話する).
    PoliteSuru,
}

#[derive(Clone, Copy)]
enum Guard {
    None,
    RegularKu,
    RegularU,
    AruNegative,
    Adjective,
    /// An Ichidan stem ends in an i/e-row kana or a kanji (見, 寝).
    IchidanStem,
    /// The stem is longer than one kana: -んな after み, そ, あ is みんな, そんな, あんな.
    LongStem,
    /// Combines `LongStem` and `Adjective`: -み/-め reject 1-kana stems (よみ, いみ, よめ, なめ) and いい.
    LongAdjective,
    /// Combines `LongAdjective` with a word-end boundary: exclamatory っ → い (すごっ！) must not fire mid-word.
    WordEndAdjective,
    /// Non-empty kanji/katakana suru-noun stem (勉強出来る, アクセス出来る): rejects standalone 出来る and が出来る.
    SuruNounStem,
    /// The whole word matches the suffix: standalone くれ/呉れ must not match 遅れ or 隠れ.
    Exact,
}

/// The word a rule takes apart.
#[derive(Clone, Copy)]
enum Input {
    /// A written form that ends in an ending of the word's own class (た, ます, ば, ん): the text itself, or the text
    /// before だろう or です.
    Ending,
    /// A plain form of an auxiliary that conjugates as this class: ている as Ichidan, てしまう as Godan, たい and ない
    /// as i-adjectives.
    Auxiliary(InflectionClass),
}

const ADJECTIVE_AUXILIARY: Input = Input::Auxiliary(InflectionClass::IAdjective);
const ICHIDAN_AUXILIARY: Input = Input::Auxiliary(InflectionClass::Ichidan);
const GODAN_AUXILIARY: Input = Input::Auxiliary(InflectionClass::Godan);
const SURU_AUXILIARY: Input = Input::Auxiliary(InflectionClass::Suru);
const KURU_AUXILIARY: Input = Input::Auxiliary(InflectionClass::Kuru);

#[derive(Default)]
struct TrieNode {
    edges: Vec<(char, u16)>,
    rules: Vec<u16>,
    ending_classes: u8,
    aux_classes: u8,
    inflections: u128,
}

impl TrieNode {
    fn add_rule_masks(&mut self, rule: &Rule) {
        match rule.input {
            Input::Ending => self.ending_classes |= 1u8 << (rule.class as u8),
            Input::Auxiliary(c) => self.aux_classes |= 1u8 << (c as u8),
        }
        self.inflections |= Inflections::bit(rule.inflection);
    }

    fn accepts_subtree(&self, parent: &Node) -> bool {
        let Some(class) = parent.class else {
            return true;
        };
        let class_bit = 1u8 << (class as u8);
        let class_ok = (parent.written && (self.ending_classes & class_bit) != 0)
            || (self.aux_classes & class_bit) != 0;
        class_ok && (self.inflections & parent.inner.0) != 0
    }
}

pub(super) struct RuleTrie {
    rules: Vec<Rule>,
    nodes: Vec<TrieNode>,
}

impl RuleTrie {
    fn new(rules: Vec<Rule>) -> Self {
        let mut nodes = vec![TrieNode::default()];
        for (rule_idx, rule) in rules.iter().enumerate() {
            let mut cursor = 0usize;
            nodes[0].add_rule_masks(rule);
            for ch in rule.suffix.chars().rev() {
                let next = match nodes[cursor]
                    .edges
                    .iter()
                    .find(|&&(c, _)| c == ch)
                    .map(|&(_, next)| next as usize)
                {
                    Some(next) => next,
                    None => {
                        let next = nodes.len();
                        nodes.push(TrieNode::default());
                        nodes[cursor].edges.push((ch, next as u16));
                        next
                    }
                };
                cursor = next;
                nodes[cursor].add_rule_masks(rule);
            }
            nodes[cursor].rules.push(rule_idx as u16);
        }
        for node in &mut nodes {
            node.edges.sort_unstable_by_key(|&(ch, _)| ch);
        }
        Self { rules, nodes }
    }

    pub(super) fn match_node(&self, parent: &Node, out: &mut Vec<u16>) {
        out.clear();
        if !self.nodes[0].accepts_subtree(parent) {
            return;
        }
        let mut cursor = 0usize;
        for &rule_idx in &self.nodes[0].rules {
            if self.rules[rule_idx as usize].accepts(parent) {
                out.push(rule_idx);
            }
        }
        for ch in parent.word.chars().rev() {
            let Ok(edge_idx) = self.nodes[cursor]
                .edges
                .binary_search_by_key(&ch, |&(c, _)| c)
            else {
                break;
            };
            let next = self.nodes[cursor].edges[edge_idx].1 as usize;
            if !self.nodes[next].accepts_subtree(parent) {
                break;
            }
            cursor = next;
            for &rule_idx in &self.nodes[cursor].rules {
                if self.rules[rule_idx as usize].accepts(parent) {
                    out.push(rule_idx);
                }
            }
        }
        if out.len() > 1 {
            out.sort_unstable();
        }
    }

    pub(super) fn rule(&self, index: u16) -> &Rule {
        &self.rules[index as usize]
    }
}

pub(super) struct Rule {
    suffix: String,
    replacement: &'static str,
    pub(super) class: InflectionClass,
    pub(super) inflection: Inflection,
    input: Input,
    empty_stem: bool,
    /// Produced node matches lexical dictionary entries directly and does not chain further inflections.
    pub(super) leaf: bool,
    guard: Guard,
    prefix: Prefix,
}

impl Rule {
    fn new(
        suffix: impl Into<String>,
        replacement: &'static str,
        class: InflectionClass,
        inflection: Inflection,
    ) -> Self {
        Self::with_input(suffix, replacement, class, inflection, Input::Ending)
    }

    fn with_input(
        suffix: impl Into<String>,
        replacement: &'static str,
        class: InflectionClass,
        inflection: Inflection,
        input: Input,
    ) -> Self {
        Self {
            suffix: suffix.into(),
            replacement,
            class,
            inflection,
            input,
            empty_stem: matches!(class, InflectionClass::Suru | InflectionClass::Kuru),
            leaf: false,
            guard: Guard::None,
            prefix: Prefix::None,
        }
    }

    /// The word as written takes any rule; a word some rule produced takes a rule for its class and for a form
    /// that may stand inside the one taken apart before.
    fn accepts(&self, parent: &Node) -> bool {
        let Some(class) = parent.class else {
            return true;
        };
        let input = match self.input {
            Input::Ending if parent.written => self.class,
            Input::Ending => return false,
            Input::Auxiliary(class) => class,
        };
        class == input && parent.inner.contains(self.inflection)
    }

    pub(super) fn apply(&self, parent: &Node) -> Option<String> {
        let raw_stem = &parent.word[..parent.word.len() - self.suffix.len()];
        let stem = match self.prefix {
            Prefix::None => raw_stem,
            Prefix::PoliteO => {
                let rest = raw_stem
                    .strip_prefix('お')
                    .or_else(|| raw_stem.strip_prefix('御'))?;
                if !rest.chars().next().is_some_and(is_kanji) {
                    return None;
                }
                rest
            }
            Prefix::PoliteSuru => {
                let rest = raw_stem
                    .strip_prefix('ご')
                    .or_else(|| raw_stem.strip_prefix('御'))
                    .or_else(|| raw_stem.strip_prefix('お'))?;
                if rest.is_empty() || !rest.chars().all(is_kanji) {
                    return None;
                }
                rest
            }
        };
        if stem.is_empty() && !self.empty_stem {
            return None;
        }
        if self.prefix == Prefix::None && self.suffix == self.replacement {
            return None;
        }
        match self.guard {
            Guard::IchidanStem => {
                if !stem.chars().last().is_some_and(|last| {
                    "いきぎしじちぢにひびぴみりえけげせぜてでねへべぺめれ".contains(last)
                        || ('\u{4E00}'..='\u{9FFF}').contains(&last)
                }) {
                    return None;
                }
            }
            Guard::LongStem | Guard::LongAdjective | Guard::WordEndAdjective => {
                if matches!(self.guard, Guard::WordEndAdjective) && !parent.at_word_end {
                    return None;
                }
                let mut chars = stem.chars();
                let kana = |ch: char| ('\u{3041}'..='\u{30FF}').contains(&ch);
                if chars.next().is_some_and(kana) && chars.next().is_none() {
                    return None;
                }
            }
            Guard::SuruNounStem => {
                if !stem
                    .chars()
                    .last()
                    .is_some_and(|ch| is_kanji(ch) || is_katakana(ch))
                {
                    return None;
                }
            }
            Guard::Exact if !stem.is_empty() => return None,
            _ => {}
        }
        let to = format!("{stem}{}", self.replacement);
        if to.is_empty() {
            return None;
        }
        let excluded = match self.guard {
            Guard::None
            | Guard::IchidanStem
            | Guard::LongStem
            | Guard::SuruNounStem
            | Guard::Exact => false,
            // 深めていた is the past of 深めている, not of a く-verb 深めてく: -てく has its own rules.
            Guard::RegularKu => ["行く", "いく", "往く", "逝く", "ゆく", "てく", "でく"]
                .iter()
                .any(|end| to.ends_with(end)),
            Guard::RegularU => [
                "問う",
                "請う",
                "乞う",
                "恋う",
                "訪う",
                "厭う",
                "宣う",
                "曰う",
                "給う",
                "賜う",
                "揺蕩う",
            ]
            .iter()
            .any(|end| to.ends_with(end)),
            Guard::AruNegative => ["ある", "有る", "在る"].iter().any(|end| to.ends_with(end)),
            Guard::Adjective | Guard::LongAdjective | Guard::WordEndAdjective => {
                matches!(to.as_str(), "いい" | "かっこいい" | "格好いい")
            }
        };
        if excluded {
            return None;
        }
        Some(to)
    }
}

const GODAN_I_ROW: [(&str, &str); 9] = [
    ("い", "う"),
    ("き", "く"),
    ("ぎ", "ぐ"),
    ("し", "す"),
    ("ち", "つ"),
    ("に", "ぬ"),
    ("び", "ぶ"),
    ("み", "む"),
    ("り", "る"),
];

const GODAN_A_ROW: [(&str, &str); 9] = [
    ("わ", "う"),
    ("か", "く"),
    ("が", "ぐ"),
    ("さ", "す"),
    ("た", "つ"),
    ("な", "ぬ"),
    ("ば", "ぶ"),
    ("ま", "む"),
    ("ら", "る"),
];

const GODAN_E_ROW: [(&str, &str); 9] = [
    ("え", "う"),
    ("け", "く"),
    ("げ", "ぐ"),
    ("せ", "す"),
    ("て", "つ"),
    ("ね", "ぬ"),
    ("べ", "ぶ"),
    ("め", "む"),
    ("れ", "る"),
];

const GODAN_O_ROW: [(&str, &str); 9] = [
    ("お", "う"),
    ("こ", "く"),
    ("ご", "ぐ"),
    ("そ", "す"),
    ("と", "つ"),
    ("の", "ぬ"),
    ("ぼ", "ぶ"),
    ("も", "む"),
    ("ろ", "る"),
];

const HONORIFIC_MASU_VERBS: [&str; 10] = [
    "いらっしゃる",
    "おっしゃる",
    "仰る",
    "仰有る",
    "なさる",
    "為さる",
    "くださる",
    "下さる",
    "ござる",
    "御座る",
];

fn push_honorific_masu_ending(rules: &mut Vec<Rule>, ending: &str, reason: Inflection) {
    for verb in HONORIFIC_MASU_VERBS {
        let mut rule = Rule::new(
            format!("{}い{ending}", verb.trim_end_matches('る')),
            verb,
            InflectionClass::Godan,
            reason,
        );
        rule.empty_stem = true;
        rules.push(rule);
    }
}

fn push_suru_kanji_rule(
    rules: &mut Vec<Rule>,
    suffix: impl Into<String>,
    reason: Inflection,
    input: Input,
) {
    rules.push(Rule::with_input(
        suffix,
        "為る",
        InflectionClass::Suru,
        reason,
        input,
    ));
}

fn push_irregular_rules(
    rules: &mut Vec<Rule>,
    suru_suffix: String,
    zuru_suffix: String,
    kuru_kana: String,
    kuru_kanji: String,
    reason: Inflection,
    input: Input,
) {
    use InflectionClass::{Kuru, Suru, Zuru};
    rules.push(Rule::with_input(
        suru_suffix.clone(),
        "する",
        Suru,
        reason,
        input,
    ));
    let mut noun = Rule::with_input(suru_suffix, "", Suru, reason, input);
    noun.empty_stem = false;
    rules.push(noun);
    rules.push(Rule::with_input(zuru_suffix, "ずる", Zuru, reason, input));
    rules.push(Rule::with_input(kuru_kana, "くる", Kuru, reason, input));
    rules.push(Rule::with_input(kuru_kanji, "来る", Kuru, reason, input));
}

fn push_renyokei_rules(rules: &mut Vec<Rule>, ending: &str, reason: Inflection, input: Input) {
    use InflectionClass::{Godan, Ichidan};
    rules.push(Rule::with_input(ending, "る", Ichidan, reason, input));
    for (stem, lemma) in GODAN_I_ROW {
        rules.push(Rule::with_input(
            format!("{stem}{ending}"),
            lemma,
            Godan,
            reason,
            input,
        ));
    }
    push_irregular_rules(
        rules,
        format!("し{ending}"),
        format!("じ{ending}"),
        format!("き{ending}"),
        format!("来{ending}"),
        reason,
        input,
    );
    if !ending.is_empty() {
        push_suru_kanji_rule(rules, format!("為{ending}"), reason, input);
    }
}

/// Honorific verbs whose polite stem is い, not り: いらっしゃいます, なさいませ, くださいました, ございます.
/// The imperative drops ます as well: いらっしゃい, なさい, ください. The whole word is the suffix, so the stem is empty.
fn push_honorific_rules(rules: &mut Vec<Rule>) {
    use Inflection::*;
    use InflectionClass::Godan;
    for verb in HONORIFIC_MASU_VERBS {
        let polite = format!("{}い", verb.trim_end_matches('る'));
        for (ending, reason) in [
            (MASU, Polite),
            ("ました", PolitePast),
            ("ません", PoliteNegative),
            ("ませんでした", PoliteNegativePast),
            ("ましょう", PoliteVolitional),
            ("ましょ", PoliteVolitional),
            ("まして", PoliteTe),
            ("ませ", PoliteImperative),
        ] {
            let mut rule = Rule::new(format!("{polite}{ending}"), verb, Godan, reason);
            rule.empty_stem = true;
            rules.push(rule);
        }
        if !matches!(verb, "仰る" | "仰有る" | "ござる" | "御座る") {
            let mut rule = Rule::new(polite, verb, Godan, Imperative);
            rule.empty_stem = true;
            rules.push(rule);
        }
    }
}

fn push_te_stem_rules(
    rules: &mut Vec<Rule>,
    unvoiced: &str,
    voiced: &str,
    reason: Inflection,
    input: Input,
) {
    use InflectionClass::{Godan, Ichidan};
    rules.push(Rule::with_input(unvoiced, "る", Ichidan, reason, input));
    for lemma in SOKUON_ENDINGS {
        let mut rule = Rule::with_input(format!("っ{unvoiced}"), lemma, Godan, reason, input);
        if lemma == "う" {
            rule.guard = Guard::RegularU;
        }
        rules.push(rule);
    }
    let mut ku = Rule::with_input(format!("い{unvoiced}"), "く", Godan, reason, input);
    ku.guard = Guard::RegularKu;
    rules.push(ku);
    rules.push(Rule::with_input(
        format!("し{unvoiced}"),
        "す",
        Godan,
        reason,
        input,
    ));
    rules.push(Rule::with_input(
        format!("い{voiced}"),
        VOICED_I_ENDING,
        Godan,
        reason,
        input,
    ));
    for lemma in NASAL_ENDINGS {
        rules.push(Rule::with_input(
            format!("ん{voiced}"),
            lemma,
            Godan,
            reason,
            input,
        ));
    }
    for (surface, lemma) in [
        ("行っ", "行く"),
        ("いっ", "いく"),
        ("往っ", "往く"),
        ("逝っ", "逝く"),
        ("ゆっ", "ゆく"),
        ("こう", "こう"),
        ("とう", "とう"),
        ("問う", "問う"),
        ("訪う", "訪う"),
        ("請う", "請う"),
        ("乞う", "乞う"),
        ("恋う", "恋う"),
        ("厭う", "厭う"),
        ("宣う", "宣う"),
        ("曰う", "曰う"),
        ("給う", "給う"),
        ("賜う", "賜う"),
        ("揺蕩う", "揺蕩う"),
        ("のたもう", "のたまう"),
        ("たもう", "たまう"),
        ("たゆとう", "たゆたう"),
    ] {
        let mut rule =
            Rule::with_input(format!("{surface}{unvoiced}"), lemma, Godan, reason, input);
        rule.empty_stem = true;
        rules.push(rule);
    }
    push_irregular_rules(
        rules,
        format!("し{unvoiced}"),
        format!("じ{unvoiced}"),
        format!("き{unvoiced}"),
        format!("来{unvoiced}"),
        reason,
        input,
    );
    push_suru_kanji_rule(rules, format!("為{unvoiced}"), reason, input);
}

pub(super) fn cached_rules(rule_set: RuleSet) -> &'static RuleTrie {
    static SETS: [OnceLock<RuleTrie>; 32] = [const { OnceLock::new() }; 32];
    let RuleSet {
        extended,
        stem,
        connective,
        auxiliary,
        kansai,
        ..
    } = rule_set;
    let index = [extended, stem, connective, auxiliary, kansai]
        .iter()
        .enumerate()
        .map(|(bit, &on)| usize::from(on) << bit)
        .sum::<usize>();
    SETS[index].get_or_init(|| RuleTrie::new(rules(rule_set)))
}

fn rules(
    RuleSet {
        extended,
        stem,
        connective,
        auxiliary,
        kansai,
        ..
    }: RuleSet,
) -> Vec<Rule> {
    use Inflection::*;
    use InflectionClass::*;
    let mut rules = Vec::new();
    for (ending, reason) in [
        (MASU, Polite),
        ("ました", PolitePast),
        ("ません", PoliteNegative),
        ("ませんでした", PoliteNegativePast),
        ("ましょう", PoliteVolitional),
        ("ましょ", PoliteVolitional),
        ("まして", PoliteTe),
    ] {
        push_renyokei_rules(&mut rules, ending, reason, Input::Ending);
    }
    push_honorific_rules(&mut rules);
    push_renyokei_rules(&mut rules, "たい", Desiderative, ADJECTIVE_AUXILIARY);

    push_te_stem_rules(&mut rules, PAST[0], PAST[1], Past, Input::Ending);
    push_te_stem_rules(&mut rules, TE[0], TE[1], Te, Input::Ending);
    push_te_stem_rules(
        &mut rules,
        "ている",
        "でいる",
        Progressive,
        ICHIDAN_AUXILIARY,
    );
    push_te_stem_rules(&mut rules, "てる", "でる", Progressive, ICHIDAN_AUXILIARY);
    // おる is the humble ている and conjugates as Godan: 食べております, 読んでおりました.
    push_te_stem_rules(&mut rules, "ておる", "でおる", Progressive, GODAN_AUXILIARY);
    push_te_stem_rules(
        &mut rules,
        "てしまう",
        "でしまう",
        Completion,
        GODAN_AUXILIARY,
    );
    push_te_stem_rules(&mut rules, "ちゃう", "じゃう", Completion, GODAN_AUXILIARY);
    push_te_stem_rules(&mut rules, "ておく", "でおく", Preparation, GODAN_AUXILIARY);
    push_te_stem_rules(&mut rules, "とく", "どく", Preparation, GODAN_AUXILIARY);

    rules.push(Rule::with_input(
        "ない",
        "る",
        Ichidan,
        Negative,
        ADJECTIVE_AUXILIARY,
    ));
    for (stem, lemma) in GODAN_A_ROW {
        let mut rule = Rule::with_input(
            format!("{stem}ない"),
            lemma,
            Godan,
            Negative,
            ADJECTIVE_AUXILIARY,
        );
        if stem == "ら" {
            rule.guard = Guard::AruNegative;
        }
        rules.push(rule);
    }
    push_irregular_rules(
        &mut rules,
        "しない".into(),
        "じない".into(),
        "こない".into(),
        "来ない".into(),
        Negative,
        ADJECTIVE_AUXILIARY,
    );
    push_suru_kanji_rule(&mut rules, "為ない", Negative, ADJECTIVE_AUXILIARY);

    // Passive: -られる (v1/vk), -aれる (v5), される/せられる (vs).
    rules.push(Rule::with_input(
        "られる",
        "る",
        Ichidan,
        Passive,
        ICHIDAN_AUXILIARY,
    ));
    for (stem, lemma) in GODAN_A_ROW {
        rules.push(Rule::with_input(
            format!("{stem}れる"),
            lemma,
            Godan,
            Passive,
            ICHIDAN_AUXILIARY,
        ));
    }
    push_irregular_rules(
        &mut rules,
        "される".into(),
        "ぜられる".into(),
        "こられる".into(),
        "来られる".into(),
        Passive,
        ICHIDAN_AUXILIARY,
    );
    rules.push(Rule::with_input(
        "せられる",
        "する",
        Suru,
        Passive,
        ICHIDAN_AUXILIARY,
    ));
    let mut serareru_passive_noun =
        Rule::with_input("せられる", "", Suru, Passive, ICHIDAN_AUXILIARY);
    serareru_passive_noun.empty_stem = false;
    rules.push(serareru_passive_noun);
    push_suru_kanji_rule(&mut rules, "為れる", Passive, ICHIDAN_AUXILIARY);
    push_suru_kanji_rule(&mut rules, "為られる", Passive, ICHIDAN_AUXILIARY);
    rules.push(Rule::with_input(
        "じられる",
        "ずる",
        Zuru,
        Passive,
        ICHIDAN_AUXILIARY,
    ));
    rules.push(Rule::with_input(
        "ざれる",
        "ずる",
        Zuru,
        Passive,
        ICHIDAN_AUXILIARY,
    ));

    // Potential: -られる / ra-nuki -れる (v1/vk), -eる (v5), できる/せられる (vs).
    rules.push(Rule::with_input(
        "られる",
        "る",
        Ichidan,
        Potential,
        ICHIDAN_AUXILIARY,
    ));
    rules.push(Rule::with_input(
        "れる",
        "る",
        Ichidan,
        Potential,
        ICHIDAN_AUXILIARY,
    ));
    for (stem, lemma) in GODAN_E_ROW {
        rules.push(Rule::with_input(
            format!("{stem}る"),
            lemma,
            Godan,
            Potential,
            ICHIDAN_AUXILIARY,
        ));
    }
    push_irregular_rules(
        &mut rules,
        "できる".into(),
        "じられる".into(),
        "こられる".into(),
        "来られる".into(),
        Potential,
        ICHIDAN_AUXILIARY,
    );
    rules.push(Rule::with_input(
        "せられる",
        "する",
        Suru,
        Potential,
        ICHIDAN_AUXILIARY,
    ));
    let mut serareru_potential_noun =
        Rule::with_input("せられる", "", Suru, Potential, ICHIDAN_AUXILIARY);
    serareru_potential_noun.empty_stem = false;
    rules.push(serareru_potential_noun);
    push_suru_kanji_rule(&mut rules, "為られる", Potential, ICHIDAN_AUXILIARY);
    let mut dekiru_suru = Rule::with_input("出来る", "する", Suru, Potential, ICHIDAN_AUXILIARY);
    dekiru_suru.empty_stem = false;
    dekiru_suru.guard = Guard::SuruNounStem;
    rules.push(dekiru_suru);
    let mut dekiru_noun = Rule::with_input("出来る", "", Suru, Potential, ICHIDAN_AUXILIARY);
    dekiru_noun.empty_stem = false;
    dekiru_noun.guard = Guard::SuruNounStem;
    rules.push(dekiru_noun);
    rules.push(Rule::with_input(
        "ぜられる",
        "ずる",
        Zuru,
        Potential,
        ICHIDAN_AUXILIARY,
    ));
    rules.push(Rule::with_input(
        "ざれる",
        "ずる",
        Zuru,
        Potential,
        ICHIDAN_AUXILIARY,
    ));
    rules.push(Rule::with_input(
        "これる",
        "くる",
        Kuru,
        Potential,
        ICHIDAN_AUXILIARY,
    ));
    rules.push(Rule::with_input(
        "来れる",
        "来る",
        Kuru,
        Potential,
        ICHIDAN_AUXILIARY,
    ));

    // Causative: -させる (v1/vs/vk), -aせる (v5). Can also sit inside Passive.
    rules.push(Rule::with_input(
        "させる",
        "る",
        Ichidan,
        Causative,
        ICHIDAN_AUXILIARY,
    ));
    for (stem, lemma) in GODAN_A_ROW {
        rules.push(Rule::with_input(
            format!("{stem}せる"),
            lemma,
            Godan,
            Causative,
            ICHIDAN_AUXILIARY,
        ));
    }
    push_irregular_rules(
        &mut rules,
        "させる".into(),
        "ぜさせる".into(),
        "こさせる".into(),
        "来させる".into(),
        Causative,
        ICHIDAN_AUXILIARY,
    );
    rules.push(Rule::with_input(
        "せさせる",
        "する",
        Suru,
        Causative,
        ICHIDAN_AUXILIARY,
    ));
    let mut sesaseru_noun = Rule::with_input("せさせる", "", Suru, Causative, ICHIDAN_AUXILIARY);
    sesaseru_noun.empty_stem = false;
    rules.push(sesaseru_noun);
    push_suru_kanji_rule(&mut rules, "為せる", Causative, ICHIDAN_AUXILIARY);
    push_suru_kanji_rule(&mut rules, "為させる", Causative, ICHIDAN_AUXILIARY);
    rules.push(Rule::with_input(
        "じさせる",
        "ずる",
        Zuru,
        Causative,
        ICHIDAN_AUXILIARY,
    ));

    // Contracted Godan causative-passive (-aされる, excluding す where 話される is simple passive).
    for (stem, lemma) in GODAN_A_ROW {
        if stem != "さ" {
            rules.push(Rule::with_input(
                format!("{stem}される"),
                lemma,
                Godan,
                CausativePassive,
                ICHIDAN_AUXILIARY,
            ));
        }
    }

    // Volitional: -よう (v1/vk), -oう (v5), しよう (vs).
    rules.push(Rule::new("よう", "る", Ichidan, Volitional));
    for (stem, lemma) in GODAN_O_ROW {
        rules.push(Rule::new(format!("{stem}う"), lemma, Godan, Volitional));
    }
    push_irregular_rules(
        &mut rules,
        "しよう".into(),
        "じよう".into(),
        "こよう".into(),
        "来よう".into(),
        Volitional,
        Input::Ending,
    );
    push_suru_kanji_rule(&mut rules, "為よう", Volitional, Input::Ending);

    // Imperative: -ろ/-よ (v1), -e (v5), しろ/せよ (vs), こい/来い (vk).
    rules.push(Rule::new("ろ", "る", Ichidan, Imperative));
    rules.push(Rule::new("よ", "る", Ichidan, Imperative));
    for (stem, lemma) in GODAN_E_ROW {
        rules.push(Rule::new(stem, lemma, Godan, Imperative));
    }
    push_irregular_rules(
        &mut rules,
        "しろ".into(),
        "じろ".into(),
        "こい".into(),
        "来い".into(),
        Imperative,
        Input::Ending,
    );
    rules.push(Rule::new("せよ", "する", Suru, Imperative));
    let mut seyo_noun = Rule::new("せよ", "", Suru, Imperative);
    seyo_noun.empty_stem = false;
    rules.push(seyo_noun);
    rules.push(Rule::new("ぜよ", "ずる", Zuru, Imperative));
    push_suru_kanji_rule(&mut rules, "為ろ", Imperative, Input::Ending);
    push_suru_kanji_rule(&mut rules, "為よ", Imperative, Input::Ending);
    for (surface, lemma) in [("くれ", "くれる"), ("呉れ", "呉れる")] {
        let mut rule = Rule::new(surface, lemma, Ichidan, Imperative);
        rule.empty_stem = true;
        rule.guard = Guard::Exact;
        rules.push(rule);
    }

    for (suffix, lemma, reason) in [
        ("かった", "い", Past),
        ("くない", "い", Negative),
        ("くて", "い", Te),
        ("くあります", "い", Polite),
        ("くありました", "い", PolitePast),
        ("くありまして", "い", PoliteTe),
        ("くありましょう", "い", PoliteVolitional),
        ("くありません", "い", PoliteNegative),
        ("くありませんでした", "い", PoliteNegativePast),
        ("です", "", AdjectivePolite),
    ] {
        // です follows the word as written; the other endings take apart an adjective a rule produced as well
        // (食べたくなかった → 食べたくない → 食べたい).
        let mut rule = if reason == AdjectivePolite {
            Rule::new(suffix, lemma, IAdjective, reason)
        } else {
            Rule::with_input(suffix, lemma, IAdjective, reason, ADJECTIVE_AUXILIARY)
        };
        if reason != AdjectivePolite {
            rule.guard = Guard::Adjective;
        }
        rules.push(rule);
    }
    // ないで is the te-form of ない (食べないで → 食べない → 食べる); いる and おく follow it as they follow て.
    for (suffix, reason, input) in [
        ("ないで", Te, Input::Ending),
        ("ないでいる", Progressive, ICHIDAN_AUXILIARY),
        ("ないでる", Progressive, ICHIDAN_AUXILIARY),
        ("ないでおる", Progressive, GODAN_AUXILIARY),
        ("ないでおく", Preparation, GODAN_AUXILIARY),
        ("ないどく", Preparation, GODAN_AUXILIARY),
    ] {
        rules.push(Rule::with_input(suffix, "ない", IAdjective, reason, input));
    }
    if extended {
        // -がる conjugates as Godan on any i-adjective (寒がる, 怖がる) and on -たい (食べたがる → 食べたい).
        let mut garu = Rule::with_input("がる", "い", IAdjective, ApparentDesire, GODAN_AUXILIARY);
        garu.guard = Guard::Adjective;
        rules.push(garu);
        for suffix in ["だろう", "でしょう", "だろ", "でしょ"] {
            for class in InflectionClass::ALL {
                rules.push(Rule::new(suffix, "", class, Conjectural));
            }
        }
        // 高かったろう / 高かったろ: the past of an adjective takes ろう/ろ without だ.
        for suffix in ["かったろう", "かったろ"] {
            rules.push(Rule::new(suffix, "かった", IAdjective, Conjectural));
        }
        // 高かろう, よかろう, 食べなかろう: conjectural of an i-adjective.
        let mut karou = Rule::new("かろう", "い", IAdjective, Conjectural);
        karou.guard = Guard::Adjective;
        rules.push(karou);
    }
    if stem {
        push_stem_rules(&mut rules);
    }
    if connective {
        push_connective_rules(&mut rules);
    }
    if auxiliary {
        push_auxiliary_rules(&mut rules);
    }
    if kansai {
        push_kansai_rules(&mut rules);
    }
    // Past/conditional/representative of negative -ん and Kansai -へん/-ひん: 知らんかった, 食べへんかった.
    if auxiliary || kansai {
        for (suffix, reason) in [
            ("んかった", Past),
            ("んかったら", PastConditional),
            ("んかったり", Representative),
        ] {
            rules.push(Rule::new(suffix, "ん", IAdjective, reason));
        }
    }
    rules
}

/// Clause-linking forms -ば, -たら, -たり, -ちゃ/-じゃ, -ながら and the auxiliary -すぎる.
fn push_connective_rules(rules: &mut Vec<Rule>) {
    use Inflection::*;
    use InflectionClass::*;
    // -ば: -eば (v5), -れば (v1), すれば/くれば (vs/vk).
    rules.push(Rule::new("れば", "る", Ichidan, Conditional));
    for (stem, lemma) in GODAN_E_ROW {
        rules.push(Rule::new(format!("{stem}ば"), lemma, Godan, Conditional));
    }
    push_irregular_rules(
        rules,
        "すれば".into(),
        "ずれば".into(),
        "くれば".into(),
        "来れば".into(),
        Conditional,
        Input::Ending,
    );
    push_suru_kanji_rule(rules, "為れば", Conditional, Input::Ending);
    push_renyokei_rules(rules, "ましたら", PastConditional, Input::Ending);
    push_honorific_masu_ending(rules, "ましたら", PastConditional);
    push_renyokei_rules(rules, "ますれば", Conditional, Input::Ending);
    push_honorific_masu_ending(rules, "ますれば", Conditional);
    for (unvoiced, voiced, reason) in [
        ("たら", "だら", PastConditional),
        ("たり", "だり", Representative),
        ("ちゃ", "じゃ", ContractedTeWa),
    ] {
        push_te_stem_rules(rules, unvoiced, voiced, reason, Input::Ending);
    }
    // -ゃ contracts -ば: 見りゃ, 書きゃ, すりゃ. Of the Godan rows only -りゃ and -きゃ are read: -しゃ, -にゃ, -みゃ end
    // common nouns (でんしゃ, いしゃ), -や makes いや the conditional of 言う, -ちゃ is the contracted -ては.
    let ichidan = rules.len();
    rules.push(Rule::new("りゃ", "る", Ichidan, ContractedConditional));
    rules[ichidan].guard = Guard::IchidanStem;
    for (stem, lemma) in [("きゃ", "く"), ("りゃ", "る")] {
        rules.push(Rule::new(stem, lemma, Godan, ContractedConditional));
    }
    push_irregular_rules(
        rules,
        "すりゃ".into(),
        "ずりゃ".into(),
        "くりゃ".into(),
        "来りゃ".into(),
        ContractedConditional,
        Input::Ending,
    );
    for (suffix, reason) in [
        ("ければ", Conditional),
        ("けりゃ", ContractedConditional),
        // 行かなきゃ: the contracted -ければ of ない.
        ("きゃ", ContractedConditional),
        ("くちゃ", ContractedTeWa),
        ("かったら", PastConditional),
        ("くありましたら", PastConditional),
        ("かったり", Representative),
    ] {
        let mut rule = Rule::new(suffix, "い", IAdjective, reason);
        rule.guard = Guard::Adjective;
        rules.push(rule);
    }

    for ending in ["ながら", "つつ"] {
        push_guarded_renyokei_rules(rules, ending, Simultaneous, Input::Ending);
    }
    // -すぎる conjugates as Ichidan, like -ている.
    for ending in ["すぎる", "過ぎる"] {
        let ichidan = rules.len();
        push_renyokei_rules(rules, ending, Excessive, ICHIDAN_AUXILIARY);
        rules[ichidan].guard = Guard::IchidanStem;
        // なさすぎる, よさすぎる keep さ like -そう.
        for suffix in [ending.to_owned(), format!("さ{ending}")] {
            let mut rule = Rule::with_input(suffix, "い", IAdjective, Excessive, ICHIDAN_AUXILIARY);
            rule.guard = Guard::Adjective;
            rules.push(rule);
        }
    }
}

/// Surface forms that end on a stem: 連用形, adjective -く/-き, -ず, -そう and the short causative.
fn push_stem_rules(rules: &mut Vec<Rule>) {
    use Inflection::*;
    use InflectionClass::*;
    for (ending, reason) in [("", Continuative), ("そう", Appearance)] {
        let ichidan = rules.len();
        push_renyokei_rules(rules, ending, reason, Input::Ending);
        // The empty ending would otherwise turn every span into an Ichidan candidate.
        rules[ichidan].guard = Guard::IchidanStem;
    }
    for (suffix, reason) in [
        ("く", Adverbial),
        ("き", Attributive),
        ("そう", Appearance),
        // なさそう, よさそう: ない and よい keep さ before -そう.
        ("さそう", Appearance),
    ] {
        let mut rule = Rule::new(suffix, "い", IAdjective, reason);
        rule.guard = Guard::Adjective;
        rules.push(rule);
    }

    rules.push(Rule::new("ず", "る", Ichidan, NegativeContinuative));
    for (stem, lemma) in GODAN_A_ROW {
        rules.push(Rule::new(
            format!("{stem}ず"),
            lemma,
            Godan,
            NegativeContinuative,
        ));
    }
    push_irregular_rules(
        rules,
        "せず".into(),
        "ぜず".into(),
        "こず".into(),
        "来ず".into(),
        NegativeContinuative,
        Input::Ending,
    );
    push_suru_kanji_rule(rules, "為ず", NegativeContinuative, Input::Ending);

    // Short causative -さす (v1/vs) / -aす (v5) / こさす (vk) conjugates as Godan.
    rules.push(Rule::with_input(
        "さす",
        "る",
        Ichidan,
        ShortCausative,
        GODAN_AUXILIARY,
    ));
    for (stem, lemma) in GODAN_A_ROW {
        rules.push(Rule::with_input(
            format!("{stem}す"),
            lemma,
            Godan,
            ShortCausative,
            GODAN_AUXILIARY,
        ));
    }
    push_irregular_rules(
        rules,
        "さす".into(),
        "ぜさす".into(),
        "こさす".into(),
        "来さす".into(),
        ShortCausative,
        GODAN_AUXILIARY,
    );
    rules.push(Rule::with_input(
        "じさす",
        "ずる",
        Zuru,
        ShortCausative,
        GODAN_AUXILIARY,
    ));
    push_suru_kanji_rule(rules, "為す", ShortCausative, GODAN_AUXILIARY);
}

/// Pushes a 連用形 ending whose Ichidan rule must keep an Ichidan-like stem.
fn push_guarded_renyokei_rules(
    rules: &mut Vec<Rule>,
    ending: &str,
    reason: Inflection,
    input: Input,
) {
    let ichidan = rules.len();
    push_renyokei_rules(rules, ending, reason, input);
    rules[ichidan].guard = Guard::IchidanStem;
}

/// Pushes a mizenkei (-a row) ending: v1 stem, v5 a-row, vs, vz and vk.
fn push_mizenkei_rules(
    rules: &mut Vec<Rule>,
    ending: &str,
    (suru, zuru, kuru_kana, kuru_kanji): (&str, &str, &str, &str),
    reason: Inflection,
    input: Input,
) {
    use InflectionClass::{Godan, Ichidan};
    let mut ichidan = Rule::with_input(ending, "る", Ichidan, reason, input);
    ichidan.guard = Guard::IchidanStem;
    rules.push(ichidan);
    for (stem, lemma) in GODAN_A_ROW {
        rules.push(Rule::with_input(
            format!("{stem}{ending}"),
            lemma,
            Godan,
            reason,
            input,
        ));
    }
    push_irregular_rules(
        rules,
        suru.into(),
        zuru.into(),
        kuru_kana.into(),
        kuru_kanji.into(),
        reason,
        input,
    );
    push_suru_kanji_rule(rules, format!("為{ending}"), reason, input);
}

/// Auxiliaries and suffixes: -ちまう, -なさい, -ぬ/-ざる/-ねば, -ん, -まい, -さ, -げ, -やがる, -やしない,
/// -てください, -てみる, -ていく, -てくる, -てあげる/-てやる, -てくれる/-てくださる, -てもらう/-ていただく, -てある,
/// and the colloquial sound changes.
fn push_auxiliary_rules(rules: &mut Vec<Rule>) {
    use Inflection::*;
    use InflectionClass::*;
    push_te_stem_rules(rules, "ちまう", "じまう", Completion, GODAN_AUXILIARY);
    // Colloquial contraction of ちまった / じまった: やっちった, 死んじった.
    rules.push(Rule::new("ちった", "ちまう", Godan, Past));
    rules.push(Rule::new("じった", "じまう", Godan, Past));
    for ending in ["なさい", "たまえ", "給え"] {
        push_guarded_renyokei_rules(rules, ending, PoliteImperative, Input::Ending);
    }
    push_guarded_renyokei_rules(rules, "がち", Tendency, Input::Ending);
    for ending in ["っぱなし", "っ放し"] {
        push_guarded_renyokei_rules(rules, ending, LeftAsIs, Input::Ending);
    }
    push_renyokei_rules(rules, "ませんで", PoliteNegativeTe, Input::Ending);
    push_honorific_masu_ending(rules, "ませんで", PoliteNegativeTe);
    push_renyokei_rules(rules, "ませんかった", PoliteNegativePast, Input::Ending);
    push_honorific_masu_ending(rules, "ませんかった", PoliteNegativePast);
    push_renyokei_rules(rules, "ましょっか", PoliteVolitional, Input::Ending);
    push_honorific_masu_ending(rules, "ましょっか", PoliteVolitional);
    // Colloquial volitional + か contraction: 行こっか → 行く, 食べよっか → 食べる, しよっか → する.
    rules.push(Rule::new("よっか", "る", Ichidan, Volitional));
    for (stem, lemma) in GODAN_O_ROW {
        rules.push(Rule::new(format!("{stem}っか"), lemma, Godan, Volitional));
    }
    push_irregular_rules(
        rules,
        "しよっか".into(),
        "じよっか".into(),
        "こよっか".into(),
        "来よっか".into(),
        Volitional,
        Input::Ending,
    );
    push_suru_kanji_rule(rules, "為よっか", Volitional, Input::Ending);
    push_guarded_renyokei_rules(rules, "やがる", Contemptuous, GODAN_AUXILIARY);
    push_te_stem_rules(rules, "てやがる", "でやがる", Contemptuous, GODAN_AUXILIARY);
    push_te_stem_rules(
        rules,
        "ていらっしゃる",
        "でいらっしゃる",
        Progressive,
        GODAN_AUXILIARY,
    );
    push_te_stem_rules(
        rules,
        "てらっしゃる",
        "でらっしゃる",
        Progressive,
        GODAN_AUXILIARY,
    );
    for (stem, lemma) in [
        ("てらっしゃい", "てらっしゃる"),
        ("でらっしゃい", "でらっしゃる"),
    ] {
        for (ending, reason) in [
            (MASU, Polite),
            ("ました", PolitePast),
            ("ません", PoliteNegative),
            ("ませんでした", PoliteNegativePast),
            ("ましょう", PoliteVolitional),
            ("ましょ", PoliteVolitional),
            ("まして", PoliteTe),
            ("ませんで", PoliteNegativeTe),
            ("ませ", PoliteImperative),
            ("", Imperative),
        ] {
            rules.push(Rule::new(format!("{stem}{ending}"), lemma, Godan, reason));
        }
    }
    push_guarded_renyokei_rules(rules, "やしない", EmphaticNegative, ADJECTIVE_AUXILIARY);
    push_guarded_renyokei_rules(rules, "やしません", EmphaticNegative, Input::Ending);
    for (ending, reason) in [
        ("やすい", Easy),
        ("易い", Easy),
        ("にくい", Hard),
        ("難い", Hard),
        ("づらい", Hard),
        ("辛い", Hard),
        ("がたい", Hard),
    ] {
        push_guarded_renyokei_rules(rules, ending, reason, ADJECTIVE_AUXILIARY);
    }

    push_mizenkei_rules(
        rules,
        "ずに",
        ("せずに", "ぜずに", "こずに", "来ずに"),
        NegativeContinuative,
        Input::Ending,
    );
    push_mizenkei_rules(
        rules,
        "ぬ",
        ("せぬ", "ぜぬ", "こぬ", "来ぬ"),
        ClassicalNegative,
        Input::Ending,
    );
    push_mizenkei_rules(
        rules,
        "ざる",
        ("せざる", "ぜざる", "こざる", "来ざる"),
        ClassicalNegative,
        Input::Ending,
    );
    push_mizenkei_rules(
        rules,
        "ねば",
        ("せねば", "ぜねば", "こねば", "来ねば"),
        Conditional,
        Input::Ending,
    );
    // -ん accepts adjective-style past/conditional (-んかった, -んかったら) and polite です.
    push_mizenkei_rules(
        rules,
        "ん",
        ("せん", "ぜん", "こん", "来ん"),
        Negative,
        ADJECTIVE_AUXILIARY,
    );
    push_mizenkei_rules(
        rules,
        "んばかり",
        ("せんばかり", "ぜんばかり", "こんばかり", "来んばかり"),
        Appearance,
        Input::Ending,
    );
    push_mizenkei_rules(
        rules,
        "んとする",
        ("せんとする", "ぜんとする", "こんとする", "来んとする"),
        Volitional,
        SURU_AUXILIARY,
    );

    // -まい after the dictionary form, or after a v1 stem (食べまい), す (すまい), こ (こまい) and じ/ぜ (じまい).
    for class in [Ichidan, Godan, Suru, Kuru, Zuru] {
        rules.push(Rule::new("まい", "", class, NegativeVolitional));
    }
    let mut stem = Rule::new("まい", "る", Ichidan, NegativeVolitional);
    stem.guard = Guard::IchidanStem;
    rules.push(stem);
    push_irregular_rules(
        rules,
        "すまい".into(),
        "ぜまい".into(),
        "こまい".into(),
        "来まい".into(),
        NegativeVolitional,
        Input::Ending,
    );
    push_suru_kanji_rule(rules, "為まい", NegativeVolitional, Input::Ending);
    rules.push(Rule::new("じまい", "ずる", Zuru, NegativeVolitional));
    push_renyokei_rules(rules, "ますまい", NegativeVolitional, Input::Ending);
    // -べき/-べし/-べく after the dictionary form, or す/ず (すべき, 勉強すべき, 論ずべき).
    for ending in ["べき", "べし", "べく"] {
        for class in [Ichidan, Godan, Suru, Kuru, Zuru] {
            rules.push(Rule::new(ending, "", class, Obligation));
        }
        rules.push(Rule::new(format!("す{ending}"), "する", Suru, Obligation));
        let mut noun = Rule::new(format!("す{ending}"), "", Suru, Obligation);
        noun.empty_stem = false;
        rules.push(noun);
        rules.push(Rule::new(format!("ず{ending}"), "ずる", Zuru, Obligation));
        push_suru_kanji_rule(rules, format!("為{ending}"), Obligation, Input::Ending);
    }

    for (suffix, reason) in [
        ("さ", Nominalized),
        ("げ", Seeming),
        // なさげ, よさげ keep さ like -そう.
        ("さげ", Seeming),
        // Classical negative of an i-adjective: 遠からず, 少なからず, 安からぬ.
        ("からず", ClassicalNegative),
        ("からぬ", ClassicalNegative),
    ] {
        let mut rule = Rule::new(suffix, "い", IAdjective, reason);
        rule.guard = Guard::Adjective;
        rules.push(rule);
    }
    for (suffix, reason, leaf) in [
        ("み", Nominalized, true),
        ("め", Degree, true),
        ("気", Seeming, true),
        ("かれ", Imperative, false),
    ] {
        let mut rule = Rule::new(suffix, "い", IAdjective, reason);
        rule.guard = Guard::LongAdjective;
        rule.leaf = leaf;
        rules.push(rule);
    }
    // Single-kana-stem classical imperatives 良かれ/無かれ in kana: よかれ → よい, なかれ → ない.
    for (surface, lemma) in [("よかれ", "よい"), ("なかれ", "ない")] {
        let mut rule = Rule::new(surface, lemma, IAdjective, Imperative);
        rule.empty_stem = true;
        rule.guard = Guard::Exact;
        rules.push(rule);
    }
    // Safe u-onbin of -しい adjectives (美しゅう, 嬉しゅう, よろしゅう) and polite -うございます forms.
    rules.push(Rule::new("しゅう", "しい", IAdjective, Adverbial));
    for (suffix, reason) in [
        ("くございません", PoliteNegative),
        ("くございませんでした", PoliteNegativePast),
    ] {
        let mut rule = Rule::with_input(suffix, "い", IAdjective, reason, ADJECTIVE_AUXILIARY);
        rule.guard = Guard::Adjective;
        rules.push(rule);
    }
    for (ending, reason) in [
        ("ございます", AdjectivePolite),
        ("ございました", PolitePast),
        ("ございません", PoliteNegative),
        ("ございませんでした", PoliteNegativePast),
    ] {
        for (stem_u, lemma_end) in [
            ("う", "い"),
            ("しゅう", "しい"),
            ("きゅう", "きい"),
            ("こう", "かい"),
            ("こう", "こい"),
            ("そう", "さい"),
            ("そう", "そい"),
            ("とう", "たい"),
            ("とう", "とい"),
            ("ろう", "らい"),
            ("ろう", "ろい"),
            ("よう", "やい"),
            ("よう", "よい"),
            ("もう", "まい"),
            ("もう", "もい"),
            ("ごう", "がい"),
            ("ごう", "ごい"),
            ("ぼう", "ばい"),
            ("ぼう", "ぼい"),
            ("のう", "ない"),
        ] {
            let mut rule = Rule::new(format!("{stem_u}{ending}"), lemma_end, IAdjective, reason);
            rule.guard = Guard::Adjective;
            rules.push(rule);
        }
    }
    // Emphatic colloquial te-form of an i-adjective: 高くって, すごくって, 食べなくって.
    let mut kutte = Rule::with_input("くって", "い", IAdjective, Te, ADJECTIVE_AUXILIARY);
    kutte.guard = Guard::Adjective;
    rules.push(kutte);
    // Negative te-form auxiliaries: 行かないでくれる, 行かないでくれ, 食べないでほしい.
    for (suffix, reason, input) in [
        ("ないでくれる", FavorReceived, ICHIDAN_AUXILIARY),
        ("ないで呉れる", FavorReceived, ICHIDAN_AUXILIARY),
        ("ないでくださる", FavorReceived, GODAN_AUXILIARY),
        ("ないで下さる", FavorReceived, GODAN_AUXILIARY),
        ("ないでほしい", Desiderative, ADJECTIVE_AUXILIARY),
        ("ないで欲しい", Desiderative, ADJECTIVE_AUXILIARY),
    ] {
        rules.push(Rule::with_input(suffix, "ない", IAdjective, reason, input));
    }

    // 食べないでください: the negative request, the negative te-form and ください in one step. Taken alone,
    // ないでください is still 薙いでください; the verb in front of ない is the context's business.
    for ending in ["ないでください", "ないで下さい"] {
        rules.push(Rule::new(ending, "る", Ichidan, NegativeRequest));
        for (stem, lemma) in GODAN_A_ROW {
            let mut rule = Rule::new(format!("{stem}{ending}"), lemma, Godan, NegativeRequest);
            if stem == "ら" {
                rule.guard = Guard::AruNegative;
            }
            rules.push(rule);
        }
        push_irregular_rules(
            rules,
            format!("し{ending}"),
            format!("じ{ending}"),
            format!("こ{ending}"),
            format!("来{ending}"),
            NegativeRequest,
            Input::Ending,
        );
    }

    for (unvoiced, voiced, reason, input) in [
        ("てください", "でください", PoliteRequest, Input::Ending),
        ("て下さい", "で下さい", PoliteRequest, Input::Ending),
        ("てみる", "でみる", Attempt, ICHIDAN_AUXILIARY),
        ("て見る", "で見る", Attempt, ICHIDAN_AUXILIARY),
        ("ていく", "でいく", DirectionalAway, GODAN_AUXILIARY),
        ("て行く", "で行く", DirectionalAway, GODAN_AUXILIARY),
        ("てく", "でく", DirectionalAway, GODAN_AUXILIARY),
        ("てくる", "でくる", DirectionalToward, KURU_AUXILIARY),
        ("て来る", "で来る", DirectionalToward, KURU_AUXILIARY),
        ("てあげる", "であげる", Benefactive, ICHIDAN_AUXILIARY),
        ("て上げる", "で上げる", Benefactive, ICHIDAN_AUXILIARY),
        ("てやる", "でやる", Benefactive, GODAN_AUXILIARY),
        ("てくれる", "でくれる", FavorReceived, ICHIDAN_AUXILIARY),
        ("て呉れる", "で呉れる", FavorReceived, ICHIDAN_AUXILIARY),
        ("てくださる", "でくださる", FavorReceived, GODAN_AUXILIARY),
        ("て下さる", "で下さる", FavorReceived, GODAN_AUXILIARY),
        ("てもらう", "でもらう", FavorAsked, GODAN_AUXILIARY),
        ("て貰う", "で貰う", FavorAsked, GODAN_AUXILIARY),
        ("ていただく", "でいただく", FavorAsked, GODAN_AUXILIARY),
        ("て頂く", "で頂く", FavorAsked, GODAN_AUXILIARY),
        ("てある", "である", Resultative, GODAN_AUXILIARY),
        ("てほしい", "でほしい", Desiderative, ADJECTIVE_AUXILIARY),
        ("て欲しい", "で欲しい", Desiderative, ADJECTIVE_AUXILIARY),
    ] {
        push_te_stem_rules(rules, unvoiced, voiced, reason, input);
    }
    // -てく conjugates as いく, whose past and te-form are った and って: 買ってった.
    for (suffix, replacement, reason) in [
        ("てった", "てく", Past),
        ("でった", "でく", Past),
        ("てって", "てく", Te),
        ("でって", "でく", Te),
    ] {
        rules.push(Rule::new(suffix, replacement, Godan, reason));
    }
    // The imperative of くれる is くれ, not くれろ: 書いてくれ.
    for (suffix, replacement) in [
        ("てくれ", "てくれる"),
        ("でくれ", "でくれる"),
        ("て呉れ", "て呉れる"),
        ("で呉れ", "で呉れる"),
    ] {
        rules.push(Rule::new(suffix, replacement, Ichidan, Imperative));
    }

    // -んな after the stem of a る-verb forbids: 忘れんな, 帰んな, すんな.
    for class in [Ichidan, Godan] {
        let mut rule = Rule::new("んな", "る", class, Prohibitive);
        rule.guard = Guard::LongStem;
        rules.push(rule);
    }
    push_irregular_rules(
        rules,
        "すんな".into(),
        "ずんな".into(),
        "くんな".into(),
        "来んな".into(),
        Prohibitive,
        Input::Ending,
    );

    // Exclamatory truncated i-adjective stem with っ: すごっ → すごい, あつっ → あつい, 高っ → 高い.
    let mut excl_adj = Rule::new("っ", "い", IAdjective, SoundChange);
    excl_adj.guard = Guard::WordEndAdjective;
    excl_adj.leaf = true;
    rules.push(excl_adj);
    // The -え sound change of an i-adjective ending (ai/oi/ui → ee, ii), Yomitan's `-え`.
    for (suffix, replacement) in [
        ("ねえ", "ない"),
        ("ねぇ", "ない"),
        ("めえ", "むい"),
        ("めぇ", "むい"),
        ("みい", "むい"),
        ("みぃ", "むい"),
        ("ちぇえ", "つい"),
        ("ちい", "つい"),
        ("ちぃ", "つい"),
        ("せえ", "すい"),
        ("せぇ", "すい"),
        ("ええ", "いい"),
        ("ええ", "わい"),
        ("ええ", "よい"),
        ("いぇえ", "よい"),
        ("うぇえ", "わい"),
        ("けえ", "かい"),
        ("けぇ", "かい"),
        ("げえ", "がい"),
        ("げぇ", "がい"),
        ("げえ", "ごい"),
        ("げぇ", "ごい"),
        ("せえ", "さい"),
        ("せぇ", "さい"),
        ("めえ", "まい"),
        ("めぇ", "まい"),
        ("ぜえ", "ずい"),
        ("ぜぇ", "ずい"),
        ("っぜえ", "ずい"),
        ("っぜぇ", "ずい"),
        ("れえ", "らい"),
        ("れぇ", "らい"),
        ("ちぇえ", "ちゃい"),
        ("でえ", "どい"),
        ("でぇ", "どい"),
        ("れえ", "れい"),
        ("れぇ", "れい"),
        ("べえ", "ばい"),
        ("べぇ", "ばい"),
        ("てえ", "たい"),
        ("てぇ", "たい"),
        ("せえ", "そい"),
        ("せぇ", "そい"),
        ("めえ", "もい"),
        ("めぇ", "もい"),
        ("れえ", "ろい"),
        ("れぇ", "ろい"),
        ("ぜえ", "ざい"),
        ("ぜぇ", "ざい"),
        ("ええ", "やい"),
        ("えぇ", "やい"),
        ("けえ", "こい"),
        ("けぇ", "こい"),
        ("てえ", "とい"),
        ("てぇ", "とい"),
        ("りい", "るい"),
        ("りぃ", "るい"),
        ("きい", "くい"),
        ("きぃ", "くい"),
        ("げえ", "ぐい"),
        ("げぇ", "ぐい"),
        ("びい", "ぶい"),
        ("びぃ", "ぶい"),
    ] {
        rules.push(Rule::new(suffix, replacement, IAdjective, SoundChange));
    }
    // ら/れ/り turn into ん before な, Yomitan's `n-slang`.
    for (suffix, replacement) in [("らんない", "られない"), ("んない", "らない")] {
        rules.push(Rule::with_input(
            suffix,
            replacement,
            IAdjective,
            NContraction,
            ADJECTIVE_AUXILIARY,
        ));
    }
    for (suffix, replacement, class) in [
        ("んなきゃ", "らなきゃ", IAdjective),
        ("んなきゃ", "れなきゃ", IAdjective),
        ("んなさい", "りなさい", Godan),
    ] {
        rules.push(Rule::new(suffix, replacement, class, NContraction));
    }

    push_polite_keigo_rules(rules);
}

/// Honorific (尊敬語) and humble (謙譲語) circumfixes built on お/ご/御 + stem + auxiliary verb.
fn push_polite_keigo_rules(rules: &mut Vec<Rule>) {
    use Inflection::*;
    use InflectionClass::*;
    let shared = [
        ("になる", Honorific, GODAN_AUXILIARY),
        ("に成る", Honorific, GODAN_AUXILIARY),
        ("くださる", Honorific, GODAN_AUXILIARY),
        ("下さる", Honorific, GODAN_AUXILIARY),
        ("なさる", Honorific, GODAN_AUXILIARY),
        ("為さる", Honorific, GODAN_AUXILIARY),
        ("する", Humble, SURU_AUXILIARY),
        ("いたす", Humble, GODAN_AUXILIARY),
        ("致す", Humble, GODAN_AUXILIARY),
        ("いただく", Humble, GODAN_AUXILIARY),
        ("頂く", Humble, GODAN_AUXILIARY),
        ("申し上げる", Humble, ICHIDAN_AUXILIARY),
        ("もうしあげる", Humble, ICHIDAN_AUXILIARY),
        ("願う", Humble, GODAN_AUXILIARY),
        ("ねがう", Humble, GODAN_AUXILIARY),
    ];
    for (ending, reason, input) in shared.into_iter().chain([
        ("です", Honorific, Input::Ending),
        ("でした", Honorific, Input::Ending),
    ]) {
        let mut ichidan = Rule::with_input(ending, "る", Ichidan, reason, input);
        ichidan.guard = Guard::IchidanStem;
        ichidan.prefix = Prefix::PoliteO;
        rules.push(ichidan);
        for (stem, lemma) in GODAN_I_ROW {
            let mut godan =
                Rule::with_input(format!("{stem}{ending}"), lemma, Godan, reason, input);
            godan.prefix = Prefix::PoliteO;
            rules.push(godan);
        }
    }
    for (ending, reason, input) in shared {
        for replacement in ["", "する"] {
            let mut rule = Rule::with_input(ending, replacement, Suru, reason, input);
            rule.empty_stem = false;
            rule.prefix = Prefix::PoliteSuru;
            rules.push(rule);
        }
    }
}

/// Kansai negative -へん/-ひん, contracted progressive -とる/-どる, and う-onbin te/past forms of わ-row Godan verbs.
fn push_kansai_rules(rules: &mut Vec<Rule>) {
    use Inflection::*;
    use InflectionClass::*;
    for ending in ["へん", "ひん"] {
        let mut ichidan =
            Rule::with_input(ending, "る", Ichidan, KansaiNegative, ADJECTIVE_AUXILIARY);
        ichidan.guard = Guard::IchidanStem;
        rules.push(ichidan);
        rules.push(Rule::with_input(
            format!("じ{ending}"),
            "ずる",
            Zuru,
            KansaiNegative,
            ADJECTIVE_AUXILIARY,
        ));
    }
    for row in [GODAN_A_ROW, GODAN_E_ROW] {
        for (stem, lemma) in row {
            rules.push(Rule::with_input(
                format!("{stem}へん"),
                lemma,
                Godan,
                KansaiNegative,
                ADJECTIVE_AUXILIARY,
            ));
        }
    }
    for suru in ["せえへん", "せーへん", "しいひん"] {
        rules.push(Rule::with_input(
            suru,
            "する",
            Suru,
            KansaiNegative,
            ADJECTIVE_AUXILIARY,
        ));
        let mut noun = Rule::with_input(suru, "", Suru, KansaiNegative, ADJECTIVE_AUXILIARY);
        noun.empty_stem = false;
        rules.push(noun);
    }
    for kuru in ["けえへん", "こーへん", "きいひん"] {
        rules.push(Rule::with_input(
            kuru,
            "くる",
            Kuru,
            KansaiNegative,
            ADJECTIVE_AUXILIARY,
        ));
    }
    for kuru in ["来へん", "来ひん"] {
        rules.push(Rule::with_input(
            kuru,
            "来る",
            Kuru,
            KansaiNegative,
            ADJECTIVE_AUXILIARY,
        ));
    }
    // Contracted -ておる/-でおる (知っとる), -てまう (食べてまう), -てやる (教えたる), -はる/-てはる (書きはる, 食べてはる), -よる.
    for (unvoiced, voiced, reason, guard_ichidan) in [
        ("とる", "どる", Progressive, true),
        ("てまう", "でまう", Completion, false),
        ("たる", "だる", Benefactive, true),
        ("てはる", "ではる", Honorific, false),
    ] {
        let ichidan = rules.len();
        push_te_stem_rules(rules, unvoiced, voiced, reason, GODAN_AUXILIARY);
        if guard_ichidan {
            rules[ichidan].guard = Guard::IchidanStem;
        }
    }
    push_guarded_renyokei_rules(rules, "はる", Honorific, GODAN_AUXILIARY);
    push_guarded_renyokei_rules(rules, "よる", Progressive, GODAN_AUXILIARY);
    for (suffix, reason, input) in [
        ("うて", Te, Input::Ending),
        ("うた", Past, Input::Ending),
        ("うたら", PastConditional, Input::Ending),
        ("うたり", Representative, Input::Ending),
        ("うてへん", KansaiNegative, ADJECTIVE_AUXILIARY),
    ] {
        rules.push(Rule::with_input(suffix, "う", Godan, reason, input));
    }
    // Kansai u-onbin of a-row wa-godan verbs and 言う (こうた → かう, わろうて → わらう, ゆうた → いう).
    for (surface, lemma) in [
        ("おう", "あう"),
        ("こう", "かう"),
        ("ごう", "がう"),
        ("そう", "さう"),
        ("ぞう", "ざう"),
        ("とう", "たう"),
        ("どう", "だう"),
        ("のう", "なう"),
        ("ほう", "はう"),
        ("ぼう", "ばう"),
        ("もう", "まう"),
        ("ろう", "らう"),
        ("よう", "やう"),
        ("ゆう", "いう"),
    ] {
        for (ending, reason, input) in [
            ("て", Te, Input::Ending),
            ("た", Past, Input::Ending),
            ("たら", PastConditional, Input::Ending),
            ("たり", Representative, Input::Ending),
            ("てへん", KansaiNegative, ADJECTIVE_AUXILIARY),
        ] {
            let mut rule =
                Rule::with_input(format!("{surface}{ending}"), lemma, Godan, reason, input);
            rule.empty_stem = true;
            rules.push(rule);
        }
    }
    // Kansai u-onbin of i-adjectives: たこうて/たこうない → たかい, ようて/ようない → よい, しゅうて → しい.
    for (surface, lemma) in [
        ("う", "い"),
        ("こう", "かい"),
        ("ごう", "がい"),
        ("そう", "さい"),
        ("とう", "たい"),
        ("のう", "ない"),
        ("ぼう", "ばい"),
        ("もう", "まい"),
        ("ろう", "らい"),
        ("よう", "よい"),
        ("しゅう", "しい"),
    ] {
        let bare = matches!(surface, "のう" | "よう");
        for (ending, reason, input) in [
            ("て", Te, Input::Ending),
            ("ない", Negative, ADJECTIVE_AUXILIARY),
        ] {
            let mut rule = Rule::with_input(
                format!("{surface}{ending}"),
                lemma,
                IAdjective,
                reason,
                input,
            );
            rule.guard = Guard::Adjective;
            rule.empty_stem = bare;
            rules.push(rule);
        }
        // Standalone adverbial u-onbin (おもしろう → おもしろい, たこう → たかい) requires a longer stem so こう/そう/よう do not fire.
        if !matches!(surface, "う" | "しゅう") {
            let mut rule = Rule::new(surface, lemma, IAdjective, Adverbial);
            rule.guard = Guard::LongAdjective;
            rules.push(rule);
        }
    }
    for (surface, lemma) in [
        ("こう", "こい"),
        ("ごう", "ごい"),
        ("そう", "そい"),
        ("とう", "とい"),
        ("ぼう", "ぼい"),
        ("もう", "もい"),
        ("ろう", "ろい"),
    ] {
        let mut rule = Rule::new(surface, lemma, IAdjective, Adverbial);
        rule.guard = Guard::LongAdjective;
        rules.push(rule);
    }
}
