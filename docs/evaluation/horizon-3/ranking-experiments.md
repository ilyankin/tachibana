# Horizon 3 path costs, boundary preferences, and nested units

Stages 3.2–3.4 are opt-in policies in the native API, contract, reader configuration, and CLI. Comparing
weights after score and frequency slightly improved Kolobok Top-3 and Hit@5 while preserving Top-1 and
recall. Comparing weights earlier reduced quality and was rejected for promotion. Boundary preferences
and nested units did not improve aggregate v1 metrics.

All new policies default to disabled. Checks on known data are complete. Promotion to an active profile
requires new manual labels and separate latency testing. [remaining-experiments.md](remaining-experiments.md)
records the conditions set before implementation. This report gives the measured results and limits.

## Conditions and sources

Reader limit of 16 hits, one pinned dictionary in each installation, Jiten global `2026-10-21`, and the same
v1 data as the original baseline. The name filter, costs, boundaries, and nested units run as separate variants.
Passing multiple flags to the evaluator adds independent ablation variants.

Final reports include full options, metrics, paired comparisons, and hashes.

- Small: Kolobok (`2026-11-01/ranking/small/kolobok/report.json`),
  NYARS (`2026-11-01/ranking/small/nyars/report.json`).
- Separate switch to core: Kolobok (`2026-11-01/ranking/core/kolobok/report.json`),
  NYARS (`2026-11-01/ranking/core/nyars/report.json`).
- Fixes and regressions by metric and first-hit changes: case-deltas.json (`2026-11-01/ranking/case-deltas.json`).

A manifest and run.log accompany each report. Source and report hashes were verified against the files on disk.
Both original small controls matched the stage 3.0 aggregate baseline metrics exactly. The initial Kolobok
(`2026-11-01/remaining/kolobok/report.json`) and NYARS (`2026-11-01/remaining/nyars/report.json`) runs are preserved
and had the same final quality metrics. The v1 data informed the design, so the results are a regression check.

## 3.2. Transformation costs

Initial weights follow the roadmap. Technical normalization and ordinary deinflection cost 1, iteration marks
and kanji variants cost 5, prolongation, emphasis, and SoundChange/NContraction cost 15, and kana conversion costs 25.
`Nfkc` costs 1, including `㍿ → 株式会社`. The experiment leaves the semantic safety of other Unicode compatibility
expansions open.

| Mode | Comparison order within a span |
|---|---|
| PathLength (`Legacy` before 2026-11-01) | dictionary → reverse kana conversion → MatchKind → score → auxiliary_depth → frequency → path lengths |
| WeightedTieBreak | same order with cost before path lengths |
| WeightedEarly | dictionary → reverse kana conversion → MatchKind → cost → score → auxiliary_depth → frequency → path lengths |

As before, `auxiliary_depth` applies only to FrequencyGuarded. Dictionary priorities, MatchKind, and kana direction
remain above cost. Span comparisons are independent of cost. Before SQL lookup, candidates of the same original
length are ordered by cost within the existing budgets.

Normalization keeps the cheaper chain for the same word before variant deduplication. All intermediate seeds
remain available for later stages. Morphological states stay separate because identical strings can differ in class,
internal rule mask, written flag, and cycle constraints. After the dictionary validates the class, the cheapest
path is selected for each entry, span, and MatchKind. Ties are stable and the chain is retained. When limits are
reached, the minimum covers only generated valid paths.

Results for small:

| Variant | Kolobok Top-1 / 304 | Recall / 304 | Top-3 / 304 | NYARS Top-1 / 150 | Recall / 150 |
|---|---:|---:|---:|---:|---:|
| Extended | 275 | 302 | 294 | 141 | 145 |
| Extended + WeightedTieBreak | 275 | 302 | 295 | 141 | 145 |
| Extended + WeightedEarly | 261 | 301 | 293 | 139 | 145 |
| Contextual | 278 | 302 | 297 | 142 | 145 |
| Contextual + WeightedTieBreak | 278 | 302 | 298 | 142 | 145 |
| Contextual + WeightedEarly | 276 | 301 | 297 | 141 | 145 |

Recall here measures accepted answers in the main list and excludes the separate search up to 1000 hits.
WeightedTieBreak also improved Kolobok Hit@5 from `297 → 298` for Extended and `300 → 301` for Contextual.
None of the nine per-case quality flags regressed. Top-3 changed on `eval-0132` and `eval-0023`, and Hit@5
changed on `eval-0093`. The conclusion is limited to these few cases. Statistical significance and generalization
remain unestablished.

WeightedEarly loses, among other examples, `グレた`, `ツカレタ`, and limited-list recall for `いこー`.
Prioritizing cost over score and frequency changes entry selection and how the hit budget is used. That behavior
is expected, but the result rules it out as a default. FP stayed at `4/40` for Kolobok and `1/40` for NYARS.

