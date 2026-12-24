//! Independently authored reverse conjugation rules for a deliberately small subset.
//! Rule families and representative forms are described in `docs/api.md`. Lookup regressions are in
//! `tests/cases/forms.md`.

use crate::{
    CancellationToken, Error, Utf8Span,
    language::normalize::{self, NormalizationOptions, NormalizationStep},
};
use serde::{Deserialize, Serialize};

mod rules;

use rules::cached_rules;

/// Japanese word inflection class used to validate deinflection chains against dictionary rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[non_exhaustive]
pub enum InflectionClass {
    /// Ichidan (一段, `v1`) verb.
    Ichidan,
    /// Godan (五段, `v5`) verb.
    Godan,
    /// Suru (する, `vs`) irregular verb.
    Suru,
    /// Kuru (来る, `vk`) irregular verb.
    Kuru,
    /// I-adjective (形容詞, `adj-i`).
    IAdjective,
    /// Zuru (ずる, `vz`) verb.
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
    /// Every class, in internal rule-bit order.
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

/// Inflection or auxiliary construction stripped by one deinflection rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[non_exhaustive]
pub enum Inflection {
    /// Polite non-past -ます / -くあります: 食べます, 書きます.
    Polite,
    /// Polite past -ました / -くありました / -ございました: 食べました.
    PolitePast,
    /// Polite negative -ません / -くありません / -ございません: 食べません.
    PoliteNegative,
    /// Polite negative past -ませんでした / -ませんかった: 食べませんでした.
    PoliteNegativePast,
    /// Polite volitional -ましょう: 食べましょう.
    PoliteVolitional,
    /// Polite te-form -まして: 食べまして.
    PoliteTe,
    /// Plain past -た / -だ / -かった: 食べた, 読んだ, 高かった.
    Past,
    /// Conjunctive te-form -て / -で / -くて: 食べて, 読んで, 高くて.
    Te,
    /// Plain negative -ない / -ん / -くない: 食べない, 書かない, 高くない.
    Negative,
    /// Polite adjective copula -です / -ございます: 高いです, 高かったです.
    AdjectivePolite,
    /// Potential form -られる / -れる / -える / -できる: 食べられる, 書ける.
    Potential,
    /// Passive form -られる / -あれる: 食べられる, 書かれる.
    Passive,
    /// Causative form -させる / -あせる: 食べさせる, 書かせる.
    Causative,
    /// Causative-passive form -させられる / -あせられる / -あされる: 食べさせられる, 書かされる.
    CausativePassive,
    /// Desiderative -たい / -ないでほしい: 食べたい, 書きたい.
    Desiderative,
    /// Volitional or hortative -よう / -おう / -ん: 食べよう, 書こう.
    Volitional,
    /// Plain imperative -ろ / -よ / -え / -くれ: 食べろ, 書け.
    Imperative,
    /// Progressive or stative -ている / -てる / -ておる: 食べている, 読んでる.
    Progressive,
    /// Completive -てしまう / -ちゃう / -ちまう: 食べてしまう, 飲んじゃう.
    Completion,
    /// Preparatory -ておく / -とく: 食べておく, 読んどく.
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
    /// Contracted -ては/-では: 食べちゃ, 読んじゃ, 高くちゃ, 書かなくちゃ.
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
    /// Polite negative te-form -ませんで: 食べませんで, 知りませんで.
    PoliteNegativeTe,
    /// Ease -やすい/-易い after a 連用形, conjugating as an i-adjective: 食べやすい, 読みやすかった.
    Easy,
    /// Difficulty -にくい/-難い/-づらい/-辛い/-がたい after a 連用形, conjugating as an i-adjective: 読みにくい, 言いづらい.
    Hard,
    /// Obligation -べき/-べし/-べく after a dictionary form or す/ず: すべき, 食べるべき.
    Obligation,
    /// Degree -め after an i-adjective stem: 大きめ, 早め.
    Degree,
    /// Tendency -がち after a 連用形: 忘れがち, 休みがち.
    Tendency,
    /// State left unchanged -っぱなし/-っ放し after a 連用形: 開けっぱなし, 出しっ放し.
    LeftAsIs,
    /// Honorific verb forms: お〜になる, お〜くださる, お〜なさる, お〜です, ご〜になる, ご〜くださる, Kansai -はる.
    Honorific,
    /// Humble verb forms: お〜する, お〜いたす, お〜いただく, お〜申し上げる, お〜願う, ご〜する, ご〜いたす, ご〜いただく.
    Humble,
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
            Self::PoliteNegativeTe => "PoliteNegativeTe",
            Self::Easy => "Easy",
            Self::Hard => "Hard",
            Self::Obligation => "Obligation",
            Self::Degree => "Degree",
            Self::Tendency => "Tendency",
            Self::LeftAsIs => "LeftAsIs",
            Self::Honorific => "Honorific",
            Self::Humble => "Humble",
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
            Honorific,
            Humble,
            Volitional,
        ]);
        // What stands before an ending: a verb, its negative, desire, ease/difficulty suffix or n-contraction.
        let endings = verb.with(&[
            Negative,
            KansaiNegative,
            EmphaticNegative,
            Desiderative,
            Easy,
            Hard,
            NContraction,
        ]);
        match self {
            // A plain predicate before だろう: past, negative, desire, ease/difficulty or any verb.
            Conjectural => verb.with(&[
                Past,
                Negative,
                KansaiNegative,
                EmphaticNegative,
                Desiderative,
                Easy,
                Hard,
                NContraction,
            ]),
            // です after an adjective: 高かったです, 食べないです, 食べたいです, 食べやすいです, 分かんないです.
            AdjectivePolite => Inflections::of(&[
                Past,
                Negative,
                KansaiNegative,
                EmphaticNegative,
                Desiderative,
                Easy,
                Hard,
                NContraction,
            ]),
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
            | PoliteNegativeTe
            | Past
            | Te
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
            | Seeming
            | PoliteRequest
            | NegativeRequest
            | ContractedConditional => endings,
            // -んとする conjugates as する (行かんとしている), so Volitional sits in `verb` without chaining into itself.
            Volitional => endings.without(Volitional),
            // -さ attaches to base adjectives and ease/difficulty/negative auxiliaries (食べやすさ, 分からなさ);
            // -み is a leaf rule in rules.rs so past verb + み (出来たみ) never chains into Desiderative (出来たい).
            Nominalized => Inflections::of(&[Easy, Hard, Negative]),
            // Only the causative stands inside the prohibitive (待たせんな): 忘れられんな is 忘れられん and な.
            Prohibitive => Inflections::of(&[Causative, ShortCausative]),
            Negative | ClassicalNegative | KansaiNegative | EmphaticNegative => {
                verb.with(&[Desiderative, Easy, Hard])
            }
            // ないでほしい is built on ないで: only the negative stands inside.
            Desiderative if class == InflectionClass::IAdjective => Inflections::of(&[Negative]),
            // 着られたい is read as the passive under たい, not as the potential.
            Desiderative => verb.without(Potential),
            // たがる is built on たい (食べたがる → 食べたい → 食べる); -がる also attaches to plain i-adjectives (寒がる).
            ApparentDesire => Inflections::of(&[Desiderative]),
            // ないでいる, ないでおく, ないでくれる are built on ないで: only the negative stands inside.
            Progressive | Preparation | FavorReceived if class == InflectionClass::IAdjective => {
                Inflections::of(&[Negative])
            }
            // ている stands outside the other te-constructions (食べてしまっている, なって来ていた): 待っていて来ない is
            // the te-form of 待っている and then 来ない.
            Progressive | Completion | Preparation | Attempt | DirectionalAway
            | DirectionalToward | Benefactive | FavorReceived | FavorAsked | Resultative => {
                verb.without(Progressive)
            }
            Passive => Inflections::of(&[Causative, Excessive]),
            // 買っておける, 食べちゃえる, 食べていける, 黙っていられない, 書いてもらえる, お読みになれる, お読みいただける.
            Potential => Inflections::of(&[
                Excessive,
                Progressive,
                Completion,
                Preparation,
                Attempt,
                DirectionalAway,
                DirectionalToward,
                Benefactive,
                FavorAsked,
                Honorific,
                Humble,
            ]),
            CausativePassive => Inflections::of(&[Excessive]),
            // 食べやすすぎる, 読みにくすぎる.
            Excessive => Inflections::of(&[Easy, Hard]),
            // 騙されやすい, 食べさせにくい, 忘れられがち, 開けられっぱなし.
            Easy | Hard | Tendency | LeftAsIs => Inflections::of(&[Causative, Passive]),
            // Honorific and humble forms wrap voice and non-progressive auxiliaries (お待たせいたしました, 食べてしまいはる).
            Honorific | Humble => verb.without(Progressive).without(Honorific).without(Humble),
            // やっておくべき, 食べられるべき.
            Obligation => verb,
            // A sound change rewrites the written text: what follows takes it apart as the text itself.
            SoundChange => Inflections::ALL,
            NContraction => Inflections::ALL.without(NContraction),
            Contemptuous => Inflections::of(&[Causative, Passive]),
            Causative | ShortCausative | Degree => Inflections::NONE,
        }
    }
}

