# Independent reader audit, 2026-12-15

The [follow-up comparison](reader-recovery.md) records fixes, reviewed labels and
remaining limitations. The numbers below describe the original audit.

Review Core's empty popups for セブン and バンク, the NYARS reading of 違った and
two katakana ranking errors before tagging 2.0. The [previous prefix rule](reader-components.md)
also adds unrelated entries below the leading place name. This audit leaves the engine
and all earlier labels unchanged.

## General sample

The third GSD sample contains 206 positive targets and 30 punctuation controls.
The table counts primary taps. Every configuration returned zero words on all 30 controls.

| Store | Profile | Top 1 | Top 3 | Recall | Empty positive popups |
|---|---|---:|---:|---:|---:|
| Kolobok | Extended | 161 | 195 | 198 | 0 |
| Kolobok | Small | 161 | 195 | 198 | 0 |
| Kolobok | Core | 159 | 194 | 196 | 2 |
| NYARS | Extended | 177 | 196 | 197 | 0 |
| NYARS | Small | 175 | 196 | 197 | 0 |
| NYARS | Core | 175 | 193 | 194 | 2 |

The [case table](reader-independent-cases.tsv) classifies all 53 IDs that missed
first place in at least one standard contextual run. The same ID may fail in multiple
runs. Keep the automatic scores frozen.

| IDs in the gsd3 series | Finding | Action |
|---|---|---|
| 060, 070 | Both stores group セブン in セブン-イレブン and バンク in ソフトバンク first. Core then drops every word on all six taps per store. Small ranks both first. | Test a fallback for empty results against the negative name controls below. |
| 037 | Sudachi reads 違っ as ちがっ. NYARS shows only 違う (たがう) for 違った. Kolobok leads with ちがう. | Check the [reading recovery branch](../../src/resolution.rs), which currently requires て. Preserve the past voicing tests. |
| 047, 066 | In NYARS both editions promote りす across ギリースーツ and 見放く across ダミーサークル. The exact analyzer tokens スーツ and サークル rank fourth and second. | Compare the normalized crossing hit with the exact token before ranking. Test interior taps too. |
| 036 | The source describes suffering bullying. 会う is an unreliable automatic label for イジメにあっている. Kolobok starts 目にあう at メ and NYARS leads with ある. | Review 遭う and あう against the dictionary rows before changing the expected article. Check the crossing メ separately. |
| 104 | NYARS Core keeps 自動車 but loses 自動 inside 自動車道. | Treat this as component access. The popup still contains a meaningful word. |
| 002, 004, 006, 007, 018 | The reader follows surface spellings such as いる, ある, みる, 生れる and 棲む. | Review acceptable spelling variants. |
| 003, 010, 021, 030, 033 | Automatic spans include そうです or ようだ, or stop before ある, いない or しまった. | Review auxiliary boundaries separately from lemma recall. |
| 36 other IDs | A longer expression leads in at least one run, for example ゴールキーパー over キーパー or 看護師 over 看護. | Keep exact component rank separate from the usefulness of the longer word. |

## Components in names

For 40 distinct dictionary components of tokens tagged as proper nouns by Core, both
stores reached Top 3 on all 40 primary taps and retained the target on all 106 character
taps in each profile. Core Top 1 was 32/40 in Kolobok and 31/40 in NYARS. Small scored
30/40 and 29/40. The analyzer supplied the splits for this diagnostic, so these scores
do not measure independent recognition of name boundaries.

A second diagnostic used six authored ソフト examples and 12 place-name controls
(five GSD and seven authored). A negative flags the specified term and span anywhere
in the popup. A valid place name can still rank first. The control build disables only
the [nested katakana prefix branch](../../src/resolution/grammar.rs).

| Core measurement | Kolobok control → current | NYARS control → current |
|---|---:|---:|
| ソフト first, primary taps | 0 → 4/6 | 0 → 4/6 |
| ソフト first, character taps | 0 → 12/18 | 0 → 12/18 |
| Incidental prefix anywhere | 12 → 39/39 | 6 → 27/39 |
| Incidental prefix first | 0 → 0/39 | 0 → 0/39 |

Core recovers ソフト inside larger names but still returns an empty popup for
ソフトバンク alone or before 株式会社. The added matches include ペンシル in
ペンシルベニア and フィン in フィンランド. Kolobok also adds カリフ in
カリフォルニア. Small already showed 39/39 and 27/39 incidental matches.
The selected controls deliberately contain dictionary prefixes. Their rate cannot
estimate prevalence in normal reading.

