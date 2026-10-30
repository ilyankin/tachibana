//! Independently authored reverse conjugation rules for a deliberately small subset.
//! Linguistic references and exclusions are recorded in ADR 0005, 0008 and 0011-0013; the order in which rules take
//! a word apart is recorded in ADR 0026; the colloquial forms and the te-constructions of giving and receiving in
//! ADR 0033.

use crate::{
    CancellationToken, Error, Utf8Span,
    language::normalize::{self, NormalizationOptions, NormalizationStep},
};
use serde::{Deserialize, Serialize};
use std::{collections::HashSet, sync::OnceLock};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[non_exhaustive]
pub enum InflectionClass {
    Ichidan,
    Godan,
    Suru,
    Kuru,
    IAdjective,
}

impl InflectionClass {
    pub fn dictionary_rule(self) -> &'static str {
        match self {
            Self::Ichidan => "v1",
            Self::Godan => "v5",
            Self::Suru => "vs",
            Self::Kuru => "vk",
            Self::IAdjective => "adj-i",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[non_exhaustive]
pub enum Inflection {
    Polite,
    PolitePast,
    PoliteNegative,
    PoliteNegativePast,
    /// Polite volitional -ましょう: 食べましょう.
    PoliteVolitional,
    /// Polite te-form -まして: 食べまして.
    PoliteTe,
    Past,
    Te,
    Negative,
    AdjectivePolite,
    Potential,
    Passive,
    Causative,
    CausativePassive,
    Desiderative,
    Volitional,
    Imperative,
    Progressive,
    Completion,
    Preparation,
    /// Plain predicate + だろう / でしょう.
    Conjectural,
    /// -たがる, followed by the existing -たい analysis.
    ApparentDesire,
    /// Bare 連用形 stem: 書き, 食べ, 勉強し.
    Continuative,
    /// Adverbial -く of an i-adjective: 強く, 食べたく.
    Adverbial,
    /// Negative continuative -ず: 書かず, せず.
    NegativeContinuative,
    /// Classical attributive -き of an i-adjective: 白き.
    Attributive,
    /// Appearance -そう after a 連用形 or adjective stem: 降りそう, 強そう.
    Appearance,
    /// Conditional -ば: 書けば, 食べれば, 高ければ.
    Conditional,
    /// Contracted conditional -ゃ: 見りゃ, 書きゃ, 高けりゃ, 行かなきゃ.
    ContractedConditional,
    /// Past conditional -たら: 食べたら, 高かったら.
    PastConditional,
    /// Representative -たり: 食べたり, 遊んだり.
    Representative,
    /// Contracted -ては/-では: 食べちゃ, 読んじゃ.
    ContractedTeWa,
    /// Simultaneous -ながら after a 連用形: 書きながら.
    Simultaneous,
    /// Auxiliary -すぎる/-過ぎる after a 連用形 or adjective stem: 食べすぎる, 高すぎる.
    Excessive,
    /// Short causative -aす/-さす, conjugating as Godan: 使わす, 浴びさす.
    ShortCausative,
    /// Polite imperative -なさい after a 連用形: 食べなさい.
    PoliteImperative,
    /// Classical negative -ぬ/-ざる: 知らぬ, 知らざる.
    ClassicalNegative,
    /// Negative volitional -まい: 行くまい, 食べまい.
    NegativeVolitional,
    /// Noun from an i-adjective stem with -さ: 高さ.
    Nominalized,
    /// Appearance -げ after an i-adjective stem: 寂しげ.
    Seeming,
    /// Contemptuous -やがる after a 連用形, conjugating as Godan: 食べやがる.
    Contemptuous,
    /// Request -てください/-て下さい: 食べてください.
    PoliteRequest,
    /// Negative request -ないでください/-ないで下さい: 食べないでください.
    NegativeRequest,
    /// Attempt -てみる/-て見る, conjugating as Ichidan: 食べてみた.
    Attempt,
    /// Direction away -ていく/-て行く, conjugating as Godan: 食べていった.
    DirectionalAway,
    /// Direction toward -てくる/-て来る, conjugating as kuru: 買ってきた.
    DirectionalToward,
    /// Favor for someone -てあげる/-てやる: 書いてあげた, 読んでやる.
    Benefactive,
    /// Favor done for the speaker -てくれる/-てくださる: 書いてくれた, 書いてくださった.
    FavorReceived,
    /// Favor the speaker gets done -てもらう/-ていただく: 読んでもらった, 書いていただく.
    FavorAsked,
    /// State left by an action -てある, conjugating as Godan: 書いてある.
    Resultative,
    /// Emphatic negative -やしない after a 連用形, conjugating as an i-adjective: 来やしない.
    EmphaticNegative,
    /// Colloquial prohibitive -んな of a る-verb: 忘れんな, すんな.
    Prohibitive,
    /// Colloquial sound change of an i-adjective ending: 知らねえ → 知らない, すげえ → すごい.
    SoundChange,
    /// Colloquial ん for ら/れ/り before な: 分かんない → 分からない, 帰んなさい → 帰りなさい.
    NContraction,
    /// Kansai negative -へん/-ひん: 行かへん, 食べへん.
    KansaiNegative,
}

impl Inflection {
    /// The forms that may stand inside this one, so a rule may take them apart after it: the past た wraps a
    /// te-construction (食べていた), a te-construction wraps the voice and another te-construction (食べさせている,
    /// 食べてしまっている), the passive wraps the causative (食べさせられる). Forms outside this set are left alone,
    /// which keeps 食べられさせる and 食べるだろうだろう out. `class` is the class of the word this form was taken
    /// from.
    fn inner(self, class: InflectionClass) -> Inflections {
        use Inflection::*;
        let te_constructions = Inflections::of(&[
            Progressive,
            Completion,
            Preparation,
            Attempt,
            DirectionalAway,
            DirectionalToward,
            Benefactive,
            FavorReceived,
            FavorAsked,
            Resultative,
        ]);
        // What a verb may be made of before an ending or a te-construction is added to it.
        let verb = te_constructions.with(&[
            Passive,
            Potential,
            CausativePassive,
            Causative,
            ShortCausative,
            Excessive,
            Contemptuous,
            ApparentDesire,
        ]);
        // What stands before an ending: a verb, its negative or its desire.
        let endings = verb.with(&[Negative, EmphaticNegative, Desiderative]);
        match self {
            // A plain predicate before だろう: past, negative, desire or any verb.
            Conjectural => verb.with(&[Past, Negative, EmphaticNegative, Desiderative]),
            // です after an adjective: 高かったです, 食べないです, 食べたいです.
            AdjectivePolite => Inflections::of(&[Past, Negative, EmphaticNegative, Desiderative]),
            // A bare -てい stem is mostly -ていく/-ていった, and -て itself is not a -てる stem. The 連用形 of the Godan
            // おる stays: 書いており.
            Continuative if class == InflectionClass::Ichidan => endings.without(Progressive),
            Continuative
            | Polite
            | PolitePast
            | PoliteNegative
            | PoliteNegativePast
            | PoliteVolitional
            | PoliteTe
            | Past
            | Te
            | Volitional
            | Imperative
            | Adverbial
            | NegativeContinuative
            | Attributive
            | Appearance
            | Conditional
            | PastConditional
            | Representative
            | ContractedTeWa
            | Simultaneous
            | PoliteImperative
            | NegativeVolitional
            | Nominalized
            | Seeming
            | PoliteRequest
            | NegativeRequest
            | ContractedConditional => endings,
            // Only the causative stands inside the prohibitive (待たせんな): 忘れられんな is 忘れられん and な.
            Prohibitive => Inflections::of(&[Causative, ShortCausative]),
            Negative | ClassicalNegative | KansaiNegative | EmphaticNegative => {
                verb.with(&[Desiderative])
            }
            // 着られたい is read as the passive under たい, not as the potential.
            Desiderative => verb.without(Potential),
            // たがる is built on たい: 食べたがる → 食べたい → 食べる.
            ApparentDesire => Inflections::of(&[Desiderative]),
            // ないでいる, ないでおく are built on ないで, the te-form of ない: only the negative stands inside.
            Progressive | Preparation if class == InflectionClass::IAdjective => {
                Inflections::of(&[Negative])
            }
            // ている stands outside the other te-constructions (食べてしまっている, なって来ていた): 待っていて来ない is
            // the te-form of 待っている and then 来ない.
            Progressive | Completion | Preparation | Attempt | DirectionalAway
            | DirectionalToward | Benefactive | FavorReceived | FavorAsked | Resultative => {
                verb.without(Progressive)
            }
            Passive => Inflections::of(&[Causative, Excessive]),
            // 書いてもらえる is the potential of 書いてもらう.
            Potential => Inflections::of(&[Excessive, FavorAsked]),
            CausativePassive => Inflections::of(&[Excessive]),
            // A sound change rewrites the written text: what follows takes it apart as the text itself.
            SoundChange | NContraction => Inflections::ALL,
            Causative | ShortCausative | Excessive | Contemptuous => Inflections::NONE,
        }
    }
}

/// A set of [`Inflection`]s.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Inflections(u64);

impl Inflections {
    const NONE: Self = Self(0);
    /// What the word as written may be: any form.
    const ALL: Self = Self(u64::MAX);

    fn of(inflections: &[Inflection]) -> Self {
        Self::NONE.with(inflections)
    }

    fn with(self, inflections: &[Inflection]) -> Self {
        Self(
            inflections
                .iter()
                .fold(self.0, |set, &inflection| set | Self::bit(inflection)),
        )
    }

    fn without(self, inflection: Inflection) -> Self {
        Self(self.0 & !Self::bit(inflection))
    }

    fn contains(self, inflection: Inflection) -> bool {
        self.0 & Self::bit(inflection) != 0
    }

    fn bit(inflection: Inflection) -> u64 {
        1 << inflection as u8
    }
}

// One bit per form: the last variant must fit into the set.
const _: () = assert!((Inflection::KansaiNegative as u8) < 64);

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
pub struct DeinflectionStep {
    pub from: String,
    pub to: String,
    pub inflection: Inflection,
    pub required_class: InflectionClass,
}

pub(crate) struct Candidate {
    pub word: String,
    pub span: Utf8Span,
    pub source_chars: usize,
    pub class: Option<InflectionClass>,
    /// The forms a rule may take apart next.
    inner: Inflections,
    /// The word is still written text: the lookup text, what stands before だろう or です, or the text after a
    /// colloquial sound change (知らねえ → 知らない).
    written: bool,
    pub normalizations: Vec<NormalizationStep>,
    pub steps: Vec<DeinflectionStep>,
}

pub(crate) struct Candidates {
    pub items: Vec<Candidate>,
    pub candidate_limited: bool,
    pub depth_limited: bool,
}

/// Optional rule groups on top of the base conjugations.
#[derive(Clone, Copy)]
pub(crate) struct RuleSet {
    pub extended: bool,
    pub stem: bool,
    pub connective: bool,
    pub auxiliary: bool,
    pub kansai: bool,
}

pub(crate) fn generate(
    text: &str,
    spans: Vec<Utf8Span>,
    normalization: Option<&NormalizationOptions>,
    rule_set: RuleSet,
    max_depth: usize,
    max_candidates: usize,
    cancellation: &CancellationToken,
) -> Result<Candidates, Error> {
    let mut output = Candidates {
        items: Vec::new(),
        candidate_limited: false,
        depth_limited: false,
    };
    for &span in &spans {
        if output.items.len() == max_candidates {
            output.candidate_limited = true;
            break;
        }
        let word = &text[span.range()];
        output.items.push(Candidate {
            word: word.to_owned(),
            span,
            source_chars: word.chars().count(),
            class: None,
            inner: Inflections::ALL,
            written: true,
            normalizations: Vec::new(),
            steps: Vec::new(),
        });
    }
    if let Some(norm) = normalization {
        'norm_spans: for &span in &spans {
            cancellation.check()?;
            if !normalize::has_valid_cluster_boundaries(text, span) {
                continue;
            }
            let source = &text[span.range()];
            let source_chars = source.chars().count();
            for variant in normalize::expand(source, norm) {
                if output.items.len() == max_candidates {
                    output.candidate_limited = true;
                    break 'norm_spans;
                }
                output.items.push(Candidate {
                    word: variant.word,
                    span,
                    source_chars,
                    class: None,
                    inner: Inflections::ALL,
                    written: true,
                    normalizations: variant.steps,
                    steps: Vec::new(),
                });
            }
        }
    }
    let rules = cached_rules(rule_set);
    let mut seen = HashSet::new();
    let mut index = 0;
    // Never iterate the set: generation order must not depend on its hash seed.
    while index < output.items.len() {
        cancellation.check()?;
        for rule in rules {
            let parent = &output.items[index];
            let Some(step) = rule.apply(parent) else {
                continue;
            };
            if parent.steps.iter().any(|old| old.from == step.to) {
                continue;
            }
            if parent.steps.len() == max_depth {
                output.depth_limited = true;
                continue;
            }
            let mut steps = parent.steps.clone();
            steps.push(step.clone());
            let key = (
                parent.span,
                step.to.clone(),
                rule.class,
                parent.normalizations.clone(),
                steps.clone(),
            );
            if seen.contains(&key) {
                continue;
            }
            if output.items.len() == max_candidates {
                output.candidate_limited = true;
                continue;
            }
            let next = Candidate {
                word: step.to,
                span: parent.span,
                source_chars: parent.source_chars,
                class: Some(rule.class),
                inner: rule.inflection.inner(rule.class),
                written: matches!(
                    rule.inflection,
                    Inflection::Conjectural
                        | Inflection::AdjectivePolite
                        | Inflection::SoundChange
                        | Inflection::NContraction
                ),
                normalizations: parent.normalizations.clone(),
                steps,
            };
            seen.insert(key);
            output.items.push(next);
        }
        index += 1;
    }
    Ok(output)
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
const KURU_AUXILIARY: Input = Input::Auxiliary(InflectionClass::Kuru);

struct Rule {
    suffix: String,
    replacement: &'static str,
    class: InflectionClass,
    inflection: Inflection,
    input: Input,
    empty_stem: bool,
    guard: Guard,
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
            guard: Guard::None,
        }
    }

