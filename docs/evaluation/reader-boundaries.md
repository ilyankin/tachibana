# Reader boundaries and lemma recovery, 2026-12-15

NYARS now returns the accepted article and full span first for 座って and 違って in two
new sentences. Both Sudachi editions gained two correct primary answers out of 236.
Kolobok already passed both. No accepted word moved down in either regression matrix
or in the new sample.

## What changed in the reader

| Evidence | Decision | Regression |
|---|---|---|
| 大教 + 会 | Retain a literal kanji word starting inside one common noun and ending with the next. At 教 the popup now shows 教会. A single 教 stays hidden. | gsd-121 |
| ヒット + で | Honor an exact noun boundary when an emphatic rewrite consumes a separate grammatical token. NYARS Small now puts ヒット first on all three characters. | gsd-096 |
| 風邪を引いて行く | Treat 行く as separate in this idiom, including the omitted を and compound 喉風邪. Keep the directional analysis for 荷物を持って行った. | gsd-031 |
| 25時間 | A width conversion crossing from a numeral into part of a noun no longer vetoes the exact noun at 時. | gsd-146 |
| 美味しかった~ | Prefer the matching inflected entry ending before a separate ASCII tilde. | gsd-002 |
| 座って, 動きます, 追っかけて | Include adjacent conjunctive て or で, or polite ます, when recovering a known verb in continuative form. The token retains its original span. | gsd-049, 065, 055 |
| 違って | Use the analyzer's ちがっ and the godan lemma ending to recover ちがう when only たがう has the rule. Retain たがう as an alternative. | gsd-053 |

See [selection](../../src/resolution.rs), [ranking guards](../../src/context/guards.rs),
[motion boundaries](../../src/context/boundaries.rs), [reader tests](../../tests/particle_homophones.rs)
and [tap tests](../../tests/cases/tap.md#motion-after-a-completed-action). Recovery operates after
direct lookup. On the original prose sample NYARS direct recall stayed at 196/200 while
displayed recall reached 200/200.

## Regression matrices

The [paired scores](reader-boundaries-scores.tsv) give counts by run, profile and split.
Arrows show before and after. A dash means no eligible cases. Conditional measures such as
recovery show both denominators when the pool changes.

| Matrix | Tap observations per build | Improved rank | Other changes |
|---|---:|---:|---|
| Migration and reader audit controls | 7,785 | 0 | 12 longer accepted spans for guarded-v2-0057 and 0060 in NYARS |
| Previous GSD and Tatoeba samples | 8,748 | 75 | 0 |
| New GSD sample | 8,658 | 12 | 0 |

The 75 improvements cover nine previous case IDs. The 12 new improvements cover two
sentences, each repeated in three contextual profiles and two editions. The NYARS
Tatoeba sense score stayed at 32/32 in Contextual. Full parity comparison found changes
at the same 99 positions across the three matrices. All 25,191 resolved ranks per build
agreed with the loaded results. No native replay diverged.

### Previously reviewed prose

Each column uses 200 positive primary taps from the [first review](held-out-reader.md).
All four contextual configurations retained 0/30 false positives on punctuation.

| Dictionary | Edition | Top 1 | Top 3 | Displayed recall |
|---|---|---:|---:|---:|
| Kolobok | Small | 171→175 | 197→200 | 197→200 |
| Kolobok | Core | 173→177 | 197→200 | 197→200 |
| NYARS | Small | 179→187 | 192→200 | 193→200 |
| NYARS | Core | 181→188 | 193→200 | 193→200 |

## Independent sample

The [case table](reader-boundaries-cases.tsv) identifies the source sentence, token and
UTF-8 boundaries. K means Kolobok and N means NYARS. The `none` columns use Extended.
Commas separate ranks for consecutive character taps. A dash marks a missing accepted
article and span. The table keeps the original labels after review.

| Dictionary | Profile | Top 1 / 236 | Top 3 / 236 | Recall / 236 | Character Top 1 / 381 |
|---|---|---:|---:|---:|---:|
| Kolobok | Extended | 204 | 223 | 226 | 282 |
| Kolobok | Small | 204 | 226 | 227 | 333 |
| Kolobok | Core | 202 | 225 | 226 | 343 |
| NYARS | Extended | 209 | 224 | 224 | 326 |
| NYARS | Small | 210→212 | 226→228 | 226→228 | 355 |
| NYARS | Core | 208→210 | 224→226 | 224→226 | 360 |

All six configurations returned no words on all 30 punctuation negatives. Character
scores cover only explicit multi-character tap ranges. The new successes are
`fresh-050` and `fresh-059`. Both lemmas appeared in the earlier review, so this tests
new contexts for those verbs. The sample cannot establish a gain for unseen lemmas.

### Misses before the component review

The [follow-up](reader-components.md) addresses 053, 092 and 108 and reviews seven labels.
The scores here preserve the original run.

- **Core selection.** In `fresh-092`, ソフト ranks first before filtering at all three
  taps in both stores. Core analyzes the entire team name 福岡ソフトバンクホークス.
  The popup is empty. In `fresh-108`, NYARS loses 売品 inside 非売品 at both taps.
  Kolobok returns the whole word first. Small passes both cases. The crossing rule for
  教会 leaves fragments contained within a single token alone.
- **Morphology and meaning.** In `fresh-053`, NYARS recovers 動く over 動い but misses
  the past ending in 動いた. In `fresh-056`, 半日たった, 経つ is fourth in Kolobok and
  third in NYARS with context. Both outcomes predate the changes.
- **Automatic labels.** Cases 006, 036 and 060 request 勤める, 乗せる and 気付く while
  the source uses 務めた, 載せて and 気づいた. Cases 012, 015, 042 and 068 stop at て
  while the reader includes あります, しまう, います or くれ. Review acceptable
  spellings and auxiliary spans before using these misses as tuning targets.

## Repeat the comparison

Use the local archive `data/evaluation/tachibana-2-boundaries.zip` for the frozen audit
JSONL, hashes, paired JSON reports and comparison scripts. The seven original fixtures
are in [tests/fixtures/eval](../../tests/fixtures/eval). Follow the
[word comparison procedure](README.md#compare-reader-words) on identical inputs. Both
release builds use local changes over `7d9d374`. Distinguish them by the SHA-256 of the CLI.
The comparison used Jiten Global 2026-10-21, both stores, Extended alone and Sudachi
Small and Core with both single-policy variants. Each build ran 39 pairs of `eval` and
`eval-words` with UTF-16 checks and full parity capture on the word runs.

The new sentences come from [UD Japanese GSD](https://github.com/UniversalDependencies/UD_Japanese-GSD)
by the treebank authors (CC BY-SA 4.0). Screen prior local examples by source ID and by
NFKC text after case folding and removal of non-alphanumeric characters. Sort candidates
by SHA-256 of `second-check-20261215/<sent_id>/<zero-based token>`. Use one sentence per
document and unique positive lemmas within this sample. Require a matching dictionary
row in each store. The 236 positives comprise 70 nouns, 64 verbs, 60 internal components,
30 katakana words, six adjectives and six kana words. Freeze automatic UniDic labels
before running either build. This is a sentence holdout with shared source corpora and
automatic labels. Keep these cases as regression data after this review.