/// A set of [`Inflection`]s.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Inflections(pub(super) u128);

impl Inflections {
    const NONE: Self = Self(0);
    /// What the word as written may be: any form.
    const ALL: Self = Self(u128::MAX);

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

    pub(super) fn bit(inflection: Inflection) -> u128 {
        1 << inflection as u8
    }
}

// One bit per form: the last variant must fit into the set.
const _: () = assert!((Inflection::Humble as u8) < 128);

/// Single reverse-conjugation step from an inflected form toward its dictionary form.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[non_exhaustive]
pub struct DeinflectionStep {
    /// Surface or intermediate form before applying this rule.
    pub from: String,
    /// Resulting stem or dictionary form after stripping the inflection.
    pub to: String,
    /// Inflection stripped by this step.
    pub inflection: Inflection,
    /// Inflection class required of `to` for this step to be valid.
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
    /// True when the span ends at a word boundary (not immediately before kana or kanji).
    pub at_word_end: bool,
    pub depth: usize,
    pub norm_id: u32,
    pub parent: Option<u32>,
}

/// A contracted desire before final な (見てーな) can also be analyzed as a stretched request
/// (見てー！). Only prefer the desire when both traces reach the same entry.
pub(crate) fn desire_before_final_na(text: &str, span: Utf8Span) -> bool {
    let end = span.end().get();
    text[span.range()].ends_with("てー")
        && text[end..].strip_prefix('な').is_some_and(|tail| {
            tail.chars().next().is_none_or(|ch| {
                ch.is_whitespace() || matches!(ch, '。' | '！' | '!' | '…' | '」' | '』')
            })
        })
}

