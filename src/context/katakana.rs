//! Evidence for suppressing a script-fold path of a whole katakana personal name.

use super::{AnalyzedToken, validate_tokens};
use crate::{Error, Utf8Span, storage::filter::FxHashSet};

fn katakana(word: &str) -> bool {
    let base = |ch| matches!(ch, 'ァ'..='ヺ' | 'ｦ'..='ﾝ');
    word.chars().any(base)
        && word.chars().all(|ch| {
            base(ch) || matches!(ch, 'ー' | 'ヽ' | 'ヾ' | '\u{3099}' | '\u{309a}' | 'ﾞ' | 'ﾟ')
        })
}

pub(crate) fn name_spans(
    text: &str,
    tokens: &[AnalyzedToken],
) -> Result<FxHashSet<Utf8Span>, Error> {
    validate_tokens(text, tokens)?;
    Ok(tokens
        .iter()
        .filter(|token| {
            !token.oov
                && token.is_personal_name()
                && text.get(token.span.range()) == Some(token.surface.as_str())
                && katakana(&token.surface)
                // A kanji lemma or normalized form supplies evidence for the reading match; keep it.
                && katakana(&token.lemma)
                && katakana(&token.normalized)
        })
        .map(|token| token.span)
        .collect())
}
