# Reader lexical exceptions removed · 2026-12-16

In three sentences the reader now highlights 引いて行く or 引いて行った
where the label calls for 引いて. The right article still comes first.
The shorter range is still available on that entry.

Those three sentences account for 20 losses across repeated taps and configurations.
One other tap improved. That leaves 19 fewer first-place matches across 26,637
covered positive taps. A strict match requires both the right entry and the right range.

The [matrix](reader-lexical-matrix.tsv) compares cb1ebc5 with 852048b using
the frozen inputs from the [release checks](reader-release-checks.md).
The [change ledger](reader-lexical-changes.tsv) lists all 63 changed observations
across variants. Byte ranges exclude the end offset. Ranks start at one.

Keep the shorter labels in the tests. Only split the predicate when independent
evidence supports that reading.

## What changed

| Rule | Primary result | Cases |
| --- | --- | --- |
| C14 removed in acb897e | 20 losses with Sudachi | gsd-031, extra-000 and extra-003 |
| L12 narrowed in 852048b | One gain without Sudachi | extra-014 |

C14 previously blocked a directional reading when a noun ending in 風邪
preceded 引く and a written form of 行く. It applied in both boundary analysis
and expression selection. The [tap tests](../../tests/cases/tap.md) now
record the known overextension. No verb list replaces the exception.
The [display rule](../../src/resolution/display.rs) for negative potential
motion still requires independent dictionary evidence.

| Case | Requested | Shown | Taps per store and analyzer |
| --- | --- | --- | ---: |
| gsd-031 | 引いて | 引いて行った | 1 |
| extra-000 | 引いて | 引いて行く | 2 |
| extra-003 | 引いて | 引いて行く | 2 |

L12 used to promote な inside かな before と思 or とおも. Without an analyzer
the following verb no longer decides whether と marks a quotation.
On the second character of かな in いつ戻るかなと思った。, Kolobok now
shows the labeled pair first. The [host tests](../../tests/reader_words.rs)
retain direct promotion before punctuation and って. The
[ranking tests](../../tests/context_ranking.rs) compare different following verbs.

The [inventory](reader-rules.md) still includes grammatical classes, particles,
irregular conjugations, spelling variants and bounded ranking heuristics.
C12 still uses a rank threshold for a secondary adjective probe. This comparison
does not measure that threshold.

## Verify the scope

- The 141 paired eval-words configurations cover 423 variants and 86,571 tap
  observations. Primary Top-1 changed from 20,689 to 20,670. The 28,857
  primary taps include negatives and dictionary gaps.
- All variants retained the same direct hit multisets. UTF-16 checks, replay
  and resolved versus shown rank checks passed. No primary profile added
  false positives or forbidden hits.
- The four additional default Core runs were unchanged across 1,956 observations.
  The separate eval lookup comparison lost 100 first places across variants on
  the same three motion cases. Those counts overlap the reader evaluation.

For a new comparison with your own dictionaries, follow the [evaluation guide](README.md#compare-reader-words).
The commands below replay the original run only if you have its private inputs and scripts.

The private directory `data/evaluation/release-cleanup` contains the candidate
binary guarded, the original input list full and the comparison scripts.
The base and default/base links point to the previous candidate reports
in release-fixes. From the repository root, build the locked release CLI
with Sudachi, load the same environment and set W to a private copy of the
directory. Preserve those links or copy their contents.

    bash "$W/matrix.sh"
    python3 "$W/report.py"
    python3 "$W/evidence.py"
