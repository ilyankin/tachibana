# Spelling

The harness in `tests/cases/spelling.rs` runs each full query with `NormalizationOptions::default()` and checks the matching word and normalization steps. See the [column guide](../README.md#spelling).

## Dictionary

| Word | Reading | Class | Score |
|---|---|---|---|
| 国 | くに | — | — |
| 株式会社 | かぶしきがいしゃ | — | — |
| Tシャツ | ティーシャツ | — | — |
| 月 | つき | — | — |
| すごい | すごい | adj-i | — |
| 急ぐ | いそぐ | v5 | — |
| タクシー | タクシー | — | — |
| やった | やった | — | — |
| キーンコーンカーンコーン | キーンコーンカーンコーン | — | — |
| コーヒー | コーヒー | — | — |
| ガー | ガー | — | — |
| シャベル | シャベル | — | 9999 |
| 喋る | しゃべる | v5 | — |
| ナレ | ナレ | — | 9999 |
| 成る | なる | v5 | — |
| デカンタ | デカンタ | — | — |
| 食べる | たべる | v1 | — |
| 書く | かく | v5 | — |
| 泳ぐ | およぐ | v5 | — |
| 高い | たかい | adj-i | — |
| 人人 | ひとびと | — | — |
| 時時 | ときどき | — | — |
| すずしい | すずしい | adj-i | — |
| 綺麗 | きれい | — | — |
| 大きい | おおきい | adj-i | — |
| 先生 | せんせい | — | — |
| ねえ | ねえ | — | — |
| 遠い | とおい | adj-i | — |
| 大道具 | おおどうぐ | — | — |
| 成長 | せいちょう | — | — |
| 嬉しい | うれしい | adj-i | — |
| ちょっと | ちょっと | — | — |
| ＮＨＫ | エヌエイチケー | — | — |
| ３Ｄ | スリーディー | — | — |
| Ａ型 | エーがた | — | — |
| うｐ主 | うぷぬし | — | — |
| コカコーラ | コカコーラ | — | — |
| イランイラク | イランイラク | — | — |
| アイアンドーム | アイアンドーム | — | — |
| 二人 | ふたり | — | — |
| 三日 | みっか | — | — |
| 二十歳 | はたち | — | — |
| 二十四日 | にじゅうよっか | — | — |
| 一つ | ひとつ | — | — |
| 百円 | ひゃくえん | — | — |
| 千円 | せんえん | — | — |
| 一万円 | いちまんえん | — | — |
| 第一 | だいいち | — | — |
| 一ヶ月 | いっかげつ | — | — |
| 一箇所 | いっかしょ | — | — |
| 数ヶ月 | すうかげつ | — | — |
| あつい | あつい | adj-i | — |
| やばい | やばい | adj-i | — |
| まじ | まじ | — | — |
| 大好き | だいすき | — | — |
| 行く | いく | v5 | — |
| いやだ | いやだ | — | — |
| 大バカ | おおバカ | — | — |
| ゴミバコ | ゴミバコ | — | — |
| 肉々しい | にくにくしい | adj-i | 0 |
| 肉肉しい | にくにくしい | adj-i | 9999 |
| がく | がく | — | — |

## Kanji variants, character width, and elongated spellings

Decision 0014 added these rules. The frozen v3 profile predates them.

| Query | Word | Normalization | Steps | First card | v3 | Why |
|---|---|---|---|---|---|---|
| 國 | 国 | KanjiVariant | — | 国 | no | Old kanji form |
| ㍿ | 株式会社 | Nfkc | — | 株式会社 | no | Single-character abbreviation |
| Ｔシャツ | Tシャツ | Nfkc | — | Tシャツ | no | Full-width Latin letters |
| ⽉ | 月 | Nfkc | — | 月 | no | Kangxi radical in place of kanji |
| やっっった | やった | EmphaticSequence | — | やった | no | Repeated っ for emphasis |
| すご〜い | すごい | EmphaticSequence → ProlongedSound | — | すごい | no | Wave dash in place of a long-vowel mark |
| すごぉい | すごい | EmphaticSequence → ProlongedSound | — | すごい | no | The small vowel lengthens the preceding syllable |
| すごぉぉい | すごい | EmphaticSequence → ProlongedSound | — | すごい | no | Repeated small vowels collapse to a long-vowel mark |
| たかぁい | 高い | EmphaticSequence → ProlongedSound | — | 高い | no | Small vowel after か |
| うれしぃ | 嬉しい | EmphaticSequence → ProlongedSound | — | 嬉しい | no | Small ぃ in place of final い |
| ちょっとぉ | ちょっと | EmphaticSequence → ProlongedSound | — | ちょっと | no | Small vowel at the end of the word |
| NHK | ＮＨＫ | FullwidthAlphanumeric | — | ＮＨＫ | no | ASCII letters match a full-width entry |
| 3D | ３Ｄ | FullwidthAlphanumeric | — | ３Ｄ | no | An ASCII digit and letters match a full-width entry |
| A型 | Ａ型 | FullwidthAlphanumeric | — | Ａ型 | no | ASCII prefix with kanji |
| うp主 | うｐ主 | FullwidthAlphanumeric | — | うｐ主 | no | Lowercase ASCII letter inside a Japanese word |
| コカ・コーラ | コカコーラ | MiddleDot | — | コカコーラ | no | Remove an internal nakaguro ・ |
| イラン゠イラク | イランイラク | MiddleDot | — | イランイラク | no | Remove an internal double hyphen ゠ |
| ｱｲｱﾝ･ﾄﾞｰﾑ | アイアンドーム | HalfwidthKatakana → MiddleDot | — | アイアンドーム | no | Half-width katakana with ･ matches the joined spelling |
| 2人 | 二人 | KanjiNumeral | — | 二人 | no | Arabic digit before a counter suffix |
| ２人 | 二人 | Nfkc → KanjiNumeral | — | 二人 | no | Full-width digit through NFKC and conversion to a kanji numeral |
| 3日 | 三日 | KanjiNumeral | — | 三日 | no | Day counter with the irregular reading みっか |
| 20歳 | 二十歳 | KanjiNumeral | — | 二十歳 | no | Two-digit numeral in 二十歳 |
| 24日 | 二十四日 | KanjiNumeral | — | 二十四日 | no | Compound two-digit numeral in 二十四日 |
| 1つ | 一つ | KanjiNumeral | — | 一つ | no | Digit before hiragana つ |
| 100円 | 百円 | KanjiNumeral | — | 百円 | no | Hundreds without a leading one in 百円 |
| 1000円 | 千円 | KanjiNumeral | — | 千円 | no | Thousands without a leading one in 千円 |
| 1万円 | 一万円 | KanjiNumeral | — | 一万円 | no | Digit before 万 |
| 第1 | 第一 | KanjiNumeral | — | 第一 | no | Ordinal prefix 第 followed by a digit |
| 1ヵ月 | 一ヶ月 | KanjiNumeral | — | 一ヶ月 | no | The digit and counter ヵ normalize to 一ヶ月 |
| 1か月 | 一ヶ月 | KanjiNumeral | — | 一ヶ月 | no | Counter か normalizes to ヶ |
| 一か所 | 一箇所 | KanjiNumeral | — | 一箇所 | no | Counter か normalizes to 箇 |
| 数ヵ月 | 数ヶ月 | KanjiNumeral | — | 数ヶ月 | no | Quantifier 数 plus ヵ |
| あっつい | あつい | EmphaticSequence | — | あつい | no | One emphatic っ inside a word |
| やっばい | やばい | EmphaticSequence | — | やばい | no | One emphatic っ inside a colloquial adjective |
| まっじ | まじ | EmphaticSequence | — | まじ | no | One emphatic っ inside a three-character word |
| 大っ好き | 大好き | EmphaticSequence | — | 大好き | no | Emphatic っ between kanji |
| すっごーい | すごい | EmphaticSequence → ProlongedSound | — | すごい | no | One っ with a long-vowel mark ー |
| スッゴイ | すごい | EmphaticSequence → KatakanaToHiragana | — | すごい | no | One small ッ in katakana |
| すごおおおい | すごい | EmphaticSequence → ProlongedSound | — | すごい | no | Repeated full-size vowels in おお+ collapse to ー |
| おおおおきい | 大きい | EmphaticSequence → ProlongedSound | — | 大きい | no | Repeated おお+ retains the long おお in 大きい |
| 行くっ | 行く | EmphaticSequence | — | 行く | no | Emphatic っ at the end of a word |
| か゛く | がく | CombiningVoicing | — | がく | yes | Standalone full-width dakuten ゛ |
| い゛や゛だ | いやだ | EmphaticSequence | — | いやだ | no | Standalone dakuten ゛ after a vowel, as used in manga |

## Variation selectors

A variation selector changes how the preceding character is drawn. Lookup includes it in the source span
and removes it before comparing with the dictionary through the `VariationSelector` step.

| Query | Word | Normalization | Steps | First card | v3 | Why |
|---|---|---|---|---|---|---|
| 食󠄀べる | 食べる | VariationSelector | — | 食べる | no | IVS U+E0100 inside a word |
| 食︀べました | 食べる | VariationSelector | PolitePast | 食べる | no | U+FE00 before the inflected part |
| 食べる󠇯 | 食べる | VariationSelector | — | 食べる | no | U+E01EF at the end of the word |
| 國󠄀 | 国 | VariationSelector → KanjiVariant | — | 国 | no | IVS with an old kanji form |
| が️ー | ガー | VariationSelector → CombiningVoicing → HiraganaToKatakana | — | ガー | no | U+FE0F after the voicing mark U+3099 |

## Hiragana in place of katakana

The dictionary entry uses only katakana.

| Query | Word | Normalization | Steps | First card | v3 | Why |
|---|---|---|---|---|---|---|
| きーんこーんかーんこーん | キーンコーンカーンコーン | HiraganaToKatakana | — | キーンコーンカーンコーン | yes | Onomatopoeia in hiragana |
| こーひー | コーヒー | HiraganaToKatakana | — | コーヒー | yes | Loanword in hiragana |
| がー | ガー | CombiningVoicing → HiraganaToKatakana | — | ガー | yes | か with a separate U+3099 voicing mark |
| でかんた | デカンタ | HiraganaToKatakana | — | デカンタ | yes | Loanword in hiragana |
| 大ばか | 大バカ | HiraganaToKatakana | — | 大バカ | yes | Kanji plus hiragana maps to kanji plus katakana |
| ゴミばこ | ゴミバコ | HiraganaToKatakana | — | ゴミバコ | yes | Mixed katakana and hiragana maps to katakana |
| 肉々しー | 肉々しい | ProlongedSound | — | 肉々しい | yes | The literal 々 spelling ranks above the higher-scoring expanded 肉肉しい |

## Fallback

Reading kana as katakana is a fallback. When hiragana already matches a reading, that entry ranks first and the katakana entry with a high dictionary score stays in the list. The order is the same under `Lexical` and `SourceOrder`.

| Query | First card | Katakana also listed | Why |
|---|---|---|---|
| しゃべる | 喋る | シャベル | 喋る matches by reading |
| なれ | 成る | ナレ | Imperative of 成る |

## Half-width katakana, iteration marks, and long vowels

| Query | Word | Normalization | Steps | First card | v3 | Why |
|---|---|---|---|---|---|---|
| ｵﾖｷﾞﾏｼﾀ | 泳ぐ | HalfwidthKatakana → KatakanaToHiragana | PolitePast | 泳ぐ | yes | Half-width katakana followed by inflection |
| およぎました | 泳ぐ | CombiningVoicing | PolitePast | 泳ぐ | yes | き with a separate U+3099 voicing mark |
| 人々 | 人人 | IterationMarks | — | 人人 | yes | 々 repeats a kanji |
| 時々 | 時時 | IterationMarks | — | 時時 | yes | 々 repeats a kanji |
| すゞしい | すずしい | IterationMarks | — | すずしい | yes | ゞ repeats a kana with voicing |
| スヾシイ | すずしい | KatakanaToHiragana → IterationMarks | — | すずしい | yes | ヾ in katakana |
| すごーい | すごい | ProlongedSound | — | すごい | yes | ー lengthens the vowel |
| たかーい | 高い | ProlongedSound | — | 高い | yes | ー lengthens the vowel |
| かこー | 書く | ProlongedSound | Volitional | 書く | yes | ー replaces う in the volitional |
| たべよー | 食べる | ProlongedSound | Volitional | 食べる | yes | ー replaces う in the volitional. 食べよ + ー ranks first through Imperative |
| きれー | 綺麗 | ProlongedSound | — | 綺麗 | yes | ー after れ restores い |
| せんせー | 先生 | ProlongedSound | — | 先生 | yes | ー after せ restores い |
| ねー | ねえ | ProlongedSound | — | ねえ | yes | The existing expansion from ー to え still applies |
| おーきい | 大きい | ProlongedSound | — | 大きい | yes | ー after お restores お |
| おーきかった | 大きい | ProlongedSound | Past | 大きい | yes | Expand the long vowel before analyzing inflection |
| とーい | 遠い | ProlongedSound | — | 遠い | yes | ー after と restores お |
| おーどーぐ | 大道具 | ProlongedSound | — | 大道具 | yes | The first ー expands to お and the second to う |
| せーちょー | 成長 | ProlongedSound | — | 成長 | yes | い after せ and う after ょ in the same word |

## No matches

| Query | Why |
|---|---|
| ｶｸﾞ | ｶｸﾞ is カグ. The lookup cannot end before the voicing mark and read ｶｸ as かく (書く) |
| でカンタ | The mixed hiragana and katakana input does not match as one word |
| 珈琲こーひー | The mixed kanji and hiragana input does not match as one word |
