//! Evidence for suppressing a script-fold path of a whole katakana personal name or loanword.

use crate::{
    Analysis, AnalyzedToken, NormalizationRule, NormalizationStep, Utf8Span,
    storage::filter::FxHashSet,
};

fn katakana(word: &str) -> bool {
    let base = |ch| matches!(ch, 'ァ'..='ヺ' | 'ｦ'..='ﾝ');
    word.chars().any(base)
        && word.chars().all(|ch| {
            base(ch) || matches!(ch, 'ー' | 'ヽ' | 'ヾ' | '\u{3099}' | '\u{309a}' | 'ﾞ' | 'ﾟ')
        })
}

/// Whole katakana tokens whose fold to hiragana has no support from the analyzer.
pub(crate) struct FoldedSpans {
    names: FxHashSet<Utf8Span>,
    /// Common nouns with a long vowel mark, see [`Self::rejects`].
    loanwords: Vec<Utf8Span>,
    /// Those of `loanwords` that can also be adjectival nouns, as the stressed バーカ and ダーメ are.
    adjectival: Vec<Utf8Span>,
}

impl FoldedSpans {
    pub(crate) fn new(analysis: &Analysis) -> Self {
        let spans = |accepts: fn(&AnalyzedToken) -> bool| {
            analysis
                .tokens()
                .iter()
                .filter(move |token| {
                    !token.oov
                        && accepts(token)
                        && katakana(&token.surface)
                        // A kanji lemma or normalized form supplies evidence for the reading match; keep it.
                        && katakana(&token.lemma)
                        && katakana(&token.normalized)
                })
                .map(|token| token.span)
        };
        Self {
            names: spans(AnalyzedToken::is_personal_name).collect(),
            loanwords: spans(|token| token.is_common_noun() && token.surface.contains('ー'))
                .collect(),
            adjectival: spans(AnalyzedToken::is_adjectival_common_noun).collect(),
        }
    }

    /// Whether a path folds a name, or folds a loanword in a way that a stressed native word does not explain.
    ///
    /// Katakana also stresses native words, and the analyzer can list such a spelling as a noun of its own: ローカ
    /// writes the う of 廊下 as ー, バーカ stretches 馬鹿 once. Those folds stay. A path through ー is rejected when it
    /// inflects the noun (データ as 出る), loses several marks (シーカー as しか), or loses one (カード as 角). The last kind
    /// stays for the whole of a noun that can be an adjectival noun: the stressed words the analyzer lists are such.
    pub(crate) fn rejects(
        &self,
        span: Utf8Span,
        normalizations: &[NormalizationStep],
        inflected: bool,
    ) -> bool {
        if !normalizations
            .iter()
            .any(|step| step.rule == NormalizationRule::KatakanaToHiragana)
        {
            return false;
        }
        if self.names.contains(&span) {
            return true;
        }
        let Some(lost) = normalizations
            .iter()
            .find(|step| step.rule == NormalizationRule::ProlongedSound)
            .map(|step| {
                let len = |word: &str| word.chars().count();
                len(&step.from).saturating_sub(len(&step.to))
            })
        else {
            return false;
        };
        self.loanwords.iter().any(|word| {
            span.start() <= word.start()
                && word.end() <= span.end()
                && (inflected
                    || lost > 1
                    || (lost == 1 && !(span == *word && self.adjectival.contains(word))))
        })
    }
}
