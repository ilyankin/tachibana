//! Independently authored reverse conjugation rules for a deliberately small subset.
//! Linguistic references and exclusions are recorded in ADR 0005, 0008 and 0011-0013.

use crate::{
    CancellationToken, Error, Utf8Span,
    language::normalize::{self, NormalizationOptions, NormalizationStep},
};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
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
    /// Favor for someone -てあげる/-て上げる, conjugating as Ichidan: 書いてあげた.
    Benefactive,
    /// Kansai negative -へん/-ひん: 行かへん, 食べへん.
    KansaiNegative,
}

impl Inflection {
    /// Strict outer-to-inner morphotactic layer (0 = outermost surface polite, 6 = innermost, next to the root).
    /// The te-compounds (4) wrap the passive and causative stems: 見させられている is ている over られる over させる.
    fn reverse_layer(self) -> u8 {
        match self {
            Self::AdjectivePolite | Self::Conjectural => 0,
            Self::Polite
            | Self::Continuative
            | Self::Adverbial
            | Self::NegativeContinuative
            | Self::Attributive
            | Self::Appearance
            | Self::Conditional
            | Self::PastConditional
            | Self::Representative
            | Self::ContractedTeWa
            | Self::Simultaneous
            | Self::PoliteImperative
            | Self::NegativeVolitional
            | Self::Nominalized
            | Self::Seeming
            | Self::PoliteRequest
            | Self::NegativeRequest
            | Self::PolitePast
            | Self::PoliteNegative
            | Self::PoliteNegativePast
            | Self::PoliteVolitional
            | Self::PoliteTe
            | Self::Past
            | Self::Te
            | Self::Volitional
            | Self::Imperative => 1,
            Self::Negative | Self::ClassicalNegative | Self::KansaiNegative => 2,
            Self::Desiderative | Self::ApparentDesire => 3,
            Self::Progressive
            | Self::Completion
            | Self::Preparation
            | Self::Attempt
            | Self::DirectionalAway
            | Self::DirectionalToward
            | Self::Benefactive => 4,
            Self::Potential | Self::Passive | Self::CausativePassive => 5,
            Self::Causative | Self::Excessive | Self::ShortCausative | Self::Contemptuous => 6,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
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
                    normalizations: variant.steps,
                    steps: Vec::new(),
                });
            }
        }
    }
    let rules = rules(rule_set);
    let mut seen = HashSet::new();
    let mut index = 0;
    // Never iterate the set: generation order must not depend on its hash seed.
    while index < output.items.len() {
        cancellation.check()?;
        for rule in &rules {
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
}

#[derive(Clone, Copy)]
enum Stage {
    SurfaceOnly,
    Adjective,
    IchidanAuxiliary,
    GodanAuxiliary,
    KuruAuxiliary,
    Causative,
}

impl Stage {
    fn accepts(
        self,
        parent: &Candidate,
        next_inflection: Inflection,
        target_class: InflectionClass,
    ) -> bool {
        let Some(class) = parent.class else {
            return true;
        };
        let Some(last) = parent.steps.last().map(|step| step.inflection) else {
            return false;
        };
        let last_layer = last.reverse_layer();
        let next_layer = next_inflection.reverse_layer();
        match self {
            Self::SurfaceOnly => {
                last == Inflection::Conjectural
                    && next_inflection == Inflection::Past
                    && class == target_class
            }
            Self::Adjective => {
                class == InflectionClass::IAdjective
                    && (last_layer < next_layer
                        || (last == Inflection::ApparentDesire
                            && next_inflection == Inflection::Desiderative))
            }
            Self::IchidanAuxiliary => {
                class == InflectionClass::Ichidan
                    && last_layer < next_layer
                    && !(next_inflection == Inflection::Potential
                        && last == Inflection::Desiderative)
                    // A bare -てい stem is mostly -ていく/-ていった, and -て itself is not a -てる stem.
                    && !(next_inflection == Inflection::Progressive
                        && last == Inflection::Continuative)
            }
            Self::GodanAuxiliary => class == InflectionClass::Godan && last_layer < 4,
            Self::KuruAuxiliary => class == InflectionClass::Kuru && last_layer < 4,
            Self::Causative => {
                class == InflectionClass::Ichidan && (last_layer < 5 || last == Inflection::Passive)
            }
        }
    }
}

struct Rule {
    suffix: String,
    replacement: &'static str,
    class: InflectionClass,
    inflection: Inflection,
    stage: Stage,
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
        Self::with_stage(suffix, replacement, class, inflection, Stage::SurfaceOnly)
    }

    fn with_stage(
        suffix: impl Into<String>,
        replacement: &'static str,
        class: InflectionClass,
        inflection: Inflection,
        stage: Stage,
    ) -> Self {
        Self {
            suffix: suffix.into(),
            replacement,
            class,
            inflection,
            stage,
            empty_stem: matches!(class, InflectionClass::Suru | InflectionClass::Kuru),
            guard: Guard::None,
        }
    }

    fn apply(&self, parent: &Candidate) -> Option<DeinflectionStep> {
        if parent
            .steps
            .last()
            .is_some_and(|step| step.inflection == Inflection::Conjectural)
            && matches!(
                self.inflection,
                Inflection::Conjectural
                    | Inflection::Polite
                    | Inflection::PolitePast
                    | Inflection::PoliteNegative
                    | Inflection::PoliteNegativePast
                    | Inflection::AdjectivePolite
                    | Inflection::Te
                    | Inflection::Volitional
                    | Inflection::Imperative
            )
        {
            return None;
        }
        if !self.stage.accepts(parent, self.inflection, self.class) {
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
            Guard::RegularKu => ["行く", "いく", "往く", "逝く", "ゆく"]
                .iter()
                .any(|end| to.ends_with(end)),
            Guard::RegularU => ["問う", "請う", "乞う"].iter().any(|end| to.ends_with(end)),
            Guard::AruNegative => ["ある", "有る", "在る"].iter().any(|end| to.ends_with(end)),
            Guard::Adjective => matches!(to.as_str(), "いい" | "かっこいい" | "格好いい"),
            Guard::IchidanStem => !stem.chars().last().is_some_and(|last| {
                "いきぎしじちぢにひびぴみりえけげせぜてでねへべぺめれ".contains(last)
                    || ('\u{4E00}'..='\u{9FFF}').contains(&last)
            }),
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
    stage: Stage,
) {
    use InflectionClass::{Kuru, Suru};
    rules.push(Rule::with_stage(
        suru_suffix.clone(),
        "する",
        Suru,
        reason,
        stage,
    ));
    let mut noun = Rule::with_stage(suru_suffix, "", Suru, reason, stage);
    noun.empty_stem = false;
    rules.push(noun);
    rules.push(Rule::with_stage(kuru_kana, "くる", Kuru, reason, stage));
    rules.push(Rule::with_stage(kuru_kanji, "来る", Kuru, reason, stage));
}

fn push_renyokei_rules(rules: &mut Vec<Rule>, ending: &str, reason: Inflection, stage: Stage) {
    use InflectionClass::{Godan, Ichidan};
    rules.push(Rule::with_stage(ending, "る", Ichidan, reason, stage));
    for (stem, lemma) in GODAN_I_ROW {
        rules.push(Rule::with_stage(
            format!("{stem}{ending}"),
            lemma,
            Godan,
            reason,
            stage,
        ));
    }
    push_suru_and_kuru(
        rules,
        format!("し{ending}"),
        format!("き{ending}"),
        format!("来{ending}"),
        reason,
        stage,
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
            ("まして", PoliteTe),
            ("ませ", PoliteImperative),
        ] {
            let mut rule = Rule::with_stage(
                format!("{polite}{ending}"),
                verb,
                Godan,
                reason,
                Stage::SurfaceOnly,
            );
            rule.empty_stem = true;
            rules.push(rule);
        }
        if !matches!(verb, "仰る" | "ござる" | "御座る") {
            let mut rule = Rule::with_stage(polite, verb, Godan, Imperative, Stage::SurfaceOnly);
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
    stage: Stage,
) {
    use InflectionClass::{Godan, Ichidan};
    rules.push(Rule::with_stage(unvoiced, "る", Ichidan, reason, stage));
    for lemma in ["う", "つ", "る"] {
        let mut rule = Rule::with_stage(format!("っ{unvoiced}"), lemma, Godan, reason, stage);
        if lemma == "う" {
            rule.guard = Guard::RegularU;
        }
        rules.push(rule);
    }
    let mut ku = Rule::with_stage(format!("い{unvoiced}"), "く", Godan, reason, stage);
    ku.guard = Guard::RegularKu;
    rules.push(ku);
    rules.push(Rule::with_stage(
        format!("し{unvoiced}"),
        "す",
        Godan,
        reason,
        stage,
    ));
    rules.push(Rule::with_stage(
        format!("い{voiced}"),
        "ぐ",
        Godan,
        reason,
        stage,
    ));
    for lemma in ["ぬ", "ぶ", "む"] {
        rules.push(Rule::with_stage(
            format!("ん{voiced}"),
            lemma,
            Godan,
            reason,
            stage,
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
            Rule::with_stage(format!("{surface}{unvoiced}"), lemma, Godan, reason, stage);
        rule.empty_stem = true;
        rules.push(rule);
    }
    push_suru_and_kuru(
        rules,
        format!("し{unvoiced}"),
        format!("き{unvoiced}"),
        format!("来{unvoiced}"),
        reason,
        stage,
    );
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
        ("まして", PoliteTe),
    ] {
        push_renyokei_rules(&mut rules, ending, reason, Stage::SurfaceOnly);
    }
    push_honorific_rules(&mut rules);
    push_renyokei_rules(&mut rules, "たい", Desiderative, Stage::Adjective);

    push_te_stem_rules(&mut rules, "た", "だ", Past, Stage::SurfaceOnly);
    push_te_stem_rules(&mut rules, "て", "で", Te, Stage::SurfaceOnly);
    push_te_stem_rules(
        &mut rules,
        "ている",
        "でいる",
        Progressive,
        Stage::IchidanAuxiliary,
    );
    push_te_stem_rules(
        &mut rules,
        "てる",
        "でる",
        Progressive,
        Stage::IchidanAuxiliary,
    );
    // おる is the humble ている and conjugates as Godan: 食べております, 読んでおりました.
    push_te_stem_rules(
        &mut rules,
        "ておる",
        "でおる",
        Progressive,
        Stage::GodanAuxiliary,
    );
    push_te_stem_rules(
        &mut rules,
        "てしまう",
        "でしまう",
        Completion,
        Stage::GodanAuxiliary,
    );
    push_te_stem_rules(
        &mut rules,
        "ちゃう",
        "じゃう",
        Completion,
        Stage::GodanAuxiliary,
    );
    push_te_stem_rules(
        &mut rules,
        "ておく",
        "でおく",
        Preparation,
        Stage::GodanAuxiliary,
    );
    push_te_stem_rules(
        &mut rules,
        "とく",
        "どく",
        Preparation,
        Stage::GodanAuxiliary,
    );

    rules.push(Rule::with_stage(
        "ない",
        "る",
        Ichidan,
        Negative,
        Stage::Adjective,
    ));
    for (stem, lemma) in GODAN_A_ROW {
        let mut rule = Rule::with_stage(
            format!("{stem}ない"),
            lemma,
            Godan,
            Negative,
            Stage::Adjective,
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
        Stage::Adjective,
    );

    // Passive: -られる (v1/vk), -aれる (v5), される (vs).
    rules.push(Rule::with_stage(
        "られる",
        "る",
        Ichidan,
        Passive,
        Stage::IchidanAuxiliary,
    ));
    for (stem, lemma) in GODAN_A_ROW {
        rules.push(Rule::with_stage(
            format!("{stem}れる"),
            lemma,
            Godan,
            Passive,
            Stage::IchidanAuxiliary,
        ));
    }
    push_suru_and_kuru(
        &mut rules,
        "される".into(),
        "こられる".into(),
        "来られる".into(),
        Passive,
        Stage::IchidanAuxiliary,
    );

    // Potential: -られる / ra-nuki -れる (v1/vk), -eる (v5), できる (vs).
    rules.push(Rule::with_stage(
        "られる",
        "る",
        Ichidan,
        Potential,
        Stage::IchidanAuxiliary,
    ));
    rules.push(Rule::with_stage(
        "れる",
        "る",
        Ichidan,
        Potential,
        Stage::IchidanAuxiliary,
    ));
    for (stem, lemma) in GODAN_E_ROW {
        rules.push(Rule::with_stage(
            format!("{stem}る"),
            lemma,
            Godan,
            Potential,
            Stage::IchidanAuxiliary,
        ));
    }
    push_suru_and_kuru(
        &mut rules,
        "できる".into(),
        "こられる".into(),
        "来られる".into(),
        Potential,
        Stage::IchidanAuxiliary,
    );
    rules.push(Rule::with_stage(
        "これる",
        "くる",
        Kuru,
        Potential,
        Stage::IchidanAuxiliary,
    ));
    rules.push(Rule::with_stage(
        "来れる",
        "来る",
        Kuru,
        Potential,
        Stage::IchidanAuxiliary,
    ));

    // Causative: -させる (v1/vs/vk), -aせる (v5). Can also sit inside Passive.
    rules.push(Rule::with_stage(
        "させる",
        "る",
        Ichidan,
        Causative,
        Stage::Causative,
    ));
    for (stem, lemma) in GODAN_A_ROW {
        rules.push(Rule::with_stage(
            format!("{stem}せる"),
            lemma,
            Godan,
            Causative,
            Stage::Causative,
        ));
    }
    push_suru_and_kuru(
        &mut rules,
        "させる".into(),
        "こさせる".into(),
        "来させる".into(),
        Causative,
        Stage::Causative,
    );

    // Contracted Godan causative-passive (-aされる, excluding す where 話される is simple passive).
    for (stem, lemma) in GODAN_A_ROW {
        if stem != "さ" {
            rules.push(Rule::with_stage(
                format!("{stem}される"),
                lemma,
                Godan,
                CausativePassive,
                Stage::IchidanAuxiliary,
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
        Stage::SurfaceOnly,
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
        Stage::SurfaceOnly,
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
        let stage = if reason == AdjectivePolite {
            Stage::SurfaceOnly
        } else {
            Stage::Adjective
        };
        let mut rule = Rule::with_stage(suffix, lemma, IAdjective, reason, stage);
        if reason != AdjectivePolite {
            rule.guard = Guard::Adjective;
        }
        rules.push(rule);
    }
    if extended {
        // -たがる conjugates as Godan; -たい is an i-adjective intermediate.
        rules.push(Rule::with_stage(
            "たがる",
            "たい",
            IAdjective,
            ApparentDesire,
            Stage::GodanAuxiliary,
        ));
        for suffix in ["だろう", "でしょう"] {
            for class in [Ichidan, Godan, Suru, Kuru, IAdjective] {
                rules.push(Rule::new(suffix, "", class, Conjectural));
            }
        }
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
        Stage::SurfaceOnly,
    );
    for (unvoiced, voiced, reason) in [
        ("たら", "だら", PastConditional),
        ("たり", "だり", Representative),
        ("ちゃ", "じゃ", ContractedTeWa),
    ] {
        push_te_stem_rules(rules, unvoiced, voiced, reason, Stage::SurfaceOnly);
    }
    for (suffix, reason) in [
        ("ければ", Conditional),
        ("かったら", PastConditional),
        ("かったり", Representative),
    ] {
        let mut rule = Rule::new(suffix, "い", IAdjective, reason);
        rule.guard = Guard::Adjective;
        rules.push(rule);
    }

    let ichidan = rules.len();
    push_renyokei_rules(rules, "ながら", Simultaneous, Stage::SurfaceOnly);
    rules[ichidan].guard = Guard::IchidanStem;
    // -すぎる conjugates as Ichidan, so it sits under the surface layer like -ている.
    for ending in ["すぎる", "過ぎる"] {
        let ichidan = rules.len();
        push_renyokei_rules(rules, ending, Excessive, Stage::IchidanAuxiliary);
        rules[ichidan].guard = Guard::IchidanStem;
        // なさすぎる, よさすぎる keep さ like -そう.
        for suffix in [ending.to_owned(), format!("さ{ending}")] {
            let mut rule =
                Rule::with_stage(suffix, "い", IAdjective, Excessive, Stage::IchidanAuxiliary);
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
        push_renyokei_rules(rules, ending, reason, Stage::SurfaceOnly);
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
        Stage::SurfaceOnly,
    );

    // Short causative -さす (v1) / -aす (v5) conjugates as Godan.
    rules.push(Rule::with_stage(
        "さす",
        "る",
        Ichidan,
        ShortCausative,
        Stage::GodanAuxiliary,
    ));
    for (stem, lemma) in GODAN_A_ROW {
        rules.push(Rule::with_stage(
            format!("{stem}す"),
            lemma,
            Godan,
            ShortCausative,
            Stage::GodanAuxiliary,
        ));
    }
}

/// Pushes a 連用形 ending whose Ichidan rule must keep an Ichidan-like stem.
fn push_guarded_renyokei_rules(
    rules: &mut Vec<Rule>,
    ending: &str,
    reason: Inflection,
    stage: Stage,
) {
    let ichidan = rules.len();
    push_renyokei_rules(rules, ending, reason, stage);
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
        Stage::SurfaceOnly,
    );
}

/// Auxiliaries and suffixes: -ちまう, -なさい, -ぬ/-ざる/-ねば, -ん, -まい, -さ, -げ, -やがる,
/// -てください, -てみる, -ていく, -てくる, -てあげる. Contracted -てく is left out: it matches
/// the start of -てくれる and the past -ていた (深めていた → 深めてく).
fn push_auxiliary_rules(rules: &mut Vec<Rule>) {
    use Inflection::*;
    use InflectionClass::*;
    push_te_stem_rules(rules, "ちまう", "じまう", Completion, Stage::GodanAuxiliary);
    push_guarded_renyokei_rules(rules, "なさい", PoliteImperative, Stage::SurfaceOnly);
    push_guarded_renyokei_rules(rules, "やがる", Contemptuous, Stage::GodanAuxiliary);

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
        rules.push(Rule::with_stage(
            ending,
            "る",
            Ichidan,
            NegativeRequest,
            Stage::SurfaceOnly,
        ));
        for (stem, lemma) in GODAN_A_ROW {
            let mut rule = Rule::with_stage(
                format!("{stem}{ending}"),
                lemma,
                Godan,
                NegativeRequest,
                Stage::SurfaceOnly,
            );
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
            Stage::SurfaceOnly,
        );
    }

    for (unvoiced, voiced, reason, stage) in [
        (
            "てください",
            "でください",
            PoliteRequest,
            Stage::SurfaceOnly,
        ),
        ("て下さい", "で下さい", PoliteRequest, Stage::SurfaceOnly),
        ("てみる", "でみる", Attempt, Stage::IchidanAuxiliary),
        ("て見る", "で見る", Attempt, Stage::IchidanAuxiliary),
        ("ていく", "でいく", DirectionalAway, Stage::GodanAuxiliary),
        ("て行く", "で行く", DirectionalAway, Stage::GodanAuxiliary),
        ("てくる", "でくる", DirectionalToward, Stage::KuruAuxiliary),
        ("て来る", "で来る", DirectionalToward, Stage::KuruAuxiliary),
        ("てあげる", "であげる", Benefactive, Stage::IchidanAuxiliary),
        ("て上げる", "で上げる", Benefactive, Stage::IchidanAuxiliary),
    ] {
        push_te_stem_rules(rules, unvoiced, voiced, reason, stage);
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