The rule changed 216 out of 12,042 tap observations across stores, modes and policies.
It recovered 72 positive taps and added 144 unwanted alternatives. All changes were
in the reader output of the prefix diagnostic. Compare a fallback that runs only when
no exact analyzer unit survives. Keep the positive controls to catch lost coverage.

## Remaining language checks

| Target | Contextual results with both editions |
|---|---|
| Elapsed time | For six new kana たった examples, Kolobok puts 立つ first and 経つ second. NYARS puts 経つ first. Both lead with 経つ on two 経った controls. Keep the earlier 半日たった case too. |
| Fruit and martial arts | Kolobok leads with 武道 on all four fruit examples written ぶどう. NYARS leads with the fruit entry on both authored martial arts examples written ぶどう. The intended entry is second in each miss. Both stores pass six ブドウ and two 武道 controls. |
| 動いた | Both stores highlight the full form first in five new sentences. Without Sudachi, NYARS misses all five full spans. |

The semantic controls score the target article and span. They cannot distinguish
definitions within a single article. A global swap of homophones would hurt the
opposite context.

## Reproduce the audit

Use the [word comparison procedure](README.md#compare-reader-words) on the local
archive `data/evaluation/tachibana-2-independent.zip`. Both CLI builds use local
changes over `7d9d374`, release mode, the Sudachi feature and Jiten Global 2026-10-21.
The current CLI hash begins `fe6e3b0fcfa9`, matching the previous component audit.
The control begins `f99ad1236706`. Each ran 24 pairs of `eval` and `eval-words`,
including UTF-16 checks, both policy variants, parity capture and native replay.
All resolved ranks matched the displayed ranks. No replay diverged.

Use [scores](reader-independent-scores.tsv) for primary counts and all explicit taps,
including singletons. The case table lists UTF-8 offsets with exclusive ends. Ranks
follow tap order. A dash in a rank column means no accepted match. FP marks a failed
negative. Each forbidden prefix tap has a separate row because negative cases cannot
carry a position range.

- Screen source IDs and normalized text against prior local datasets and reports.
  Normalize with NFKC, case folding and removal of non-alphanumeric characters.
  Use one target per sentence and unique positive lemmas in the general set.
  Sort by SHA-256 of `third-independent-20261215/<sentence ID>/<zero-based token>`.
  Require matching dictionary rows in both stores. The 206 positives include 70 nouns,
  60 internal components, 38 verbs, 30 katakana words, six kana words and two adjectives.
- The 321 distinct texts comprise 281 from [UD Japanese GSD](https://github.com/UniversalDependencies/UD_Japanese-GSD)
  by the treebank authors ([CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/)),
  23 from [Tatoeba](https://tatoeba.org/) ([CC BY 2.0 FR](https://creativecommons.org/licenses/by/2.0/fr/))
  and 17 authored controls. The case table retains source references and available author
  names. The audit adds dictionary, tap and review labels. Sentences are new, but corpora,
  authors and vocabulary can overlap earlier runs. Reuse these cases as regression data.

## Release checklist

1. Decide how to handle empty popups, the wrong past reading and the crossing
   katakana matches. Retest the three historical matrices and these new controls
   after any engine change. Preserve the original scores.
2. Check the [v2 migration](../migration-v2.md) in downstream clients. Consumers of
   `lookup_reader` and `lookup_reader_cards` need the [v2 host methods](../../src/contract/v2.rs).
   A local binding smoke test cannot establish that a downstream app has migrated.
3. Verify the exact release commit in [CI](../../.github/workflows/ci.yml) and
   [security audit](../../.github/workflows/audit.yml). The local checks did not run
   the hosted semver comparison, cargo-hack powerset, zizmor or physical devices.
   The offline dependency check used cached advisories and reported five duplicate
   dependency warnings. The browser build skipped optional wasm-opt.
4. Keep release channels separate. Rust 2.0.0 uses the
   [crate workflow](../../.github/workflows/publish.yml) and
   [CLI release workflow](../../.github/workflows/release.yml) on `v2.0.0`.
   The [browser package](../../packages/tachibana/package.json) is 0.3.0 with a
   [separate npm tag](../../.github/workflows/publish-npm.yml). No release workflow
   ran as part of this audit.

The local run passed 1,559 workspace tests and all 13 optional tests separately,
including the full Kolobok import. Formatting, Clippy, minimal and import builds,
Rustdoc, API baselines, 21 Python tests, Kotlin and Swift smoke clients, Android
and iOS cross-builds, six WASM tests, seven npm unit tests and seven Playwright
tests passed. Cargo verified the local archive offline with `--allow-dirty`.
The npm packaging check used a dry run.
