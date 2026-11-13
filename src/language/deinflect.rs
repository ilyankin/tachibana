//! Independently authored reverse conjugation rules for a deliberately small subset.
//! Linguistic references and exclusions are recorded in ADR 0005, 0008 and 0011-0013; the order in which rules take
//! a word apart is recorded in ADR 0026; the colloquial forms and the te-constructions of giving and receiving in
//! ADR 0033.

use crate::{
    CancellationToken, Error, Utf8Span,
    language::normalize::{self, NormalizationOptions, NormalizationStep},
};
use serde::{Deserialize, Serialize};

mod rules;

use rules::cached_rules;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[non_exhaustive]
pub enum InflectionClass {
    #[serde(rename = "Ichidan")]
    Ichidan,
    #[serde(rename = "Godan")]
    Godan,
    #[serde(rename = "Suru")]
    Suru,
    #[serde(rename = "Kuru")]
    Kuru,
    #[serde(rename = "IAdjective")]
    IAdjective,
    #[serde(rename = "Zuru")]
    Zuru,
}

impl InflectionClass {
    /// Stable identifier shared by serialized results and foreign-language adapters.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ichidan => "Ichidan",
            Self::Godan => "Godan",
            Self::Suru => "Suru",
            Self::Kuru => "Kuru",
            Self::IAdjective => "IAdjective",
            Self::Zuru => "Zuru",
        }
    }
}

impl InflectionClass {
    /// Every class, in the order of its [`rule_bit`](Self::rule_bit).
    pub const ALL: [Self; 6] = [
        Self::Ichidan,
        Self::Godan,
        Self::Suru,
        Self::Kuru,
        Self::IAdjective,
        Self::Zuru,
    ];