    /// The word as written takes any rule; a word some rule produced takes a rule for its class and for a form
    /// that may stand inside the one taken apart before.
    fn accepts(&self, parent: &Candidate) -> bool {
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

    fn apply(&self, parent: &Candidate) -> Option<DeinflectionStep> {
        if !self.accepts(parent) {
            return None;
        }
        let stem = parent.word.strip_suffix(&self.suffix)?;
        if stem.is_empty() && !self.empty_stem {
            return None;
        }
        let to = format!("{stem}{}", self.replacement);
        if to.is_empty() || to == parent.word {
            return None;
        }
        let excluded = match self.guard {
            Guard::None => false,
            // 深めていた is the past of 深めている, not of a く-verb 深めてく: -てく has its own rules.
            Guard::RegularKu => ["行く", "いく", "往く", "逝く", "ゆく", "てく", "でく"]
                .iter()
                .any(|end| to.ends_with(end)),
            Guard::RegularU => ["問う", "請う", "乞う"].iter().any(|end| to.ends_with(end)),
            Guard::AruNegative => ["ある", "有る", "在る"].iter().any(|end| to.ends_with(end)),
            Guard::Adjective => matches!(to.as_str(), "いい" | "かっこいい" | "格好いい"),
            Guard::IchidanStem => !stem.chars().last().is_some_and(|last| {
                "いきぎしじちぢにひびぴみりえけげせぜてでねへべぺめれ".contains(last)
                    || ('\u{4E00}'..='\u{9FFF}').contains(&last)
            }),
            Guard::LongStem => {
                let mut chars = stem.chars();
                let kana = |ch: char| ('\u{3041}'..='\u{30FF}').contains(&ch);
                chars.next().is_some_and(kana) && chars.next().is_none()
            }
        };
        if excluded {
            return None;
        }
        Some(DeinflectionStep {
            from: parent.word.clone(),
            to,
            inflection: self.inflection,
            required_class: self.class,
        })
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

fn push_suru_and_kuru(
    rules: &mut Vec<Rule>,
    suru_suffix: String,
    kuru_kana: String,
    kuru_kanji: String,
    reason: Inflection,
    input: Input,
) {
    use InflectionClass::{Kuru, Suru};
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
    push_suru_and_kuru(
        rules,
        format!("し{ending}"),
        format!("き{ending}"),
        format!("来{ending}"),
        reason,
        input,
    );
}

/// Honorific verbs whose polite stem is い, not り: いらっしゃいます, なさいませ, くださいました, ございます.
/// The imperative drops ます as well: いらっしゃい, なさい, ください. The whole word is the suffix, so the stem is empty.
fn push_honorific_rules(rules: &mut Vec<Rule>) {
    use Inflection::*;
    use InflectionClass::Godan;
    for verb in [
        "いらっしゃる",
        "おっしゃる",
        "仰る",
        "なさる",
        "くださる",
        "下さる",
        "ござる",
        "御座る",
    ] {
        let polite = format!("{}い", verb.trim_end_matches('る'));
        for (ending, reason) in [
            ("ます", Polite),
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
        if !matches!(verb, "仰る" | "ござる" | "御座る") {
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
    for lemma in ["う", "つ", "る"] {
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
        "ぐ",
        Godan,
        reason,
        input,
    ));
    for lemma in ["ぬ", "ぶ", "む"] {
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
        ("問う", "問う"),
        ("請う", "請う"),
        ("乞う", "乞う"),
    ] {
        let mut rule =
            Rule::with_input(format!("{surface}{unvoiced}"), lemma, Godan, reason, input);
        rule.empty_stem = true;
        rules.push(rule);
    }
    push_suru_and_kuru(
        rules,
        format!("し{unvoiced}"),
        format!("き{unvoiced}"),
        format!("来{unvoiced}"),
        reason,
        input,
    );
}

/// The rules of each of the 32 rule sets, built once per process: about a thousand rules take 47 µs to build, as long
/// as deinflecting a short word.
fn cached_rules(rule_set: RuleSet) -> &'static [Rule] {
    static SETS: [OnceLock<Vec<Rule>>; 32] = [const { OnceLock::new() }; 32];
    let RuleSet {
        extended,
        stem,
        connective,
        auxiliary,
        kansai,
    } = rule_set;
    let index = [extended, stem, connective, auxiliary, kansai]
        .iter()
        .enumerate()
        .map(|(bit, &on)| usize::from(on) << bit)
        .sum::<usize>();
    SETS[index].get_or_init(|| rules(rule_set))
}

fn rules(
    RuleSet {
        extended,
        stem,
        connective,
        auxiliary,
        kansai,
    }: RuleSet,
) -> Vec<Rule> {
    use Inflection::*;
    use InflectionClass::*;
    let mut rules = Vec::new();
    for (ending, reason) in [
        ("ます", Polite),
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

    push_te_stem_rules(&mut rules, "た", "だ", Past, Input::Ending);
    push_te_stem_rules(&mut rules, "て", "で", Te, Input::Ending);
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
    push_suru_and_kuru(
        &mut rules,
        "しない".into(),
        "こない".into(),
        "来ない".into(),
        Negative,
        ADJECTIVE_AUXILIARY,
    );

    // Passive: -られる (v1/vk), -aれる (v5), される (vs).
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
    push_suru_and_kuru(
        &mut rules,
        "される".into(),
        "こられる".into(),
        "来られる".into(),
        Passive,
        ICHIDAN_AUXILIARY,
    );

    // Potential: -られる / ra-nuki -れる (v1/vk), -eる (v5), できる (vs).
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
    push_suru_and_kuru(
        &mut rules,
        "できる".into(),
        "こられる".into(),
        "来られる".into(),
        Potential,
        ICHIDAN_AUXILIARY,
    );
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
    push_suru_and_kuru(
        &mut rules,
        "させる".into(),
        "こさせる".into(),
        "来させる".into(),
        Causative,
        ICHIDAN_AUXILIARY,
    );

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
    push_suru_and_kuru(
        &mut rules,
        "しよう".into(),
        "こよう".into(),
        "来よう".into(),
        Volitional,
        Input::Ending,
    );

    // Imperative: -ろ/-よ (v1), -e (v5), しろ/せよ (vs), こい/来い (vk).
    rules.push(Rule::new("ろ", "る", Ichidan, Imperative));
    rules.push(Rule::new("よ", "る", Ichidan, Imperative));
    for (stem, lemma) in GODAN_E_ROW {
        rules.push(Rule::new(stem, lemma, Godan, Imperative));
    }
    push_suru_and_kuru(
        &mut rules,
        "しろ".into(),
        "こい".into(),
        "来い".into(),
        Imperative,
        Input::Ending,
    );
    rules.push(Rule::new("せよ", "する", Suru, Imperative));
    let mut seyo_noun = Rule::new("せよ", "", Suru, Imperative);
    seyo_noun.empty_stem = false;
    rules.push(seyo_noun);

    for (suffix, lemma, reason) in [
        ("かった", "い", Past),
        ("くない", "い", Negative),
        ("くて", "い", Te),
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
        // -たがる conjugates as Godan; -たい is an i-adjective intermediate.
        rules.push(Rule::with_input(
            "たがる",
            "たい",
            IAdjective,
            ApparentDesire,
            GODAN_AUXILIARY,
        ));
        for suffix in ["だろう", "でしょう"] {
            for class in [Ichidan, Godan, Suru, Kuru, IAdjective] {
                rules.push(Rule::new(suffix, "", class, Conjectural));
            }
        }
        // 高かったろう: the past of an adjective takes ろう without だ.
        rules.push(Rule::new("かったろう", "かった", IAdjective, Conjectural));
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
    push_suru_and_kuru(
        rules,
        "すれば".into(),
        "くれば".into(),
        "来れば".into(),
        Conditional,
        Input::Ending,
    );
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
    push_suru_and_kuru(
        rules,
        "すりゃ".into(),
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
        ("かったら", PastConditional),
        ("かったり", Representative),
    ] {
        let mut rule = Rule::new(suffix, "い", IAdjective, reason);
        rule.guard = Guard::Adjective;
        rules.push(rule);
    }

    let ichidan = rules.len();
    push_renyokei_rules(rules, "ながら", Simultaneous, Input::Ending);
    rules[ichidan].guard = Guard::IchidanStem;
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
    push_suru_and_kuru(
        rules,
        "せず".into(),
        "こず".into(),
        "来ず".into(),
        NegativeContinuative,
        Input::Ending,
    );

    // Short causative -さす (v1) / -aす (v5) conjugates as Godan.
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

/// Pushes a mizenkei (-a row) ending: v1 stem, v5 a-row, vs and vk.
fn push_mizenkei_rules(
    rules: &mut Vec<Rule>,
    ending: &str,
    (suru, kuru_kana, kuru_kanji): (&str, &str, &str),
    reason: Inflection,
) {
    use InflectionClass::{Godan, Ichidan};
    let mut ichidan = Rule::new(ending, "る", Ichidan, reason);
    ichidan.guard = Guard::IchidanStem;
    rules.push(ichidan);
    for (stem, lemma) in GODAN_A_ROW {
        rules.push(Rule::new(format!("{stem}{ending}"), lemma, Godan, reason));
    }
    push_suru_and_kuru(
        rules,
        suru.into(),
        kuru_kana.into(),
        kuru_kanji.into(),
        reason,
        Input::Ending,
    );
}

/// Auxiliaries and suffixes: -ちまう, -なさい, -ぬ/-ざる/-ねば, -ん, -まい, -さ, -げ, -やがる, -やしない,
/// -てください, -てみる, -ていく, -てくる, -てあげる/-てやる, -てくれる/-てくださる, -てもらう/-ていただく, -てある,
/// and the colloquial sound changes. Contracted -てく is left out: it matches the past -ていた
/// (深めていた → 深めてく).
fn push_auxiliary_rules(rules: &mut Vec<Rule>) {
    use Inflection::*;
    use InflectionClass::*;
    push_te_stem_rules(rules, "ちまう", "じまう", Completion, GODAN_AUXILIARY);
    push_guarded_renyokei_rules(rules, "なさい", PoliteImperative, Input::Ending);
    push_guarded_renyokei_rules(rules, "やがる", Contemptuous, GODAN_AUXILIARY);
    push_guarded_renyokei_rules(rules, "やしない", EmphaticNegative, ADJECTIVE_AUXILIARY);
    push_guarded_renyokei_rules(rules, "やしません", EmphaticNegative, Input::Ending);

    push_mizenkei_rules(rules, "ぬ", ("せぬ", "こぬ", "来ぬ"), ClassicalNegative);
    push_mizenkei_rules(
        rules,
        "ざる",
        ("せざる", "こざる", "来ざる"),
        ClassicalNegative,
    );
    push_mizenkei_rules(rules, "ねば", ("せねば", "こねば", "来ねば"), Conditional);
    push_mizenkei_rules(rules, "ん", ("せん", "こん", "来ん"), Negative);

    // -まい after the dictionary form, or after a v1 stem (食べまい) and す (すまい).
    for class in [Ichidan, Godan, Suru, Kuru] {
        rules.push(Rule::new("まい", "", class, NegativeVolitional));
    }
    let mut stem = Rule::new("まい", "る", Ichidan, NegativeVolitional);
    stem.guard = Guard::IchidanStem;
    rules.push(stem);
    rules.push(Rule::new("すまい", "する", Suru, NegativeVolitional));

    for (suffix, reason) in [
        ("さ", Nominalized),
        ("げ", Seeming),
        // なさげ, よさげ keep さ like -そう.
        ("さげ", Seeming),
    ] {
        let mut rule = Rule::new(suffix, "い", IAdjective, reason);
        rule.guard = Guard::Adjective;
        rules.push(rule);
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
        push_suru_and_kuru(
            rules,
            format!("し{ending}"),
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
    push_suru_and_kuru(
        rules,
        "すんな".into(),
        "くんな".into(),
        "来んな".into(),
        Prohibitive,
        Input::Ending,
    );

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
    ] {
        rules.push(Rule::new(suffix, replacement, IAdjective, SoundChange));
    }
    // ら/れ/り turn into ん before な, Yomitan's `n-slang`.
    for (suffix, replacement, class) in [
        ("らんない", "られない", IAdjective),
        ("んない", "らない", IAdjective),
        ("んなきゃ", "らなきゃ", IAdjective),
        ("んなきゃ", "れなきゃ", IAdjective),
        ("んなさい", "りなさい", Godan),
    ] {
        rules.push(Rule::new(suffix, replacement, class, NContraction));
    }
}

/// Kansai negative -へん/-ひん and the う-onbin te/past forms of わ-row Godan verbs (買うて).
fn push_kansai_rules(rules: &mut Vec<Rule>) {
    use Inflection::*;
    use InflectionClass::*;
    for ending in ["へん", "ひん"] {
        let mut ichidan = Rule::new(ending, "る", Ichidan, KansaiNegative);
        ichidan.guard = Guard::IchidanStem;
        rules.push(ichidan);
    }
    for row in [GODAN_A_ROW, GODAN_E_ROW] {
        for (stem, lemma) in row {
            rules.push(Rule::new(
                format!("{stem}へん"),
                lemma,
                Godan,
                KansaiNegative,
            ));
        }
    }
    for suru in ["せえへん", "せーへん", "しいひん"] {
        rules.push(Rule::new(suru, "する", Suru, KansaiNegative));
        let mut noun = Rule::new(suru, "", Suru, KansaiNegative);
        noun.empty_stem = false;
        rules.push(noun);
    }
    for kuru in ["けえへん", "こーへん", "きいひん"] {
        rules.push(Rule::new(kuru, "くる", Kuru, KansaiNegative));
    }
    rules.push(Rule::new("来へん", "来る", Kuru, KansaiNegative));
    for (suffix, reason) in [
        ("うて", Te),
        ("うた", Past),
        ("うたら", PastConditional),
        ("うたり", Representative),
    ] {
        rules.push(Rule::new(suffix, "う", Godan, reason));
    }
}
