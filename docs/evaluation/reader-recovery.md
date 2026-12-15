# Reader recovery and independent check, 2026-12-15

Core now shows セブン and バンク at every tested character. The revised rule removed
144 incidental alternatives across repeated configurations. NYARS now leads with
ちがう for 違った and preserves both readings. Across four regression matrices,
114 tap observations improved in rank and none fell. The 278 new sentences produced
identical results on both builds.

## Regression matrices

The [paired scores](reader-recovery-scores.tsv) count primary answers by run, profile
and split. Arrows mark changes. A dash indicates no eligible cases. Tap counts below
include repeated positions across dictionaries, analyzer editions and policies.

| Inputs | Taps per build | Rank improvements | Removed forbidden matches |
|---|---:|---:|---:|
| Migration and reader controls | 7,785 | 0 | 0 |
| First GSD and Tatoeba sample | 8,748 | 0 | 0 |
| Second GSD sample | 8,658 | 0 | 0 |
| Third audit, including name controls | 12,042 | 114 | 144 |
| Total | 37,233 | 114 | 144 |

All 258 differences occurred in the [third audit](reader-independent.md).
The ordinary lookup reports changed only for gsd3-047 and 066 in NYARS Small
and Core. The [ranking guard](../../src/context/guards.rs) keeps the proposed
literal noun when removing long vowel marks from a competing match cuts across
two katakana nouns. In ギリースーツ and ダミーサークル, スーツ and サークル
now lead instead of りす and 見放く. The alternatives remain available.

| Third GSD sample, 206 positives | Top 1 | Top 3 | Recall |
|---|---:|---:|---:|
| Kolobok Small | 161 | 195 | 198 |
| Kolobok Core | 159 → 161 | 194 → 196 | 196 → 198 |
| NYARS Small | 175 → 178 | 196 → 198 | 197 → 198 |
| NYARS Core | 175 → 180 | 193 → 198 | 194 → 198 |

The [reader](../../src/resolution.rs) checks the analyzer reading of a godan stem
ending in っ before both て and a validated past た. NYARS previously supplied a
conjugation rule only for たがう in gsd3-037. The [regression tests](../../tests/particle_homophones.rs)
check both readings and the result without context.

## Name boundaries

The [component rules](../../src/resolution/grammar.rs) consider a katakana fallback
only when the token is a known proper noun, no supported group survives and lemma
recovery finds nothing. Use a nested proper noun if the analyzer split the name.
Otherwise use the token itself. Both pieces must contain at least three katakana
letters. Check the candidate's spelling and reading. An ASCII hyphen supplies a
boundary in セブン-イレブン. A solid name like ソフトバンク requires a dictionary
headword for the other half. Only the first qualifying group survives.

| Core controls | Kolobok | NYARS |
|---|---:|---:|
| ソフト first on primary taps | 4 → 6/6 | 4 → 6/6 |
| ソフト first on character taps | 12 → 18/18 | 12 → 18/18 |
| Incidental alternatives on 39 negative taps | 39 → 12 | 27 → 6 |

The remaining Core alternatives are アイス and フィン in the Iceland and Finland
controls (name-7 through name-10 for Kolobok, name-8 and name-10 for NYARS).
They also appeared with the old prefix rule disabled. Small still shows 39 and 27
incidental matches, respectively. These tests forbid specific
lower-ranked entries anywhere in the popup. They do not estimate their frequency
in prose. The original 40 analyzer components retained Top 3 in both stores.

NYARS Core now keeps 自動 second after 自動車 in 自動車道. For a common noun
followed by a nominal suffix, the shorter literal kanji form must cover at least
two characters, omit exactly one final kanji from the noun and match the beginning
of its reading. The [reader tests](../../tests/reader_words.rs) also check a
wrong reading, a single character and an unsupported katakana split.

## Reviewed labels

The separate [Kolobok](../../tests/fixtures/eval/reader-reviewed-kolobok.jsonl) and
[NYARS](../../tests/fixtures/eval/reader-reviewed-nyars.jsonl) controls reuse 12
sentences. Their 234 observations are excluded from the four matrices.

