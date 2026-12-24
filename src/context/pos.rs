//! What an analyzer token is, by name: the rules ask `token.is_conjunctive_particle()` instead of comparing the levels
//! of the UniDic part of speech as strings.

use super::AnalyzedToken;
use crate::{
    InflectionClass,
    language::inflection::{MASU, PAST, TE, takes_voiced_ending},
};

/// The first level of the UniDic part of speech.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Word {
    /// 名詞
    Noun,
    /// 代名詞
    Pronoun,
    /// 動詞
    Verb,
    /// 形容詞
    Adjective,
    /// 形状詞
    AdjectivalNoun,
    /// 副詞
    Adverb,
    /// 連体詞
    Adnominal,
    /// 接続詞
    Conjunction,
    /// 感動詞
    Interjection,
    /// 接頭辞
    Prefix,
    /// 接尾辞
    Suffix,
    /// 助詞
    Particle,
    /// 助動詞
    Auxiliary,
    /// 補助記号
    Symbol,
    /// 空白
    Blank,
    /// Any other first level, or none.
    Other,
}

/// The second level of a 助詞 that the rules tell apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Particle {
    /// 格助詞: が, を, に
    Case,
    /// 係助詞: は, も
    Binding,
    /// 副助詞: まで, たり
    Adverbial,
    /// 接続助詞: て, ば, ては
    Conjunctive,
}

impl AnalyzedToken {
    /// Display names derived from the UniDic schema, shared by host token annotations and ranking.
    pub(crate) fn display_part_of_speech(&self) -> (&str, bool) {
        match (self.word(), self.level(1), self.level(2)) {
            (Word::Noun, "固有名詞", "人名") => ("人名", true),
            (Word::Noun, "固有名詞", "地名") => ("地名", true),
            (Word::Noun, "固有名詞", _) => ("固有名詞", true),
            (Word::Noun, "数詞", _) => ("数詞", false),
            _ => (self.level(0), false),
        }
    }

    /// `記号` has no word to show, but ranking keeps treating it as `Other`; moving it to `Symbol`
    /// changes `literal_token_group` and needs a measurement.
    pub(crate) fn has_word(&self) -> bool {
        !matches!(self.word(), Word::Symbol | Word::Blank) && !matches!(self.level(0), "" | "記号")
    }