    /// The tag of the class in the `rules` field of a Yomitan term row (the vocabulary of JMdict word classes).
    pub fn dictionary_rule(self) -> &'static str {
        match self {
            Self::Ichidan => "v1",
            Self::Godan => "v5",
            Self::Suru => "vs",
            Self::Kuru => "vk",
            Self::IAdjective => "adj-i",
            Self::Zuru => "vz",
        }
    }

    /// The class a tag of the `rules` field names; `None` for the tags the deinflection does not use.
    pub fn from_dictionary_rule(tag: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|class| class.dictionary_rule() == tag)
    }

    pub(crate) const fn rule_bit(self) -> i64 {
        match self {
            Self::Ichidan => 1 << 0,
            Self::Godan => 1 << 1,
            Self::Suru => 1 << 2,
            Self::Kuru => 1 << 3,
            Self::IAdjective => 1 << 4,
            // Bit 5 in stored masks marks FormOf links, not an inflection class.
            Self::Zuru => 1 << 6,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[non_exhaustive]
pub enum Inflection {
    #[serde(rename = "Polite")]
    Polite,
    #[serde(rename = "PolitePast")]
    PolitePast,
    #[serde(rename = "PoliteNegative")]
    PoliteNegative,
    #[serde(rename = "PoliteNegativePast")]
    PoliteNegativePast,
    /// Polite volitional -ましょう: 食べましょう.
    #[serde(rename = "PoliteVolitional")]
    PoliteVolitional,
    /// Polite te-form -まして: 食べまして.
    #[serde(rename = "PoliteTe")]
    PoliteTe,
    #[serde(rename = "Past")]
    Past,
    #[serde(rename = "Te")]
    Te,
    #[serde(rename = "Negative")]
    Negative,
    #[serde(rename = "AdjectivePolite")]
    AdjectivePolite,
    #[serde(rename = "Potential")]
    Potential,
    #[serde(rename = "Passive")]
    Passive,
    #[serde(rename = "Causative")]
    Causative,
    #[serde(rename = "CausativePassive")]
    CausativePassive,
    #[serde(rename = "Desiderative")]
    Desiderative,
    #[serde(rename = "Volitional")]
    Volitional,
    #[serde(rename = "Imperative")]
    Imperative,
    #[serde(rename = "Progressive")]
    Progressive,
    #[serde(rename = "Completion")]
    Completion,
    #[serde(rename = "Preparation")]
    Preparation,
    /// Plain predicate + だろう / でしょう.
    #[serde(rename = "Conjectural")]
    Conjectural,
    /// -たがる, followed by the existing -たい analysis.
    #[serde(rename = "ApparentDesire")]
    ApparentDesire,
    /// Bare 連用形 stem: 書き, 食べ, 勉強し.
    #[serde(rename = "Continuative")]
    Continuative,
    /// Adverbial -く of an i-adjective: 強く, 食べたく.
    #[serde(rename = "Adverbial")]
    Adverbial,
    /// Negative continuative -ず: 書かず, せず.
    #[serde(rename = "NegativeContinuative")]
    NegativeContinuative,
    /// Classical attributive -き of an i-adjective: 白き.
    #[serde(rename = "Attributive")]
    Attributive,
    /// Appearance -そう after a 連用形 or adjective stem: 降りそう, 強そう.
    #[serde(rename = "Appearance")]
    Appearance,
    /// Conditional -ば: 書けば, 食べれば, 高ければ.
    #[serde(rename = "Conditional")]
    Conditional,
    /// Contracted conditional -ゃ: 見りゃ, 書きゃ, 高けりゃ, 行かなきゃ.
    #[serde(rename = "ContractedConditional")]
    ContractedConditional,
    /// Past conditional -たら: 食べたら, 高かったら.
    #[serde(rename = "PastConditional")]
    PastConditional,
    /// Representative -たり: 食べたり, 遊んだり.
    #[serde(rename = "Representative")]
    Representative,
    /// Contracted -ては/-では: 食べちゃ, 読んじゃ, 高くちゃ, 書かなくちゃ.
    #[serde(rename = "ContractedTeWa")]
    ContractedTeWa,
    /// Simultaneous -ながら after a 連用形: 書きながら.
    #[serde(rename = "Simultaneous")]
    Simultaneous,
    /// Auxiliary -すぎる/-過ぎる after a 連用形 or adjective stem: 食べすぎる, 高すぎる.
    #[serde(rename = "Excessive")]
    Excessive,
    /// Short causative -aす/-さす, conjugating as Godan: 使わす, 浴びさす.
    #[serde(rename = "ShortCausative")]
    ShortCausative,
    /// Polite imperative -なさい after a 連用形: 食べなさい.
    #[serde(rename = "PoliteImperative")]
    PoliteImperative,
    /// Classical negative -ぬ/-ざる: 知らぬ, 知らざる.
    #[serde(rename = "ClassicalNegative")]
    ClassicalNegative,
    /// Negative volitional -まい: 行くまい, 食べまい.
    #[serde(rename = "NegativeVolitional")]
    NegativeVolitional,
    /// Noun from an i-adjective stem with -さ: 高さ.
    #[serde(rename = "Nominalized")]
    Nominalized,
    /// Appearance -げ after an i-adjective stem: 寂しげ.
    #[serde(rename = "Seeming")]
    Seeming,
    /// Contemptuous -やがる after a 連用形, conjugating as Godan: 食べやがる.
    #[serde(rename = "Contemptuous")]
    Contemptuous,
    /// Request -てください/-て下さい: 食べてください.
    #[serde(rename = "PoliteRequest")]
    PoliteRequest,
    /// Negative request -ないでください/-ないで下さい: 食べないでください.
    #[serde(rename = "NegativeRequest")]
    NegativeRequest,
    /// Attempt -てみる/-て見る, conjugating as Ichidan: 食べてみた.
    #[serde(rename = "Attempt")]
    Attempt,
    /// Direction away -ていく/-て行く, conjugating as Godan: 食べていった.
    #[serde(rename = "DirectionalAway")]
    DirectionalAway,
    /// Direction toward -てくる/-て来る, conjugating as kuru: 買ってきた.
    #[serde(rename = "DirectionalToward")]
    DirectionalToward,
    /// Favor for someone -てあげる/-てやる: 書いてあげた, 読んでやる.
    #[serde(rename = "Benefactive")]
    Benefactive,
    /// Favor done for the speaker -てくれる/-てくださる: 書いてくれた, 書いてくださった.
    #[serde(rename = "FavorReceived")]
    FavorReceived,
    /// Favor the speaker gets done -てもらう/-ていただく: 読んでもらった, 書いていただく.
    #[serde(rename = "FavorAsked")]
    FavorAsked,
    /// State left by an action -てある, conjugating as Godan: 書いてある.
    #[serde(rename = "Resultative")]
    Resultative,
    /// Emphatic negative -やしない after a 連用形, conjugating as an i-adjective: 来やしない.
    #[serde(rename = "EmphaticNegative")]
    EmphaticNegative,
    /// Colloquial prohibitive -んな of a る-verb: 忘れんな, すんな.
    #[serde(rename = "Prohibitive")]
    Prohibitive,
    /// Colloquial sound change of an i-adjective ending: 知らねえ → 知らない, すげえ → すごい.
    #[serde(rename = "SoundChange")]
    SoundChange,
    /// Colloquial ん for ら/れ/り before な: 分かんない → 分からない, 帰んなさい → 帰りなさい.
    #[serde(rename = "NContraction")]
    NContraction,
    /// Kansai negative -へん/-ひん: 行かへん, 食べへん.
    #[serde(rename = "KansaiNegative")]
    KansaiNegative,
}

impl Inflection {
    /// Stable identifier shared by serialized results and foreign-language adapters.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Polite => "Polite",
            Self::PolitePast => "PolitePast",
            Self::PoliteNegative => "PoliteNegative",
            Self::PoliteNegativePast => "PoliteNegativePast",
            Self::PoliteVolitional => "PoliteVolitional",
            Self::PoliteTe => "PoliteTe",
            Self::Past => "Past",
            Self::Te => "Te",
            Self::Negative => "Negative",
            Self::AdjectivePolite => "AdjectivePolite",
            Self::Potential => "Potential",
            Self::Passive => "Passive",
            Self::Causative => "Causative",
            Self::CausativePassive => "CausativePassive",
            Self::Desiderative => "Desiderative",
            Self::Volitional => "Volitional",
            Self::Imperative => "Imperative",
            Self::Progressive => "Progressive",
            Self::Completion => "Completion",
            Self::Preparation => "Preparation",
            Self::Conjectural => "Conjectural",
            Self::ApparentDesire => "ApparentDesire",
            Self::Continuative => "Continuative",
            Self::Adverbial => "Adverbial",
            Self::NegativeContinuative => "NegativeContinuative",
            Self::Attributive => "Attributive",
            Self::Appearance => "Appearance",
            Self::Conditional => "Conditional",
            Self::ContractedConditional => "ContractedConditional",
            Self::PastConditional => "PastConditional",
            Self::Representative => "Representative",
            Self::ContractedTeWa => "ContractedTeWa",
            Self::Simultaneous => "Simultaneous",
            Self::Excessive => "Excessive",
            Self::ShortCausative => "ShortCausative",
            Self::PoliteImperative => "PoliteImperative",
            Self::ClassicalNegative => "ClassicalNegative",
            Self::NegativeVolitional => "NegativeVolitional",
            Self::Nominalized => "Nominalized",
            Self::Seeming => "Seeming",
            Self::Contemptuous => "Contemptuous",
            Self::PoliteRequest => "PoliteRequest",
            Self::NegativeRequest => "NegativeRequest",
            Self::Attempt => "Attempt",
            Self::DirectionalAway => "DirectionalAway",
            Self::DirectionalToward => "DirectionalToward",
            Self::Benefactive => "Benefactive",
            Self::FavorReceived => "FavorReceived",
            Self::FavorAsked => "FavorAsked",
            Self::Resultative => "Resultative",
            Self::EmphaticNegative => "EmphaticNegative",
            Self::Prohibitive => "Prohibitive",
            Self::SoundChange => "SoundChange",
            Self::NContraction => "NContraction",
            Self::KansaiNegative => "KansaiNegative",
        }
    }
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
pub(crate) struct Inflections(pub(super) u64);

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

    pub(super) fn contains(self, inflection: Inflection) -> bool {
        self.0 & Self::bit(inflection) != 0
    }

    pub(super) fn bit(inflection: Inflection) -> u64 {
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

pub(super) struct Node {
    pub word: String,
    pub span: Utf8Span,
    pub source_chars: usize,
    pub class: Option<InflectionClass>,
    pub inflection: Option<Inflection>,
    /// The forms a rule may take apart next.
    pub inner: Inflections,
    /// The word is still written text: the lookup text, what stands before だろう or です, or the text after a
    /// colloquial sound change (知らねえ → 知らない).
    pub written: bool,
    pub depth: usize,
    pub norm_id: u32,
    pub parent: Option<u32>,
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
    pub weighted: bool,
    pub rendaku: bool,
}

pub(crate) fn generate(
    text: &str,
    mut spans: Vec<Utf8Span>,
    normalization: Option<&NormalizationOptions>,
    rule_set: RuleSet,
    max_depth: usize,
    max_candidates: usize,
    cancellation: &CancellationToken,
) -> Result<Candidates, Error> {
    // Literal dictionary hits must keep the base and its marks together too.
    spans.retain(|&span| normalize::has_valid_cluster_boundaries(text, span));
    let mut nodes: Vec<Node> = Vec::new();
    let mut norm_arena: Vec<Vec<NormalizationStep>> = vec![Vec::new()];
    let mut candidate_limited = false;
    let mut depth_limited = false;

    for &span in &spans {
        if nodes.len() == max_candidates {
            candidate_limited = true;
            break;
        }
        let word = &text[span.range()];
        nodes.push(Node {
            word: word.to_owned(),
            span,
            source_chars: word.chars().count(),
            class: None,
            inflection: None,
            inner: Inflections::ALL,
            written: true,
            depth: 0,
            norm_id: 0,
            parent: None,
        });
    }
    if normalization.is_some() || rule_set.rendaku {
        'norm_spans: for &span in &spans {
            cancellation.check()?;
            let source = &text[span.range()];
            let source_chars = source.chars().count();
            // One extra variant lets the loop report Candidates when normalization exhausts the shared budget.
            let max_variants = max_candidates - nodes.len() + 1;
            let mut variants = normalization
                .map(|norm| normalize::expand(source, norm, rule_set.weighted, max_variants))
                .unwrap_or_default();
            if rule_set.rendaku {
                variants.extend(normalize::rendaku_variants(
                    text,
                    span,
                    normalization,
                    rule_set.weighted,
                    max_variants.saturating_sub(variants.len()),
                ));
            }
            for variant in variants {
                if nodes.len() == max_candidates {
                    candidate_limited = true;
                    break 'norm_spans;
                }
                let norm_id = norm_arena.len() as u32;
                norm_arena.push(variant.steps);
                nodes.push(Node {
                    word: variant.word,
                    span,
                    source_chars,
                    class: None,
                    inflection: None,
                    inner: Inflections::ALL,
                    written: true,
                    depth: 0,
                    norm_id,
                    parent: None,
                });
            }
        }
    }
    let rules = cached_rules(rule_set);
    let mut matched = Vec::new();
    let mut index = 0;
    while index < nodes.len() {
        cancellation.check()?;
        let children_start = nodes.len();
        rules.match_node(&nodes[index], &mut matched);
        for &rule_idx in &matched {
            let rule = rules.rule(rule_idx);
            let Some(to) = rule.apply(&nodes[index]) else {
                continue;
            };
            let mut cycle = false;
            let mut anc = nodes[index].parent;
            while let Some(p) = anc {
                let ancestor = &nodes[p as usize];
                if ancestor.word == to {
                    cycle = true;
                    break;
                }
                anc = ancestor.parent;
            }
            if cycle {
                continue;
            }
            if nodes[index].depth == max_depth {
                depth_limited = true;
                continue;
            }
            if nodes[children_start..].iter().any(|sib| {
                sib.word == to
                    && sib.class == Some(rule.class)
                    && sib.inflection == Some(rule.inflection)
            }) {
                continue;
            }
            if nodes.len() == max_candidates {
                candidate_limited = true;
                continue;
            }
            let parent = &nodes[index];
            let next = Node {
                word: to,
                span: parent.span,
                source_chars: parent.source_chars,
                class: Some(rule.class),
                inflection: Some(rule.inflection),
                inner: rule.inflection.inner(rule.class),
                written: matches!(
                    rule.inflection,
                    Inflection::Conjectural
                        | Inflection::AdjectivePolite
                        | Inflection::SoundChange
                        | Inflection::NContraction
                ),
                depth: parent.depth + 1,
                norm_id: parent.norm_id,
                parent: Some(index as u32),
            };
            nodes.push(next);
        }
        index += 1;
    }
    let items = nodes
        .iter()
        .map(|node| {
            let mut steps = Vec::with_capacity(node.depth);
            let mut curr = node;
            while let Some(parent_idx) = curr.parent {
                let parent = &nodes[parent_idx as usize];
                steps.push(DeinflectionStep {
                    from: parent.word.clone(),
                    to: curr.word.clone(),
                    inflection: curr.inflection.expect("derived node has inflection"),
                    required_class: curr.class.expect("derived node has class"),
                });
                curr = parent;
            }
            steps.reverse();
            Candidate {
                word: node.word.clone(),
                span: node.span,
                source_chars: node.source_chars,
                class: node.class,
                normalizations: norm_arena[node.norm_id as usize].clone(),
                steps,
            }
        })
        .collect();
    Ok(Candidates {
        items,
        candidate_limited,
        depth_limited,
    })
}
