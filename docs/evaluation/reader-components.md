# Compound components and past tense, 2026-12-15

With Sudachi Core, both stores now show ソフト at all three taps inside 福岡ソフトバンクホークス.
NYARS shows 売品 at both taps inside 非売品. Kolobok keeps 非売品 first and 売品 second.
With either Sudachi edition, NYARS highlights 動いた when recovering 動く at 動.
Without an analyzer, NYARS still misses the full past form.

The [independent name audit](reader-independent.md#components-in-names) measures the
additional matches this prefix rule introduces in place names.

## Selection rules

- [Component selection](../../src/resolution/grammar.rs) keeps exact analyzer units.
  When no group covers the whole token, it also allows a literal katakana prefix of
  a nested proper noun such as ソフトバンク. The unit must match its reading, the
  prefix must match its own reading, and each side must contain at least three kana.
  This is a heuristic for component lookup. It cannot establish the meaning of a name.
- Core splits 非売品 as 非売 + 品. A literal suffix after 非 can survive in a split
  common noun when it contains at least two kanji and its reading accounts for the
  whole noun after ひ. The [reader test](../../tests/reader_words.rs) checks both
  readings of a synthetic entry and rejects the unrelated one.
- [Lemma recovery](../../src/context/pos.rs) includes a contiguous past auxiliary
  tagged 助動詞-タ. Godan verbs ending in ぐ, ぬ, ぶ or む take だ. The others take た.
  The analyzer token keeps the stem span. Checking the POS tag alone incorrectly
  accepted 泳いた, 書いだ and 漕いた in the first run. The [verb tests](../../tests/particle_homophones.rs)
  and the original negative controls cover voicing and the copula.

## Reviewed labels

Both dictionaries already returned the following seven words first with context.
The [Kolobok](../../tests/fixtures/eval/reader-components-kolobok.jsonl) and
[NYARS](../../tests/fixtures/eval/reader-components-nyars.jsonl) tuning fixtures use
the source spelling and the full displayed construction for a tap on the verb stem.

| Original ID | Automatic target | Reviewed entry and surface | Reason |
|---|---|---|---|
| fresh-006 | 勤める | 務める · 務めた | Holding the position of 室長 |
| fresh-012 | 書いて | 書く · 書いてあります | Resulting written state with ある |
| fresh-015 | 疲れて | 疲れる · 疲れてしまう | Auxiliary しまう |
| fresh-036 | 乗せる · 載せて | 載せる · 載せています | Publishing information, including polite いる |
| fresh-042 | 分かれて | 分かれる · 分かれています | Continuing state with polite いる |
| fresh-060 | 気付く | 気づく · 気づいた | Both spellings express noticing. The source uses kana for づ. |
| fresh-068 | 締めて | 締める · 締めてくれ | Request with くれ. Preserve the source spelling. |

The ten controls per store include these seven and the three regression cases.
They reuse [UD Japanese GSD](https://github.com/UniversalDependencies/UD_Japanese-GSD)
sentences by the treebank authors under [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/).
The fixtures retain source IDs and add reader annotations. Component ranks measure
word access. They do not score a sense of ソフト or the meaning of the entire team name.

## Paired results

The [scores by profile and split](reader-components-scores.tsv) keep all frozen
labels. Arrows show before and after. The last 18 rows score the reviewed controls
separately. A dash means no eligible cases. A tap repeated across policies, stores
or analyzer editions counts once per configuration.

| Matrix | Taps per build | Rank improvements | Other changes |
|---|---:|---:|---|
| Migration and reader controls | 7,785 | 0 | 12 longer accepted spans for NYARS guarded-v2-0112 and 0178 |
| First GSD and Tatoeba sample | 8,748 | 0 | None |
| Second GSD sample | 8,658 | 30 | None |

All 30 improvements went from missing to first. ソフト accounts for 18, 売品 for six
and 動いた for six. No accepted rank fell. Full field comparison found reader changes
at exactly these 42 positions. Direct lookup and grouping stayed unchanged. All
resolved ranks matched the loaded results and native replay agreed throughout.

| Dictionary | Sudachi | Second GSD Top 1 / 236 | Top 3 / 236 | Recall / 236 | Reviewed Top 1 / 10 |
|---|---|---:|---:|---:|---:|
| Kolobok | Small | 204 | 226 | 227 | 10 |
| Kolobok | Core | 202→203 | 225→226 | 226→227 | 8→9 |
| NYARS | Small | 212→213 | 228→229 | 228→229 | 9→10 |
| NYARS | Core | 210→213 | 226→229 | 226→229 | 7→10 |

All four contextual configurations kept 0/30 false positives on the second sample.
The reviewed controls reached Top 3 on all ten primary taps with context. The
234 extra tap observations repeat existing sentences and are excluded from the
25,191 total. These results measure regression coverage on known examples.
The earlier ambiguity of 半日たった in fresh-056 remains open.

## Repeat the comparison

Follow the [word comparison procedure](README.md#compare-reader-words) with the
[previous inputs](reader-boundaries.md#repeat-the-comparison). Run each build on the
39 original configurations and six additional configurations for the two reviewed
fixtures. Pair each `eval` run with `eval-words` using `--check-utf16` and a unique
`--parity-output` path. Compare the candidate to the matching baseline with
`--compare-with`. Check `reader-words-v1` and `HostSession::lookup_words` in every
word report. Include both policy variants with Small and Core.

Both CLI builds use local changes over `7d9d374` with the `sudachi` feature.
The baseline SHA-256 starts with `822622801b89` and the candidate with `fe6e3b0fcfa9`.
The local archive `data/evaluation/tachibana-2-components.zip` contains the full
hashes, run lists, scripts, datasets and paired reports. It excludes raw parity
files containing dictionary content.