pub(crate) struct Candidate<'a> {
    pub word: &'a String,
    pub span: Utf8Span,
    pub source_chars: usize,
    pub class: Option<InflectionClass>,
    pub normalizations: &'a Vec<NormalizationStep>,
    pub depth: usize,
    pub cost: u32,
    pub reverse_kana: bool,
    nodes: &'a [Node],
    index: usize,
}
impl Candidate<'_> {
    pub(crate) fn steps(&self) -> Vec<DeinflectionStep> {
        let mut curr = &self.nodes[self.index];
        let mut steps = Vec::with_capacity(self.depth);
        while let Some(parent_idx) = curr.parent {
            let parent = &self.nodes[parent_idx as usize];
            steps.push(DeinflectionStep {
                from: parent.word.clone(),
                to: curr.word.clone(),
                inflection: curr.inflection.expect("derived node has inflection"),
                required_class: curr.class.expect("derived node has class"),
            });
            curr = parent;
        }
        steps.reverse();
        steps
    }
}
pub(crate) struct Candidates {
    nodes: Vec<Node>,
    norms: Vec<Vec<NormalizationStep>>,
    pub candidate_limited: bool,
    pub depth_limited: bool,
}
impl Candidates {
    pub(crate) fn len(&self) -> usize {
        self.nodes.len()
    }