| gsd3 IDs | Review decision |
|---|---|
| 002, 004, 006, 007, 018 | Accept the applicable dictionary forms for いる, ある, みる, 生れる and 棲む. For the NYARS auxiliary in 行ってみました use bank 2 rows 7398 and 7404. |
| 003, 010, 021, 030, 033 | Check しない, 書いてある, 見せなかった, 打っていない and 忘れてしまった. Keep reported speech and ようだ outside the verb. |
| 036 | Both dictionaries include adverse encounters under 会う and 遭う. NYARS also lists あう. Accept the applicable articles for あっている. |
| 104 | Check both taps of 自動 independently of the longer word. |

Both builds already placed the first ten reviewed answers first with context.
The candidate returns all 12 in every contextual configuration. In 036, Kolobok
still starts 目にあう inside イジメ and NYARS leads with ある. The first accepted
article ranks sixth and third respectively. This remains a ranking issue even after
review. The label changes alone do not count as improvements.

## Independent sample

The [case table](reader-recovery-cases.tsv) lists source IDs, byte positions and
half-open UTF-8 spans. Commas separate ranks in character order. A dash in a rank
column marks a missing target. The none columns use Extended. All six configurations
kept empty popups on all 30 punctuation controls.

| Store and profile | Top 1 / 212 | Top 3 / 212 | Recall / 212 | Component Top 1 / 36 | Component Top 3 / 36 |
|---|---:|---:|---:|---:|---:|
| Kolobok Extended | 184 | 209 | 212 | 23 | 36 |
| Kolobok Small | 188 | 210 | 212 | 22 | 36 |
| Kolobok Core | 188 | 210 | 212 | 23 | 36 |
| NYARS Extended | 200 | 208 | 211 | 24 | 36 |
| NYARS Small | 204 | 211 | 212 | 24 | 36 |
| NYARS Core | 204 | 211 | 212 | 24 | 36 |

No rank or popup changed across 11,088 observations. The sample provides evidence
against regressions on these sentences, with no measured gain on unseen text.
In gsd4-055, NYARS promotes のみ from ノーミ inside ノーミス. Both editions mark the whole
token unknown. The component ノー ranks ninth in NYARS. The new crossing guard requires two analyzer nouns and does not
apply here. Kolobok shows ノーミス first. In gsd4-028, NYARS misses the requested
reading of 違って without Sudachi. Both contextual editions return it first.

The new texts come from [UD Japanese GSD](https://github.com/UniversalDependencies/UD_Japanese-GSD)
by the treebank authors under [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/).
The case table adds selection and rank annotations. Screen earlier source IDs and
normalized sentences as in the [third audit](reader-independent.md#reproduce-the-audit).
Use 12–135 characters, one sentence per target and the SHA-256 ordering seed
`fourth-independent-20261215`. Before lookup, exclude ambiguous auxiliary or
copular targets 003, 005 and 025, review する, 務める and 飲めます, and extend
recognized auxiliary chains. The 36 separate components use Core's proposed splits
and dictionary coverage in both stores. The sample holds out sentences, with
shared vocabulary and corpora. Treat these cases as regression inputs from now on.

## Repeat the comparison

Use the [reader comparison procedure](README.md#compare-reader-words) with the local
archive `data/evaluation/tachibana-2-recovery.zip`. Both release CLIs use local
changes over `7d9d374`, the Sudachi feature and Jiten Global 2026-10-21. The
baseline SHA-256 starts with `fe6e3b0fcfa9` and the candidate with `32ef31aca9cd`.
Each ran 81 pairs of `eval` and `eval-words` across both dictionaries. Word runs used
`HostSession::lookup_words`, schema `reader-words-v1`, UTF-16 checks and full
parity capture. Include both single-policy variants on Small and Core. Every
resolved rank matched the displayed rank and native replay agreed throughout.

Three local Core runs on the prefix controls gave median warm p95 times of
0.87 → 0.83 ms for Kolobok and 2.85 → 0.90 ms for NYARS. Median process peak RSS
was 201.7 → 202.0 MiB and 194.9 → 196.1 MiB respectively. Builds were running
concurrently. These small, noisy samples cannot establish a speedup.

The workspace passed 1,561 tests and all 13 optional tests separately. Local checks
also passed for the API baselines, Python, Kotlin and Swift smoke clients, Android
and iOS cross-builds, WASM, Playwright and package verification. The offline
dependency check reported five duplicate-version warnings. The browser build skipped
optional wasm-opt. Hosted CI and physical device tests remain outside this local run.
