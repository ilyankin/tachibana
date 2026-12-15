//! Dictionary spellings for grammatical tokens. Only adverbial aliases can spell part of an expression.
#[derive(Clone, Copy)]
pub(crate) enum Usage {
    Expression,
    Grammar,
}

pub(crate) fn spellings(kana: &str, usage: Usage) -> &'static [&'static str] {
    match kana {
        "ほど" => &["程"],
        "まで" => &["迄"],
        "くらい" | "ぐらい" => &["位"],
        "だけ" => &["丈"],
        _ if matches!(usage, Usage::Expression) => &[],
        "など" => &["等"],
        "ばかり" => &["許り", "許"],
        "きり" => &["切り"],
        "ごとし" => &["如し", "如く"],
        "なり" => &["也"],
        "ながら" => &["乍ら"],
        "ずつ" => &["宛"],
        "なし" => &["無し"],
        _ => &[],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expression_aliases_are_a_subset_of_grammatical_spellings() {
        for (kana, kanji) in [
            ("ほど", "程"),
            ("だけ", "丈"),
            ("くらい", "位"),
            ("ぐらい", "位"),
            ("まで", "迄"),
        ] {
            assert_eq!(spellings(kana, Usage::Expression), [kanji]);
            assert_eq!(spellings(kana, Usage::Grammar), [kanji]);
        }
        for kana in [
            "など",
            "ばかり",
            "きり",
            "ごとし",
            "なり",
            "ながら",
            "ずつ",
            "なし",
        ] {
            assert!(spellings(kana, Usage::Expression).is_empty());
            assert!(!spellings(kana, Usage::Grammar).is_empty());
        }
        assert!(spellings("が", Usage::Grammar).is_empty());
    }
}
