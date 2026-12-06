# Frequency and morphology guards

The harness compares whole-query results under `Frequency` and `FrequencyGuarded` with the rank in `Frequency`. See the [column guide](../README.md#frequency-ranking).

## Dictionary

Frequency is a rank. Smaller numbers mean more common words.

| Word | Reading | Class | Frequency |
|---|---|---|---|
| 入れる | いれる | v1 | 100 |
| 入る | はいる | v5 | 1 |
| 点ける | つける | v1 | 100 |
| 点く | つく | v5 | 1 |
| 並べる | ならべる | v1 | 100 |
| 並ぶ | ならぶ | v5 | 1 |
| 挙げた | あげた | — | 100 |
| 挙げる | あげる | v1 | 1 |
| 食べる | たべる | v1 | 1 |

## Simple inflection outranks raw frequency

A frequent word that needs an extra auxiliary step, such as 入る through the potential 入れる, stays below a simpler analysis. Both readings remain in the results.

| Query | By frequency | With guard | Guarded steps | Also listed | Why |
|---|---|---|---|---|---|
| 入れました | 入る | 入れる | PolitePast | 入る | 入れる + ました versus 入る + potential + ました |
| 点けろ | 点く | 点ける | Imperative | 点く | Imperative of 点ける versus potential of 点く |
| 並べよう | 並ぶ | 並べる | Volitional | 並ぶ | Volitional of 並べる versus potential of 並ぶ |
| 挙げた | 挙げる | 挙げる | Past | 挙げた | A single past-tense step does not put the separate 挙げた entry above 挙げる |
| 食べられました | 食べる | 食べる | Passive → PolitePast | — | The auxiliary step is required to reach the lemma, so the guard keeps it |
