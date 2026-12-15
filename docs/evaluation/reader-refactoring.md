# Reader refactoring · 2026-12-15

The [boundary selection follow-up](reader-boundary-selection.md) supersedes the original ordering and display policies.
The structural changes in this first pass preserved the measured
outputs. The [trial ledger](reader-refactoring-trials.tsv) records changes from
isolated experiments. The [holdout ledger](reader-refactoring-residuals.tsv)
records every position where the labeled word missed first place in the six
primary profiles. A dash is an absent rank or span. Ranks start at one, offsets
at zero and ranges are half-open UTF-8 bytes. Counts across profiles repeat texts.

## Follow a decision

1. [Retrieval](../../src/japanese_lookup/retrieval.rs) collects hits within budgets.
   Nested units can reserve slots. Name filtering can remove a spelling before
   grouping. Inspect `RejectedKatakanaName`, `RejectedDuplicatePath` and `Limit`.
2. [Lexical ranking](../../src/japanese_lookup/lexical_ranking.rs) orders paths in
   a span. [Context](../../src/context.rs) permutes available hits.
   Context now applies nested unit promotion and confirmed noun reanalysis before committing the order.
   Compare `ContextProposal`, `ContextFallback`, `ContextPromotion` and
   `TappedAdjective` in order. A promotion can be displaced.
3. [Grouping](../../src/resolution/grouping.rs) preserves the hit sequence for each
   term and reading. [Display selection](../../src/resolution/display.rs) can move a retained path to the front.
   `WordGroup` keeps display bounds separate from original paths.
   Ruby can change order and extent. For `SelectedWord` and `MergedWordEvidence`
   the first parent identifies the group and the second identifies its primary
   retained hit. Compare the original hit span with the materialized span.
4. [Alignment](../../src/context/alignment.rs) compares each edge with a known
   token. Missing analysis bypasses token checks. [Eligibility](../../src/resolution/eligibility.rs)
   checks fragment support and records rejection. [Recovery](../../src/resolution/recovery.rs)
   probes the same session. [Resolution](../../src/resolution.rs) sequences filters
   and chooses placement. Check `RejectedTokenFragment`, `RejectedParticleHomophone`
   and `RecoveryProbe` before diagnosing a missing article.
5. [Inflection](../../src/language/inflection.rs) supplies regular godan endings
   and voicing. POS and adjacency checks remain with analyzer interpretation.
   [Particle aliases](../../src/language/particles.rs) allow five of thirteen
   kana forms inside expressions. Polite recovery and article preference keep
   distinct POS checks. Extended still works without Sudachi.

## Decide which rules to keep

Each trial uses the v2 loaded reader, Core and Jiten on both dictionaries.
The common sets are natural, probe and stress from the [audit](reader-layers.md).
Additional sets are listed below. Each row in the ledger compares a single
configuration against its own default. A trace-only difference preserves the
loaded word list. A changed list can retain the same top word and highlight.
No trial is part of the shipped options. Keep unobserved branches open.