    pub(crate) fn conjugation_class(&self) -> Option<&'static str> {
        if !matches!(self.word(), Word::Verb | Word::Auxiliary) {
            return None;
        }
        let class = self.level(4);
        if class.contains("一段") {
            Some("一段")
        } else if class.contains("五段") {
            Some("五段")
        } else if class.contains("サ行変格") || class.contains("サ変") {
            Some("サ変")
        } else if class.contains("カ行変格") || class.contains("カ変") {
            Some("カ変")
        } else {
            None
        }
    }

    pub(crate) fn conjugation_form(&self) -> Option<&str> {
        self.is_inflected()
            .then(|| self.level(5).split('-').next().unwrap_or_default())
    }
    pub(super) fn begin(&self) -> usize {
        self.span.start().get()
    }

    pub(super) fn end(&self) -> usize {
        self.span.end().get()
    }

    fn level(&self, level: usize) -> &str {
        self.pos.get(level).map_or("", String::as_str)
    }

    pub(crate) fn word(&self) -> Word {
        match self.level(0) {
            "名詞" => Word::Noun,
            "代名詞" => Word::Pronoun,
            "動詞" => Word::Verb,
            "形容詞" => Word::Adjective,
            "形状詞" => Word::AdjectivalNoun,
            "副詞" => Word::Adverb,
            "連体詞" => Word::Adnominal,
            "接続詞" => Word::Conjunction,
            "感動詞" => Word::Interjection,
            "接頭辞" => Word::Prefix,
            "接尾辞" => Word::Suffix,
            "助詞" => Word::Particle,
            "助動詞" => Word::Auxiliary,
            "補助記号" => Word::Symbol,
            "空白" => Word::Blank,
            _ => Word::Other,
        }
    }

    /// The kind of a particle; `None` for other tokens and for particles the rules do not name, such as の as 準体助詞.
    pub(crate) fn particle(&self) -> Option<Particle> {
        if self.word() != Word::Particle {
            return None;
        }
        match self.level(1) {
            "格助詞" => Some(Particle::Case),
            "係助詞" => Some(Particle::Binding),
            "副助詞" => Some(Particle::Adverbial),
            "接続助詞" => Some(Particle::Conjunctive),
            _ => None,
        }
    }

    pub(super) fn is_final_particle(&self) -> bool {
        self.word() == Word::Particle && self.level(1) == "終助詞"
    }

    /// 名詞,普通名詞,副詞可能 (とき, ため, うち): a noun that a clause before it usually modifies.
    pub(super) fn is_adverbial_noun(&self) -> bool {
        self.word() == Word::Noun && self.level(2) == "副詞可能"
    }

    /// 名詞,普通名詞,形状詞可能 (ばか, ふう): a noun that also takes the copula as an adjectival noun.
    pub(super) fn is_adjectival_common_noun(&self) -> bool {
        self.word() == Word::Noun && self.level(2) == "形状詞可能"
    }

    /// A formal noun (もの, こと, ところ): it stands for a clause before it, so もの+が+ある in 欲しいものがある is a
    /// noun, a case particle and a verb, not 物がある. UniDic tags them as ordinary nouns of several third levels
    /// (もの is サ変可能, こと is 一般), so the lemmas are listed.
    pub(super) fn is_formal_noun(&self) -> bool {
        self.word() == Word::Noun
            && matches!(
                self.lemma.as_str(),
                "もの"
                    | "こと"
                    | "ところ"
                    | "とき"
                    | "ため"
                    | "わけ"
                    | "はず"
                    | "ほう"
                    | "よう"
                    | "うち"
                    | "まま"
                    | "つもり"
                    | "ほか"
                    | "ふう"
                    | "の"
            )
    }

    /// A question word (何, 誰, どこ, いつ, なぜ), also as a counted quantity (何+匹, 幾+つ). UniDic spreads them over six parts
    /// of speech without a mark of their own, so the closed set is listed. どうぞ and どんどん do not belong to it; the
    /// analyzer cuts どっか after どっ.
    pub(crate) fn is_interrogative(&self) -> bool {
        self.normalized.starts_with(['何', '誰', '幾'])
            || matches!(
                self.normalized.as_str(),
                "いつ"
                    | "いずれ"
                    | "如何"
                    | "どう"
                    | "どこ"
                    | "どれ"
                    | "どの"
                    | "どんな"
                    | "どちら"
                    | "どっち"
                    | "どっ"
                    | "どなた"
                    | "どういう"
            )
    }

    /// そう, こう and ああ point at something known, so with 言う they modify a noun as そんな does. どう asks.
    pub(crate) fn is_demonstrative_adverb(&self) -> bool {
        self.word() == Word::Adverb && matches!(self.normalized.as_str(), "そう" | "こう" | "ああ")
    }

    /// The verb 言う in any spelling (いう, ゆう).
    pub(crate) fn is_say(&self) -> bool {
        self.word() == Word::Verb && self.normalized == "言う"
    }

    /// A particle that forms one particle with か: とか, しか.
    pub(crate) fn joins_ka(&self) -> bool {
        self.word() == Word::Particle && matches!(self.surface.as_str(), "と" | "し")
    }

    pub(super) fn is_conjunctive_particle(&self) -> bool {
        self.particle() == Some(Particle::Conjunctive)
    }

    pub(super) fn is_personal_name(&self) -> bool {
        self.word() == Word::Noun && self.level(1) == "固有名詞" && self.level(2) == "人名"
    }

    pub(crate) fn is_interjection(&self) -> bool {
        self.word() == Word::Interjection
    }

    pub(crate) fn is_pronoun(&self) -> bool {
        self.word() == Word::Pronoun
    }

    /// A word that does not inflect and does not belong to a verb or an adjective: a pronoun, particle, adnominal,
    /// conjunction or interjection. An inflected form of a predicate cannot be one of these.
    pub(crate) fn is_closed_class(&self) -> bool {
        matches!(
            self.word(),
            Word::Pronoun
                | Word::Particle
                | Word::Adnominal
                | Word::Conjunction
                | Word::Interjection
        )
    }

    /// In classical conjugations the dictionary form can be a stem of the modern verb (す → する).
    pub(super) fn is_classical_verb(&self) -> bool {
        self.word() == Word::Verb && self.level(4).starts_with("文語")
    }

    /// Whether the head token can carry the dictionary entry's conjugation class.
    pub(crate) fn matches_class(&self, class: InflectionClass) -> bool {
        let expected = match class {
            InflectionClass::Godan
            | InflectionClass::Ichidan
            | InflectionClass::Suru
            | InflectionClass::Zuru
            | InflectionClass::Kuru => Word::Verb,
            InflectionClass::IAdjective => Word::Adjective,
        };
        self.word() == expected
    }

    pub(crate) fn is_particle(&self) -> bool {
        self.word() == Word::Particle
    }

    /// A particle or an auxiliary.
    pub(crate) fn is_grammatical(&self) -> bool {
        matches!(self.word(), Word::Particle | Word::Auxiliary)
    }

    /// The continuative stem of a polite auxiliary (まし, でし) can itself name another dictionary entry.
    pub(crate) fn is_polite_stem(&self) -> bool {
        self.word() == Word::Auxiliary
            && self.is_renyokei()
            && self.surface != self.lemma
            && matches!(self.lemma.as_str(), "ます" | "です")
    }

    /// A verb, an adjective or an auxiliary: a word that inflects.
    pub(crate) fn is_predicate(&self) -> bool {
        matches!(self.word(), Word::Verb | Word::Adjective | Word::Auxiliary)
    }

    /// A word with meaning of its own that an expression can start or continue with.
    pub(super) fn is_content_word(&self) -> bool {
        matches!(
            self.word(),
            Word::Noun
                | Word::Verb
                | Word::Adjective
                | Word::Adverb
                | Word::AdjectivalNoun
                | Word::Adnominal
                | Word::Pronoun
        )
    }

    /// 非自立可能: a verb or an adjective that may follow another word (いる in 読んでいる, ない).
    pub(crate) fn is_non_independent(&self) -> bool {
        self.level(1) == "非自立可能"
    }

    /// The token is in a conjugated form that differs from the dictionary form: the fifth level of UniDic names a form
    /// other than 終止形 and 連体形, which are spelled as the dictionary form. Its reading is then the reading of the
    /// form, not of the dictionary entry.
    pub fn is_inflected(&self) -> bool {
        let form = self.level(5);
        !matches!(form, "" | "*") && !form.starts_with("終止形") && !form.starts_with("連体形")
    }

    /// The conjugated form is a 連用形.
    pub(super) fn is_renyokei(&self) -> bool {
        self.level(5).starts_with("連用形")
    }

    /// An adjective ない following an inflected auxiliary or adjective completes the negative (じゃなかった).
    pub(crate) fn continues_negative(&self, previous: &Self) -> bool {
        self.is_negative_adjective()
            && matches!(previous.word(), Word::Auxiliary | Word::Adjective)
            && previous.is_renyokei()
    }

    /// The lemma ない in either spelling Sudachi gives it (ない, 無い), whatever the part of speech.
    pub(super) fn has_negative_lemma(&self) -> bool {
        matches!(self.lemma.as_str(), "ない" | "無い")
    }

    /// The adjective ない, as in 食べたくない.
    pub(crate) fn is_negative_adjective(&self) -> bool {
        self.word() == Word::Adjective && self.has_negative_lemma()
    }

    /// The verb ある (有る), as in the あり of 高くありません.
    pub(super) fn is_aru(&self) -> bool {
        self.word() == Word::Verb && matches!(self.lemma.as_str(), "ある" | "有る")
    }

    /// The verb なる (成る), as in お読みになる.
    pub(super) fn is_naru(&self) -> bool {
        self.word() == Word::Verb && matches!(self.lemma.as_str(), "なる" | "成る")
    }

    /// A verb that closes an honorific or humble predicate (なさる, いたす, いただく, 申し上げる; する and なる too).
    /// UniDic tags most of them as ordinary verbs, so the lemmas are listed in both spellings Sudachi gives.
    pub(super) fn is_keigo_verb(&self) -> bool {
        self.word() == Word::Verb
            && matches!(
                self.lemma.as_str(),
                "なる"
                    | "成る"
                    | "くださる"
                    | "下さる"
                    | "なさる"
                    | "為さる"
                    | "する"
                    | "為る"
                    | "いたす"
                    | "致す"
                    | "いただく"
                    | "頂く"
                    | "いただける"
                    | "頂ける"
                    | "申し上げる"
                    | "もうしあげる"
                    | "願う"
                    | "ねがう"
            )
    }

    /// A verb UniDic tags as 一般 that still closes an inflected word: the honorific いらっしゃる and the pejorative
    /// やがる (食べやがる).
    pub(super) fn is_tail_verb(&self) -> bool {
        self.word() == Word::Verb
            && (self.is_non_independent()
                || matches!(
                    self.lemma.as_str(),
                    "いらっしゃる" | "らっしゃる" | "やがる"
                ))
    }

    /// A suffix that makes a noun or an adjectival noun (さ, げ).
    pub(crate) fn is_nominal_suffix(&self) -> bool {
        self.word() == Word::Suffix && matches!(self.level(1), "名詞的" | "形状詞的")
    }

    /// An adjectival suffix that inflects like an i-adjective (やすい, にくい, っぽい).
    pub(super) fn is_adjectival_suffix(&self) -> bool {
        self.word() == Word::Suffix && self.level(1) == "形容詞的"
    }

    /// A verbal suffix that inflects like a verb (がる in 寒がる, 怖がる).
    pub(super) fn is_verbal_suffix(&self) -> bool {
        self.word() == Word::Suffix && self.level(1) == "動詞的"
    }

    /// Closing bracket/quote (」, 』, ）); does not start a new clause unless preceded by sentence-ending punctuation.
    pub(super) fn is_closing_bracket(&self) -> bool {
        self.word() == Word::Symbol && self.level(1) == "括弧閉"
    }

    /// A symbol that separates clauses (punctuation or opening brackets, excluding mid-word dots like `・`).
    pub(crate) fn is_clause_separator(&self) -> bool {
        self.word() == Word::Blank
            || (self.word() == Word::Symbol
                && !self.is_closing_bracket()
                && !matches!(self.surface.as_str(), "・" | "･"))
    }

    /// The copula だ in its adverbial form に, as UniDic tags it after an adjectival noun (明らか+に, 馬鹿+に).
    pub(super) fn is_adverbial_copula(&self) -> bool {
        self.word() == Word::Auxiliary
            && self.level(4) == "助動詞-ダ"
            && self.level(5).starts_with("連用形-ニ")
    }

    /// The stem of an auxiliary such as そう in 降りそう.
    pub(crate) fn is_auxiliary_stem(&self) -> bool {
        self.word() == Word::AdjectivalNoun && self.level(1) == "助動詞語幹"
    }

    // A recovered lemma can include the adjacent ending, while the analyzer token stays on the stem.
    pub(crate) fn attached_verb_ending<'a>(&self, tokens: &'a [Self]) -> Option<&'a Self> {
        if self.word() != Word::Verb || !self.is_renyokei() {
            return None;
        }
        let class = self.conjugation_class()?;
        let next = tokens.iter().find(|t| t.begin() == self.end())?;
        if next.oov {
            return None;
        }
        if next.is_te() && TE.contains(&next.surface.as_str()) {
            return Some(next);
        }
        if next.word() != Word::Auxiliary {
            return None;
        }
        // The analyzer can tag even 書いだ or 泳いた as past. Check voicing against the lemma.
        let voiced = class == "五段" && takes_voiced_ending(&self.lemma);
        let [plain, voiced_form] = PAST;
        let past = next.level(4) == "助動詞-タ"
            && next.surface == if voiced { voiced_form } else { plain };
        (past || (next.surface == MASU && next.lemma == MASU)).then_some(next)
    }

    pub(crate) fn is_proper_noun(&self) -> bool {
        self.word() == Word::Noun && self.level(1) == "固有名詞"
    }

    pub(crate) fn is_common_noun(&self) -> bool {
        self.word() == Word::Noun && self.level(1) == "普通名詞"
    }

    /// A plain common noun (普通名詞 一般), such as こと or ところ.
    pub(super) fn is_general_common_noun(&self) -> bool {
        self.is_common_noun() && self.level(2) == "一般"
    }

    /// A numeral (名詞 数詞); Sudachi's numeric plugin emits these with `oov = true` even for kanji digits.
    pub(super) fn is_numeral(&self) -> bool {
        self.word() == Word::Noun && self.level(1) == "数詞"
    }

    // 非自立可能 also covers lexical verbs. Preserve explicit kanji spellings such as 立って見る.
    pub(crate) fn follows_te_as_auxiliary(&self, tokens: &[Self]) -> bool {
        self.word() == Word::Verb
            && self.is_non_independent()
            && self.surface.chars().all(crate::language::kana::is_kana)
            && tokens.windows(3).any(|w| {
                w[2].span == self.span
                    && w[1].is_te()
                    && w[0].word() == Word::Verb
                    && !w[0].oov
                    && !w[1].oov
                    && w[0].end() == w[1].begin()
                    && w[1].end() == self.begin()
            })
    }

    /// The conjunctive particle て or its voiced で (読んで). The case particle で and the で of the copula are other
    /// tokens.
    /// UniDic normalizes an elongated てー to て.
    pub(super) fn is_te(&self) -> bool {
        self.is_conjunctive_particle()
            && (TE.contains(&self.surface.as_str()) || TE.contains(&self.normalized.as_str()))
    }

    /// The polite prefix お, ご or 御 (UniDic normalizes all three to 御).
    pub(super) fn is_polite_prefix(&self) -> bool {
        self.word() == Word::Prefix
            && (self.normalized == "御" || matches!(self.surface.as_str(), "お" | "ご" | "御"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Utf8Span;

    fn token(surface: &str, normalized: &str, pos: &str) -> AnalyzedToken {
        AnalyzedToken::new(surface, Utf8Span::new(surface, 0..surface.len()).unwrap())
            .with_normalized(normalized)
            .with_pos(pos.split('.').map(String::from).collect())
    }

    #[test]
    fn question_words_are_a_closed_set_over_several_parts_of_speech() {
        for (surface, normalized, pos) in [
            ("なに", "何", "代名詞"),
            ("何", "何", "名詞.数詞"),
            ("何者", "何者", "名詞.普通名詞"),
            ("だれ", "誰", "代名詞"),
            ("いく", "幾", "名詞.数詞"),
            ("いくら", "幾ら", "副詞"),
            ("なぜ", "何故", "副詞"),
            ("いかが", "如何", "形状詞.一般"),
            ("いつ", "いつ", "代名詞"),
            ("どう", "どう", "副詞"),
            ("どんな", "どんな", "形状詞.一般"),
            ("どの", "どの", "連体詞"),
            ("どっ", "どっ", "代名詞"),
        ] {
            assert!(
                token(surface, normalized, pos).is_interrogative(),
                "{surface}"
            );
        }
        for (surface, normalized, pos) in [
            ("どうぞ", "どうぞ", "副詞"),
            ("どうも", "どうも", "副詞"),
            ("どんどん", "どんどん", "副詞"),
            ("いつも", "いつも", "副詞"),
            ("そんな", "そんな", "連体詞"),
            ("ここ", "ここ", "代名詞"),
            ("行く", "行く", "動詞.非自立可能"),
        ] {
            assert!(
                !token(surface, normalized, pos).is_interrogative(),
                "{surface}"
            );
        }
    }

    #[test]
    fn demonstrative_adverbs_do_not_ask() {
        for (surface, normalized) in [("そう", "そう"), ("こー", "こう"), ("ああ", "ああ")]
        {
            assert!(token(surface, normalized, "副詞").is_demonstrative_adverb());
        }
        assert!(!token("どう", "どう", "副詞").is_demonstrative_adverb());
        assert!(!token("もう", "もう", "副詞").is_demonstrative_adverb());
        // The stem そう of 降りそう.
        assert!(!token("そう", "そう", "形状詞.助動詞語幹").is_demonstrative_adverb());
    }

    #[test]
    fn only_particles_join_ka() {
        assert!(token("と", "と", "助詞.格助詞").joins_ka());
        assert!(token("し", "し", "助詞.接続助詞").joins_ka());
        assert!(!token("に", "に", "助詞.格助詞").joins_ka());
        assert!(!token("し", "為る", "動詞.非自立可能").joins_ka());
    }
}