    /// The candidates whose word `keep` accepts, in the order they were generated.
    pub(crate) fn items(&self, keep: impl Fn(&str) -> bool) -> Vec<Candidate<'_>> {
        self.nodes
            .iter()
            .enumerate()
            .filter(|(_, node)| keep(&node.word))
            .map(|(index, node)| {
                let normalizations = &self.norms[node.norm_id as usize];
                let mut cost = super::cost::normalizations(normalizations);
                let mut curr = node;
                while let Some(parent_idx) = curr.parent {
                    cost += super::cost::inflection(
                        curr.inflection.expect("derived node has inflection"),
                    );
                    curr = &self.nodes[parent_idx as usize];
                }
                Candidate {
                    word: &node.word,
                    span: node.span,
                    source_chars: node.source_chars,
                    class: node.class,
                    normalizations,
                    depth: node.depth,
                    cost,
                    nodes: &self.nodes,
                    index,
                    reverse_kana: normalizations
                        .iter()
                        .any(|s| s.rule == normalize::NormalizationRule::HiraganaToKatakana),
                }
            })
            .collect()
    }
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
            at_word_end: normalize::is_word_end(text, span),
            depth: 0,
            norm_id: 0,
            parent: None,
        });
    }
    if normalization.is_some() || rule_set.auxiliary {
        let triggers = normalize::TriggerMap::new(text, &spans);
        'norm_spans: for &span in &spans {
            cancellation.check()?;
            let source = &text[span.range()];
            let source_chars = source.chars().count();
            let at_word_end = normalize::is_word_end(text, span);
            let ascii_bounds = normalize::has_ascii_word_boundaries(text, span);
            // One extra variant lets the loop report Candidates when normalization exhausts the shared budget.
            let max_variants = max_candidates - nodes.len() + 1;
            let mut variants = normalization
                .map(|norm| {
                    normalize::expand_known(
                        source,
                        triggers.of(span),
                        norm,
                        rule_set.weighted,
                        max_variants,
                    )
                })
                .unwrap_or_default();
            if !ascii_bounds {
                variants.retain(|v| {
                    !v.steps
                        .iter()
                        .any(|s| s.rule == normalize::NormalizationRule::FullwidthAlphanumeric)
                });
            }
            if let Some(norm) = normalization {
                variants.extend(normalize::emphatic_sokuon_variants(
                    text,
                    span,
                    norm,
                    rule_set.weighted,
                    max_variants.saturating_sub(variants.len()),
                ));
            }
            if rule_set.auxiliary {
                if variants.len() < max_variants {
                    variants.extend(normalize::colloquial_auxiliary(source));
                }
                variants.extend(normalize::polite_prefix_variants(
                    source,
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
                    at_word_end,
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
                inner: if rule.leaf {
                    Inflections::NONE
                } else {
                    rule.inflection.inner(rule.class)
                },
                written: !rule.leaf
                    && matches!(
                        rule.inflection,
                        Inflection::Conjectural
                            | Inflection::AdjectivePolite
                            | Inflection::SoundChange
                            | Inflection::NContraction
                    ),
                at_word_end: parent.at_word_end,
                depth: parent.depth + 1,
                norm_id: parent.norm_id,
                parent: Some(index as u32),
            };
            nodes.push(next);
        }
        index += 1;
    }
    Ok(Candidates {
        nodes,
        norms: norm_arena,
        candidate_limited,
        depth_limited,
    })
}