| Family and trial | Observed change and decision |
| --- | --- |
| R1 · paths | Among 19,626 entry-labeled observations across 99 primary runs, 481 had direct credit without grouped credit. Only two had a partial leading path with an alternative covering the tapped token. Neither changed the recovery gate. Choosing that alternative changed 世話 from bytes 12..18 to 9..18 at both interior taps of extra-039, Kolobok Core. Revisit when prefix scope is explicitly labeled. |
| R4–R6 · fragments, demote, literal | Retention and stable demotion each changed 56 lists, rescued 12 Top-1 taps and populated both empty ユキ controls. Requiring a literal path of at least two characters at or across a token edge rescued the same 12 and changed 22 lists. It admitted マイク and マイ inside マイクロ (probe-041). Require independent constituent evidence before widening. |
| C14, C2 · motion_off, motion_predicate, motion_lexical, plus GSD | Removing the veto lost all credit at ten taps on gsd-031 and extra-000/003. Extending it to predicates gained six short-span labels on probe-012/015. Extending it to 引く gained four. Literal pulling and crossing can also include directional 行く. Require contrastive directional labels on additional predicates. |
| R5, C7 · exact_unit, reading_edge, plus GSD, fresh and units | Requiring an exact analyzer part inside the unit check lost both 売品 taps in 非売品 (fresh-108, NYARS). Relaxing the cut with reading and edge checks produced no delta. Keep the constrained cut pending new suffix and prefix contrasts. |
| R6, L2–L4 · membership, names, two_kana, separator | Disabling the name fallback lost ten taps on マイクロ and セブン. Disabling kana-fold suppression introduced forbidden 雪 on both probe-078 runs. On the common sets plus third and prefix, requiring a separator lost 46 taps. Reducing both length thresholds to two rescued only ミニ (two taps, one name). Require more independent short compounds and country negatives. |
| C6–C8, R7 · capture, capture_off, prefix_off | Disabling capture gained two Top-1 taps on とまと but lost four on gsd5-037 and extra-049. The repetition with third and reader-contrast produced the same losses. Removing prefix protection lost four Top-1 taps on comparison-0 and extra-005. Keep the prefix until genuine particles and complete spellings separate reliably. |
| C12–C13, M6, L9 · adjective_off, rank_free, comparison_off, desire_off, plus reader-contrast and reader-audit | Removing the comparison probe lost six first places on extra-005 and comparison-0. No measured position changed when disabling the adjective probe, relaxing its rank threshold or disabling the desire tie break. These runs do not establish branch coverage or equivalent transformation paths. |
| C4–C5, L5–L6 · reading_off, normalized, plus reader-contrast and remaining | Removing reading preference changed nine lists without a Top-1 gain. Normalized spelling gained 18 first places on six fruit examples and lost nine on three martial arts examples. Require sense evidence before making this default. |

The remaining [inventory](reader-rules.md) has output parity coverage only.
Individual triggers remain unverified for S1–4, N1–8, M1–5, L1, L7–8,
L10–12, C1, C3, C9–11, R2–3 and R8–12. Tests cover selected branches
including ruby, lazy loading, polite recovery and failed analysis. A measured
delta for one member of a family does not validate every member.

## Verify the frozen sample

The holdout has 114 UD Japanese GSD sentences and seven authored dialogue
lines. Before either build ran, the selection excluded previously used GSD IDs,
normalized texts and previously labeled GSD target lemmas from the available
local pools. The dialogue tests inflections separately and can reuse lemmas.
Each text has one target. Of 101 positives, 94 have interior labels. The 20
punctuation controls all stayed empty. The strong dictionary coverage requirement
and the emphasis on nouns and names limit generalization.

| Store | Analysis | Start Top-1 /101 | Start Top-3 /101 | Interior Top-1 /164 | All Top-1 /265 |
| --- | --- | ---: | ---: | ---: | ---: |
| Kolobok | Extended | 82 | 101 | 79 | 161 |
| Kolobok | Small | 81 | 100 | 131 | 212 |
| Kolobok | Core | 80 | 100 | 139 | 219 |
| NYARS | Extended | 92 | 101 | 122 | 214 |
| NYARS | Small | 91 | 101 | 151 | 242 |
| NYARS | Core | 90 | 101 | 157 | 247 |

Every profile retained all 101 primary targets in direct hits, groups and
loaded words. Primary highlight exactness equaled Top-1. No positive primary
popup was empty. The new sample lacks independent sense and preferred-spelling
labels. The older matrices check those fields where available.

Core versus Extended changed interior Top-1 by +36.6 percentage points on
Kolobok (95% interval +28.2 to +44.9) and +21.3 on NYARS (+14.9 to +27.8).
At starts both differences were −2.0 points (−5.0 to 0.0).
Paired bootstrap resampled documents with all their positions, 10,000 draws,
seed 20261215. Before and after refactoring every paired difference was zero.
These are within-sample comparisons of profiles.

### Review the residuals

- At gsd6-036, byte 25 in ハムカンパニー, Core encounters an unknown token.
  The crossing span 25..34 leads with 向く on Kolobok and 無感 on NYARS.
  ハム at 22..28 stays fifth and second respectively. Both builds agree.
  Reopen lexical ordering with several unknown names and real inflections.
  Do not ban kana transformations throughout a name.
- At gsd6-066, byte 21 in お土産, NYARS groups the correct row under 15..24
  instead of the labeled 18..24. All three profiles have the same strict miss.
  Accepting the honorific range for this article in a separate sensitivity
  check raises interior recall from 163/164 to 164/164 and Top-1 by one.
  Keep the original label until the prefix convention is settled.
