# Reader quality on new sentences, 2026-12-15

On 16 new NYARS examples of trying an action, the auxiliary article now leads in all 16.
All 16 lexical controls kept their correct first article. On the separate prose sample,
the changes left every reader response unchanged. Both dictionaries lost 教会
at the first character in 牛込大教会 in this run. The [subsequent comparison](reader-boundaries.md)
covers the fix, all nine affected cases and a second independent sample.

See the [per-tap ranks](held-out-reader-cases.tsv) and [scores by profile](held-out-reader-scores.tsv).
The two samples answer different questions. Keep their scores separate.

## How often does the requested word appear?

The prose sample contains 200 positive targets with matching dictionary rows in both stores
and 30 punctuation negatives. Each primary tap gets one vote. A correct word requires an
accepted row and displayed span. The last column counts individual character taps on
132 targets with an explicit position range, including their first characters.

| Dictionary | Profile | Top 1 / 200 | Top 3 / 200 | Recall / 200 | Character Top 1 / 340 |
|---|---|---:|---:|---:|---:|
| Kolobok | Extended | 172 | 196 | 197 | 219 |
| Kolobok | Small | 171 | 197 | 197 | 282 |
| Kolobok | Core | 173 | 197 | 197 | 301 |
| NYARS | Extended | 180 | 193 | 193 | 275 |
| NYARS | Small | 179 | 192 | 193 | 313 |
| NYARS | Core | 181 | 193 | 193 | 324 |

Small and Core use default Contextual. Each returned zero words on all 30 punctuation
negatives, as did Extended. These negatives do not measure false positives on names or unknown
words. Core improved character-level Top 1 over Extended by 82 taps in Kolobok and 49 in
NYARS. It improved primary Top 1 by one case per store. This sample favors words with known
dictionary coverage and cannot estimate coverage in a book.

### Where the primary answer changes

Use the numeric suffixes below with the `gsd-` prefix in the case table.
Inspect `shown[0]` for the actual popup. The [native evaluator](../../src/eval/words/native.rs)
fills `first_word` from the groups before selection.

| Stage | Cases | Finding |
|---|---|---|
| Selection | 121 | On 教, Sudachi returns 大教. Both stores rank 教会 first before filtering. [RejectedTokenFragment](../../src/resolution.rs) removes it, leaving a token highlight and no words. The tap on 会 still finds 教会. Extended ranks it first on both taps. |
| Group span | 002, 031 | Both dictionaries have the accepted direct hit. Grouping chooses 美味しかった~ including the expressive marker, or 引いて行った through a directional analysis. In 喉風邪引いて行った the person went somewhere with a cold. Review the second verb separately. The first case is sensitive to highlight conventions. |
| Direct retrieval | 049, 053, 055, 065 | NYARS lacks the required full-span hit. 座る, 違う (ちがう) and 動く have empty inflection rules in the corresponding bank rows. For 違って the displayed reading is たがう. The other three recover 座っ, 追っかけ or 動き at the analyzer stem. The standard 追い掛ける row has a verb rule but the colloquial spelling differs. |
| Reading or meaning | 017, 039, 056 | Both stores put だく above いだく for 不信感を抱く. NYARS favors 好く over 空く for すいていた. Kolobok favors 立つ over 経つ after 5年. The target is second in each affected Core run. |
| Token boundary | 096, 146 | NYARS Small reduces ヒットで to ヒトで and then ひとで. ヒット ranks 6, 9 and 6 across its three characters. Core ranks it first throughout. Kolobok favors ２５時 at 時 in 25時間. 時間 remains second there and first at 間. |
| Compounds | 085, 091, 098, 101, 110, 120, 125, 126, 138, 143, 154, 158, 159, 166, 167, 174, 178, 184, 187, 189, 191, 193, 196 | The labels request a component. Longer entries such as 飛行場 and 商店街 can be useful. They account for 21 of 27 Kolobok Core Top 1 misses and 10 of 19 in NYARS. 110 and 126 affect Small only among the contextual runs. |

