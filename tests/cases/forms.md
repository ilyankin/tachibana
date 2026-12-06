# Словоформы

Тест `tests/cases/forms.rs` проверяет каждую строку этого файла: ищет форму целиком, без контекста предложения, в словаре из раздела «Словарь». Как читать столбцы, написано в [README тестов](../README.md#inflections).

## Словарь

| Слово | Чтение | Класс |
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

## Основные спряжения

| Форма | Лемма | Шаги | Правила |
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
| 論ずるだろう | 論ずる | Conjectural | расширенные |
| 論じ | 論ずる | Continuative | основы |
| 論ぜず | 論ずる | NegativeContinuative | основы |
| 論じそう | 論ずる | Appearance | основы |
| 論ずれば | 論ずる | Conditional | связки |
| 論ずりゃ | 論ずる | ContractedConditional | связки |
| 論じたら | 論ずる | PastConditional | связки |
| 論じたり | 論ずる | Representative | связки |
| 論じちゃ | 論ずる | ContractedTeWa | связки |
| 論じながら | 論ずる | Simultaneous | связки |
| 論じすぎた | 論ずる | Excessive → Past | связки |
| 論じなさい | 論ずる | PoliteImperative | вспомогательные |
| 論ぜぬ | 論ずる | ClassicalNegative | вспомогательные |
| 論ぜざる | 論ずる | ClassicalNegative | вспомогательные |
| 論ぜねば | 論ずる | Conditional | вспомогательные |
| 論ぜん | 論ずる | Negative | вспомогательные |
| 論ずるまい | 論ずる | NegativeVolitional | вспомогательные |
| 論じないでください | 論ずる | NegativeRequest | вспомогательные |
| 論じてください | 論ずる | PoliteRequest | вспомогательные |
| 論じてみた | 論ずる | Attempt → Past | вспомогательные |
| 論じてきた | 論ずる | DirectionalToward → Past | вспомогательные |
| 論ずんな | 論ずる | Prohibitive | вспомогательные |
| 論じへん | 論ずる | KansaiNegative | кансай |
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

## Залоги, желание, приказ и ている

| Форма | Лемма | Шаги | Правила |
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

## Длинные цепочки

Пять и шесть шагов от словарной формы (решение 0020).

| Форма | Лемма | Шаги | Правила |
|---|---|---|---|
| 食べさせられたくなかった | 食べる | Causative → Passive → Desiderative → Negative → Past | — |
| 食べさせられたくなかったです | 食べる | Causative → Passive → Desiderative → Negative → Past → AdjectivePolite | — |
| 食べたがらなかっただろう | 食べる | Desiderative → ApparentDesire → Negative → Past → Conjectural | расширенные |

## Вежливые формы

| Форма | Лемма | Шаги | Правила |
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

## Почтительные глаголы

Основа на -い перед ます и в повелительной форме.

| Форма | Лемма | Шаги | Правила |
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

## ておる и te-конструкции над каузативом и пассивом

| Форма | Лемма | Шаги | Правила |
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

## te-конструкция над te-конструкцией и над たがる

Решение 0026.

| Форма | Лемма | Шаги | Правила |
|---|---|---|---|
| 食べてしまっている | 食べる | Completion → Progressive | — |
| 読んでしまっていた | 読む | Completion → Progressive → Past | — |
| 食べておいてしまった | 食べる | Preparation → Completion → Past | — |
| 書いてみている | 書く | Attempt → Progressive | — |
| 食べたがっている | 食べる | Desiderative → ApparentDesire → Progressive | расширенные |

## Отрицательная те-форма и te-конструкции над ней

`ないで` — те-форма `ない`, поэтому под `ないでいる` и `ないでおく` стоит только отрицание (решение 0028).

| Форма | Лемма | Шаги | Правила |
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

## Отрицательная просьба

Один шаг от словарной формы (решение 0023). Без глагола впереди ないでください остаётся просьбой глагола 薙ぐ: какой глагол стоит перед ない, решает контекст предложения.

| Форма | Лемма | Шаги | Правила |
|---|---|---|---|
| 食べないでください | 食べる | NegativeRequest | — |
| 食べないで下さい | 食べる | NegativeRequest | — |
| 書かないでください | 書く | NegativeRequest | — |
| 泳がないでください | 泳ぐ | NegativeRequest | — |
| しないでください | する | NegativeRequest | — |
| 来ないでください | 来る | NegativeRequest | — |
| こないでください | 来る | NegativeRequest | — |
| ないでください | 薙ぐ | PoliteRequest | — |

## Предположение и たがる

| Форма | Лемма | Шаги | Правила |
|---|---|---|---|
| 食べたがる | 食べる | Desiderative → ApparentDesire | расширенные |
| 食べたがった | 食べる | Desiderative → ApparentDesire → Past | расширенные |
| 食べたがらない | 食べる | Desiderative → ApparentDesire → Negative | расширенные |
| 食べたがらなかった | 食べる | Desiderative → ApparentDesire → Negative → Past | расширенные |
| 買いたがる | 買う | Desiderative → ApparentDesire | расширенные |
| したがる | する | Desiderative → ApparentDesire | расширенные |
| 来たがる | 来る | Desiderative → ApparentDesire | расширенные |
| 寒がる | 寒い | ApparentDesire | расширенные |
| 怖がっていた | 怖い | ApparentDesire → Progressive → Past | расширенные |
| 食べるだろう | 食べる | Conjectural | расширенные |
| 食べただろう | 食べる | Past → Conjectural | расширенные |
| 食べないだろう | 食べる | Negative → Conjectural | расширенные |
| 食べなかったでしょう | 食べる | Negative → Past → Conjectural | расширенные |
| 書いただろう | 書く | Past → Conjectural | расширенные |
| 高かったでしょう | 高い | Past → Conjectural | расширенные |
| 高かったろう | 高い | Past → Conjectural | расширенные |
| 高かったろ | 高い | Past → Conjectural | расширенные |
| 食べただろ | 食べる | Past → Conjectural | расширенные |
| 食べるでしょ | 食べる | Conjectural | расширенные |
| 高かろう | 高い | Conjectural | расширенные |
| よかろう | よい | Conjectural | расширенные |
| 食べなかろう | 食べる | Negative → Conjectural | расширенные |
| 高くないだろう | 高い | Negative → Conjectural | расширенные |
| 書かんだろう | 書く | Negative → Conjectural | вспомогательные |

## Основы, -く, -ず, -そう и короткий каузатив

| Форма | Лемма | Шаги | Правила |
|---|---|---|---|
| 食べ | 食べる | Continuative | основы |
| 書き | 書く | Continuative | основы |
| 話し | 話す | Continuative | основы |
| 勉強し | 勉強 | Continuative | основы |
| おくれ | 遅れる | Continuative | основы |
| よみ | 読む | Continuative | основы |
| 来 | 来る | Continuative | основы |
| 書かれ | 書く | Passive → Continuative | основы |
| 食べられ | 食べる | Passive → Continuative | основы |
| 高く | 高い | Adverbial | основы |
| 食べたく | 食べる | Desiderative → Adverbial | основы |
| 食べなく | 食べる | Negative → Adverbial | основы |
| 食べず | 食べる | NegativeContinuative | основы |
| 書かず | 書く | NegativeContinuative | основы |
| せず | する | NegativeContinuative | основы |
| 勉強せず | 勉強 | NegativeContinuative | основы |
| 書かれず | 書く | Passive → NegativeContinuative | основы |
| 高き | 高い | Attributive | основы |
| よき | よい | Attributive | основы |
| 食べそう | 食べる | Appearance | основы |
| 書きそう | 書く | Appearance | основы |
| 高そう | 高い | Appearance | основы |
| よさそう | よい | Appearance | основы |
| 食べなさそう | 食べる | Negative → Appearance | основы |
| 買わす | 買う | ShortCausative | основы |
| 死なす | 死ぬ | ShortCausative | основы |
| 食べさす | 食べる | ShortCausative | основы |
| 買わした | 買う | ShortCausative → Past | основы |
| 勉強さす | 勉強 | ShortCausative | основы |
| 勉強さした | 勉強 | ShortCausative → Past | основы |
| 来さす | 来る | ShortCausative | основы |
| 論じさす | 論ずる | ShortCausative | основы |

## Связки: -ば, -たら, -たり, -ちゃ, -ながら, -すぎる

| Форма | Лемма | Шаги | Правила |
|---|---|---|---|
| 書けば | 書く | Conditional | связки |
| 行けば | 行く | Conditional | связки |
| 食べれば | 食べる | Conditional | связки |
| すれば | する | Conditional | связки |
| 勉強すれば | 勉強 | Conditional | связки |
| 来れば | 来る | Conditional | связки |
| 高ければ | 高い | Conditional | связки |
| 食べなければ | 食べる | Negative → Conditional | связки |
| 食べたら | 食べる | PastConditional | связки |
| 書いたら | 書く | PastConditional | связки |
| 読んだら | 読む | PastConditional | связки |
| 行ったら | 行く | PastConditional | связки |
| したら | する | PastConditional | связки |
| 高かったら | 高い | PastConditional | связки |
| 食べたり | 食べる | Representative | связки |
| 遊んだり | 遊ぶ | Representative | связки |
| 高かったり | 高い | Representative | связки |
| 食べちゃ | 食べる | ContractedTeWa | связки |
| 読んじゃ | 読む | ContractedTeWa | связки |
| 書いちゃ | 書く | ContractedTeWa | связки |
| 高くちゃ | 高い | ContractedTeWa | связки |
| 書かなくちゃ | 書く | Negative → ContractedTeWa | связки |
| 食べなくちゃ | 食べる | Negative → ContractedTeWa | связки |
| しなくちゃ | する | Negative → ContractedTeWa | связки |
| 来なくちゃ | 来る | Negative → ContractedTeWa | связки |
| 高くなくちゃ | 高い | Negative → ContractedTeWa | связки |
| 食べながら | 食べる | Simultaneous | связки |
| 書きながら | 書く | Simultaneous | связки |
| しながら | する | Simultaneous | связки |
| 食べつつ | 食べる | Simultaneous | связки |
| 書きつつ | 書く | Simultaneous | связки |
| しつつ | する | Simultaneous | связки |
| 食べすぎる | 食べる | Excessive | связки |
| 食べすぎた | 食べる | Excessive → Past | связки |
| 食べ過ぎる | 食べる | Excessive | связки |
| 書きすぎ | 書く | Excessive → Continuative | связки |
| 高すぎる | 高い | Excessive | связки |
| よさすぎる | よい | Excessive | связки |
| 食べりゃ | 食べる | ContractedConditional | связки |
| 書きゃ | 書く | ContractedConditional | связки |
| すりゃ | する | ContractedConditional | связки |
| 高けりゃ | 高い | ContractedConditional | связки |
| 高きゃ | 高い | ContractedConditional | связки |
| 食べなきゃ | 食べる | Negative → ContractedConditional | связки |

## Вспомогательные глаголы и суффиксы

| Форма | Лемма | Шаги | Правила |
|---|---|---|---|
| 食べちまう | 食べる | Completion | вспомогательные |
| 読んじまった | 読む | Completion → Past | вспомогательные |
| 食べちった | 食べる | Completion → Past | вспомогательные |
| 死んじった | 死ぬ | Completion → Past | вспомогательные |
| 食べなさい | 食べる | PoliteImperative | вспомогательные |
| 書きなさい | 書く | PoliteImperative | вспомогательные |
| しなさい | する | PoliteImperative | вспомогательные |
| 見たまえ | 見る | PoliteImperative | вспомогательные |
| 書き給え | 書く | PoliteImperative | вспомогательные |
| 勉強したまえ | 勉強 | PoliteImperative | вспомогательные |
| 忘れがち | 忘れる | Tendency | вспомогательные |
| 忘れられがち | 忘れる | Passive → Tendency | вспомогательные |
| 開けっぱなし | 開ける | LeftAsIs | вспомогательные |
| 開けっ放し | 開ける | LeftAsIs | вспомогательные |
| 書きっぱなし | 書く | LeftAsIs | вспомогательные |
| 食べませんで | 食べる | PoliteNegativeTe | вспомогательные |
| 知りませんで | 知る | PoliteNegativeTe | вспомогательные |
| しませんで | する | PoliteNegativeTe | вспомогательные |
| いらっしゃいませんで | いらっしゃる | PoliteNegativeTe | вспомогательные |
| ございませんで | ござる | PoliteNegativeTe | вспомогательные |
| 食べずに | 食べる | NegativeContinuative | вспомогательные |
| 書かずに | 書く | NegativeContinuative | вспомогательные |
| せずに | する | NegativeContinuative | вспомогательные |
| 勉強せずに | 勉強 | NegativeContinuative | вспомогательные |
| 来ずに | 来る | NegativeContinuative | вспомогательные |
| 食べやすい | 食べる | Easy | вспомогательные |
| 食べやすかった | 食べる | Easy → Past | вспомогательные |
| 食べやすくない | 食べる | Easy → Negative | вспомогательные |
| 食べやすさ | 食べる | Easy → Nominalized | вспомогательные |
| 食べやすすぎる | 食べる | Easy → Excessive | вспомогательные |
| 見られやすい | 見る | Passive → Easy | вспомогательные |
| 読みにくい | 読む | Hard | вспомогательные |
| 読みにくかった | 読む | Hard → Past | вспомогательные |
| 言いづらい | 言う | Hard | вспомогательные |
| 信じがたい | 信ずる | Hard | вспомогательные |
| 食べさせにくい | 食べる | Causative → Hard | вспомогательные |
| 書かぬ | 書く | ClassicalNegative | вспомогательные |
| 食べぬ | 食べる | ClassicalNegative | вспомогательные |
| せぬ | する | ClassicalNegative | вспомогательные |
| 書かざる | 書く | ClassicalNegative | вспомогательные |
| 書かねば | 書く | Conditional | вспомогательные |
| 食べねば | 食べる | Conditional | вспомогательные |
| せねば | する | Conditional | вспомогательные |
| 書かん | 書く | Negative | вспомогательные |
| 食べん | 食べる | Negative | вспомогательные |
| 勉強せん | 勉強 | Negative | вспомогательные |
| 知らんかった | 知る | Negative → Past | вспомогательные |
| 食べんかった | 食べる | Negative → Past | вспомогательные |
| 知らんかったら | 知る | Negative → PastConditional | вспомогательные |
| 知らんかったです | 知る | Negative → Past → AdjectivePolite | вспомогательные |
| 行くまい | 行く | NegativeVolitional | вспомогательные |
| 食べまい | 食べる | NegativeVolitional | вспомогательные |
| 食べるまい | 食べる | NegativeVolitional | вспомогательные |
| すまい | する | NegativeVolitional | вспомогательные |
| 勉強すまい | 勉強 | NegativeVolitional | вспомогательные |
| こまい | 来る | NegativeVolitional | вспомогательные |
| 来まい | 来る | NegativeVolitional | вспомогательные |
| 論じまい | 論ずる | NegativeVolitional | вспомогательные |
| 論ぜまい | 論ずる | NegativeVolitional | вспомогательные |
| 食べるべき | 食べる | Obligation | вспомогательные |
| 行くべし | 行く | Obligation | вспомогательные |
| 来るべく | 来る | Obligation | вспомогательные |
| すべき | する | Obligation | вспомогательные |
| 勉強すべき | 勉強 | Obligation | вспомогательные |
| 論ずべき | 論ずる | Obligation | вспомогательные |
| 食べておくべき | 食べる | Preparation → Obligation | вспомогательные |
| 高くって | 高い | Te | вспомогательные |
| 食べなくって | 食べる | Negative → Te | вспомогательные |
| 高さ | 高い | Nominalized | вспомогательные |
| よさ | よい | Nominalized | вспомогательные |
| 深み | 深い | Nominalized | вспомогательные |
| 重み | 重い | Nominalized | вспомогательные |
| 大きめ | 大きい | Degree | вспомогательные |
| 高め | 高い | Degree | вспомогательные |
| はやめ | 早い | Degree | вспомогательные |
| 遠からず | 遠い | ClassicalNegative | вспомогательные |
| 高からぬ | 高い | ClassicalNegative | вспомогательные |
| 遅かれ | 遅い | Imperative | вспомогательные |
| 早かれ | 早い | Imperative | вспомогательные |
| よかれ | よい | Imperative | вспомогательные |
| 美しゅう | 美しい | Adverbial | вспомогательные |
| 嬉しゅう | 嬉しい | Adverbial | вспомогательные |
| 高うございます | 高い | AdjectivePolite | вспомогательные |
| たこうございます | 高い | AdjectivePolite | вспомогательные |
| 美しゅうございます | 美しい | AdjectivePolite | вспомогательные |
| 大きゅうございます | 大きい | AdjectivePolite | вспомогательные |
| 高うございました | 高い | PolitePast | вспомогательные |
| 高うございません | 高い | PoliteNegative | вспомогательные |
| 高くございません | 高い | PoliteNegative | вспомогательные |
| 食べたくございません | 食べる | Desiderative → PoliteNegative | вспомогательные |
| かわいげ | かわいい | Seeming | вспомогательные |
| 食べやがる | 食べる | Contemptuous | вспомогательные |
| 書きやがった | 書く | Contemptuous → Past | вспомогательные |
| 食べてください | 食べる | PoliteRequest | вспомогательные |
| 読んでください | 読む | PoliteRequest | вспомогательные |
| 書いて下さい | 書く | PoliteRequest | вспомогательные |
| 食べてみる | 食べる | Attempt | вспомогательные |
| 書いてみた | 書く | Attempt → Past | вспомогательные |
| 読んで見る | 読む | Attempt | вспомогательные |
| 食べていく | 食べる | DirectionalAway | вспомогательные |
| 買っていった | 買う | DirectionalAway → Past | вспомогательные |
| 食べてく | 食べる | DirectionalAway | вспомогательные |
| 買ってった | 買う | DirectionalAway → Past | вспомогательные |
| 読んでく | 読む | DirectionalAway | вспомогательные |
| 食べてくる | 食べる | DirectionalToward | вспомогательные |
| 買ってきた | 買う | DirectionalToward → Past | вспомогательные |
| 食べて来た | 食べる | DirectionalToward → Past | вспомогательные |
| 食べてあげる | 食べる | Benefactive | вспомогательные |
| 書いてあげた | 書く | Benefactive → Past | вспомогательные |
| 読んでやる | 読む | Benefactive | вспомогательные |
| 書いてくれる | 書く | FavorReceived | вспомогательные |
| 食べてくれた | 食べる | FavorReceived → Past | вспомогательные |
| 書いてくれ | 書く | FavorReceived → Imperative | вспомогательные |
| 書いてくださった | 書く | FavorReceived → Past | вспомогательные |
| 買ってきてくださった | 買う | DirectionalToward → FavorReceived → Past | вспомогательные |
| 書いてくれてる | 書く | FavorReceived → Progressive | вспомогательные |
| 書いてもらう | 書く | FavorAsked | вспомогательные |
| 読んでもらった | 読む | FavorAsked → Past | вспомогательные |
| 書いて貰った | 書く | FavorAsked → Past | вспомогательные |
| 書いてもらえる | 書く | FavorAsked → Potential | вспомогательные |
| 読んで貰えなかった | 読む | FavorAsked → Potential → Negative → Past | вспомогательные |
| 食べていただく | 食べる | FavorAsked | вспомогательные |
| 書いて頂いた | 書く | FavorAsked → Past | вспомогательные |
| 書いてある | 書く | Resultative | вспомогательные |
| 書いてあった | 書く | Resultative → Past | вспомогательные |
| 食べてほしい | 食べる | Desiderative | вспомогательные |
| 来てほしかった | 来る | Desiderative → Past | вспомогательные |
| 読んで欲しい | 読む | Desiderative | вспомогательные |
| 食べないでほしい | 食べる | Negative → Desiderative | вспомогательные |
| 行かないでくれる | 行く | Negative → FavorReceived | вспомогательные |
| 行かないでくれ | 行く | Negative → FavorReceived → Imperative | вспомогательные |
| 行かないでくださった | 行く | Negative → FavorReceived → Past | вспомогательные |
| 書きやしない | 書く | EmphaticNegative | вспомогательные |
| 食べやしない | 食べる | EmphaticNegative | вспомогательные |
| 来やしない | 来る | EmphaticNegative | вспомогательные |
| 書きやしなかった | 書く | EmphaticNegative → Past | вспомогательные |
| 書きやしません | 書く | EmphaticNegative | вспомогательные |

## Разговорные формы

Звуковые слияния разговорной речи: -ねえ вместо -ない, -ん- вместо ら/れ перед な, запрет -んな. Источник правил — `japanese-transforms.js` Yomitan (`-え`, `n-slang`, `imperative negative slang`).

| Форма | Лемма | Шаги | Правила |
|---|---|---|---|
| 知らねえ | 知る | Negative → SoundChange | вспомогательные |
| 知らねぇ | 知る | Negative → SoundChange | вспомогательные |
| すげえ | すごい | SoundChange | вспомогательные |
| たけえ | 高い | SoundChange | вспомогательные |
| おせえ | 遅い | SoundChange | вспомогательные |
| おめえ | 重い | SoundChange | вспомогательные |
| おもしれえ | 面白い | SoundChange | вспомогательные |
| うぜえ | うざい | SoundChange | вспомогательные |
| はええ | 早い | SoundChange | вспомогательные |
| しつけえ | しつこい | SoundChange | вспомогательные |
| ふてえ | 太い | SoundChange | вспомогательные |
| わりい | 悪い | SoundChange | вспомогательные |
| わりぃ | 悪い | SoundChange | вспомогательные |
| ひきい | 低い | SoundChange | вспомогательные |
| えげえ | えぐい | SoundChange | вспомогательные |
| しびい | 渋い | SoundChange | вспомогательные |
| 食べてえ | 食べる | Desiderative → SoundChange | вспомогательные |
| 分かんない | 分かる | Negative → NContraction | вспомогательные |
| 分かんなかった | 分かる | Negative → NContraction → Past | вспомогательные |
| 分かんなくて | 分かる | Negative → NContraction → Te | вспомогательные |
| 分かんなければ | 分かる | Negative → NContraction → Conditional | вспомогательные |
| 分かんなかったら | 分かる | Negative → NContraction → PastConditional | вспомогательные |
| 分かんないです | 分かる | Negative → NContraction → AdjectivePolite | вспомогательные |
| 分かんないだろう | 分かる | Negative → NContraction → Conjectural | вспомогательные |
| つまんなかった | つまらない | NContraction → Past | вспомогательные |
| 食べらんない | 食べる | Potential → Negative → NContraction | вспомогательные |
| 食べらんなかった | 食べる | Potential → Negative → NContraction → Past | вспомогательные |
| 帰んなさい | 帰る | PoliteImperative → NContraction | вспомогательные |
| 分かんねえ | 分かる | Negative → NContraction → SoundChange | вспомогательные |
| すごっ | すごい | SoundChange | вспомогательные |
| 高っ | 高い | SoundChange | вспомогательные |
| 暑っ | 暑い | SoundChange | вспомогательные |
| おいしっ | 美味しい | SoundChange | вспомогательные |
| 笑ってやがる | 笑う | Contemptuous | вспомогательные |
| 笑ってやがった | 笑う | Contemptuous → Past | вспомогательные |
| 読んでやがる | 読む | Contemptuous | вспомогательные |
| 食べてやがった | 食べる | Contemptuous → Past | вспомогательные |
| 来てやがる | 来る | Contemptuous | вспомогательные |
| 騙されやがった | 騙す | Passive → Contemptuous → Past | вспомогательные |
| 待たせやがった | 待つ | Causative → Contemptuous → Past | вспомогательные |
| 騙されてやがる | 騙す | Passive → Contemptuous | вспомогательные |
| 待っていらっしゃる | 待つ | Progressive | вспомогательные |
| 待っていらっしゃいます | 待つ | Progressive → Polite | вспомогательные |
| 待っていらっしゃいました | 待つ | Progressive → PolitePast | вспомогательные |
| 待っていらっしゃいません | 待つ | Progressive → PoliteNegative | вспомогательные |
| 待っていらっしゃった | 待つ | Progressive → Past | вспомогательные |
| 読んでいらっしゃいます | 読む | Progressive → Polite | вспомогательные |
| 食べてらっしゃる | 食べる | Progressive | вспомогательные |
| 食べてらっしゃいます | 食べる | Progressive → Polite | вспомогательные |
| 食べてらっしゃいました | 食べる | Progressive → PolitePast | вспомогательные |
| 食べてらっしゃいません | 食べる | Progressive → PoliteNegative | вспомогательные |
| 食べてらっしゃった | 食べる | Progressive → Past | вспомогательные |
| 読んでらっしゃいます | 読む | Progressive → Polite | вспомогательные |
| 来てらっしゃいます | 来る | Progressive → Polite | вспомогательные |
| 忘れんな | 忘れる | Prohibitive | вспомогательные |
| 帰んな | 帰る | Prohibitive | вспомогательные |
| すんな | する | Prohibitive | вспомогательные |
| 待たせんな | 待つ | Causative → Prohibitive | вспомогательные |
| 見んな | 見る | Prohibitive | вспомогательные |

## Кансайские формы

| Форма | Лемма | Шаги | Правила |
|---|---|---|---|
| 食べへん | 食べる | KansaiNegative | кансай |
| 食べへんかった | 食べる | KansaiNegative → Past | кансай |
| 食べへんかったら | 食べる | KansaiNegative → PastConditional | кансай |
| 食べへんです | 食べる | KansaiNegative → AdjectivePolite | кансай |
| 書かへん | 書く | KansaiNegative | кансай |
| 書かへんかった | 書く | KansaiNegative → Past | кансай |
| 書けへん | 書く | KansaiNegative | кансай |
| せえへん | する | KansaiNegative | кансай |
| せえへんかった | する | KansaiNegative → Past | кансай |
| けえへん | 来る | KansaiNegative | кансай |
| 来ひん | 来る | KansaiNegative | кансай |
| 知っとる | 知る | Progressive | кансай |
| 食べとる | 食べる | Progressive | кансай |
| 読んどる | 読む | Progressive | кансай |
| 書いとった | 書く | Progressive → Past | кансай |
| 食べてまう | 食べる | Completion | кансай |
| 読んでまった | 読む | Completion → Past | кансай |
| 買ったる | 買う | Benefactive | кансай |
| 読んだる | 読む | Benefactive | кансай |
| 見たる | 見る | Benefactive | кансай |
| 書きはる | 書く | Honorific | кансай |
| 書きはった | 書く | Honorific → Past | кансай |
| 書きはらへん | 書く | Honorific → KansaiNegative | кансай |
| 食べてはる | 食べる | Honorific | кансай |
| 食べてはった | 食べる | Honorific → Past | кансай |
| 食べよる | 食べる | Progressive | кансай |
| 書きよった | 書く | Progressive → Past | кансай |
| 買うて | 買う | Te | кансай |
| 買うた | 買う | Past | кансай |
| 買うたら | 買う | PastConditional | кансай |
| 買うてへん | 買う | KansaiNegative | кансай |
| 買うてへんかった | 買う | KansaiNegative → Past | кансай |
| こうた | 買う | Past | кансай |
| こうて | 買う | Te | кансай |
| こうたら | 買う | PastConditional | кансай |
| こうてへん | 買う | KansaiNegative | кансай |
| わろうた | 笑う | Past | кансай |
| つこうて | 使う | Te | кансай |
| ゆうた | 言う | Past | кансай |
| ゆうて | 言う | Te | кансай |
| ゆうてへん | 言う | KansaiNegative | кансай |
| たこうて | 高い | Te | кансай |
| たこうない | 高い | Negative | кансай |
| たこうなかった | 高い | Negative → Past | кансай |
| ようて | よい | Te | кансай |
| ようない | よい | Negative | кансай |
| うつくしゅうて | 美しい | Te | кансай |
| うつくしゅうない | 美しい | Negative | кансай |
| おもしろう | 面白い | Adverbial | кансай |

## Вежливые конструкции кеиго (`お〜` / `ご〜`)

Циркумфиксы 尊敬語 (`お〜になる`, `お〜くださる`, `お〜なさる`, `お〜です`, `ご〜になる`, `ご〜くださる`, `ご〜なさる`) и 謙譲語 (`お〜する`, `お〜いたす`, `お〜いただく`, `お〜申し上げる`, `お〜願う`, `ご〜する`, `ご〜いたす`, `ご〜いただく`, `ご〜申し上げる`, `ご〜願う`). Работают только при наличии префикса `お`/`ご`/`御` перед основой на кандзи.

| Форма | Лемма | Шаги | Правила |
|---|---|---|---|
| お読みになる | 読む | Honorific | вспомогательные |
| お読みになります | 読む | Honorific → Polite | вспомогательные |
| お読みになりました | 読む | Honorific → PolitePast | вспомогательные |
| お読みになって | 読む | Honorific → Te | вспомогательные |
| お読みになれる | 読む | Honorific → Potential | вспомогательные |
| お帰りになりました | 帰る | Honorific → PolitePast | вспомогательные |
| お帰りになりません | 帰る | Honorific → PoliteNegative | вспомогательные |
| お掛けください | 掛ける | Honorific → Imperative | вспомогательные |
| お使いください | 使う | Honorific → Imperative | вспомогательные |
| お書きください | 書く | Honorific → Imperative | вспомогательные |
| お書きくださいませ | 書く | Honorific → PoliteImperative | вспомогательные |
| お書きくださり | 書く | Honorific → Continuative | вспомогательные |
| お書きくださった | 書く | Honorific → Past | вспомогательные |
| 御書き下さい | 書く | Honorific → Imperative | вспомогательные |
| お帰りなさる | 帰る | Honorific | вспомогательные |
| お帰りなさい | 帰る | Honorific → Imperative | вспомогательные |
| お帰りなさいませ | 帰る | Honorific → PoliteImperative | вспомогательные |
| お帰り為さいます | 帰る | Honorific → Polite | вспомогательные |
| お帰りです | 帰る | Honorific | вспомогательные |
| お疲れです | 疲れる | Honorific | вспомогательные |
| お疲れでした | 疲れる | Honorific | вспомогательные |
| お済みです | 済む | Honorific | вспомогательные |
| お分かりです | 分かる | Honorific | вспомогательные |
| お持ちします | 持つ | Humble → Polite | вспомогательные |
| お送りします | 送る | Humble → Polite | вспомогательные |
| お待ちしています | 待つ | Humble → Progressive → Polite | вспомогательные |
| お待ちしております | 待つ | Humble → Progressive → Polite | вспомогательные |
| お伝えしたい | 伝える | Humble → Desiderative | вспомогательные |
| お持ちできます | 持つ | Humble → Potential → Polite | вспомогательные |
| お預かりいたします | 預かる | Humble → Polite | вспомогательные |
| お預かり致します | 預かる | Humble → Polite | вспомогательные |
| お待たせいたしました | 待つ | Causative → Humble → PolitePast | вспомогательные |
| お送りいただきました | 送る | Humble → PolitePast | вспомогательные |
| お読みいただけます | 読む | Humble → Potential → Polite | вспомогательные |
| お読みいただきたい | 読む | Humble → Desiderative | вспомогательные |
| お待ち頂く | 待つ | Humble | вспомогательные |
| お詫び申し上げます | 詫びる | Humble → Polite | вспомогательные |
| お待ち願います | 待つ | Humble → Polite | вспомогательные |
| ご出席になります | 出席 | Honorific → Polite | вспомогательные |
| ご利用になった | 利用 | Honorific → Past | вспомогательные |
| ご利用になれます | 利用 | Honorific → Potential → Polite | вспомогательные |
| ご確認ください | 確認 | Honorific → Imperative | вспомогательные |
| ご理解下さい | 理解 | Honorific → Imperative | вспомогательные |
| 御理解ください | 理解 | Honorific → Imperative | вспомогательные |
| ご検討くださり | 検討 | Honorific → Continuative | вспомогательные |
| お約束ください | 約束 | Honorific → Imperative | вспомогательные |
| ご心配なさる | 心配 | Honorific | вспомогательные |
| ご心配なさいません | 心配 | Honorific → PoliteNegative | вспомогательные |
| ご相談します | 相談 | Humble → Polite | вспомогательные |
| ご説明いたします | 説明 | Humble → Polite | вспомогательные |
| ご説明致します | 説明 | Humble → Polite | вспомогательные |
| お電話いたします | 電話 | Humble → Polite | вспомогательные |
| ご協力いただき | 協力 | Humble → Continuative | вспомогательные |
| ご検討いただけます | 検討 | Humble → Potential → Polite | вспомогательные |
| ご確認いただきたい | 確認 | Humble → Desiderative | вспомогательные |
| ご報告申し上げます | 報告 | Humble → Polite | вспомогательные |
| ご確認願います | 確認 | Humble → Polite | вспомогательные |

## Разговорные и книжные формы (дополнительные)

| Форма | Лемма | Шаги | Правила |
|---|---|---|---|
| 行こっか | 行く | Volitional | вспомогательные |
| 食べよっか | 食べる | Volitional | вспомогательные |
| しよっか | する | Volitional | вспомогательные |
| 来よっか | 来る | Volitional | вспомогательные |
| 行きましょっか | 行く | PoliteVolitional | вспомогательные |
| いらっしゃいましょっか | いらっしゃる | PoliteVolitional | вспомогательные |
| 食べましたら | 食べる | PastConditional | связки |
| 行きましたら | 行く | PastConditional | связки |
| いらっしゃいましたら | いらっしゃる | PastConditional | связки |
| 食べますれば | 食べる | Conditional | связки |
| 高くあります | 高い | Polite | — |
| 高くありました | 高い | PolitePast | — |
| 高くありまして | 高い | PoliteTe | — |
| 高くありましたら | 高い | PastConditional | связки |
| 高くありましょう | 高い | PoliteVolitional | — |
| 食べませんかった | 食べる | PoliteNegativePast | вспомогательные |
| 食べますまい | 食べる | NegativeVolitional | вспомогательные |
| 勉強せられる | 勉強 | Passive | — |
| 勉強せさせる | 勉強 | Causative | — |
| 論ざれる | 論ずる | Passive | — |
| 言わんばかり | 言う | Appearance | вспомогательные |
| せんばかり | する | Appearance | вспомогательные |
| 行かんとする | 行く | Volitional | вспомогательные |
| 行かんとしている | 行く | Volitional → Progressive | вспомогательные |
| 行かんとした | 行く | Volitional → Past | вспомогательные |
| せんとする | する | Volitional | вспомогательные |
| 為た | 為る | Past | — |
| 為て | 為る | Te | — |
| 為ない | 為る | Negative | — |
| 為ます | 為る | Polite | — |
| 為れる | 為る | Passive | — |
| 為せる | 為る | Causative | — |
| 為よう | 為る | Volitional | — |
| 為れば | 為る | Conditional | связки |
| 為ず | 為る | NegativeContinuative | основы |
| 為んばかり | 為る | Appearance | вспомогательные |
| 恋うた | 恋う | Past | — |
| 給うて | 給う | Te | — |
| のたもうた | 宣う | Past | — |
| たもうて | 給う | Te | — |
| 仰有います | 仰有る | Polite | — |
| 寂し気 | 寂しい | Seeming | вспомогательные |

## Не находит

Ни одного слова, даже со всеми группами правил, включая кансайскую.

| Запрос | Почему |
|---|---|
| 猫ました | 猫 — существительное, ます к нему не присоединяется |
| あらない | отрицание ある — ない, формы あらない нет |
| 有らない | то же в записи кандзи |
| 行いた | прошедшее время 行く — 行った |
| 行いて | те-форма 行く — 行って |
| 行いている | та же ошибка внутри ている |
| 行いちゃう | та же ошибка внутри ちゃう |
| 問った | 問う спрягается через う: 問うた |
| 問って | те-форма 問う — 問うて |
| 問っている | та же ошибка внутри ている |
| ゆいた | прошедшее время ゆく — ゆった |
| 厭った | 厭う спрягается через う: 厭うた |
| 恋った | 恋う спрягается через う: 恋うた |
| い気 | основа из одного знака каны не принимает -気 |
| よう | краткое よう не разбирается как кансайское наречие от よい |
| いかった | прошедшее время いい — よかった |
| いくない | отрицание いい — よくない |
| いかろう | предположение いい — よかろう |
| いくって | те-форма いい — よくって |
| いがる | いい не принимает -がる |
| いみ | основа из одного знака каны не принимает -み |
| いめ | основа из одного знака каны не принимает -め |
| いからず | いい не принимает -からず |
| 食べましたです | です после ました не ставится |
| 食べるました | ます присоединяется к основе 食べ |
| 食べられさせる | каузатив не надевается на пассив, порядок обратный: させられる |
| 話さされる | у глаголов на -す нет короткого каузатива-пассива, только 話させられる |
| ｶｷﾏｼﾀ | полуширинную катакану ищет только нормализация, здесь она выключена |
| unknown | латиница |
| 食べますだろう | だろう не ставится после ます |
| 食べてだろう | だろう не ставится после те-формы |
| 高くてだろう | то же у прилагательного |
| 高くてです | です не ставится после те-формы |
| 食べるだろうだろう | だろう дважды |
| 猫し | 猫 — не する-существительное |
| 書きず | ず присоединяется к основе на -а: 書かず |
| 高かず | у い-прилагательного нет -ず |
| 高す | короткий каузатив бывает только у глаголов |
| 食べそうそう | そう дважды |
| 猫すれば | 猫 — не する-существительное |
| 高けば | условная форма 高い — 高ければ |
| 猫じゃ | じゃ как сокращение ては бывает только после глагола |
| 書けばば | ば дважды |
| 食べればだろう | だろう не ставится после ば |
| 猫さ | -さ образует существительное только от прилагательных |
| 書きまい | まい присоединяется к 書く: 書くまい |
| 猫へん | 猫 — не глагол |
| 書くへん | へん присоединяется к 書か или 書け |
| 食べんくない | -ん не принимает отрицание -くない |
| 食べへんくない | -へん не принимает отрицание -くない |
| 高ぬ | ぬ бывает только у глаголов |
| 書いてみるみる | みる дважды |
| 読みゃ | из сокращённых -ゃ у годан-глаголов читаются только -りゃ и -きゃ: на -しゃ, -みゃ, -にゃ кончаются обычные слова (でんしゃ) |
| 読みになる | без префикса お глагол + になる не является конструкцией кеиго |
| 書きください | без префикса お глагол + ください не является конструкцией кеиго |
| 持ちします | без префикса お глагол + する не является конструкцией кеиго |
| 確認くださる | без префикса ご/御/お суру-основа + くださる не разбирается как кеиго |
| おなじです | хирагана после お не запускает кеиго お〜です (не превращается в 詰る) |
| おわりになる | хирагана после お не запускает кеиго お〜になる (не превращается в 割る) |
| ごくする | хирагана после ご не запускает кеиго ご〜する |

## Не объясняет целиком

Слово может найтись внутри запроса, но не как форма всего запроса. Если лемма указана, проверяется только она.

| Запрос | Лемма | Почему |
|---|---|---|
| 猫くありません | — | 猫 — не прилагательное |
| 食べくありません | — | у глагола нет формы на -く |
| 猫させている | — | 猫 — не глагол |
| あらないでください | ある | у ある нет отрицательной основы あら |
| 待っていてくる | 待つ | ている стоит снаружи других te-конструкций: здесь те-форма 待っている и глагол くる |
| 勉強せんし | 勉強 | ん закрывает слово, し после него — частица, а не основа する |
| みんな | 見る | запрет -んな читается только после основы длиннее одного знака каны: иначе им становятся みんな, そんな, あんな |
| 忘れられんな | 忘れる | запрет -んな не надевается на потенциал и пассив: это 忘れられん и частица な |
| よめ | よい | основа из одного знака каны не принимает -め (это повелительная форма 読む) |
| いかれ | いい | いい не принимает -かれ (это основа страдательного залога 行く) |
| よっ | よい | односложная основа на кану не принимает усечённое восклицательное -っ |
| おそいです | 添う | это 遅い + AdjectivePolite, а не кеиго от 添う |
| が出来た | 臥する | 出来る → する требует суру-основу на кандзи или катакану и не склеивает частицу が |
| 出来るだろう | する | отдельное 出来る не сводится к する через Potential |
| 出来たみ | 出来る | -み крепится только к базовому прилагательному и не уходит в Desiderative (出来たい) |
| でたっ | 出る | восклицательное -っ не уходит в Desiderative (でたい → 出る) |