- At gsd6-033, Kolobok Small and Core put ソース fourth behind チリソース
  and competing readings. The whole compound is a useful first answer.
  Keep component rank separate from whole-word quality. In Core, 45 of 46
  Kolobok misses and 16 of 18 NYARS misses have a strictly longer first span
  excluding the honorific case. The ledger classifies range geometry only.
  Require independent intent labels before changing length preference.
- Prior controls remain open. On NYARS Core gsd5-125, both 173 and 176 lose
  rank-one 代表 at 173..179 to fragment rejection under 堀代 and 表側.
  At probe-051 byte 12, the particle filter rejects sixth-ranked トマト.
  At probe-079 byte zero, the whole country covers the token and アイス
  survives fourth. Recheck these together with probe-078 and extra-016
  before admitting fragments or deleting homophones.

## Reproduce the comparison

Use the [word evaluation procedure](README.md#compare-reader-words). The local
baseline was 7d9d374 with pending reader fixes, tracked diff SHA-256 beginning
69fe79ff. Release CLI with Sudachi, baseline 32ef31ac and candidate 9c86ca6d,
used pinned Kolobok and NYARS stores, Jiten global 2026-10-21, Small and Core.
The private manifest records full hashes. The current reader uses limit 16.
Context runs include the no-particle-filter and normalized-spelling variants.
The audit uses explicit lookup policy flags. Historical lookup defaults stay
with the [recovery matrices](reader-recovery.md).

The extraction checkpoint matched 99 configurations. The final 111 paired
configurations contain 68,319 position observations per build. The four
regression matrices contribute 7,785, 8,748, 8,658 and 12,042. Reviewed and
component controls contribute 234 each, the follow-up 11,088, the audit
14,400 and the holdout 5,130. Repeated profiles count separately. Each pair
passed lookup case comparison excluding latency, `eval-words --check-utf16`,
`--compare-with` and full reader parity. No changes to loaded articles,
ordering, tags, highlights or hit paths. No replay or resolved-rank mismatch.

## Interpret local performance

Nine alternating release processes per build and store ran the natural audit
with Jiten and Core on Apple Silicon. The table gives milliseconds for the
contextual profile and MiB for process peak resident memory. Cold means the
first contextual query in each process, after Extended has run. Cold p95 uses
nearest rank and is the maximum of nine samples. Warm columns and peak memory
use medians across runs. The host timer excludes diagnostic replay. No parity
dump or UTF-16 recheck ran during timing.

| Store | Build | Cold p50 | Cold p95 | Warm p50 | Warm p95 | Peak MiB |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Kolobok | Baseline | 0.904 | 0.971 | 0.452 | 1.915 | 250.5 |
| Kolobok | Final | 0.972 | 1.592 | 0.455 | 1.880 | 235.6 |
| NYARS | Baseline | 1.024 | 1.418 | 0.459 | 1.667 | 252.6 |
| NYARS | Final | 1.056 | 1.304 | 0.457 | 1.622 | 252.8 |

Warm medians moved by less than 0.004 ms. Both first-query medians increased.
Kolobok's slowest first query rose by 0.62 ms. Repeat with more cold samples
on target devices before drawing a startup conclusion.

A separate allocation check ran the first three Kolobok reader-contrast cases
(grapes, martial-arts, rain) with Core and Jiten in fresh processes. The loaded
case records matched. Instruments recorded both traces but its exported tables
omitted counts. Full malloc stack logging with `leaks --noContent --fullStackHistory`
and `malloc_history -allEvents` gave the following totals for heap events.

| Build | ALLOC events | Requested bytes | FREE events |
| --- | ---: | ---: | ---: |
| Baseline | 1,564,807 | 296,262,864 | 1,558,584 |
| Final | 1,564,806 | 296,266,125 | 1,558,583 |

The 3,261 extra bytes include process startup, both profiles, replay and report
serialization. One pair cannot isolate per-tap cost or establish a memory trend.

## Check the build

The all-feature workspace passed 1,565 tests. All 13 optional tests passed
separately, including the three full Kolobok tests after setting
`TACHIBANA_TEST_KOLOBOK` to the verified archive. The contract filter passed
nine tests, Python passed 21 and the two WASM suites passed five and one.
Workspace check, standalone examples, formatting and strict Clippy passed.
No physical-device or hosted CI results are included.