Two further Extended cases illustrate the difference between a ranking and a span miss.
In 003 the group misses the requested 多かった span. In 145 Kolobok favors 通る over
通り. Contextual restores first place in both cases. The original labels and all strict
scores remain unchanged after review.

## Does the first article match the meaning?

The targeted Tatoeba set contains 40 sentences. Only NYARS has separately labeled lexical
and auxiliary articles for these 32 verb cases. Kolobok combines meanings in a single row.
In both Small and Core, NYARS word Top 1 on the verbs stayed at 32/32. The first article
changed on all 16 auxiliary examples and none of the lexical controls.

| NYARS first article | Before | After |
|---|---:|---:|
| Contextual, auxiliary てみる or でみる including past forms | 0/16 | 16/16 |
| Contextual, lexical みる or 見る | 16/16 | 16/16 |
| Extended, both meanings | 16/32 | 16/32 |

The two single-policy variants reproduced the Contextual result. All four grape examples
put 武道 before 葡萄 in default Kolobok and the accepted ぶどう first in NYARS.
Normalized spelling corrected all four in Kolobok. This sample has no martial arts controls.
The [earlier contrast pair](reader-selection.md#check-meaning-and-reading) shows the cost
of that setting. All four 文 examples mean sentence. Kolobok matched 4/4. NYARS lacks
the entry, so its positive denominator is 36. Neither letters nor currency were tested here.

## Inputs and reproduction

The local archive `data/evaluation/tachibana-2-held-out-reader.zip` contains frozen inputs,
hashes, paired JSON reports, selection scripts and comparison logs. The text sources are
[UD Japanese GSD](https://github.com/UniversalDependencies/UD_Japanese-GSD) by the treebank
authors (CC BY-SA 4.0) and the Japanese [Tatoeba export](https://tatoeba.org/en/downloads)
(CC BY 2.0 FR, authors in the JSONL). Source IDs and UTF-8 offsets are in the case table.

- Screen prior project examples and local evaluation datasets by normalized text before
  selection. Apply NFKC, case folding and retain alphanumeric characters. Exclude known
  source IDs. Use one sentence per document. This checks text reuse within the screened
  material. Authors, lemmas and constructions can recur.
- Order aligned GSD candidates by SHA-256 of `reader-check-20261215/<sent_id>/<zero-based token>`.
  Take unique positive lemmas across categories. The sample contains 8 adjectives, 60 verbs,
  12 kana words, 30 katakana words, 40 internal components and 50 other nouns.
  Use UniDic readings and lemmas with dictionary rows, reviewing inflection boundaries
  before lookup. The labels are semi-automatic. Select Tatoeba contrasts by context
  before lookup. These are targeted examples, without independent human adjudication.
- Freeze both dictionaries' inputs before either run. Follow the [evaluation procedure](README.md)
  with the archived pre-selection-fix CLI and the candidate on local tree `7d9d374` with
  the [selection and auxiliary fixes](reader-selection.md). Both are release builds with
  Sudachi and Jiten Global 2026-10-21. Match binaries by hash because both report the same
  Git revision. Use Extended alone, then Small and Core each with Extended, Contextual
  and both policy variants. Enable UTF-16 replay, full parity capture and paired comparison.
- Each build produced 12 lookup and 12 word reports. All 8,748 tap observations per build
  agreed on resolved and loaded ranks with zero replay divergences. The only full parity
  changes were 16 NYARS auxiliary taps repeated across six contextual configurations.
  Direct lookup outcomes matched after excluding timing. This run measures quality only.

In the case table K means Kolobok and N means NYARS. Each cell lists displayed ranks in
tap order. A dash indicates no matching entry and span, including the four NYARS coverage
gaps. An exclamation mark indicates a wrong first sense. In the scores table a dash means
zero eligible cases. Treat these sentences as regression material after this review.
