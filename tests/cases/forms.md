# Inflected forms

The harness in `tests/cases/forms.rs` looks up each full form in the Dictionary section without sentence context. See the [column guide](../README.md#inflections).

## Dictionary

| Word | Reading | Class |
|---|---|---|
| 食べる | たべる | v1 |
| 深める | ふかめる | v1 |
| 忘れる | わすれる | v1 |
| 開ける | あける | v1 |
| 見る | みる | v1 |
| くれる | くれる | v1 |
| 呉れる | くれる | v1 |
| 遅れる | おくれる | v1 |
| 書く | かく | v5 |
| 泳ぐ | およぐ | v5 |
| 話す | はなす | v5 |
| 待つ | まつ | v5 |
| 死ぬ | しぬ | v5 |
| 遊ぶ | あそぶ | v5 |
| 読む | よむ | v5 |
| 帰る | かえる | v5 |
| 買う | かう | v5 |
| 言う | いう | v5 |
| 行く | いく | v5 |
| ゆく | ゆく | v5 |
| 知る | しる | v5 |
| 分かる | わかる | v5 |
| 問う | とう | v5 |
| 厭う | いとう | v5 |
| 宣う | のたまう | v5 |
| ある | ある | v5 |
| 薙ぐ | なぐ | v5 |
| いらっしゃる | いらっしゃる | v5 |
| なさる | なさる | v5 |
| くださる | くださる | v5 |
| 下さる | くださる | v5 |
| おっしゃる | おっしゃる | v5 |
| 仰る | おっしゃる | v5 |
| 仰有る | おっしゃる | v5 |
| ござる | ござる | v5 |
| する | する | vs |
| 為る | する | vs |
| 恋う | こう | v5 |
| 給う | たまう | v5 |
| 寂しい | さびしい | adj-i |
| 勉強 | べんきょう | vs |
| 論ずる | ろんずる | vz |
| 信ずる | しんずる | vz |
| 来る | くる | vk |
| 高い | たかい | adj-i |
| 寒い | さむい | adj-i |
| 怖い | こわい | adj-i |
| 深い | ふかい | adj-i |
| 大きい | おおきい | adj-i |
| 遠い | とおい | adj-i |
| 美しい | うつくしい | adj-i |
| 嬉しい | うれしい | adj-i |
| いい | いい | adj-i |
| よい | よい | adj-i |
| すごい | すごい | adj-i |
| かわいい | — | adj-i |
| 遅い | おそい | adj-i |
| 重い | おもい | adj-i |
| 面白い | おもしろい | adj-i |
| うざい | うざい | adj-i |
| 早い | はやい | adj-i |
| しつこい | しつこい | adj-i |
| 太い | ふとい | adj-i |
| 悪い | わるい | adj-i |
| 低い | ひくい | adj-i |
| えぐい | えぐい | adj-i |
| 渋い | しぶい | adj-i |
| 掛ける | かける | v1 |
| 伝える | つたえる | v1 |
| 疲れる | つかれる | v1 |
| 詫びる | わびる | v1 |
| 詰る | なじる | v1 |
| 使う | つかう | v5 |
| 持つ | もつ | v5 |
| 送る | おくる | v5 |
| 預かる | あずかる | v5 |
| 済む | すむ | v5 |
| 添う | そう | v5 |
| 割る | わる | v5 |
| 確認 | かくにん | vs |
| 説明 | せつめい | vs |
| 利用 | りよう | vs |
| 理解 | りかい | vs |
| 検討 | けんとう | vs |
| 出席 | しゅっせき | vs |
| 相談 | そうだん | vs |
| 協力 | きょうりょく | vs |
| 心配 | しんぱい | vs |
| 報告 | ほうこく | vs |
| 電話 | でんわ | vs |
| 約束 | やくそく | vs |
| 笑う | わらう | v5 |
| 騙す | だます | v5 |
| つまらない | つまらない | adj-i |
| 暑い | あつい | adj-i |
| 美味しい | おいしい | adj-i |
| 出来る | できる | v1 |
| 出る | でる | v1 |
| 臥する | がする | vs |
| 猫 | ねこ | — |

## Basic conjugations

| Form | Lemma | Steps | Rules |
|---|---|---|---|
| 食べます | 食べる | Polite | — |
| 食べました | 食べる | PolitePast | — |
| 食べません | 食べる | PoliteNegative | — |
| 食べませんでした | 食べる | PoliteNegativePast | — |
| 食べた | 食べる | Past | — |
| 食べて | 食べる | Te | — |
| 食べない | 食べる | Negative | — |
| 食べなかった | 食べる | Negative → Past | — |
| たべました | 食べる | PolitePast | — |
| 論じます | 論ずる | Polite | — |
| 論じました | 論ずる | PolitePast | — |
| 論じません | 論ずる | PoliteNegative | — |
| 論じませんでした | 論ずる | PoliteNegativePast | — |
| 論じましょう | 論ずる | PoliteVolitional | — |
| 論じまして | 論ずる | PoliteTe | — |
| 論じた | 論ずる | Past | — |
| 論じて | 論ずる | Te | — |
| 論じない | 論ずる | Negative | — |
| 論じなかった | 論ずる | Negative → Past | — |
| 論じられる | 論ずる | Passive | — |
| 論ぜられる | 論ずる | Passive | — |
| 信じられる | 信ずる | Potential | — |
| 信ぜられる | 信ずる | Potential | — |
| 信じさせる | 信ずる | Causative | — |
| 信ぜさせる | 信ずる | Causative | — |
| 信じさせられなかった | 信ずる | Causative → Passive → Negative → Past | — |
| 論じたい | 論ずる | Desiderative | — |
| 論じよう | 論ずる | Volitional | — |
| 論じろ | 論ずる | Imperative | — |
| 論ぜよ | 論ずる | Imperative | — |
| 論じている | 論ずる | Progressive | — |
| 論じちゃった | 論ずる | Completion → Past | — |
| 論じといた | 論ずる | Preparation → Past | — |
| ろんじました | 論ずる | PolitePast | — |
| 論ずるだろう | 論ずる | Conjectural | extended |
| 論じ | 論ずる | Continuative | stem |
| 論ぜず | 論ずる | NegativeContinuative | stem |
| 論じそう | 論ずる | Appearance | stem |
| 論ずれば | 論ずる | Conditional | connective |
| 論ずりゃ | 論ずる | ContractedConditional | connective |
| 論じたら | 論ずる | PastConditional | connective |
| 論じたり | 論ずる | Representative | connective |
| 論じちゃ | 論ずる | ContractedTeWa | connective |
| 論じながら | 論ずる | Simultaneous | connective |
| 論じすぎた | 論ずる | Excessive → Past | connective |
| 論じなさい | 論ずる | PoliteImperative | auxiliary |
| 論ぜぬ | 論ずる | ClassicalNegative | auxiliary |
| 論ぜざる | 論ずる | ClassicalNegative | auxiliary |
| 論ぜねば | 論ずる | Conditional | auxiliary |
| 論ぜん | 論ずる | Negative | auxiliary |
| 論ずるまい | 論ずる | NegativeVolitional | auxiliary |
| 論じないでください | 論ずる | NegativeRequest | auxiliary |
| 論じてください | 論ずる | PoliteRequest | auxiliary |
| 論じてみた | 論ずる | Attempt → Past | auxiliary |
| 論じてきた | 論ずる | DirectionalToward → Past | auxiliary |
| 論ずんな | 論ずる | Prohibitive | auxiliary |
| 論じへん | 論ずる | KansaiNegative | kansai |
| 書きました | 書く | PolitePast | — |
| 泳ぎました | 泳ぐ | PolitePast | — |
| 話しました | 話す | PolitePast | — |
| 待ちました | 待つ | PolitePast | — |
| 死にました | 死ぬ | PolitePast | — |
| 遊びました | 遊ぶ | PolitePast | — |
| 読みました | 読む | PolitePast | — |
| 帰りました | 帰る | PolitePast | — |
| 帰ります | 帰る | Polite | — |
| 買いました | 買う | PolitePast | — |
| 書いた | 書く | Past | — |
| 泳いだ | 泳ぐ | Past | — |
| 話した | 話す | Past | — |
| 待った | 待つ | Past | — |
| 死んだ | 死ぬ | Past | — |
| 遊んだ | 遊ぶ | Past | — |
| 読んだ | 読む | Past | — |
| 帰った | 帰る | Past | — |
| 買った | 買う | Past | — |
| 行った | 行く | Past | — |
| 書いて | 書く | Te | — |
| 泳いで | 泳ぐ | Te | — |
| 話して | 話す | Te | — |
| 待って | 待つ | Te | — |
| 死んで | 死ぬ | Te | — |
| 遊んで | 遊ぶ | Te | — |
| 読んで | 読む | Te | — |
| 帰って | 帰る | Te | — |
| 買って | 買う | Te | — |
| 行って | 行く | Te | — |
| 書かない | 書く | Negative | — |
| 泳がない | 泳ぐ | Negative | — |
| 話さない | 話す | Negative | — |
| 待たない | 待つ | Negative | — |
| 死なない | 死ぬ | Negative | — |
| 遊ばない | 遊ぶ | Negative | — |
| 読まない | 読む | Negative | — |
| 帰らない | 帰る | Negative | — |
| 買わない | 買う | Negative | — |
| しました | する | PolitePast | — |
| した | する | Past | — |
| して | する | Te | — |
| しない | する | Negative | — |
| しなかった | する | Negative → Past | — |
| 来ました | 来る | PolitePast | — |
| 来た | 来る | Past | — |
| 来て | 来る | Te | — |
| 来ない | 来る | Negative | — |
| 来なかった | 来る | Negative → Past | — |
| きました | 来る | PolitePast | — |
| こない | 来る | Negative | — |
| 勉強しました | 勉強 | PolitePast | — |
| 勉強しなかった | 勉強 | Negative → Past | — |
| 高かった | 高い | Past | — |
| 高くない | 高い | Negative | — |
| 高くなかった | 高い | Negative → Past | — |
| 高くて | 高い | Te | — |
| 高いです | 高い | AdjectivePolite | — |
| 高くなかったです | 高い | Negative → Past → AdjectivePolite | — |
| よかった | よい | Past | — |
| 問うた | 問う | Past | — |
| 問うて | 問う | Te | — |
| 厭うた | 厭う | Past | — |
| 厭うて | 厭う | Te | — |
| 宣うた | 宣う | Past | — |
| ゆった | ゆく | Past | — |
| ゆって | ゆく | Te | — |
| くれ | くれる | Imperative | — |
| 呉れ | 呉れる | Imperative | — |
| いいです | いい | AdjectivePolite | — |
| かわいかった | かわいい | Past | — |

## Voice, desire, commands, and ている

| Form | Lemma | Steps | Rules |
|---|---|---|---|
| 食べられる | 食べる | Passive | — |
| 食べれる | 食べる | Potential | — |
| 食べられた | 食べる | Passive → Past | — |
| 食べさせる | 食べる | Causative | — |
| 食べさせられた | 食べる | Causative → Passive → Past | — |
| 食べさせられなかった | 食べる | Causative → Passive → Negative → Past | — |
| 食べたい | 食べる | Desiderative | — |
| 食べたかった | 食べる | Desiderative → Past | — |
| 食べたくなかった | 食べる | Desiderative → Negative → Past | — |
| 食べよう | 食べる | Volitional | — |
| 食べろ | 食べる | Imperative | — |
| 食べている | 食べる | Progressive | — |
| 食べてる | 食べる | Progressive | — |
| 食べていなかった | 食べる | Progressive → Negative → Past | — |
| 食べちゃった | 食べる | Completion → Past | — |
| 食べちゃわなかった | 食べる | Completion → Negative → Past | — |
| 食べといた | 食べる | Preparation → Past | — |
| 書ける | 書く | Potential | — |
| 書けなかった | 書く | Potential → Negative → Past | — |
| 書かれる | 書く | Passive | — |
| 書かせる | 書く | Causative | — |
| 書かせられた | 書く | Causative → Passive → Past | — |
| 書かされた | 書く | CausativePassive → Past | — |
| 書きたい | 書く | Desiderative | — |
| 書こう | 書く | Volitional | — |
| 書け | 書く | Imperative | — |
| 書いている | 書く | Progressive | — |
| 書いてる | 書く | Progressive | — |
| 読んじゃった | 読む | Completion → Past | — |
| 読んでおいた | 読む | Preparation → Past | — |
| 行っている | 行く | Progressive | — |
| 行っちゃう | 行く | Completion | — |
| 勉強できる | 勉強 | Potential | — |
| 勉強出来る | 勉強 | Potential | — |
| 勉強出来た | 勉強 | Potential → Past | — |
| 買っておける | 買う | Preparation → Potential | — |
| 買っとける | 買う | Preparation → Potential | — |
| 食べちゃえる | 食べる | Completion → Potential | — |
| 食べていける | 食べる | DirectionalAway → Potential | — |
| 食べてみれる | 食べる | Attempt → Potential | — |
| 書いてあげられる | 書く | Benefactive → Potential | — |
| 待っていられない | 待つ | Progressive → Potential → Negative | — |
| 勉強される | 勉強 | Passive | — |
| 勉強させる | 勉強 | Causative | — |
| 勉強したい | 勉強 | Desiderative | — |
| 勉強しよう | 勉強 | Volitional | — |
| 勉強しろ | 勉強 | Imperative | — |
| 勉強せよ | 勉強 | Imperative | — |
| 来られる | 来る | Passive | — |
| 来れる | 来る | Potential | — |
| こられる | 来る | Passive | — |
| 来させる | 来る | Causative | — |
| 来たい | 来る | Desiderative | — |
| 来よう | 来る | Volitional | — |
| 来い | 来る | Imperative | — |
| こい | 来る | Imperative | — |

## Long inflection chains

Five or six steps from the dictionary form (decision 0020).

| Form | Lemma | Steps | Rules |
|---|---|---|---|
| 食べさせられたくなかった | 食べる | Causative → Passive → Desiderative → Negative → Past | — |
| 食べさせられたくなかったです | 食べる | Causative → Passive → Desiderative → Negative → Past → AdjectivePolite | — |
| 食べたがらなかっただろう | 食べる | Desiderative → ApparentDesire → Negative → Past → Conjectural | extended |

## Polite forms

| Form | Lemma | Steps | Rules |
|---|---|---|---|
| 食べましょう | 食べる | PoliteVolitional | — |
| 食べましょ | 食べる | PoliteVolitional | — |
| 行きましょう | 行く | PoliteVolitional | — |
| 書きましょう | 書く | PoliteVolitional | — |
| しましょう | する | PoliteVolitional | — |
| 来ましょう | 来る | PoliteVolitional | — |
| 食べまして | 食べる | PoliteTe | — |
| 読みまして | 読む | PoliteTe | — |
| しまして | する | PoliteTe | — |
| 高くありません | 高い | PoliteNegative | — |
| 高くありませんでした | 高い | PoliteNegativePast | — |
| よくありません | よい | PoliteNegative | — |
| 食べたくありませんでした | 食べる | Desiderative → PoliteNegativePast | — |

## Honorific verbs

The stem ends in -い before ます and in the imperative.

| Form | Lemma | Steps | Rules |
|---|---|---|---|
| いらっしゃいます | いらっしゃる | Polite | — |
| いらっしゃいました | いらっしゃる | PolitePast | — |
| いらっしゃいません | いらっしゃる | PoliteNegative | — |
| いらっしゃいませ | いらっしゃる | PoliteImperative | — |
| いらっしゃいましょう | いらっしゃる | PoliteVolitional | — |
| いらっしゃい | いらっしゃる | Imperative | — |
| なさいます | なさる | Polite | — |
| なさいませんでした | なさる | PoliteNegativePast | — |
| なさい | なさる | Imperative | — |
| くださいました | くださる | PolitePast | — |
| 下さいました | 下さる | PolitePast | — |
| ください | くださる | Imperative | — |
| おっしゃいます | おっしゃる | Polite | — |
| 仰いました | 仰る | PolitePast | — |
| ございます | ござる | Polite | — |
| ございました | ござる | PolitePast | — |

## ておる and te-constructions on causative and passive forms

| Form | Lemma | Steps | Rules |
|---|---|---|---|
| 食べております | 食べる | Progressive → Polite | — |
| しております | する | Progressive → Polite | — |
| 買っておりました | 買う | Progressive → PolitePast | — |
| 読んでおります | 読む | Progressive → Polite | — |
| 書いておる | 書く | Progressive | — |
| 食べさせている | 食べる | Causative → Progressive | — |
| 食べさせられている | 食べる | Causative → Passive → Progressive | — |
| 書かされていた | 書く | CausativePassive → Progressive → Past | — |
| 読まされてしまった | 読む | CausativePassive → Completion → Past | — |
| 書かせておけば | 書く | Causative → Preparation → Conditional | — |
| 食べられている | 食べる | Passive → Progressive | — |
| 書いており | 書く | Progressive → Continuative | — |

## Te-constructions on other te-constructions and on たがる

Decision 0026.

| Form | Lemma | Steps | Rules |
|---|---|---|---|
| 食べてしまっている | 食べる | Completion → Progressive | — |
| 読んでしまっていた | 読む | Completion → Progressive → Past | — |
| 食べておいてしまった | 食べる | Preparation → Completion → Past | — |
| 書いてみている | 書く | Attempt → Progressive | — |
| 食べたがっている | 食べる | Desiderative → ApparentDesire → Progressive | extended |

## Negative te-form and constructions that use it

`ないで` is the te-form of `ない`. The analysis beneath `ないでいる` and `ないでおく` therefore contains only the negative step (decision 0028).

| Form | Lemma | Steps | Rules |
|---|---|---|---|
| 食べないで | 食べる | Negative → Te | — |
| 書かないで | 書く | Negative → Te | — |
| しないで | する | Negative → Te | — |
| 食べないでおく | 食べる | Negative → Preparation | — |
| 書かないでおいた | 書く | Negative → Preparation → Past | — |
| 食べないどく | 食べる | Negative → Preparation | — |
| 食べないでいる | 食べる | Negative → Progressive | — |
| 食べないでいた | 食べる | Negative → Progressive → Past | — |
| 食べないでる | 食べる | Negative → Progressive | — |
| 食べないでおります | 食べる | Negative → Progressive → Polite | — |

## Negative requests

The negative request takes one step from the dictionary form (decision 0023). Without a preceding verb, ないでください can still be a request formed from 薙ぐ. Sentence context determines the verb before ない.

| Form | Lemma | Steps | Rules |
|---|---|---|---|
| 食べないでください | 食べる | NegativeRequest | — |
| 食べないで下さい | 食べる | NegativeRequest | — |
| 書かないでください | 書く | NegativeRequest | — |
| 泳がないでください | 泳ぐ | NegativeRequest | — |
| しないでください | する | NegativeRequest | — |
| 来ないでください | 来る | NegativeRequest | — |
| こないでください | 来る | NegativeRequest | — |
| ないでください | 薙ぐ | PoliteRequest | — |

## Conjectural forms and たがる

| Form | Lemma | Steps | Rules |
|---|---|---|---|
| 食べたがる | 食べる | Desiderative → ApparentDesire | extended |
| 食べたがった | 食べる | Desiderative → ApparentDesire → Past | extended |
| 食べたがらない | 食べる | Desiderative → ApparentDesire → Negative | extended |
| 食べたがらなかった | 食べる | Desiderative → ApparentDesire → Negative → Past | extended |
| 買いたがる | 買う | Desiderative → ApparentDesire | extended |
| したがる | する | Desiderative → ApparentDesire | extended |
| 来たがる | 来る | Desiderative → ApparentDesire | extended |
| 寒がる | 寒い | ApparentDesire | extended |
| 怖がっていた | 怖い | ApparentDesire → Progressive → Past | extended |
| 食べるだろう | 食べる | Conjectural | extended |
| 食べただろう | 食べる | Past → Conjectural | extended |
| 食べないだろう | 食べる | Negative → Conjectural | extended |
| 食べなかったでしょう | 食べる | Negative → Past → Conjectural | extended |
| 書いただろう | 書く | Past → Conjectural | extended |
| 高かったでしょう | 高い | Past → Conjectural | extended |
| 高かったろう | 高い | Past → Conjectural | extended |
| 高かったろ | 高い | Past → Conjectural | extended |
| 食べただろ | 食べる | Past → Conjectural | extended |
| 食べるでしょ | 食べる | Conjectural | extended |
| 高かろう | 高い | Conjectural | extended |
| よかろう | よい | Conjectural | extended |
| 食べなかろう | 食べる | Negative → Conjectural | extended |
| 高くないだろう | 高い | Negative → Conjectural | extended |
| 書かんだろう | 書く | Negative → Conjectural | auxiliary |

## Stems, -く, -ず, -そう, and the short causative

| Form | Lemma | Steps | Rules |
|---|---|---|---|
| 食べ | 食べる | Continuative | stem |
| 書き | 書く | Continuative | stem |
| 話し | 話す | Continuative | stem |
| 勉強し | 勉強 | Continuative | stem |
| おくれ | 遅れる | Continuative | stem |
| よみ | 読む | Continuative | stem |
| 来 | 来る | Continuative | stem |
| 書かれ | 書く | Passive → Continuative | stem |
| 食べられ | 食べる | Passive → Continuative | stem |
| 高く | 高い | Adverbial | stem |
| 食べたく | 食べる | Desiderative → Adverbial | stem |
| 食べなく | 食べる | Negative → Adverbial | stem |
| 食べず | 食べる | NegativeContinuative | stem |
| 書かず | 書く | NegativeContinuative | stem |
| せず | する | NegativeContinuative | stem |
| 勉強せず | 勉強 | NegativeContinuative | stem |
| 書かれず | 書く | Passive → NegativeContinuative | stem |
| 高き | 高い | Attributive | stem |
| よき | よい | Attributive | stem |
| 食べそう | 食べる | Appearance | stem |
| 書きそう | 書く | Appearance | stem |
| 高そう | 高い | Appearance | stem |
| よさそう | よい | Appearance | stem |
| 食べなさそう | 食べる | Negative → Appearance | stem |
| 買わす | 買う | ShortCausative | stem |
| 死なす | 死ぬ | ShortCausative | stem |
| 食べさす | 食べる | ShortCausative | stem |
| 買わした | 買う | ShortCausative → Past | stem |
| 勉強さす | 勉強 | ShortCausative | stem |
| 勉強さした | 勉強 | ShortCausative → Past | stem |
| 来さす | 来る | ShortCausative | stem |
| 論じさす | 論ずる | ShortCausative | stem |

## Connectives -ば, -たら, -たり, -ちゃ, -ながら, and -すぎる

| Form | Lemma | Steps | Rules |
|---|---|---|---|
| 書けば | 書く | Conditional | connective |
| 行けば | 行く | Conditional | connective |
| 食べれば | 食べる | Conditional | connective |
| すれば | する | Conditional | connective |
| 勉強すれば | 勉強 | Conditional | connective |
| 来れば | 来る | Conditional | connective |
| 高ければ | 高い | Conditional | connective |
| 食べなければ | 食べる | Negative → Conditional | connective |
| 食べたら | 食べる | PastConditional | connective |
| 書いたら | 書く | PastConditional | connective |
| 読んだら | 読む | PastConditional | connective |
| 行ったら | 行く | PastConditional | connective |
| したら | する | PastConditional | connective |
| 高かったら | 高い | PastConditional | connective |
| 食べたり | 食べる | Representative | connective |
| 遊んだり | 遊ぶ | Representative | connective |
| 高かったり | 高い | Representative | connective |
| 食べちゃ | 食べる | ContractedTeWa | connective |
| 読んじゃ | 読む | ContractedTeWa | connective |
| 書いちゃ | 書く | ContractedTeWa | connective |
| 高くちゃ | 高い | ContractedTeWa | connective |
| 書かなくちゃ | 書く | Negative → ContractedTeWa | connective |
| 食べなくちゃ | 食べる | Negative → ContractedTeWa | connective |
| しなくちゃ | する | Negative → ContractedTeWa | connective |
| 来なくちゃ | 来る | Negative → ContractedTeWa | connective |
| 高くなくちゃ | 高い | Negative → ContractedTeWa | connective |
| 食べながら | 食べる | Simultaneous | connective |
| 書きながら | 書く | Simultaneous | connective |
| しながら | する | Simultaneous | connective |
| 食べつつ | 食べる | Simultaneous | connective |
| 書きつつ | 書く | Simultaneous | connective |
| しつつ | する | Simultaneous | connective |
| 食べすぎる | 食べる | Excessive | connective |
| 食べすぎた | 食べる | Excessive → Past | connective |
| 食べ過ぎる | 食べる | Excessive | connective |
| 書きすぎ | 書く | Excessive → Continuative | connective |
| 高すぎる | 高い | Excessive | connective |
| よさすぎる | よい | Excessive | connective |
| 食べりゃ | 食べる | ContractedConditional | connective |
| 書きゃ | 書く | ContractedConditional | connective |
| すりゃ | する | ContractedConditional | connective |
| 高けりゃ | 高い | ContractedConditional | connective |
| 高きゃ | 高い | ContractedConditional | connective |
| 食べなきゃ | 食べる | Negative → ContractedConditional | connective |

## Auxiliary verbs and suffixes

| Form | Lemma | Steps | Rules |
|---|---|---|---|
| 食べちまう | 食べる | Completion | auxiliary |
| 読んじまった | 読む | Completion → Past | auxiliary |
| 食べちった | 食べる | Completion → Past | auxiliary |
| 死んじった | 死ぬ | Completion → Past | auxiliary |
| 食べなさい | 食べる | PoliteImperative | auxiliary |
| 書きなさい | 書く | PoliteImperative | auxiliary |
| しなさい | する | PoliteImperative | auxiliary |
| 見たまえ | 見る | PoliteImperative | auxiliary |
| 書き給え | 書く | PoliteImperative | auxiliary |
| 勉強したまえ | 勉強 | PoliteImperative | auxiliary |
| 忘れがち | 忘れる | Tendency | auxiliary |
| 忘れられがち | 忘れる | Passive → Tendency | auxiliary |
| 開けっぱなし | 開ける | LeftAsIs | auxiliary |
| 開けっ放し | 開ける | LeftAsIs | auxiliary |
| 書きっぱなし | 書く | LeftAsIs | auxiliary |
| 食べませんで | 食べる | PoliteNegativeTe | auxiliary |
| 知りませんで | 知る | PoliteNegativeTe | auxiliary |
| しませんで | する | PoliteNegativeTe | auxiliary |
| いらっしゃいませんで | いらっしゃる | PoliteNegativeTe | auxiliary |
| ございませんで | ござる | PoliteNegativeTe | auxiliary |
| 食べずに | 食べる | NegativeContinuative | auxiliary |
| 書かずに | 書く | NegativeContinuative | auxiliary |
| せずに | する | NegativeContinuative | auxiliary |
| 勉強せずに | 勉強 | NegativeContinuative | auxiliary |
| 来ずに | 来る | NegativeContinuative | auxiliary |
| 食べやすい | 食べる | Easy | auxiliary |
| 食べやすかった | 食べる | Easy → Past | auxiliary |
| 食べやすくない | 食べる | Easy → Negative | auxiliary |
| 食べやすさ | 食べる | Easy → Nominalized | auxiliary |
| 食べやすすぎる | 食べる | Easy → Excessive | auxiliary |
| 見られやすい | 見る | Passive → Easy | auxiliary |
| 読みにくい | 読む | Hard | auxiliary |
| 読みにくかった | 読む | Hard → Past | auxiliary |
| 言いづらい | 言う | Hard | auxiliary |
| 信じがたい | 信ずる | Hard | auxiliary |
| 食べさせにくい | 食べる | Causative → Hard | auxiliary |
| 書かぬ | 書く | ClassicalNegative | auxiliary |
| 食べぬ | 食べる | ClassicalNegative | auxiliary |
| せぬ | する | ClassicalNegative | auxiliary |
| 書かざる | 書く | ClassicalNegative | auxiliary |
| 書かねば | 書く | Conditional | auxiliary |
| 食べねば | 食べる | Conditional | auxiliary |
| せねば | する | Conditional | auxiliary |
| 書かん | 書く | Negative | auxiliary |
| 食べん | 食べる | Negative | auxiliary |
| 勉強せん | 勉強 | Negative | auxiliary |
| 知らんかった | 知る | Negative → Past | auxiliary |
| 食べんかった | 食べる | Negative → Past | auxiliary |
| 知らんかったら | 知る | Negative → PastConditional | auxiliary |
| 知らんかったです | 知る | Negative → Past → AdjectivePolite | auxiliary |
| 行くまい | 行く | NegativeVolitional | auxiliary |
| 食べまい | 食べる | NegativeVolitional | auxiliary |
| 食べるまい | 食べる | NegativeVolitional | auxiliary |
| すまい | する | NegativeVolitional | auxiliary |
| 勉強すまい | 勉強 | NegativeVolitional | auxiliary |
| こまい | 来る | NegativeVolitional | auxiliary |
| 来まい | 来る | NegativeVolitional | auxiliary |
| 論じまい | 論ずる | NegativeVolitional | auxiliary |
| 論ぜまい | 論ずる | NegativeVolitional | auxiliary |
| 食べるべき | 食べる | Obligation | auxiliary |
| 行くべし | 行く | Obligation | auxiliary |
| 来るべく | 来る | Obligation | auxiliary |
| すべき | する | Obligation | auxiliary |
| 勉強すべき | 勉強 | Obligation | auxiliary |
| 論ずべき | 論ずる | Obligation | auxiliary |
| 食べておくべき | 食べる | Preparation → Obligation | auxiliary |
| 高くって | 高い | Te | auxiliary |
| 食べなくって | 食べる | Negative → Te | auxiliary |
| 高さ | 高い | Nominalized | auxiliary |
| よさ | よい | Nominalized | auxiliary |
| 深み | 深い | Nominalized | auxiliary |
| 重み | 重い | Nominalized | auxiliary |
| 大きめ | 大きい | Degree | auxiliary |
| 高め | 高い | Degree | auxiliary |
| はやめ | 早い | Degree | auxiliary |
| 遠からず | 遠い | ClassicalNegative | auxiliary |
| 高からぬ | 高い | ClassicalNegative | auxiliary |
| 遅かれ | 遅い | Imperative | auxiliary |
| 早かれ | 早い | Imperative | auxiliary |
| よかれ | よい | Imperative | auxiliary |
| 美しゅう | 美しい | Adverbial | auxiliary |
| 嬉しゅう | 嬉しい | Adverbial | auxiliary |
| 高うございます | 高い | AdjectivePolite | auxiliary |
| たこうございます | 高い | AdjectivePolite | auxiliary |
| 美しゅうございます | 美しい | AdjectivePolite | auxiliary |
| 大きゅうございます | 大きい | AdjectivePolite | auxiliary |
| 高うございました | 高い | PolitePast | auxiliary |
| 高うございません | 高い | PoliteNegative | auxiliary |
| 高くございません | 高い | PoliteNegative | auxiliary |
| 食べたくございません | 食べる | Desiderative → PoliteNegative | auxiliary |
| かわいげ | かわいい | Seeming | auxiliary |
| 食べやがる | 食べる | Contemptuous | auxiliary |
| 書きやがった | 書く | Contemptuous → Past | auxiliary |
| 食べてください | 食べる | PoliteRequest | auxiliary |
| 読んでください | 読む | PoliteRequest | auxiliary |
| 書いて下さい | 書く | PoliteRequest | auxiliary |
| 食べてみる | 食べる | Attempt | auxiliary |
| 書いてみた | 書く | Attempt → Past | auxiliary |
| 読んで見る | 読む | Attempt | auxiliary |
| 食べていく | 食べる | DirectionalAway | auxiliary |
| 買っていった | 買う | DirectionalAway → Past | auxiliary |
| 食べてく | 食べる | DirectionalAway | auxiliary |
| 買ってった | 買う | DirectionalAway → Past | auxiliary |
| 読んでく | 読む | DirectionalAway | auxiliary |
| 食べてくる | 食べる | DirectionalToward | auxiliary |
| 買ってきた | 買う | DirectionalToward → Past | auxiliary |
| 食べて来た | 食べる | DirectionalToward → Past | auxiliary |
| 食べてあげる | 食べる | Benefactive | auxiliary |
| 書いてあげた | 書く | Benefactive → Past | auxiliary |
| 読んでやる | 読む | Benefactive | auxiliary |
| 書いてくれる | 書く | FavorReceived | auxiliary |
| 食べてくれた | 食べる | FavorReceived → Past | auxiliary |
| 書いてくれ | 書く | FavorReceived → Imperative | auxiliary |
| 書いてくださった | 書く | FavorReceived → Past | auxiliary |
| 買ってきてくださった | 買う | DirectionalToward → FavorReceived → Past | auxiliary |
| 書いてくれてる | 書く | FavorReceived → Progressive | auxiliary |
| 書いてもらう | 書く | FavorAsked | auxiliary |
| 読んでもらった | 読む | FavorAsked → Past | auxiliary |
| 書いて貰った | 書く | FavorAsked → Past | auxiliary |
| 書いてもらえる | 書く | FavorAsked → Potential | auxiliary |
| 読んで貰えなかった | 読む | FavorAsked → Potential → Negative → Past | auxiliary |
| 食べていただく | 食べる | FavorAsked | auxiliary |
| 書いて頂いた | 書く | FavorAsked → Past | auxiliary |
| 書いてある | 書く | Resultative | auxiliary |
| 書いてあった | 書く | Resultative → Past | auxiliary |
| 食べてほしい | 食べる | Desiderative | auxiliary |
| 来てほしかった | 来る | Desiderative → Past | auxiliary |
| 読んで欲しい | 読む | Desiderative | auxiliary |
| 食べないでほしい | 食べる | Negative → Desiderative | auxiliary |
| 行かないでくれる | 行く | Negative → FavorReceived | auxiliary |
| 行かないでくれ | 行く | Negative → FavorReceived → Imperative | auxiliary |
| 行かないでくださった | 行く | Negative → FavorReceived → Past | auxiliary |
| 書きやしない | 書く | EmphaticNegative | auxiliary |
| 食べやしない | 食べる | EmphaticNegative | auxiliary |
| 来やしない | 来る | EmphaticNegative | auxiliary |
| 書きやしなかった | 書く | EmphaticNegative → Past | auxiliary |
| 書きやしません | 書く | EmphaticNegative | auxiliary |

## Colloquial forms

These contractions include -ねえ for -ない, -ん- for ら/れ before な, and prohibitive -んな. The rules come from Yomitan's `japanese-transforms.js` (`-え`, `n-slang`, `imperative negative slang`).

| Form | Lemma | Steps | Rules |
|---|---|---|---|
| 知らねえ | 知る | Negative → SoundChange | auxiliary |
| 知らねぇ | 知る | Negative → SoundChange | auxiliary |
| すげえ | すごい | SoundChange | auxiliary |
| たけえ | 高い | SoundChange | auxiliary |
| おせえ | 遅い | SoundChange | auxiliary |
| おめえ | 重い | SoundChange | auxiliary |
| おもしれえ | 面白い | SoundChange | auxiliary |
| うぜえ | うざい | SoundChange | auxiliary |
| はええ | 早い | SoundChange | auxiliary |
| しつけえ | しつこい | SoundChange | auxiliary |
| ふてえ | 太い | SoundChange | auxiliary |
| わりい | 悪い | SoundChange | auxiliary |
| わりぃ | 悪い | SoundChange | auxiliary |
| ひきい | 低い | SoundChange | auxiliary |
| えげえ | えぐい | SoundChange | auxiliary |
| しびい | 渋い | SoundChange | auxiliary |
| 食べてえ | 食べる | Desiderative → SoundChange | auxiliary |
| 分かんない | 分かる | Negative → NContraction | auxiliary |
| 分かんなかった | 分かる | Negative → NContraction → Past | auxiliary |
| 分かんなくて | 分かる | Negative → NContraction → Te | auxiliary |
| 分かんなければ | 分かる | Negative → NContraction → Conditional | auxiliary |
| 分かんなかったら | 分かる | Negative → NContraction → PastConditional | auxiliary |
| 分かんないです | 分かる | Negative → NContraction → AdjectivePolite | auxiliary |
| 分かんないだろう | 分かる | Negative → NContraction → Conjectural | auxiliary |
| つまんなかった | つまらない | NContraction → Past | auxiliary |
| 食べらんない | 食べる | Potential → Negative → NContraction | auxiliary |
| 食べらんなかった | 食べる | Potential → Negative → NContraction → Past | auxiliary |
| 帰んなさい | 帰る | PoliteImperative → NContraction | auxiliary |
| 分かんねえ | 分かる | Negative → NContraction → SoundChange | auxiliary |
| すごっ | すごい | SoundChange | auxiliary |
| 高っ | 高い | SoundChange | auxiliary |
| 暑っ | 暑い | SoundChange | auxiliary |
| おいしっ | 美味しい | SoundChange | auxiliary |
| 笑ってやがる | 笑う | Contemptuous | auxiliary |
| 笑ってやがった | 笑う | Contemptuous → Past | auxiliary |
| 読んでやがる | 読む | Contemptuous | auxiliary |
| 食べてやがった | 食べる | Contemptuous → Past | auxiliary |
| 来てやがる | 来る | Contemptuous | auxiliary |
| 騙されやがった | 騙す | Passive → Contemptuous → Past | auxiliary |
| 待たせやがった | 待つ | Causative → Contemptuous → Past | auxiliary |
| 騙されてやがる | 騙す | Passive → Contemptuous | auxiliary |
| 待っていらっしゃる | 待つ | Progressive | auxiliary |
| 待っていらっしゃいます | 待つ | Progressive → Polite | auxiliary |
| 待っていらっしゃいました | 待つ | Progressive → PolitePast | auxiliary |
| 待っていらっしゃいません | 待つ | Progressive → PoliteNegative | auxiliary |
| 待っていらっしゃった | 待つ | Progressive → Past | auxiliary |
| 読んでいらっしゃいます | 読む | Progressive → Polite | auxiliary |
| 食べてらっしゃる | 食べる | Progressive | auxiliary |
| 食べてらっしゃいます | 食べる | Progressive → Polite | auxiliary |
| 食べてらっしゃいました | 食べる | Progressive → PolitePast | auxiliary |
| 食べてらっしゃいません | 食べる | Progressive → PoliteNegative | auxiliary |
| 食べてらっしゃった | 食べる | Progressive → Past | auxiliary |
| 読んでらっしゃいます | 読む | Progressive → Polite | auxiliary |
| 来てらっしゃいます | 来る | Progressive → Polite | auxiliary |
| 忘れんな | 忘れる | Prohibitive | auxiliary |
| 帰んな | 帰る | Prohibitive | auxiliary |
| すんな | する | Prohibitive | auxiliary |
| 待たせんな | 待つ | Causative → Prohibitive | auxiliary |
| 見んな | 見る | Prohibitive | auxiliary |

## Kansai forms

| Form | Lemma | Steps | Rules |
|---|---|---|---|
| 食べへん | 食べる | KansaiNegative | kansai |
| 食べへんかった | 食べる | KansaiNegative → Past | kansai |
| 食べへんかったら | 食べる | KansaiNegative → PastConditional | kansai |
| 食べへんです | 食べる | KansaiNegative → AdjectivePolite | kansai |
| 書かへん | 書く | KansaiNegative | kansai |
| 書かへんかった | 書く | KansaiNegative → Past | kansai |
| 書けへん | 書く | KansaiNegative | kansai |
| せえへん | する | KansaiNegative | kansai |
| せえへんかった | する | KansaiNegative → Past | kansai |
| けえへん | 来る | KansaiNegative | kansai |
| 来ひん | 来る | KansaiNegative | kansai |
| 知っとる | 知る | Progressive | kansai |
| 食べとる | 食べる | Progressive | kansai |
| 読んどる | 読む | Progressive | kansai |
| 書いとった | 書く | Progressive → Past | kansai |
| 食べてまう | 食べる | Completion | kansai |
| 読んでまった | 読む | Completion → Past | kansai |
| 買ったる | 買う | Benefactive | kansai |
| 読んだる | 読む | Benefactive | kansai |
| 見たる | 見る | Benefactive | kansai |
| 書きはる | 書く | Honorific | kansai |
| 書きはった | 書く | Honorific → Past | kansai |
| 書きはらへん | 書く | Honorific → KansaiNegative | kansai |
| 食べてはる | 食べる | Honorific | kansai |
| 食べてはった | 食べる | Honorific → Past | kansai |
| 食べよる | 食べる | Progressive | kansai |
| 書きよった | 書く | Progressive → Past | kansai |
| 買うて | 買う | Te | kansai |
| 買うた | 買う | Past | kansai |
| 買うたら | 買う | PastConditional | kansai |
| 買うてへん | 買う | KansaiNegative | kansai |
| 買うてへんかった | 買う | KansaiNegative → Past | kansai |
| こうた | 買う | Past | kansai |
| こうて | 買う | Te | kansai |
| こうたら | 買う | PastConditional | kansai |
| こうてへん | 買う | KansaiNegative | kansai |
| わろうた | 笑う | Past | kansai |
| つこうて | 使う | Te | kansai |
| ゆうた | 言う | Past | kansai |
| ゆうて | 言う | Te | kansai |
| ゆうてへん | 言う | KansaiNegative | kansai |
| たこうて | 高い | Te | kansai |
| たこうない | 高い | Negative | kansai |
| たこうなかった | 高い | Negative → Past | kansai |
| ようて | よい | Te | kansai |
| ようない | よい | Negative | kansai |
| うつくしゅうて | 美しい | Te | kansai |
| うつくしゅうない | 美しい | Negative | kansai |
| おもしろう | 面白い | Adverbial | kansai |

## Keigo constructions with `お〜` and `ご〜`

These are 尊敬語 circumfixes (`お〜になる`, `お〜くださる`, `お〜なさる`, `お〜です`, `ご〜になる`, `ご〜くださる`, `ご〜なさる`) and 謙譲語 circumfixes (`お〜する`, `お〜いたす`, `お〜いただく`, `お〜申し上げる`, `お〜願う`, `ご〜する`, `ご〜いたす`, `ご〜いただく`, `ご〜申し上げる`, `ご〜願う`). They require an `お`, `ご`, or `御` prefix before a kanji stem.

| Form | Lemma | Steps | Rules |
|---|---|---|---|
| お読みになる | 読む | Honorific | auxiliary |
| お読みになります | 読む | Honorific → Polite | auxiliary |
| お読みになりました | 読む | Honorific → PolitePast | auxiliary |
| お読みになって | 読む | Honorific → Te | auxiliary |
| お読みになれる | 読む | Honorific → Potential | auxiliary |
| お帰りになりました | 帰る | Honorific → PolitePast | auxiliary |
| お帰りになりません | 帰る | Honorific → PoliteNegative | auxiliary |
| お掛けください | 掛ける | Honorific → Imperative | auxiliary |
| お使いください | 使う | Honorific → Imperative | auxiliary |
| お書きください | 書く | Honorific → Imperative | auxiliary |
| お書きくださいませ | 書く | Honorific → PoliteImperative | auxiliary |
| お書きくださり | 書く | Honorific → Continuative | auxiliary |
| お書きくださった | 書く | Honorific → Past | auxiliary |
| 御書き下さい | 書く | Honorific → Imperative | auxiliary |
| お帰りなさる | 帰る | Honorific | auxiliary |
| お帰りなさい | 帰る | Honorific → Imperative | auxiliary |
| お帰りなさいませ | 帰る | Honorific → PoliteImperative | auxiliary |
| お帰り為さいます | 帰る | Honorific → Polite | auxiliary |
| お帰りです | 帰る | Honorific | auxiliary |
| お疲れです | 疲れる | Honorific | auxiliary |
| お疲れでした | 疲れる | Honorific | auxiliary |
| お済みです | 済む | Honorific | auxiliary |
| お分かりです | 分かる | Honorific | auxiliary |
| お持ちします | 持つ | Humble → Polite | auxiliary |
| お送りします | 送る | Humble → Polite | auxiliary |
| お待ちしています | 待つ | Humble → Progressive → Polite | auxiliary |
| お待ちしております | 待つ | Humble → Progressive → Polite | auxiliary |
| お伝えしたい | 伝える | Humble → Desiderative | auxiliary |
| お持ちできます | 持つ | Humble → Potential → Polite | auxiliary |
| お預かりいたします | 預かる | Humble → Polite | auxiliary |
| お預かり致します | 預かる | Humble → Polite | auxiliary |
| お待たせいたしました | 待つ | Causative → Humble → PolitePast | auxiliary |
| お送りいただきました | 送る | Humble → PolitePast | auxiliary |
| お読みいただけます | 読む | Humble → Potential → Polite | auxiliary |
| お読みいただきたい | 読む | Humble → Desiderative | auxiliary |
| お待ち頂く | 待つ | Humble | auxiliary |
| お詫び申し上げます | 詫びる | Humble → Polite | auxiliary |
| お待ち願います | 待つ | Humble → Polite | auxiliary |
| ご出席になります | 出席 | Honorific → Polite | auxiliary |
| ご利用になった | 利用 | Honorific → Past | auxiliary |
| ご利用になれます | 利用 | Honorific → Potential → Polite | auxiliary |
| ご確認ください | 確認 | Honorific → Imperative | auxiliary |
| ご理解下さい | 理解 | Honorific → Imperative | auxiliary |
| 御理解ください | 理解 | Honorific → Imperative | auxiliary |
| ご検討くださり | 検討 | Honorific → Continuative | auxiliary |
| お約束ください | 約束 | Honorific → Imperative | auxiliary |
| ご心配なさる | 心配 | Honorific | auxiliary |
| ご心配なさいません | 心配 | Honorific → PoliteNegative | auxiliary |
| ご相談します | 相談 | Humble → Polite | auxiliary |
| ご説明いたします | 説明 | Humble → Polite | auxiliary |
| ご説明致します | 説明 | Humble → Polite | auxiliary |
| お電話いたします | 電話 | Humble → Polite | auxiliary |
| ご協力いただき | 協力 | Humble → Continuative | auxiliary |
| ご検討いただけます | 検討 | Humble → Potential → Polite | auxiliary |
| ご確認いただきたい | 確認 | Humble → Desiderative | auxiliary |
| ご報告申し上げます | 報告 | Humble → Polite | auxiliary |
| ご確認願います | 確認 | Humble → Polite | auxiliary |

## Additional colloquial and literary forms

| Form | Lemma | Steps | Rules |
|---|---|---|---|
| 行こっか | 行く | Volitional | auxiliary |
| 食べよっか | 食べる | Volitional | auxiliary |
| しよっか | する | Volitional | auxiliary |
| 来よっか | 来る | Volitional | auxiliary |
| 行きましょっか | 行く | PoliteVolitional | auxiliary |
| いらっしゃいましょっか | いらっしゃる | PoliteVolitional | auxiliary |
| 食べましたら | 食べる | PastConditional | connective |
| 行きましたら | 行く | PastConditional | connective |
| いらっしゃいましたら | いらっしゃる | PastConditional | connective |
| 食べますれば | 食べる | Conditional | connective |
| 高くあります | 高い | Polite | — |
| 高くありました | 高い | PolitePast | — |
| 高くありまして | 高い | PoliteTe | — |
| 高くありましたら | 高い | PastConditional | connective |
| 高くありましょう | 高い | PoliteVolitional | — |
| 食べませんかった | 食べる | PoliteNegativePast | auxiliary |
| 食べますまい | 食べる | NegativeVolitional | auxiliary |
| 勉強せられる | 勉強 | Passive | — |
| 勉強せさせる | 勉強 | Causative | — |
| 論ざれる | 論ずる | Passive | — |
| 言わんばかり | 言う | Appearance | auxiliary |
| せんばかり | する | Appearance | auxiliary |
| 行かんとする | 行く | Volitional | auxiliary |
| 行かんとしている | 行く | Volitional → Progressive | auxiliary |
| 行かんとした | 行く | Volitional → Past | auxiliary |
| せんとする | する | Volitional | auxiliary |
| 為た | 為る | Past | — |
| 為て | 為る | Te | — |
| 為ない | 為る | Negative | — |
| 為ます | 為る | Polite | — |
| 為れる | 為る | Passive | — |
| 為せる | 為る | Causative | — |
| 為よう | 為る | Volitional | — |
| 為れば | 為る | Conditional | connective |
| 為ず | 為る | NegativeContinuative | stem |
| 為んばかり | 為る | Appearance | auxiliary |
| 恋うた | 恋う | Past | — |
| 給うて | 給う | Te | — |
| のたもうた | 宣う | Past | — |
| たもうて | 給う | Te | — |
| 仰有います | 仰有る | Polite | — |
| 寂し気 | 寂しい | Seeming | auxiliary |

## No matches

No words match, even with all rule groups enabled, including Kansai.

| Query | Why |
|---|---|
| 猫ました | 猫 is a noun and cannot take ます |
| あらない | The negative of ある is ない. There is no form あらない |
| 有らない | The same case in kanji |
| 行いた | The past tense of 行く is 行った |
| 行いて | The te-form of 行く is 行って |
| 行いている | The same error inside ている |
| 行いちゃう | The same error inside ちゃう |
| 問った | 問う keeps う in the past form 問うた |
| 問って | The te-form of 問う is 問うて |
| 問っている | The same error inside ている |
| ゆいた | The past tense of ゆく is ゆった |
| 厭った | 厭う keeps う in the past form 厭うた |
| 恋った | 恋う keeps う in the past form 恋うた |
| い気 | A one-kana stem cannot take -気 |
| よう | Short よう is not analyzed as a Kansai adverb derived from よい |
| いかった | The past tense of いい is よかった |
| いくない | The negative of いい is よくない |
| いかろう | The conjectural form of いい is よかろう |
| いくって | The te-form of いい is よくって |
| いがる | いい cannot take -がる |
| いみ | A one-kana stem cannot take -み |
| いめ | A one-kana stem cannot take -め |
| いからず | いい cannot take -からず |
| 食べましたです | です cannot follow ました |
| 食べるました | ます attaches to the stem 食べ |
| 食べられさせる | The passive follows the causative, as in させられる |
| 話さされる | Verbs ending in -す take the full causative-passive, as in 話させられる |
| ｶｷﾏｼﾀ | Half-width katakana requires normalization, which is disabled here |
| unknown | Latin text |
| 食べますだろう | だろう cannot follow ます |
| 食べてだろう | だろう cannot follow the te-form |
| 高くてだろう | The same applies to an adjective |
| 高くてです | です cannot follow the te-form |
| 食べるだろうだろう | Repeated だろう |
| 猫し | 猫 is not a する noun |
| 書きず | ず attaches to the -a stem, as in 書かず |
| 高かず | I-adjectives cannot take -ず |
| 高す | The short causative applies only to verbs |
| 食べそうそう | Repeated そう |
| 猫すれば | 猫 is not a する noun |
| 高けば | The conditional of 高い is 高ければ |
| 猫じゃ | じゃ as a contraction of ては follows only a verb |
| 書けばば | Repeated ば |
| 食べればだろう | だろう cannot follow ば |
| 猫さ | -さ forms nouns only from adjectives |
| 書きまい | まい attaches to 書く, giving 書くまい |
| 猫へん | 猫 is not a verb |
| 書くへん | へん attaches to 書か or 書け |
| 食べんくない | -ん cannot take the negative ending -くない |
| 食べへんくない | -へん cannot take the negative ending -くない |
| 高ぬ | ぬ applies only to verbs |
| 書いてみるみる | Repeated みる |
| 読みゃ | Only -りゃ and -きゃ are analyzed as contracted godan forms. Ordinary words also end in -しゃ, -みゃ, and -にゃ, as in でんしゃ |
| 読みになる | The verb plus になる needs お to form a keigo construction |
| 書きください | The verb plus ください needs お to form a keigo construction |
| 持ちします | The verb plus する needs お to form a keigo construction |
| 確認くださる | A suru stem plus くださる needs ご, 御, or お to form a keigo construction |
| おなじです | Hiragana after お does not trigger お〜です keigo or reduce to 詰る |
| おわりになる | Hiragana after お does not trigger お〜になる keigo or reduce to 割る |
| ごくする | Hiragana after ご does not trigger ご〜する keigo |

## No full-span analysis

A word may match part of the query. These cases reject an analysis of the full query. If the row specifies a lemma, the harness checks only that lemma.

| Query | Lemma | Why |
|---|---|---|
| 猫くありません | — | 猫 is not an adjective |
| 食べくありません | — | Verbs have no adjective form in -く |
| 猫させている | — | 猫 is not a verb |
| あらないでください | ある | ある has no negative stem あら |
| 待っていてくる | 待つ | ている is outside other te-constructions. This is the te-form of 待っている plus くる |
| 勉強せんし | 勉強 | ん ends the word. The following し is a particle |
| みんな | 見る | Prohibitive -んな requires a stem longer than one kana to avoid matches such as みんな, そんな, and あんな |
| 忘れられんな | 忘れる | Prohibitive -んな cannot stack on the potential-passive form. This is 忘れられん plus な |
| よめ | よい | A one-kana adjective stem cannot take -め. This is the imperative of 読む |
| いかれ | いい | いい cannot take -かれ. This is a passive stem of 行く |
| よっ | よい | A one-mora kana stem cannot take exclamatory -っ |
| おそいです | 添う | This is 遅い + AdjectivePolite. 添う is a false keigo match |
| が出来た | 臥する | 出来る → する requires a kanji or katakana suru stem and cannot absorb the particle が |
| 出来るだろう | する | Standalone 出来る does not reduce to する through Potential |
| 出来たみ | 出来る | -み attaches only to a base adjective and cannot extend the Desiderative 出来たい |
| でたっ | 出る | Exclamatory -っ cannot extend the Desiderative in でたい → 出る |
