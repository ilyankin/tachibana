# Tap lookup

The harness in `tests/cases/tap.rs` taps the character inside ［］ and compares words with and without analysis. The tables record Sudachi analyses by hand. See the [column guide](../README.md#taps).

## Shared dictionary

The dictionary for each section includes these words.

| Word | Reading | Class |
|---|---|---|
| 見に行く | みにいく | v5 |
| 見る | みる | v1 |
| 行く | いく | v5 |
| に | に | — |

## Matches that start at the tap rank ahead of earlier starts

These cases compare decision 0017 with `forward_span_chars` set to 2 and 0, without an analyzer. The “Words” columns list all words in order. A match that joins the preceding particle to the tapped word must stay below the word.

| Word | Reading | Class |
|---|---|---|
| とうしろ | とうしろ | — |
| ふとう | ふとう | — |
| うしろ | うしろ | — |
| 白熊 | しろくま | — |
| 熊 | くま | — |

| Text | Words | Words with rule 0017 | Why |
|---|---|---|---|
| ふと［う］しろ | とうしろ (とうしろ), ふとう (ふとう), うしろ (うしろ) | うしろ (うしろ), とうしろ (とうしろ), ふとう (ふとう) | Without the rule, とうしろ starts at the particle と before the tap and ranks first |
| 白［熊］ | 白熊 (白熊), 熊 (熊) | 白熊 (白熊), 熊 (熊) | Tapping the single-character 熊 keeps the compound 白熊 first |

## Expressions with a predicate, such as 見に行く

Tapping the first word selects the expression. Tapping later words selects those words (decision 0018).

| Word | Reading | Class |
|---|---|---|
| を見に行く | をみにいく | v5 |
| 花見 | はなみ | — |
| 明らかにする | あきらかにする | vs |
| 明らか | あきらか | — |
| 馬鹿にする | ばかにする | vs |
| 馬鹿に | ばかに | — |
| 馬鹿 | ばか | — |
| なるようになる | なるようになる | v5 |
| 様になる | ようになる | v5 |
| なる | なる | v5 |

| Text | Analysis | Without analysis | First word | Expression | Why |
|---|---|---|---|---|---|
| ［見］に行きました | 見/見る:動詞.非自立可能 に:助詞.格助詞 行き/行く:動詞.非自立可能 まし/ます:助動詞 た:助動詞 | 見に行く (見に行きました) | 見に行く (見に行きました) | yes | Tap the first word of the expression |
| 見［に］行きました | 見/見る:動詞.非自立可能 に:助詞.格助詞 行き/行く:動詞.非自立可能 まし/ます:助動詞 た:助動詞 | 見に行く (見に行きました) | に (に) | no | Tap the particle inside the expression |
| 見に［行］きました | 見/見る:動詞.非自立可能 に:助詞.格助詞 行き/行く:動詞.非自立可能 まし/ます:助動詞 た:助動詞 | 見に行く (見に行きました) | 行く (行きました) | no | Tap the verb inside the expression |
| 見に行［き］ました | 見/見る:動詞.非自立可能 に:助詞.格助詞 行き/行く:動詞.非自立可能 まし/ます:助動詞 た:助動詞 | 見に行く (見に行きました) | 行く (行きました) | no | Tap the verb ending |
| ［見］に行く | 見/見る:動詞.非自立可能 に:助詞.格助詞 行く:動詞.非自立可能 | 見に行く (見に行く) | 見に行く (見に行く) | yes | Dictionary form of the expression |
| ［見］に行けなかった | 見/見る:動詞.非自立可能 に:助詞.格助詞 行け/行ける:動詞.一般 なかっ/ない:助動詞 た:助動詞 | 見に行く (見に行けなかった) | 見に行く (見に行けなかった) | yes | Potential form. Sudachi reads 行け as the separate verb 行ける |
| を［見］に行きました | を:助詞.格助詞 見/見る:動詞.非自立可能 に:助詞.格助詞 行き/行く:動詞.非自立可能 まし/ます:助動詞 た:助動詞 | を見に行く (を見に行きました) | 見に行く (見に行きました) | yes | The longer match を見に行く starts before the tap and is omitted |
| ［明］らかにした | 明らか:形状詞.一般 に/だ:助動詞.*.*.*.助動詞-ダ.連用形-ニ し/する/為る:動詞.非自立可能.*.*.サ行変格.連用形-一般 た:助動詞.*.*.*.助動詞-タ.終止形-一般 | 明らかにする (明らかにした) | 明らかにする (明らかにした) | yes | UniDic reads に after the adjectival noun 明らか as the copula だ |
| ［明］らかにしました | 明らか:形状詞.一般 に/だ:助動詞.*.*.*.助動詞-ダ.連用形-ニ し/する/為る:動詞.非自立可能.*.*.サ行変格.連用形-一般 まし/ます:助動詞 た:助動詞 | 明らかにする (明らかにしました) | 明らかにする (明らかにしました) | yes | Polite past of the same expression |
| ［馬］鹿にされた | 馬鹿:名詞.普通名詞.形状詞可能 に/だ:助動詞.*.*.*.助動詞-ダ.連用形-ニ さ/する/為る:動詞.非自立可能.*.*.サ行変格.未然形-サ れ/れる:助動詞 た:助動詞 | 馬鹿にする (馬鹿にされた) | 馬鹿にする (馬鹿にされた) | yes | A noun that takes the copula like an adjectival noun gives the expression, not the adverb 馬鹿に |
| 受けなく［な］るようになった | 受け/受ける:動詞.一般 なく/ない:助動詞 なる/なる/成る:動詞.非自立可能.*.*.五段-ラ行.連体形-一般 よう:形状詞.助動詞語幹 に/だ:助動詞.*.*.*.助動詞-ダ.連用形-ニ なっ/なる/成る:動詞.非自立可能.*.*.五段-ラ行.連用形-促音便 た:助動詞 | なるようになる (なるようになった) | なる (なる) | no | なる plus the grammar ようになる. The idiom なるようになる only spells the same kana |
| 受けなく［な］るようになる | 受け/受ける:動詞.一般 なく/ない:助動詞 なる/なる/成る:動詞.非自立可能 よう:形状詞.助動詞語幹 に/だ:助動詞.*.*.*.助動詞-ダ.連用形-ニ なる/なる/成る:動詞.非自立可能 | なるようになる (なるようになる) | なる (なる) | no | The same grammar in the nonpast must also keep the first verb |
| ［な］るようになるさ | なる/なる/成る:動詞.非自立可能 よう:形状詞.助動詞語幹 に/だ:助動詞.*.*.*.助動詞-ダ.連用形-ニ なる/なる/成る:動詞.非自立可能 さ:助詞.終助詞 | なるようになる (なるようになる) | なるようになる (なるようになる) | yes | The independent idiom starts a clause |
| 感じる［よ］うになった | 感じる:動詞.一般 よう:形状詞.助動詞語幹 に/だ:助動詞.*.*.*.助動詞-ダ.連用形-ニ なっ/なる/成る:動詞.非自立可能.*.*.五段-ラ行.連用形-促音便 た:助動詞 | 様になる (ようになった) | 様になる (ようになった) | no | The tap is on the stem よう, where 様になる starts, so the expression stays first |
| 明らか［に］した | 明らか:形状詞.一般 に/だ:助動詞.*.*.*.助動詞-ダ.連用形-ニ し/する/為る:動詞.非自立可能.*.*.サ行変格.連用形-一般 た:助動詞.*.*.*.助動詞-タ.終止形-一般 | 明らかにする (明らかにした) | に (に) | no | Tapping the copula inside the expression keeps the local word |
| 花［見］に行きました | 花見:名詞.普通名詞 に:助詞.格助詞 行き/行く:動詞.非自立可能 まし/ます:助動詞 た:助動詞 | 見に行く (見に行きました) | 花見 (花見) | no | The expression cannot start inside 花見 |
| ［見］に行きました | 見/見る:動詞.非自立可能 に:助詞.格助詞 行き/行く:動詞.非自立可能? まし/ます:助動詞 た:助動詞 | 見に行く (見に行きました) | 見る (見) | no | The analyzer does not recognize 行き |
| ［見］に行きました | 見/見る:動詞.非自立可能 に:助詞.格助詞 行き/異なる:動詞.非自立可能 まし/ます:助動詞 た:助動詞 | 見に行く (見に行きました) | 見る (見) | no | The analyzer lemma differs from the verb in the expression |

## Noun compounds

Sudachi splits 一言二言 into 一言 and 二言. Tapping the first part selects the whole word (decision 0018).

| Word | Reading | Class |
|---|---|---|
| 一言二言 | ひとことふたこと | — |
| 一言 | ひとこと | — |
| 二言 | ふたこと | — |
| 二言目 | ふたことめ | — |

| Text | Analysis | Without analysis | First word | Expression | Why |
|---|---|---|---|---|---|
| 彼に［一］言二言言った | 彼:代名詞 に:助詞.格助詞 一言:名詞.普通名詞 二言:名詞.普通名詞 言っ/言う:動詞.一般 た:助動詞 | 一言二言 (一言二言) | 一言二言 (一言二言) | yes | Tap the first part of the compound |
| 彼に一言［二］言言った | 彼:代名詞 に:助詞.格助詞 一言:名詞.普通名詞 二言:名詞.普通名詞 言っ/言う:動詞.一般 た:助動詞 | 一言二言 (一言二言) | 二言 (二言) | no | Tapping the second part shows that part |
| 彼に［二］言目言った | 彼:代名詞 に:助詞.格助詞 二言:名詞.普通名詞 目:接尾辞.名詞的 言っ/言う:動詞.一般 た:助動詞 | 二言目 (二言目) | 二言目 (二言目) | yes | The suffix after the noun belongs to the word |
| 彼に［一］言二言言った | 彼:代名詞 に:助詞.格助詞 一言:名詞.普通名詞 二言:名詞.普通名詞? 言っ/言う:動詞.一般 た:助動詞 | 一言二言 (一言二言) | 一言 (一言) | no | The analyzer does not recognize 二言 |

## Fixed phrases without a predicate

| Word | Reading | Class |
|---|---|---|
| 机上の空論 | きじょうのくうろん | — |
| 机上 | きじょう | — |
| あまりにも | あまりにも | — |
| あまり | あまり | — |
| には | には | — |

| Text | Analysis | Without analysis | First word | Expression | Why |
|---|---|---|---|---|---|
| ［机］上の空論を語る | 机上:名詞.普通名詞 の:助詞.格助詞 空論:名詞.普通名詞 を:助詞.格助詞 語る:動詞.一般 | 机上の空論 (机上の空論) | 机上の空論 (机上の空論) | yes | The particle の is part of the headword |
| ［あ］まりにもひどい | あまり:副詞 に:助詞.格助詞 も:助詞.係助詞 ひどい:形容詞.一般 | あまりにも (あまりにも) | あまりにも (あまりにも) | yes | An adverb followed by two particles |
| ［に］はならない | に:助詞.格助詞 は:助詞.係助詞 ならない/なる:動詞.非自立可能 | には (には) | には (には) | no | For the two-character には, tapping the particle requests that particle |

## Adverbs written in kana with kanji headwords

| Word | Reading | Class |
|---|---|---|
| 余り | あまり | — |
| 余りにも | あまりにも | — |
| 時 | とき | — |
| 時には | ときには | — |
| 浴する | よくする | vs |
| 良くする | よくする | vs |
| 良く | よく | — |

| Text | Analysis | Without analysis | First word | Expression | Why |
|---|---|---|---|---|---|
| ［あ］まりにもひどい | あまり:形状詞.一般 に/だ:助動詞 も:助詞.係助詞 ひどい:形容詞.一般 | 余りにも (あまりにも) | 余りにも (あまりにも) | yes | あまりにも matches 余りにも by reading |
| 壊した［と］きには、 | 壊し/壊す:動詞.一般 た:助動詞 とき/時:名詞.普通名詞.副詞可能 に:助詞.格助詞 は:助詞.係助詞 、:補助記号.読点 | 時には (ときには) | 時 (とき) | no | ときには after たとき means “when”. 時には means “sometimes” |
| レスポンスを［よ］くする | レスポンス:名詞.普通名詞 を:助詞.格助詞 よく/よく/良く:副詞 する/する/為る:動詞.非自立可能 | 浴する (よくする) | 良くする (よくする) | yes | The normalized 良く rules out the homophone 浴する and promotes 良くする |

## Phrases starting with a particle or auxiliary

A phrase at least three characters long that starts with a particle or auxiliary ranks first when tapped at its start (decision 0021). Its kana may represent a headword containing kanji.

| Word | Reading | Class |
|---|---|---|
| 一瞬にして | いっしゅんにして | — |
| にして | にして | — |
| 行かざるを得ない | いかざるをえない | — |
| ざるを得ない | ざるをえない | — |
| ざる | ざる | — |
| との事 | とのこと | — |
| と | と | — |
| ことが出来る | ことができる | — |
| こと | こと | — |

| Text | Analysis | Without analysis | First word | Expression | Why |
|---|---|---|---|---|---|
| 一瞬［に］して燃えた | 一瞬:名詞.普通名詞 に:助詞.格助詞 し/する:動詞.非自立可能 て:助詞.接続助詞 燃え/燃える:動詞.一般 た:助動詞 | 一瞬にして (一瞬にして) | にして (にして) | yes | Without analysis, 一瞬にして starts before the tap and ranks first |
| 彼は行か［ざ］るを得ない | 彼:代名詞 は:助詞.係助詞 行か/行く:動詞.非自立可能 ざる/ず:助動詞 を:助詞.格助詞 得ない/得る:動詞.非自立可能 | 行かざるを得ない (行かざるを得ない) | ざるを得ない (ざるを得ない) | yes | The phrase starts with a classical auxiliary |
| 雨［と］のことだ | 雨:名詞.普通名詞 と:助詞.格助詞 の:助詞.格助詞 こと:名詞.普通名詞.一般 だ:助動詞 | との事 (とのこと) | との事 (とのこと) | yes | Hiragana とのこと matches との事 |
| 行く［こ］とができる | 行く:動詞.非自立可能 こと:名詞.普通名詞.一般 が:助詞.格助詞 できる/できる/出来る:動詞.非自立可能 | ことが出来る (ことができる) | ことが出来る (ことができる) | yes | Hiragana ことができる matches ことが出来る |
## Homophones stay below the grammatical match

A dictionary homophone cannot override the grammatical analysis.

| Word | Reading | Class |
|---|---|---|
| こと | こと | — |
| 殊に | ことに | — |
| 内海 | ないかい | — |
| ない | ない | — |
| 似つく | につく | v5 |
| 賀する | がする | — |
| が | が | — |
| があ | があ | — |
| も | も | — |
| もう | もう | — |
| は | は | — |
| はし | はし | — |
| 手負い | ておい | — |
| て | て | — |

| Text | Analysis | Without analysis | First word | Expression | Why |
|---|---|---|---|---|---|
| 嬉しい［こ］とに、 | 嬉しい:形容詞.一般 こと:名詞.普通名詞.一般 に:助詞.格助詞 、:補助記号.読点 | 殊に (ことに) | こと (こと) | no | The reading of 殊に is ことに. The text uses こと plus に |
| 開け［な］いかい | 開け/開ける:動詞.一般 ない:助動詞 かい:助詞.終助詞 | 内海 (ないかい) | ない (ない) | no | The reading of 内海 is ないかい. The text uses ない plus かい |
| 見る［に］つけ | 見る:動詞.一般 に:助詞.格助詞 つけ/付ける:動詞.一般 | 似つく (につけ) | に (に) | no | The つく in 似つく differs from つけ in 見るにつけ |
| 匂い［が］する | 匂い:名詞.普通名詞 が:助詞.格助詞 する:動詞.非自立可能 | 賀する (がする) | が (が) | no | The particle-led phrase keeps its particle in kana. 賀する starts with kanji |
| 基準［が］あるが、 | 基準:名詞.普通名詞 が:助詞.格助詞 ある/ある/有る:動詞.非自立可能 が:助詞.接続助詞 、:補助記号.読点 | があ (があ) | が (が) | no | The kana word があ ends inside ある, so it does not count as a word that holds the particle |
| 時間［が］あります | 時間:名詞.普通名詞 が:助詞.格助詞 あり/ある/有る:動詞.非自立可能 ます:助動詞 | があ (があ) | が (が) | no | The same split before the polite form of ある |
| 私［も］うれしい | 私:代名詞 も:助詞.係助詞 うれしい/うれしい/嬉しい:形容詞.一般 | もう (もう) | も (も) | no | The adverb もう ends inside うれしい |
| 私［は］しない | 私:代名詞 は:助詞.係助詞 し/する/為る:動詞.非自立可能.*.*.サ行変格.未然形-一般 ない:助動詞 | はし (はし) | は (は) | no | はし ends on a token boundary, but し is a verb, not a particle |
| やっ［て］おいた | やっ/やる:動詞.一般 て:助詞.接続助詞 おい/置く:動詞.非自立可能 た:助動詞 | 手負い (ておい) | て (て) | no | The reading of 手負い is ておい. Here て belongs to やって and おい belongs to おく |

## Inflected expressions

An expression starting with a particle, auxiliary, ない, or a formal noun stays one word in polite or past tense (decision 0022). The verb within it retains its own form.

| Word | Reading | Class |
|---|---|---|
| ことが出来る | ことができる | v1 |
| こと | こと | — |
| しかない | しかない | adj-i |
| しか | しか | — |
| ずには居られない | ずにはいられない | adj-i |
| ず | ず | — |
| ことになっている | ことになっている | v1 |
| ないといけない | ないといけない | adj-i |
| ない | ない | adj-i |
| 無くてはいけません | なくてはいけません | — |

| Text | Analysis | Without analysis | First word | Expression | Why |
|---|---|---|---|---|---|
| 入場する［こ］とができます | 入場:名詞.普通名詞 する/為る:動詞.非自立可能 こと:名詞.普通名詞.一般 が:助詞.格助詞 でき/できる/出来る:動詞.非自立可能 ます:助動詞 | ことが出来る (ことができます) | ことが出来る (ことができます) | yes | Polite form of ことが出来る |
| もう帰る［し］かないです | もう:副詞 帰る:動詞.一般 しか:助詞.副助詞 ない:形容詞.非自立可能 です:助動詞 | しかない (しかないです) | しかない (しかないです) | yes | しかない with です |
| 認め［ず］にはいられなかった | 認め/認める:動詞.一般 ず:助動詞 に:助詞.格助詞 は:助詞.係助詞 いら/居る:動詞.非自立可能 れ/れる:助動詞 なかっ/ない:助動詞 た:助動詞 | ずには居られない (ずにはいられなかった) | ずには居られない (ずにはいられなかった) | yes | Past tense of ずには居られない |
| 日本に住む［こ］とになっています | 日本:名詞.固有名詞 に:助詞.格助詞 住む:動詞.一般 こと:名詞.普通名詞.一般 に:助詞.格助詞 なっ/なる:動詞.非自立可能 て:助詞.接続助詞 い/いる:動詞.非自立可能 ます:助動詞 | ことになっている (ことになっています) | ことになっている (ことになっています) | yes | Polite form of ことになっている |
| 寝［な］いといけなかった | 寝/寝る:動詞.一般 ない:形容詞.非自立可能 と:助詞.接続助詞 いけ/行ける:動詞.非自立可能 なかっ/ない:助動詞 た:助動詞 | ないといけない (ないといけなかった) | ないといけない (ないといけなかった) | yes | Past tense of ないといけない |
| 待た［な］くてはいけません | 待た/待つ:動詞.一般 なく/ない:助動詞 て:助詞.接続助詞 は:助詞.係助詞 いけ/行ける:動詞.非自立可能 ませ/ます:助動詞 ん/ず:助動詞 | 無くてはいけません (なくてはいけません) | 無くてはいけません (なくてはいけません) | yes | The headword spells ない as 無く |

## Negative requests

| Word | Reading | Class |
|---|---|---|
| 食べる | たべる | v1 |
| ない | ない | adj-i |
| 薙ぐ | なぐ | v5 |

| Text | Analysis | Without analysis | First word | Expression | Why |
|---|---|---|---|---|---|
| ［食］べないでください | 食べ/食べる:動詞.一般 ない/ない/無い:助動詞 で:助詞.接続助詞 ください/下さる:動詞.非自立可能 | 食べる (食べないでください) | 食べる (食べないでください) | no | -ないでください is one step from 食べる (decision 0023) |
| 食べ［な］いでください | 食べ/食べる:動詞.一般 ない/ない/無い:助動詞 で:助詞.接続助詞 ください/下さる:動詞.非自立可能 | 食べる (食べないでください) | ない (ない) | no | After 食べ the analyzer sees negative ない. 薙いでください is a false match |

## Te-form with an auxiliary verb

The te-form and auxiliary make one word with a multi-step inflection chain (decision 0019).

| Word | Reading | Class |
|---|---|---|
| 支える | ささえる | v1 |
| 習う | ならう | v5 |
| 来る | くる | vk |
| 行く | いく | v5 |
| 読む | よむ | v5 |
| 怖い | こわい | adj-i |
| 忘れる | わすれる | v1 |
| 開ける | あける | v1 |
| 遠い | とおい | adj-i |
| 高い | たかい | adj-i |

| Text | Analysis | Without analysis | First word | Expression | Why |
|---|---|---|---|---|---|
| ［支］えておいた | 支え/支える:動詞.一般 て:助詞.接続助詞 おい/おく:動詞.非自立可能 た:助動詞 | 支える (支えておいた) | 支える (支えておいた) | no | ておく |
| ［支］えている | 支え/支える:動詞.一般 て:助詞.接続助詞 いる:動詞.非自立可能 | 支える (支えている) | 支える (支えている) | no | ている |
| 前に［習］っている | 前:名詞.普通名詞 に:助詞.格助詞 習っ/習う:動詞.一般 て:助詞.接続助詞 いる:動詞.非自立可能 | 習う (習っている) | 習う (習っている) | no | Keep the progressive auxiliary inside the displayed span |
| ［支］えてしまった | 支え/支える:動詞.一般 て:助詞.接続助詞 しまっ/しまう:動詞.非自立可能 た:助動詞 | 支える (支えてしまった) | 支える (支えてしまった) | no | てしまう |
| ［支］えてみた | 支え/支える:動詞.一般 て:助詞.接続助詞 み/みる:動詞.非自立可能 た:助動詞 | 支える (支えてみた) | 支える (支えてみた) | no | てみる |
| ［来］てほしい | 来/来る:動詞.非自立可能 て:助詞.接続助詞 ほしい/ほしい/欲しい:形容詞.非自立可能 | 来る (来てほしい) | 来る (来てほしい) | no | てほしい with 形容詞.非自立可能 |
| ［行］かないでくれ | 行か/行く:動詞.非自立可能 ない:助動詞 で:助詞.接続助詞 くれ/くれる/呉れる:動詞.非自立可能 | 行く (行かないでくれ) | 行く (行かないでくれ) | no | ないでくれ with 動詞.非自立可能 |
| ［読］みにくかった | 読み/読む:動詞.一般 にくかっ/にくい/難い:接尾辞.形容詞的 た:助動詞 | 読む (読みにくかった) | 読む (読みにくかった) | no | にくい with 接尾辞.形容詞的 |
| ［怖］がっていた | 怖/怖い:形容詞.一般 がっ/がる:接尾辞.動詞的 て:助詞.接続助詞 い/いる/居る:動詞.非自立可能 た:助動詞 | 怖い (怖がっていた) | 怖い (怖がっていた) | no | がる with 接尾辞.動詞的 |
| ［忘］れがち | 忘れ/忘れる:動詞.非自立可能 がち:接尾辞.形状詞的 | 忘れる (忘れがち) | 忘れる (忘れがち) | no | がち with 接尾辞.形状詞的 |
| ［開］けっぱなし | 開け/開ける:動詞.一般 っぱなし/っぱなし/放し:接尾辞.形状詞的 | 開ける (開けっぱなし) | 開ける (開けっぱなし) | no | っぱなし with 接尾辞.形状詞的 |
| ［遠］からず | 遠から/遠し/遠い:形容詞.一般 ず:助動詞 | 遠い (遠からず) | 遠い (遠からず) | no | Classical negative からず |
| ［高］うございます | 高う/高い:形容詞.一般 ござい/ござる/御座る:動詞.非自立可能 ます:助動詞 | 高い (高うございます) | 高い (高うございます) | no | Polite adjective form with ウ音便 |

## Polite negative adjectives

Sudachi splits 高くありません into 高く, あり, ませ, and ん. The card covers the full form.

| Word | Reading | Class |
|---|---|---|
| 高い | たかい | adj-i |
| 食べる | たべる | v1 |

| Text | Analysis | Without analysis | First word | Expression | Why |
|---|---|---|---|---|---|
| ［高］くありません | 高く/高い:形容詞.一般 あり/ある:動詞.非自立可能 ませ/ます:助動詞 ん/ず:助動詞 | 高い (高くありません) | 高い (高くありません) | no | くありません |
| ［高］くありませんでした | 高く/高い:形容詞.一般 あり/ある:動詞.非自立可能 ませ/ます:助動詞 ん/ず:助動詞 でし/です:助動詞 た:助動詞 | 高い (高くありませんでした) | 高い (高くありませんでした) | no | くありませんでした |
| ［食］べたくありません | 食べ/食べる:動詞.一般 たく/たい:助動詞 あり/ある:動詞.非自立可能 ませ/ます:助動詞 ん/ず:助動詞 | 食べる (食べたくありません) | 食べる (食べたくありません) | no | たくありません |

## Expressions that share the first card's span

A dictionary expression takes first place when it covers the same span as the first card and needs fewer deinflection steps. The dictionary entry already encodes part of that card's chain (decision 0028). Without this rule, the Sudachi lemma `出る` places `出る` with `DirectionalToward` ahead of `出て来る`.

| Word | Reading | Class |
|---|---|---|
| 出て来る | でてくる | vk |
| 出る | でる | v1 |
| 来る | くる | vk |

| Text | Analysis | Without analysis | First word | Expression | Why |
|---|---|---|---|---|---|
| ［出］て来ていた | 出/出る:動詞.一般 て:助詞.接続助詞 来/来る:動詞.非自立可能 て:助詞.接続助詞 い/いる:動詞.非自立可能 た:助動詞 | 出て来る (出て来ていた) | 出て来る (出て来ていた) | yes | The dictionary entry covers the same span as the inflected form of 出る |
| 出て［来］ていた | 出/出る:動詞.一般 て:助詞.接続助詞 来/来る:動詞.非自立可能 て:助詞.接続助詞 い/いる:動詞.非自立可能 た:助動詞 | 出て来る (出て来ていた) | 来る (来ていた) | no | Tapping the second word of the expression shows that word |

## Expressions that begin with a predicate and have no second predicate

A tap at the start of an exact dictionary expression can promote it when the first token is a verb or adjective. The expression must have at least three tokens including a verb (`言うなれば`, `あるがまま`), form a noun phrase (`見る目`, `いい気味`, `早い話が`, `青い鳥`), or start a sentence or clause with a grammatical tail (`すると、ドアが開いた`, excluding `勉強すると`).

| Word | Reading | Class |
|---|---|---|
| すると | すると | — |
| する | する | vs |
| と | と | — |
| 言うなれば | いうなれば | — |
| 言う | いう | v5 |
| 在るがまま | あるがまま | — |
| ある | ある | v5 |
| 見る目 | みるめ | — |
| 目 | め | — |
| いい気味 | いいきみ | — |
| いい | いい | adj-i |
| 早い話が | はやいはなしが | — |
| 早い | はやい | adj-i |
| 青い鳥 | あおいとり | — |
| 青い | あおい | adj-i |
| 少なくとも | すくなくとも | — |
| 少ない | すくない | adj-i |
| 一つ | ひとつ | — |
| ひと | ひと | — |
| これ等 | これら | — |
| これ | これ | — |
| 因みに | ちなみに | — |
| ちなみ | ちなみ | — |
| 又は | または | — |
| また | また | — |
| お勧め | おすすめ | — |
| お | お | — |
| 見やすい | みやすい | adj-i |
| し易い | しやすい | adj-i |
| 第二 | だいに | — |
| 第二次世界大戦 | だいにじせかいたいせん | — |
| 第 | だい | — |

| Text | Analysis | Without analysis | First word | Expression | Why |
|---|---|---|---|---|---|
| ［す］ると、ドアが開いた | する/する/為る:動詞.非自立可能 と:助詞.接続助詞 、:補助記号.読点 ドア:名詞.普通名詞 が:助詞.格助詞 開い/開く:動詞.一般 た:助動詞 | すると (すると) | すると (すると) | yes | Conjunction すると at the start of the text |
| ［す］ると現れ出た文字 | する/する/為る:動詞.非自立可能 と:助詞.格助詞 現れ出/現れ出る:動詞.一般 た:助動詞 文字:名詞.普通名詞 | すると (すると) | すると (すると) | yes | Conjunction すると without a comma (Sudachi tags と as 格助詞) |
| 押した。［す］ると、開いた | 押し/押す:動詞.一般 た:助動詞 。:補助記号.句点 する/する/為る:動詞.非自立可能 と:助詞.接続助詞 、:補助記号.読点 開い/開く:動詞.一般 た:助動詞 | すると (すると) | すると (すると) | yes | Conjunction すると after punctuation |
| 「行く。」［す］ると、開いた | 「:補助記号.括弧開 行く:動詞.一般 。:補助記号.句点 」:補助記号.括弧閉 する/する/為る:動詞.非自立可能 と:助詞.接続助詞 、:補助記号.読点 開い/開く:動詞.一般 た:助動詞 | すると (すると) | すると (すると) | yes | A closing quote after a full stop allows a new sentence |
| 「結婚」［す］ると聞いた | 「:補助記号.括弧開 結婚:名詞.普通名詞 」:補助記号.括弧閉 する/する/為る:動詞.非自立可能 と:助詞.接続助詞 聞い/聞く:動詞.一般 た:助動詞 | すると (すると) | する (する) | no | A closing quote after a word does not start a clause. This is the verb する |
| 勉強［す］ると眠くなる | 勉強:名詞.普通名詞 する/する/為る:動詞.非自立可能 と:助詞.接続助詞 眠く/眠い:形容詞.一般 なる:動詞.非自立可能 | すると (すると) | する (する) | no | After a noun, this is する followed by the particle と |
| ［言］うなれば家族だ | 言う:動詞.一般 なれ/だ:助動詞 ば:助詞.接続助詞 家族:名詞.普通名詞 だ:助動詞 | 言うなれば (言うなれば) | 言うなれば (言うなれば) | yes | Three-token expression starting with a verb |
| ［あ］るがままに生きる | ある/ある/有る:動詞.非自立可能 が:助詞.格助詞 まま:名詞.普通名詞 に:助詞.格助詞 生きる:動詞.一般 | 在るがまま (あるがまま) | 在るがまま (あるがまま) | yes | Kana spelling of a three-token kanji headword |
| 彼には［見］る目がある | 彼:代名詞 に:助詞.格助詞 は:助詞.係助詞 見る:動詞.一般 目:名詞.普通名詞 が:助詞.格助詞 ある/ある/有る:動詞.非自立可能 | 見る目 (見る目) | 見る目 (見る目) | yes | Two-token verb–noun expression |
| ［見］やすい本 | 見/見る:動詞.一般 やすい:接尾辞.形容詞的 本:名詞.普通名詞 | 見やすい (見やすい) | 見やすい (見やすい) | yes | Verb with the suffix やすい |
| ［見］やすかった本 | 見/見る:動詞.一般 やすかっ/やすい/易い:接尾辞.形容詞的 た:助動詞 本:名詞.普通名詞 | 見やすい (見やすかった) | 見やすい (見やすかった) | yes | Inflected verb with the adjectival suffix やすい |
| 理解［し］やすい本 | 理解:名詞.普通名詞 し/する:動詞.非自立可能 やすい:接尾辞.形容詞的 本:名詞.普通名詞 | する (しやすい) | し易い (しやすい) | yes | Kana verb and suffix for the headword し易い |
| ［い］い気味だ | いい:形容詞.非自立可能 気味:名詞.普通名詞 だ:助動詞 | いい気味 (いい気味) | いい気味 (いい気味) | yes | Fixed adjective–noun expression |
| ［早］い話が失敗だ | 早い:形容詞.一般 話:名詞.普通名詞 が:助詞.格助詞 失敗:名詞.普通名詞 だ:助動詞 | 早い話が (早い話が) | 早い話が (早い話が) | yes | Adjective, noun, and particle expression |
| ［青］い鳥を探す | 青い:形容詞.一般 鳥:名詞.普通名詞 を:助詞.格助詞 探す:動詞.一般 | 青い鳥 (青い鳥) | 青い鳥 (青い鳥) | yes | Compound name formed from an adjective and a noun |
| ［少］なくとも95人が死亡 | 少なく/少ない:形容詞.一般 とも:助詞.接続助詞 95:名詞.数詞 人:接尾辞.名詞的 が:助詞.格助詞 死亡:名詞.普通名詞 | 少なくとも (少なくとも) | 少なくとも (少なくとも) | yes | Fixed adverb formed from an adjective and particle |
| 検討対象の［ひ］とつに挙がる | 検討:名詞.普通名詞 対象:名詞.普通名詞 の:助詞.格助詞 ひと/一:名詞.数詞 つ:接尾辞.名詞的 に:助詞.格助詞 挙がる:動詞.一般 | 一つ (ひとつ) | 一つ (ひとつ) | yes | Numeral and kana suffix for the headword 一つ |
| 、［こ］れらが要因になる | 、:補助記号.読点 これ:代名詞 ら:接尾辞.名詞的 が:助詞.格助詞 要因:名詞.普通名詞 に:助詞.格助詞 なる:動詞.非自立可能 | これ等 (これら) | これ等 (これら) | yes | Pronoun with a kana suffix for the headword これ等 |
| ［ち］なみに、ここは混む | ちなみ/因み:名詞.普通名詞 に:助詞.格助詞 、:補助記号.読点 ここ:代名詞 は:助詞.係助詞 混む:動詞.一般 | 因みに (ちなみに) | 因みに (ちなみに) | yes | Clause-initial conjunction in kana for the headword 因みに |
| A［ま］たはBを選ぶ | A:名詞.普通名詞 また:接続詞 は:助詞.係助詞 B:名詞.普通名詞 を:助詞.格助詞 選ぶ:動詞.一般 | 又は (または) | 又は (または) | yes | Conjunction and particle in kana for the headword 又は |
| ［お］すすめは炒飯だ | お:接頭辞 すすめ/進める:動詞.一般 は:助詞.係助詞 炒飯:名詞.普通名詞 だ:助動詞 | お勧め (おすすめ) | お勧め (おすすめ) | yes | Prefixed word in kana for the headword お勧め |
| ［第］二の事件 | 第:接頭辞 二/二/2:名詞.数詞? の:助詞.格助詞 事件:名詞.普通名詞 | 第二 (第二) | 第二 (第二) | yes | A numeral marked OOV by the Sudachi number plugin does not block the expression |
| ［第］二次世界大戦が始まる | 第:接頭辞 二/二/2:名詞.数詞? 次:接尾辞.名詞的 世界:名詞.普通名詞 大戦:名詞.普通名詞 が:助詞.格助詞 始まる:動詞.一般 | 第二次世界大戦 (第二次世界大戦) | 第二次世界大戦 (第二次世界大戦) | yes | Compound name with an OOV numeral |

## Particle pairs treated as one word by UniDic

The core defaults disable `particle_pairs`. The contextual profile enables it. Tapping the first token of a listed two-character expression (`ので`, `のだ`, `んだ`, `んで`, `だが`, `かも`) selects the expression, as it does for longer expressions. Other pairs such as `には` and `では` keep their original rank and can still win as longer matches without frequencies. Sudachi splits `ので` into `の` (準体助詞) and `で` (助動詞 だ), so `の` comes first with the policy off.

| Word | Reading | Class |
|---|---|---|
| の | の | — |
| 野 | の | — |
| ので | ので | — |
| なので | なので | — |
| なの | なの | — |
| たの | たの | — |
| のだ | のだ | — |
| だ | だ | — |
| だが | だが | — |
| が | が | — |
| で | で | — |
| では | では | — |
| は | は | — |
| か | か | — |
| かも | かも | — |
| も | も | — |
| ん | ん | — |
| んだ | んだ | — |
| んで | んで | — |
| なんだ | なんだ | — |
| なんで | なんで | — |

| Text | Analysis | Words | Words with policy 0043 | Why |
|---|---|---|---|---|
| 小さいお店な［の］で、 | 小さい:形容詞.一般.*.*.形容詞.連体形-一般 お店:名詞.普通名詞 な/だ:助動詞.*.*.*.助動詞-ダ.連体形-一般 の:助詞.準体助詞 で/だ:助動詞.*.*.*.助動詞-ダ.連用形-一般 、:補助記号 | の (の), 野 (の), ので (ので), なので (なので), なの (なの) | ので (ので), の (の), 野 (の), なので (なので), なの (なの) | Listed pair. の and で cover the full expression |
| 行った［の］で、 | 行っ/行く:動詞.非自立可能.*.*.五段-カ行.連体形-一般.*.*.五段-カ行.連用形-促音便 た:助動詞.*.*.*.助動詞-タ.連体形-一般 の:助詞.準体助詞 で/だ:助動詞.*.*.*.助動詞-ダ.連用形-一般 、:補助記号 | の (の), 野 (の), ので (ので), たの (たの) | ので (ので), の (の), 野 (の), たの (たの) | The same pair after a verb |
| 行く［の］だが、 | 行く:動詞.非自立可能.*.*.五段-カ行.連体形-一般 の:助詞.準体助詞 だ:助動詞.*.*.*.助動詞-ダ.終止形-一般 が:助詞.接続助詞 、:補助記号 | のだ (のだ), の (の), 野 (の) | のだ (のだ), の (の), 野 (の) | のだ ranks first even with the policy off. The analyzer places だ after の and the tail guard already promotes the expression |
| 行った［の］でした | 行っ/行く:動詞.非自立可能.*.*.五段-カ行.連体形-一般.*.*.五段-カ行.連用形-促音便 た:助動詞.*.*.*.助動詞-タ.連体形-一般 の:助詞.準体助詞 でし/です:助動詞.*.*.*.助動詞-デス.連用形-一般 た:助動詞.*.*.*.助動詞-タ.終止形-一般 | の (の), 野 (の), たの (たの), ので (ので) | の (の), 野 (の), たの (たの), ので (ので) | The token でし extends beyond ので. The tokens do not align with the expression, so the order stays the same |
| 雨［で］は、 | 雨:名詞.普通名詞 で:助詞.格助詞 は:助詞.係助詞 、:補助記号 | では (では), で (で) | では (では), で (で) | では is outside the list and stays first as the longer match |
| 雨［か］も。 | 雨:名詞.普通名詞 か:助詞.副助詞 も:助詞.係助詞 。:補助記号 | かも (かも), か (か) | かも (かも), か (か) | かも is listed and already ranks first without the policy |
| 雨な［ん］だ。 | 雨:名詞.普通名詞 な/だ:助動詞.*.*.*.助動詞-ダ.連体形-一般 ん/ん/の:助詞.準体助詞 だ:助動詞.*.*.*.助動詞-ダ.終止形-一般 。:補助記号 | ん (ん), んだ (んだ), なんだ (なんだ) | んだ (んだ), ん (ん), なんだ (なんだ) | Colloquial のだ. Without the policy, the matching lemma puts ん above んだ |
| 雨な［ん］で、 | 雨:名詞.普通名詞 な/だ:助動詞.*.*.*.助動詞-ダ.連体形-一般 ん/ん/の:助詞.準体助詞 で/だ:助動詞.*.*.*.助動詞-ダ.連用形-一般 、:補助記号 | ん (ん), んで (んで), なんで (なんで) | んで (んで), ん (ん), なんで (なんで) | Colloquial ので |
| 行か［ん］でいい | 行か/行く:動詞.非自立可能.*.*.五段-カ行.未然形-一般 ん/ん/ず:助動詞.*.*.*.助動詞-ヌ.終止形-撥音便 で:助詞.接続助詞 いい/いい/良い:形容詞.非自立可能 | ん (ん), んで (んで), 行く (行かん) | ん (ん), んで (んで), 行く (行かん) | The policy does not join negative ん (助動詞) into the conjunction んで |

## Particle pairs split by UniDic

Pairs outside the decision 0043 list keep their baseline order. With frequencies disabled here, the longer pair wins. In Kolobok with Jiten frequencies, かな and よね fall behind homonyms and single particles, ranking 12th and 8th after か and よ. The table records this behavior. The core defaults disable `split_pairs`, and no profile enables it. When enabled, tapping the first particle puts that particle first and the pair second, ahead of homonyms. The rule leaves listed pairs and phrase-initial pairs alone. Analyses are from SudachiDict small. In ［で］は、始めましょう, Sudachi also splits では into で and は even though the word is a conjunction meaning “well then.”

| Word | Reading | Class |
|---|---|---|
| か | か | — |
| 課 | か | — |
| な | な | — |
| かな | かな | — |
| よ | よ | — |
| ね | ね | — |
| よね | よね | — |
| かね | かね | — |
| よな | よな | — |
| は | は | — |
| には | には | — |
| で | で | — |
| では | では | — |
| かしら | かしら | — |
| の | の | — |
| ので | ので | — |

| Text | Analysis | Words | Words with 0043 and split_pairs | Why |
|---|---|---|---|---|
| これでいい［か］な？ | これ/これ/此れ:代名詞 で:助詞.格助詞 いい/いい/良い:形容詞.非自立可能 か:助詞.終助詞 な:助詞.終助詞 ？/?:補助記号.句点 | かな (かな), か (か), 課 (か) | か (か), かな (かな), 課 (か) | か + な, both tagged 終助詞 |
| 行くの［か］な？ | 行く:動詞.非自立可能 の:助詞.準体助詞 か:助詞.終助詞 な:助詞.終助詞 ？/?:補助記号.句点 | かな (かな), か (か), 課 (か) | か (か), かな (かな), 課 (か) | かな after の |
| 行くのか［な］？ | 行く:動詞.非自立可能 の:助詞.準体助詞 か:助詞.終助詞 な:助詞.終助詞 ？/?:補助記号.句点 | な (な), かな (かな) | な (な), かな (かな) | Tap the second token of the pair |
| これでいい［よ］ね？ | これ/これ/此れ:代名詞 で:助詞.格助詞 いい/いい/良い:形容詞.非自立可能 よ:助詞.終助詞 ね:助詞.終助詞 ？/?:補助記号.句点 | よね (よね), よ (よ) | よ (よ), よね (よね) | よ + ね, both tagged 終助詞 |
| そう［か］ね。 | そう:副詞 か:助詞.副助詞 ね:助詞.終助詞 。:補助記号.句点 | かね (かね), か (か), 課 (か) | か (か), かね (かね), 課 (か) | Sudachi tags か as 副助詞 |
| そうだ［よ］な。 | そう:副詞 だ:助動詞 よ:助詞.終助詞 な:助詞.終助詞 。:補助記号.句点 | よな (よな), よ (よ) | よ (よ), よな (よな) | よ + な, both tagged 終助詞 |
| 彼［に］は聞いた | 彼:代名詞 に:助詞.格助詞 は:助詞.係助詞 聞い/聞く:動詞.一般 た:助動詞 | には (には), に (に) | に (に), には (には) | Case particle に plus topic particle は |
| 雨［で］は行けない | 雨:名詞.普通名詞.一般 で:助詞.格助詞 は:助詞.係助詞 行け/行ける/行く:動詞.非自立可能 ない:助動詞 | では (では), で (で) | で (で), では (では) | Case particle で plus topic particle は |
| ［で］は、始めましょう | で:助詞.格助詞 は:助詞.係助詞 、:補助記号.読点 始め/始める:動詞.非自立可能 ましょう/ます:助動詞 | では (では), で (で) | では (では), で (で) | Conjunction では at the start of a turn. The analysis matches its analysis in the middle |
| そう［か］しら | そう:副詞 かしら:助詞.終助詞 | かしら (かしら), か (か), 課 (か) | かしら (かしら), か (か), 課 (か) | かしら is one token |
| 小さいお店な［の］で、 | 小さい:形容詞.一般.*.*.形容詞.連体形-一般 お店:名詞.普通名詞 な/だ:助動詞.*.*.*.助動詞-ダ.連体形-一般 の:助詞.準体助詞 で/だ:助動詞.*.*.*.助動詞-ダ.連用形-一般 、:補助記号 | ので (ので), の (の) | ので (ので), の (の) | The pair from the decision 0043 list stays first |

## Polite prefixes お/ご/御 and keigo constructions

The productive prefixes `お`, `ご`, and `御` before kanji expand through `PolitePrefix` (`ご家族` → `家族`, `お忙しい` → `忙しい`, `お薬` → `薬`, `御理解` → `理解`). Dictionary entries with the prefix (`お茶`, `お名前`, `ご連絡`) stay ahead, as does the root when tapped directly (`ご［家］族`). Verbal keigo constructions (`お〜になる`, `お〜ください`, `お〜する`, `お〜いたす`, `お〜いただく`, and `ご〜ください` with `vs`) are analyzed in full on taps at the prefix or verb stem.

| Word | Reading | Class |
|---|---|---|
| お | お | — |
| 五 | ご | — |
| 御 | ご | — |
| お茶 | おちゃ | — |
| 茶 | ちゃ | — |
| お名前 | おなまえ | — |
| 名前 | なまえ | — |
| ご連絡 | ごれんらく | — |
| 連絡 | れんらく | — |
| 家族 | かぞく | — |
| 薬 | くすり | — |
| 忙しい | いそがしい | adj-i |
| 優しい | やさしい | adj-i |
| 理解 | りかい | — |
| 確認 | かくにん | vs |
| 社長 | しゃちょう | — |
| 帰る | かえる | v5 |
| 読む | よむ | v5 |
| 読み | よみ | — |
| 掛ける | かける | v1 |
| 持つ | もつ | v5 |
| 待つ | まつ | v5 |
| 預かる | あずかる | v5 |
| 送る | おくる | v5 |
| 飲む | のむ | v5 |
| 書く | かく | v5 |
| 荷物 | にもつ | — |
| 資料 | しりょう | — |
| ところ | ところ | — |
| もう | もう | — |
| こちら | こちら | — |
| パンフレット | パンフレット | — |
| は | は | — |
| を | を | — |
| に | に | — |
| です | です | — |
| ね | ね | — |
| か | か | — |

| Text | Analysis | Without analysis | First word | Expression | Why |
|---|---|---|---|---|---|
| ［ご］家族です | ご/ご/御:接頭辞 家族:名詞.普通名詞 です:助動詞 | 家族 (ご家族) | 家族 (ご家族) | no | The prefix ご before kanji gives 家族 ahead of the numeral 五 |
| ご［家］族です | ご/ご/御:接頭辞 家族:名詞.普通名詞 です:助動詞 | 家族 (家族) | 家族 (家族) | no | A tap on the noun root excludes the prefix |
| ［お］薬を飲む | お/お/御:接頭辞 薬:名詞.普通名詞 を:助詞.格助詞 飲む:動詞.一般 | 薬 (お薬) | 薬 (お薬) | no | Productive お before kanji matches 薬 |
| お［薬］を飲む | お/お/御:接頭辞 薬:名詞.普通名詞 を:助詞.格助詞 飲む:動詞.一般 | 薬 (薬) | 薬 (薬) | no | A tap on 薬 stays on that token |
| ［お］忙しいところ | お/お/御:接頭辞 忙しい:形容詞.一般 ところ:名詞.普通名詞 | 忙しい (お忙しい) | 忙しい (お忙しい) | no | Polite i-adjective with お |
| お［忙］しいところ | お/お/御:接頭辞 忙しい:形容詞.一般 ところ:名詞.普通名詞 | 忙しい (忙しい) | 忙しい (忙しい) | no | A tap on the adjective root stays on 忙しい |
| ［お］優しいですね | お/お/御:接頭辞 優しい:形容詞.一般 です:助動詞 ね:助詞.終助詞 | 優しい (お優しいです) | 優しい (お優しいです) | no | PolitePrefix + AdjectivePolite over です |
| ［御］理解ください | 御/御/御:接頭辞 理解:名詞.普通名詞 ください/くださる:動詞.非自立可能 | 理解 (御理解) | 理解 (御理解) | no | A noun without a vs tag, as in Kolobok, still gives 御理解 → 理解 |
| ［ご］確認ください | ご/ご/御:接頭辞 確認:名詞.普通名詞.サ変可能 ください/くださる:動詞.非自立可能 | 確認 (ご確認ください) | 確認 (ご確認ください) | no | A suru noun tagged vs supports analysis of the full construction |
| ご［確］認ください | ご/ご/御:接頭辞 確認:名詞.普通名詞.サ変可能 ください/くださる:動詞.非自立可能 | 確認 (ご確認ください) | 確認 (ご確認ください) | no | Tapping the root of the suru noun in keigo also selects the whole construction |
| ［お］茶を飲む | お/お/御:接頭辞 茶:名詞.普通名詞 を:助詞.格助詞 飲む:動詞.一般 | お茶 (お茶) | お茶 (お茶) | yes | The dictionary entry with the prefix stays ahead of PolitePrefix |
| ［お］名前を書く | お/お/御:接頭辞 名前:名詞.普通名詞 を:助詞.格助詞 書く:動詞.一般 | お名前 (お名前) | お名前 (お名前) | yes | The dictionary entry お名前 retains priority after prefix stripping |
| ［ご］連絡いたします | ご/ご/御:接頭辞 連絡:名詞.普通名詞.サ変可能 いたし/いたす:動詞.非自立可能 ます:助動詞 | ご連絡 (ご連絡) | ご連絡 (ご連絡) | yes | The dictionary entry ご連絡 retains priority when 連絡 lacks a vs tag |
| 社長はもう［お］帰りになりました | 社長:名詞.普通名詞 は:助詞.係助詞 もう:副詞 お/お/御:接頭辞 帰り/帰る:動詞.一般 に:助詞.格助詞 なり/なる:動詞.非自立可能 まし/ます:助動詞 た:助動詞 | 帰る (お帰りになりました) | 帰る (お帰りになりました) | no | 尊敬語 お〜になる when tapping お |
| 社長はもうお［帰］りになりました | 社長:名詞.普通名詞 は:助詞.係助詞 もう:副詞 お/お/御:接頭辞 帰り/帰る:動詞.一般 に:助詞.格助詞 なり/なる:動詞.非自立可能 まし/ます:助動詞 た:助動詞 | 帰る (お帰りになりました) | 帰る (お帰りになりました) | no | 尊敬語 お〜になる when tapping the verb stem |
| ［お］読みになりました | お/お/御:接頭辞 読み:名詞.普通名詞 に:助詞.格助詞 なり/なる:動詞.非自立可能 まし/ます:助動詞 た:助動詞 | 読む (お読みになりました) | 読む (お読みになりました) | no | Tapping お gives 読む even when the analyzer tags 読み as 名詞 |
| お［読］みになりました | お/お/御:接頭辞 読み:名詞.普通名詞 に:助詞.格助詞 なり/なる:動詞.非自立可能 まし/ます:助動詞 た:助動詞 | 読む (お読みになりました) | 読む (お読みになりました) | no | A tap on 読 corrects the analyzer's 名詞 reading of 読み and returns 読む |
| こちらに［お］掛けください | こちら:代名詞 に:助詞.格助詞 お/お/御:接頭辞 掛け/掛ける:動詞.一般 ください/くださる:動詞.非自立可能 | 掛ける (お掛けください) | 掛ける (お掛けください) | no | Ichidan verb in 尊敬語 お〜ください |
| こちらにお［掛］けください | こちら:代名詞 に:助詞.格助詞 お/お/御:接頭辞 掛け/掛ける:動詞.一般 ください/くださる:動詞.非自立可能 | 掛ける (お掛けください) | 掛ける (お掛けください) | no | Ichidan verb in お〜ください when tapping the stem |
| 資料を［お］持ちします | 資料:名詞.普通名詞 を:助詞.格助詞 お/お/御:接頭辞 持ち/持つ:動詞.一般 し/する:動詞.非自立可能 ます:助動詞 | 持つ (お持ちします) | 持つ (お持ちします) | no | 謙譲語 お〜する |
| 荷物をお［預］かりいたします | 荷物:名詞.普通名詞 を:助詞.格助詞 お/お/御:接頭辞 預かり/預かる:動詞.一般 いたし/いたす:動詞.非自立可能 ます:助動詞 | 預かる (お預かりいたします) | 預かる (お預かりいたします) | no | 謙譲語 お〜いたす when tapping the stem |
| パンフレットを［お］送りいただきました | パンフレット:名詞.普通名詞 を:助詞.格助詞 お/お/御:接頭辞 送り/送る:動詞.一般 いただき/いただく:動詞.非自立可能 まし/ます:助動詞 た:助動詞 | 送る (お送りいただきました) | 送る (お送りいただきました) | no | 謙譲語 お〜いただく |
| ［お］待ちしています | お/お/御:接頭辞 待ち/待つ:動詞.一般 し/する:動詞.非自立可能 て:助詞.接続助詞 い/いる:動詞.非自立可能 ます:助動詞 | 待つ (お待ちしています) | 待つ (お待ちしています) | no | 謙譲語 お〜する with ている |
| ［お］待たせいたしました | お/お/御:接頭辞 待た/待つ:動詞.一般 せ/せる:助動詞 いたし/いたす:動詞.非自立可能 まし/ます:助動詞 た:助動詞 | 待つ (お待たせいたしました) | 待つ (お待たせいたしました) | no | 謙譲語 お〜いたす with the causative |
| ［お］読みいただけますか | お/お/御:接頭辞 読み/読む:動詞.一般 いただけ/いただける:動詞.非自立可能 ます:助動詞 か:助詞.終助詞 | 読む (お読みいただけます) | 読む (お読みいただけます) | no | 謙譲語 お〜いただく in the potential |

## Nakaguro, exclamatory っ, and colloquial chains

| Word | Reading | Class |
|---|---|---|
| アイアン・ドーム | アイアン・ドーム | — |
| アイアンドーム | アイアンドーム | — |
| アイアン | アイアン | — |
| ドーム | ドーム | — |
| すごい | すごい | adj-i |
| 守護 | すご | — |
| 打つ | うつ | v5 |
| 這う | はう | v5 |
| 分かる | わかる | v5 |
| 待つ | まつ | v5 |
| 食べる | たべる | v1 |
| 笑う | わらう | v5 |
| 表立つ | おもてだつ | v5 |
| 表立って | おもてだって | v5 |
| 食べられる | たべられる | v1 |
| 忘れる | わすれる | v1 |
| 忘れられない | わすれられない | v1 |
| 先生 | せんせい | — |
| あいつ | あいつ | — |
| 現在 | げんざい | — |
| 反対 | はんたい | — |
| 感覚 | かんかく | — |
| が | が | — |
| は | は | — |
| よ | よ | — |

| Text | Analysis | Without analysis | First word | Expression | Why |
|---|---|---|---|---|---|
| ［ア］イアン・ドームが迎撃 | アイアン:名詞.普通名詞 ・:補助記号.一般 ドーム:名詞.普通名詞 が:助詞.格助詞 迎撃:名詞.普通名詞 | アイアン・ドーム (アイアン・ドーム) | アイアン・ドーム (アイアン・ドーム) | yes | Tapping the first token of a dotted compound ranks the dotted entry above the joined spelling |
| アイアン［・］ドームが迎撃 | アイアン:名詞.普通名詞 ・:補助記号.一般 ドーム:名詞.普通名詞 が:助詞.格助詞 迎撃:名詞.普通名詞 | アイアン・ドーム (アイアン・ドーム) | アイアン・ドーム (アイアン・ドーム) | no | Tapping ・ itself also selects アイアン・ドーム |
| ［す］ごっ！ | すご/すごい:形容詞.一般 っ:補助記号.一般 ！:補助記号.一般 | すごい (すごっ) | すごい (すごっ) | no | Exclamatory すごっ includes final っ and avoids the false match 守護 [すご] |
| 手段は［う］っている | 手段:名詞.普通名詞 は:助詞.係助詞 うっ/うつ:動詞.一般 て:助詞.接続助詞 いる:動詞.非自立可能 | 打つ (うっている) | 打つ (うっている) | no | Medial っ before て in はうっている does not trigger final っ stripping for 這う |
| ［分］かんなかったよ | 分かん/分かる:動詞.一般 なかっ/ない:助動詞 た:助動詞 よ:助詞.終助詞 | 分かる (分かんなかった) | 分かる (分かんなかった) | no | NContraction inside a past-tense form |
| 先生が［待］っていらっしゃいます | 先生:名詞.普通名詞 が:助詞.格助詞 待っ/待つ:動詞.一般 て:助詞.接続助詞 いらっしゃい/いらっしゃる:動詞.一般 ます:助動詞 | 待つ (待っていらっしゃいます) | 待つ (待っていらっしゃいます) | no | The full polite progressive 〜ていらっしゃる |
| 先生が［食］べてらっしゃいます | 先生:名詞.普通名詞 が:助詞.格助詞 食べ/食べる:動詞.一般 て:助詞.接続助詞 らっしゃい/らっしゃる:動詞.一般 ます:助動詞 | 食べる (食べてらっしゃいます) | 食べる (食べてらっしゃいます) | no | The full colloquial polite progressive 〜てらっしゃる |
| あいつ［笑］ってやがる | あいつ:代名詞 笑っ/笑う:動詞.一般 て:助詞.接続助詞 やがる:動詞.一般 | 笑う (笑ってやがる) | 笑う (笑ってやがる) | no | The full disparaging 〜てやがる |
| 現在、［表］立って反対 | 現在:名詞.普通名詞 、:補助記号.読点 表立っ/表立つ:動詞.一般 て:助詞.接続助詞 反対:名詞.普通名詞 | 表立って (表立って) | 表立つ (表立って) | no | The dictionary te-form of one verb leaves the lemma 表立つ first on the same span |
| ［食］べられる | 食べ/食べる:動詞.一般 られる:助動詞 | 食べられる (食べられる) | 食べる (食べられる) | no | The dictionary potential 食べられる leaves 食べる first |
| 感覚は［忘］れられない | 感覚:名詞.普通名詞 は:助詞.係助詞 忘れ/忘れる:動詞.一般 られ/られる:助動詞 ない:助動詞 | 忘れられない (忘れられない) | 忘れる (忘れられない) | no | The three-token inflected entry 忘れられない leaves the lemma 忘れる first |

## Kana expressions with kanji headwords

The core defaults disable `kana_expressions`. Sudachi splits kana expressions into short tokens, such as なん, で, も, and ない for なんでもない. With the policy off, the first token's card leads. With it on, a tap on the first token selects the expression when the tokens spell the headword in order with their surface or normalized forms. Kana particles ほど, まで, くらい, ぐらい, and だけ can stand for the headword kanji 程, 迄, 位, and 丈. When Sudachi leaves a noun, verb, adjective, or the stem よう in kana even after normalization, it can spell the headword kanji. Its trailing kana can fall within the same token or the next one, as in かえる for 返る and いま for 今 in 今までにない. An exact token spelling of the same span ranks higher. A noun with one case marker, a 副詞可能 noun with a case marker after a modifier, and a formal noun (もの, こと, ところ) with a case marker before the predicate stay separate. A kana noun followed by に or で, optionally followed by も, can still spell an adverb (しだいに → 次第に, いまにも → 今にも). This requires a non-formal noun (excluding ため + に) that does not follow a suffix (ここらへんに) or, for 副詞可能 nouns, a modifier (箱のなかに, 見たとたんに).

| Word | Reading | Class |
|---|---|---|
| 何でもない | なんでもない | — |
| 何で | なんで | — |
| なんで | なんで | — |
| 何 | なん | — |
| 何時も | いつも | — |
| いつ | いつ | — |
| 其のまま | そのまま | — |
| 其の儘 | そのまま | — |
| その | その | — |
| まま | まま | — |
| 所が | ところが | — |
| ところ | ところ | — |
| 時には | ときには | — |
| とき | とき | — |
| 物がある | ものがある | v5 |
| もの | もの | — |
| 大丈夫 | だいじょうぶ | — |
| どの位 | どのくらい | — |
| どの | どの | — |
| 其れ丈 | それだけ | — |
| 其れだけ | それだけ | — |
| それ | それ | — |
| 不利 | ふり | — |
| 振り | ふり | — |
| 振りをする | ふりをする | — |
| 我 | われ | — |
| 我に返る | われにかえる | — |
| 馬鹿 | ばか | — |
| 馬鹿に | ばかに | — |
| 事なく | ことなく | — |
| こと無く | ことなく | — |
| こと | こと | — |
| 次第 | しだい | — |
| 次第に | しだいに | — |
| お陰 | おかげ | — |
| お陰で | おかげで | — |
| 中 | なか | — |
| 中に | なかに | — |
| 途端 | とたん | — |
| 途端に | とたんに | — |
| 辺 | へん | — |
| 変に | へんに | — |
| この | この | — |
| この様に | このように | — |
| 実際 | じっさい | — |
| 実際の所 | じっさいのところ | — |
| 間 | あいだ | — |
| 間にある | あいだにある | — |
| 今 | いま | — |
| 今までにない | いままでにない | — |

| Text | Analysis | Words | Words with kana_expressions | Why |
|---|---|---|---|---|
| 大丈夫、［な］んでもないよ | 大丈夫:形状詞.一般 、:補助記号.読点 なん/なん/何:代名詞 で:助詞.格助詞 も:助詞.係助詞 ない/ない/無い:形容詞.非自立可能.*.*.形容詞.終止形-一般 よ:助詞.終助詞 | なんで (なんで), 何で (なんで), 何 (なん), 何でもない (なんでもない) | 何でもない (なんでもない), 何 (なん), なんで (なんで), 何で (なんで) | The tokens なん→何, で, も, and ない spell 何でもない |
| ［い］つも遅れる | いつ:代名詞 も:助詞.係助詞 遅れる:動詞.非自立可能.*.*.下一段-ラ行.終止形-一般 | いつ (いつ), 何時も (いつも) | 何時も (いつも), いつ (いつ) | SudachiDict small leaves いつ in kana. The headword 何時 represents the pronoun |
| ［そ］のまま帰った | その/その/其の:連体詞 まま/まま/侭:名詞.普通名詞.副詞可能 帰っ/帰る:動詞.一般.*.*.五段-ラ行.連用形-促音便 た:助動詞.*.*.*.助動詞-タ.終止形-一般 | その (その), 其のまま (そのまま), 其の儘 (そのまま) | 其のまま (そのまま), 其の儘 (そのまま), その (その) | その→其の + まま spell 其のまま. Sudachi normalizes まま to 侭, so it does not spell 其の儘 |
| 静かな［と］ころが好き | 静か:形状詞.一般 な/だ:助動詞.*.*.*.助動詞-ダ.連体形-一般 ところ/ところ/所:名詞.普通名詞.副詞可能 が:助詞.格助詞 好き:形状詞.一般 | ところ (ところ), 所が (ところが) | ところ (ところ), 所が (ところが) | A noun followed by one case particle stays separate: ところ + が |
| 帰った［と］きには | 帰っ/帰る:動詞.一般.*.*.五段-ラ行.連用形-促音便 た:助動詞.*.*.*.助動詞-タ.連体形-一般 とき/とき/時:名詞.普通名詞.副詞可能 に:助詞.格助詞 は:助詞.係助詞 | とき (とき), 時には (ときには) | とき (とき), 時には (ときには) | とき after a modifier means “when”. 時には means “sometimes” |
| 欲しい［も］のがあれば | 欲しい:形容詞.非自立可能.*.*.形容詞.連体形-一般 もの/もの/物:名詞.普通名詞.サ変可能 が:助詞.格助詞 あれ/ある/有る:動詞.非自立可能.*.*.五段-ラ行.仮定形-一般 ば:助詞.接続助詞 | もの (もの), 物がある (ものがあれば), 物がある (ものがあれ) | もの (もの), 物がある (ものがあれば), 物がある (ものがあれ) | A predicate follows the case particle. The text uses もの + が + ある |
| 駅まで［ど］のくらいかかる | 駅:名詞.普通名詞.一般 まで:助詞.副助詞 どの:連体詞 くらい:助詞.副助詞 かかる/かかる/掛かる:動詞.非自立可能.*.*.五段-ラ行.終止形-一般 | どの (どの), どの位 (どのくらい) | どの位 (どのくらい), どの (どの) | Kana particle くらい spells 位 in the headword: どの + くらい→位 |
| 知らない［ふ］りをする | 知ら/知る:動詞.一般.*.*.五段-ラ行.未然形-一般 ない:助動詞.*.*.*.助動詞-ナイ.連体形-一般 ふり/ふり/振り:名詞.普通名詞.助数詞可能 を:助詞.格助詞 する/する/為る:動詞.非自立可能.*.*.サ行変格.終止形-一般 | 不利 (ふり), 振り (ふり), 振りをする (ふりをする) | 振りをする (ふりをする), 不利 (ふり), 振り (ふり) | A content noun, case particle, and predicate form the idiom ふり→振り + を + する |
| はっと［わ］れにかえる | はっと:副詞 われ/われ/我:代名詞 に:助詞.格助詞 かえる:動詞.一般.*.*.五段-ラ行.終止形-一般 | 我 (われ), 我に返る (われにかえる) | 我に返る (われにかえる), 我 (われ) | Sudachi leaves かえる in kana (帰る or 返る). 返 takes the token ending in the same る |
| 人を［ば］かにする | 人:名詞.普通名詞.一般 を:助詞.格助詞 ばか:名詞.普通名詞.形状詞可能 に/だ:助動詞.*.*.*.助動詞-ダ.連用形-ニ する/する/為る:動詞.非自立可能.*.*.サ行変格.終止形-一般 | 馬鹿 (ばか), 馬鹿に (ばかに) | 馬鹿 (ばか), 馬鹿に (ばかに) | ばか tagged 形状詞可能 takes the copula に and acts as an adjective. 馬鹿に (“very”) is a different word |
| 迷う［こ］となく進む | 迷う:動詞.一般.*.*.五段-ワア行.連体形-一般 こと:名詞.普通名詞.一般 なく/ない/無い:形容詞.非自立可能.*.*.形容詞.連用形-一般 進む:動詞.一般.*.*.五段-マ行.終止形-一般 | こと (こと), 事なく (ことなく), こと無く (ことなく) | こと無く (ことなく), 事なく (ことなく), こと (こと) | The literal spelling こと無く ranks ahead of 事なく, whose kanji the analyzer did not supply |
| ［そ］れだけです | それ/それ/其れ:代名詞 だけ:助詞.副助詞 です:助動詞.*.*.*.助動詞-デス.終止形-一般 | それ (それ), 其れ丈 (それだけ), 其れだけ (それだけ) | 其れだけ (それだけ), 其れ丈 (それだけ), それ (それ) | The kana-particle spelling 其れだけ ranks ahead of 其れ丈 |
| 船は［し］だいに近づいた | 船:名詞.普通名詞.一般 は:助詞.係助詞 しだい/しだい/次第:名詞.普通名詞.副詞可能 に:助詞.格助詞 近づい/近づく/近付く:動詞.一般.*.*.五段-カ行.連用形-イ音便 た:助動詞.*.*.*.助動詞-タ.終止形-一般 | 次第 (しだい), 次第に (しだいに) | 次第に (しだいに), 次第 (しだい) | A noun in kana with に forms an adverb: しだい→次第 + に |
| あなたの［お］かげで助かった | あなた/あなた/貴方:代名詞 の:助詞.格助詞 おかげ/おかげ/御陰:名詞.普通名詞.一般 で:助詞.格助詞 助かっ/助かる:動詞.一般.*.*.五段-ラ行.連用形-促音便 た:助動詞.*.*.*.助動詞-タ.終止形-一般 | お陰 (おかげ), お陰で (おかげで) | お陰で (おかげで), お陰 (おかげ) | UniDic normalizes おかげ to 御陰. The dictionary spelling お陰 takes お from the surface token |
| 箱の［な］かに入れる | 箱:名詞.普通名詞.一般 の:助詞.格助詞 なか/なか/中:名詞.普通名詞.副詞可能 に:助詞.格助詞 入れる:動詞.一般.*.*.下一段-ラ行.終止形-一般 | 中 (なか), 中に (なかに) | 中 (なか), 中に (なかに) | なか tagged 副詞可能 after の means “inside”. 中に is a false match |
| 見た［と］たんに走った | 見/見る:動詞.非自立可能.*.*.上一段-マ行.連用形-一般 た:助動詞.*.*.*.助動詞-タ.連体形-一般 とたん/とたん/途端:名詞.普通名詞.副詞可能 に:助詞.格助詞 走っ/走る:動詞.一般.*.*.五段-ラ行.連用形-促音便 た:助動詞.*.*.*.助動詞-タ.終止形-一般 | 途端 (とたん), 途端に (とたんに) | 途端 (とたん), 途端に (とたんに) | とたん tagged 副詞可能 after a modifier stays separate. UniDic tags it like とき |
| ここら［へ］んにある | ここ/ここ/此処:代名詞 ら/ら/等:接尾辞.名詞的.一般 へん:名詞.普通名詞.一般 に:助詞.格助詞 ある/ある/有る:動詞.非自立可能.*.*.五段-ラ行.終止形-一般 | 辺 (へん), 変に (へんに) | 辺 (へん), 変に (へんに) | After the suffix ら, the noun continues the word ここら辺. 変に is a false match |
| ［こ］のようにして解決した | この/この/此の:連体詞 よう:形状詞.助動詞語幹 に/だ:助動詞.*.*.*.助動詞-ダ.連用形-ニ し/する/為る:動詞.非自立可能.*.*.サ行変格.連用形-一般 て:助詞.接続助詞 解決:名詞.普通名詞.サ変可能 し/する/為る:動詞.非自立可能.*.*.サ行変格.連用形-一般 た:助動詞.*.*.*.助動詞-タ.終止形-一般 | この (この), この様に (このように) | この様に (このように), この (この) | The kana stem よう spells 様: この→此の + よう→様 + に |
| ［じ］っさいのところ、小さかった | じっさい/じっさい/実際:名詞.普通名詞.副詞可能 の:助詞.格助詞 ところ/ところ/所:名詞.普通名詞.副詞可能 、:補助記号.読点 小さかっ/小さい:形容詞.一般.*.*.形容詞.連用形-促音便 た:助動詞.*.*.*.助動詞-タ.終止形-一般 | 実際 (じっさい), 実際の所 (じっさいのところ) | 実際の所 (じっさいのところ), 実際 (じっさい) | A sentence-initial noun tagged 副詞可能 forms the expression 実際の所 |
| 町の［あ］いだにある | 町:名詞.普通名詞.一般 の:助詞.格助詞 あいだ/あいだ/間:名詞.普通名詞.副詞可能 に:助詞.格助詞 ある/ある/有る:動詞.非自立可能.*.*.五段-ラ行.終止形-一般 | 間 (あいだ), 間にある (あいだにある) | 間 (あいだ), 間にある (あいだにある) | A noun tagged 副詞可能 after の remains the separate word 間 |
| 彼は［い］ままでにないほど働く | 彼:代名詞 は:助詞.係助詞 いま:名詞.普通名詞.副詞可能 まで:助詞.副助詞 に:助詞.格助詞 ない/ない/無い:形容詞.非自立可能.*.*.形容詞.連体形-一般 ほど:助詞.副助詞 働く:動詞.一般.*.*.五段-カ行.終止形-一般 | 今 (いま), 今までにない (いままでにない) | 今までにない (いままでにない), 今 (いま) | The final ま of いま starts まで in the headword: いま→今 + まで + に + ない |

## Colloquial spellings and numbers

Only the optional normalized spelling tier selects a homophone by its spelling. Numbers keep all their digits. `tests/context_ranking.rs` covers an elongated token, which this table's dictionary does not normalize.

| Word | Reading | Class |
|---|---|---|
| 難 | なん | — |
| 何 | なん | — |
| 機能 | きのう | — |
| 昨日 | きのう | — |
| 寸 | すん | — |
| 為る | する | vs |
| 歳 | さい | — |
| 5歳 | ごさい | — |

| Text | Analysis | Words | Words with normalized_spelling | Why |
|---|---|---|---|---|
| ［な］んの役 | なん/なん/何:代名詞 の:助詞.格助詞 役:名詞.普通名詞.一般 | 難 (なん), 何 (なん) | 何 (なん), 難 (なん) | UniDic normalizes なん to 何, so the homophone 難 stays below it |
| ［き］のうも寝た | きのう/きのう/昨日:名詞.普通名詞.副詞可能 も:助詞.係助詞 寝/寝る:動詞.一般.*.*.下一段-ナ行.連用形-一般 た:助動詞.*.*.*.助動詞-タ.終止形-一般 | 機能 (きのう), 昨日 (きのう) | 昨日 (きのう), 機能 (きのう) | UniDic normalizes きのう to 昨日 |

| Text | Analysis | Without analysis | First word | Expression | Why |
|---|---|---|---|---|---|
| 顔［す］んな | 顔:名詞.普通名詞.一般 すん/する/為る:動詞.非自立可能.*.*.サ行変格.終止形-撥音便 な:助詞.終助詞 | 為る (すんな) | 為る (すんな) | no | The prohibitive な closes すんな, which the analyzer tags as a final particle |
| 25［歳］ | 25:名詞.数詞? 歳:接尾辞.名詞的.助数詞 | 歳 (歳) | 歳 (歳) | no | 5歳 inside 25歳 is not a candidate: a match never starts between two digits |

## Motion after a completed action

| Word | Reading | Class |
|---|---|---|
| 引く | ひく | v5 |
| 持つ | もつ | v5 |

| Text | Analysis | Without analysis | First word | Expression | Why |
|---|---|---|---|---|---|
| 喉風邪［引］いて行った | 喉風邪:名詞.普通名詞 引い/引く:動詞.一般 て:助詞.接続助詞 行っ/行く:動詞.非自立可能 た:助動詞 | 引く (引いて行った) | 引く (引いて行った) | no | Known overextension. The analyzer cannot distinguish an earlier illness from directional motion |
| 風邪を［引］いて行く | 風邪:名詞.普通名詞 を:助詞.格助詞 引い/引く:動詞.一般 て:助詞.接続助詞 行く:動詞.非自立可能 | 引く (引いて行く) | 引く (引いて行く) | no | Known overextension. An explicit object alone does not resolve the two readings |
| 荷物を［持］って行った | 荷物:名詞.普通名詞 を:助詞.格助詞 持っ/持つ:動詞.一般 て:助詞.接続助詞 行っ/行く:動詞.非自立可能 た:助動詞 | 持つ (持って行った) | 持つ (持って行った) | no | Keep the directional reading of carrying something away |
| そりを［引］いて行けなかった道 | そり:名詞.普通名詞 を:助詞.格助詞 引い/引く:動詞.一般 て:助詞.接続助詞 行け/行ける/行く:動詞.非自立可能 なかっ/ない:助動詞 た:助動詞 道:名詞.普通名詞 | 引く (引いて行けなかった) | 引く (引いて行けなかった) | no | Negative potential alone cannot exclude a directional reading |

## Counting and noun readings

| Word | Reading | Class |
|---|---|---|
| 幾つ | いくつ | |
| 靴 | くつ | |

| Text | Analysis | Without analysis | First word | Expression | Why |
|---|---|---|---|---|---|
| 箱はい［く］つある | 箱:名詞.普通名詞 は:助詞.係助詞 いくつ:名詞.普通名詞 ある:動詞.非自立可能 | 幾つ (いくつ) | 幾つ (いくつ) | no | The topic particle separates the question from its subject |