`JapaneseLookupHit::transformation_cost()` returns the cost of the displayed chain. `WeightedEarly` was removed
after this run because it lost Top-1 and recall on v1. It remains listed here as an experimental result.
CLI `search-at --weighted-costs` selects WeightedTieBreak. SourceOrder requires PathLength. Reader Recall
preserves the original order and candidates.

## 3.3. Boundary preferences without an analyzer

`boundary_ranking` compares already discovered alternatives before the final hit limit. When a span captures one
particle on the left, it prefers a hit starting at the tap with the same end and a length of at least two characters.
On the right, it checks for a captured particle on a spelling path separately. These are weak signals for
morphological boundaries.

A direct dictionary headword protects the whole span, including technically equivalent normalizations.
A trailing particle does not split a verb chain. The policy retains candidates and only reorders a complete list.
With a small limit the preference affects selection. Generation and ranking budgets stay the same, so alternatives
that miss those budgets are unavailable to the rule.

Tests verify the correction `はやめて → 早める` when tapping `や`, right-side capture, taps after emoji, a limit of 1,
and protection of `と金`, `目の前`, `火の粉`, `國の`, and verb chains. On v1, metrics and first hits match Extended,
which already uses `forward_span_chars = 2` to address some left capture. The effect of the additional rule on
new natural text remains unestablished.

## 3.4. Nested A/B/C units

`ContextAnalysis` stores the primary C list and separate `AnalyzedUnit` values containing a parent span and an
A/B mode. The default implementation of `ContextAnalyzer::analyze_with_units` returns no nested units, allowing
existing custom analyzers to keep working. Sudachi uses `split_into` with a reusable buffer and no retokenization.
The session caches the complete result for repeated taps.

Supported noun-phrase spans under the tap receive priority before generation and SQL budgets and reserve one
hit each before the final limit. For an initial tap, the whole C unit comes first, followed by the component.
Inside the word, the order is A, whole C, then B if distinct. The order is restored after the flat context proposal,
and `NestedUnitsAtTap` marks the change. The rule preserves verb-chain behavior.

Splits must cover the parent exactly with contiguous source spans. Invalid coordinates and incomplete splits are
rejected. OOV tokens yield no supported spans. Empty nesting preserves the prior policy. Two cards require distinct
term/reading values, both entries, adequate budgets, and a limit of at least two hits. Existing reader code groups
matching entries from different dictionaries.

Diagnostics:

| Edition 20261015 | C for 国家公務員 | B | A |
|---|---|---|---|
| small | 国家 / 公務 / 員 | no separate split | no separate split |
| core | 国家公務員 | 国家 / 公務員 | 国家 / 公務 / 員 |

[Rust small](sudachi-diagnostics.json), [Rust core](sudachi-core-diagnostics.json).
Core SHA-256: `e815659f6ad6f6118725103d47d317d660276ff3a15f668f8fc123ec3c4e6646`.
Core was downloaded separately to a temporary cache. SDK installation and the selected edition stayed the same.

With small, nesting left v1 unchanged. With core, it preserved Top-1 and recall at `277/304` and `302/304` on
Kolobok and `142/150` and `145/150` on NYARS. Four first answers on Kolobok switched to accepted components:
`県議会議員 → 議員`, `国会議員 → 議員`, `定期的 → 定期`, and `宣誓式 → 宣誓`. Both answers in each case are
accepted by the labels. The edition switch alone reduced Kolobok Top-1 from `278 → 277`. Treat that as a
separate effect and keep edition changes explicit.

## Runtime cost and verification

The final JSON files record p50/p95 and first-request latency. The historical `warm_*` field measures a pass
in an open session after one probe request. The first variant also warms pages and caches for later variants.
These figures establish neither a speedup nor compliance with the +20% p95 budget. Promotion requires a
separate measurement with per-text warm-up and alternating variant order.

Whole-process RSS was 173.5 MiB for small Kolobok, 177.2 MiB for small NYARS, 230.5 MiB for core Kolobok,
and 230.2 MiB for core NYARS. Each process contains several sequential variants, so per-policy memory and
Wasm heap require separate measurements.

`cargo test --all-features --locked` passed (19 unit, 472 table, 187 integration, 4 doc tests, with 1 unit and
8 integration tests on external data skipped). Clippy with `-D warnings`, the pure-Rust check, rustfmt, and
the Sudachi patches check passed. A separate test of real small and core analyses passed. The Node/Wasm test
passed and Wasm with the sudachi feature compiled. Two FST tests and five Python tests passed.
See [wsd-pilot.md](wsd-pilot.md) and [frequency-fst.md](frequency-fst.md) for the WSD and frequency index results.
