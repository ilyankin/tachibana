//! Regular stem alternations shared by reverse conjugation and token-based recovery.
//! Irregular forms such as 行って are handled by explicit reverse rules.
pub(crate) const SOKUON_ENDINGS: [&str; 3] = ["う", "つ", "る"];
pub(crate) const NASAL_ENDINGS: [&str; 3] = ["ぬ", "ぶ", "む"];
pub(crate) const VOICED_I_ENDING: &str = "ぐ";
pub(crate) const TE: [&str; 2] = ["て", "で"];
pub(crate) const PAST: [&str; 2] = ["た", "だ"];
pub(crate) const MASU: &str = "ます";

pub(crate) fn has_sokuon_stem(lemma: &str) -> bool {
    SOKUON_ENDINGS.iter().any(|ending| lemma.ends_with(ending))
}

pub(crate) fn takes_voiced_ending(lemma: &str) -> bool {
    lemma.ends_with(VOICED_I_ENDING) || NASAL_ENDINGS.iter().any(|ending| lemma.ends_with(ending))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_regular_godan_endings_participate_in_reading_recovery() {
        for verb in ["違う", "待つ", "座る"] {
            assert!(has_sokuon_stem(verb));
            assert!(!takes_voiced_ending(verb));
        }
        for verb in ["泳ぐ", "死ぬ", "遊ぶ", "読む"] {
            assert!(takes_voiced_ending(verb));
            assert!(!has_sokuon_stem(verb));
        }
        assert!(!takes_voiced_ending("動く"));
        assert!(!has_sokuon_stem("行く"));
    }
}
