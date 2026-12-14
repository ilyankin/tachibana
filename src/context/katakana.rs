//! Evidence for suppressing a script-fold path of a whole katakana personal name.

use crate::{Analysis, Utf8Span, storage::filter::FxHashSet};

fn katakana(word: &str) -> bool {
    let base = |ch| matches!(ch, 'ァ'..='ヺ' | 'ｦ'..='ﾝ');
    word.chars().any(base)
        && word.chars().all(|ch| {
            base(ch) || matches!(ch, 'ー' | 'ヽ' | 'ヾ' | '\u{3099}' | '\u{309a}' | 'ﾞ' | 'ﾟ')
        })
}

pub(crate) fn name_spans(analysis: &Analysis) -> FxHashSet<Utf8Span> {
    analysis
        .tokens()
        .iter()
        .filter(|token| {
            !token.oov
                && token.is_personal_name()
                && katakana(&token.surface)
                // A kanji lemma or normalized form supplies evidence for the reading match; keep it.
                && katakana(&token.lemma)
                && katakana(&token.normalized)
        })
        .map(|token| token.span)
        .collect()
}
