# Horizon 3 reader profiles with promoted policies

This report, dated 2026-11-01, records acceptance evidence for stages 3.1–3.4.
The `contextual` profile enables the personal-name filter and nested A/B/C units.
Both `reader()` profiles enable WeightedTieBreak. The report compares each profile
with its previous configuration (`reader_*_baseline`) across the Horizon 3 datasets.
Labels come from UD and UniDic or from a language model (`review-v1-model` and
`wsd-review-model`). A Japanese speaker did not review them.

Neither profile regressed on the initial 16 datasets with SudachiDict small or core.
On the 17th dataset, taps at the start of compound words, the contextual profile with
core lost one of 54 NYARS cases. On core, contextual nested units improved Top-1 for
8 of 200 Kolobok compounds and 9 of 200 NYARS compounds. They also improved 5 and 4
of 150 katakana cases, respectively. The name filter reduced false positives on
katakana names from 91/95 to 37–38/95 on Kolobok and from 35/95 to 10/95 on NYARS. It
reduced v1 false positives to zero. WeightedTieBreak improved extended Top-3 by one
case on v1 and one case on fresh-v1. The `review-v1-model` and WSD results were
unchanged. Those datasets contain no katakana names and few compounds.

## Evidence

| Finding | Confidence | Location |
|---|---|---|
| Neither profile regressed against its baseline on the initial 16 datasets with small or core | Confirmed | `2026-11-01/promotion/{small,core}/*/report.json`, `scripts/promotion-summary.py` |
| Contextual false positives on katakana names: Kolobok 91→38 (small) and 91→37 (core), NYARS 35→10. On v1, Kolobok 4→0 and NYARS 1→0 | Confirmed | `promotion/*/fresh-names-*`, `promotion/*/sdk-eval-v1-*` |
| With core and nested units, contextual Top-1 gained +8/−0 (Kolobok) and +9/−0 (NYARS) on the 200-case datasets | Confirmed | `promotion/core/fresh-nested-*` |
| Contextual Top-1 on the 150 katakana cases gained +5/−0 (Kolobok) and +4/−0 (NYARS) with core. No change with small | Confirmed | `promotion/*/fresh-katakana-*` |
| Inflection Top-3: extended +1 (NYARS), contextual +2 (Kolobok) and +3 (NYARS) | Confirmed | `promotion/*/fresh-inflection-*` |
| On v1 (360 cases), both Kolobok profiles gained +1/−0 for Top-3 and Hit@5 | Confirmed | `promotion/*/sdk-eval-v1-kolobok` |
| No changes on `review-v1-model` (59 and 24) or WSD (12 and 8) | Confirmed | `promotion/*/review-v1-model-*`, `promotion/*/wsd-*` |
| WeightedTieBreak changed the result list for 1.5–10.5% of queries and the first hit for 0 of 1,311 | Confirmed | Table below |
| Kolobok p95 and RSS stayed within budget (+20% and +10%) with small and core | Confirmed | `perf/promotion-{small,core}-kolobok/report.json` |
| 472 `tests/cases` snapshots passed without edits | Confirmed | `cargo test --locked` |
| Compound-start taps (150 from UD, with entries in 144 Kolobok and 54 NYARS cases), core contextual Top-1: Kolobok 0, NYARS −1 (52→51). Before the fixes, −3 and −2 | Confirmed | `2026-11-01/compound-start-{before-fix,after-fix,final}/` |
| All 46 Hotaru fixture taps passed with real dictionaries and core | Confirmed | `hotaru/engine/tests/fixture_lookups.rs` |
| Gains on text outside these datasets, other dictionaries, and WASM | Unverified | Requires independent labels and fresh data |

## Results by dataset

The figures are the same for small and core unless specified. Extended compares
with `reader_extended_baseline` and contextual compares with `reader_contextual_baseline`.

| Dataset | Dictionary | Cases with an entry | Extended | Contextual |
|---|---|---:|---|---|
| fresh names (negative) | Kolobok | 95 | FP 91→91 | FP 91→38 (small), 91→37 (core) |
| fresh names (negative) | NYARS | 95 | FP 35→35 | FP 35→10 |
| fresh katakana | Kolobok | 150 | Unchanged | Core: Top-1 108→113 (+5/−0), span 124→129. Small unchanged |
| fresh katakana | NYARS | 150 | Unchanged | Core: Top-1 125→129 (+4/−0), span 140→144. Small unchanged |
| fresh nested | Kolobok | 200 | Unchanged | Core: Top-1 171→179 (+8/−0), Top-3 191→193, span 179→186. Small unchanged |
| fresh nested | NYARS | 200 | Unchanged | Core: Top-1 173→182 (+9/−0), Top-3 192→193, span 179→188. Small unchanged |
| fresh inflection | Kolobok | 172 | Unchanged | Top-3 145→147 (+2/−0) |
| fresh inflection | NYARS | 172 | Top-3 133→134 (+1/−0) | Top-3 137→140 (+3/−0) |
| fresh boundaries | Kolobok, NYARS | 102 | Unchanged | Unchanged |
| v1 (`sdk-eval-v1`) | Kolobok | 304 | Top-3 294→295, Hit@5 297→298 (+1/−0) | Top-3 297→298 (small) and 295→296 (core), Hit@5 300→301 (+1/−0), FP 4→0 |
| v1 | NYARS | 150 | FP 1→1 | FP 1→0 |
| `review-v1-model` | Kolobok, NYARS | 59, 24 | Unchanged | Unchanged |
| WSD (`wsd-review-model`) | Kolobok, NYARS | 12, 8 | Unchanged | Unchanged |

## Taps at the start of a compound

The first run missed taps on the first character of a compound because
`fresh-v1/nested` covers only internal components. An end-to-end client check found
that a tap on `日` in `日本語教育` returned `日本語` first. Sudachi Core did not
recognize the compound, so the nested-unit policy put `日本語` ahead of its full
dictionary entry. The `outranks_units` function in `src/japanese_lookup.rs` corrects
the order. The frozen `compound-start-v1` dataset checks it on 150 taps from UD GSD
dev and test, using the entry for the full word as the reference.

Core contextual Top-1 against baseline, among cases with a dictionary entry.

| State | Kolobok (144) | NYARS (54) |
|---|---|---|
| Before the fix (`compound-start-before-fix`) | 142 → 139 (−3) | 52 → 50 (−2) |
| After the first fix (`compound-start-after-fix`) | 142 → 141 (−1) | 52 → 50 (−2) |
| Final (`compound-start-final`) | 142 → 142 (0) | 52 → 51 (−1) |

Small and the extended profile had no changes. The remaining case is `鎌倉市`
on NYARS. The tap lands at the beginning of a B unit inside a token where the policy
intentionally selects the A unit. Rerunning the other 16 datasets on the final code
gave the same figures.

## How often WeightedTieBreak changes results

The historical example `../../../examples/horizon3_order_diff.rs` compares complete
result lists, including which entries appear and their order. The table compares
the extended baseline with the same baseline plus WeightedTieBreak on Kolobok,
except for the last NYARS row. Contextual gives the same counts except on v1
(36 instead of 35).

| Dataset | Cases | List changed | First hit changed |
|---|---:|---:|---:|
| v1 (`sdk-eval-v1`) | 360 | 35 (9.7%) | 0 |
| fresh inflection | 172 | 18 (10.5%) | 0 |
| fresh katakana | 150 | 12 (8.0%) | 0 |
| fresh nested | 200 | 3 (1.5%) | 0 |
| fresh boundaries | 102 | 5 (4.9%) | 0 |
| fresh names | 95 | 3 (3.2%) | 0 |
| `review-v1-model` | 60 | 2 (3.3%) | 0 |
| fresh inflection, NYARS | 172 | 12 (7.0%) | 0 |

Each changed list contained a different set of entries. The first hit matched in
every case.

## Speed and memory

The [performance protocol](performance.md) ran seven rounds with a separate process
for each variant and round and a warmup for each text, using v1 and Kolobok. It
compared each profile with its baseline. The budget check used the maximum of seven
paired ratios, with limits of +20% p95 latency and +10% RSS. The busy host (load 5–7)
made the measurements noisy. All ratios stayed within budget.

| Edition | Profile | p95 median | p95 max | RSS median | RSS max |
|---|---|---:|---:|---:|---:|
| small | extended | ×1.035 | ×1.148 | ×0.999 | ×1.026 |
| small | contextual | ×0.999 | ×1.061 | ×1.016 | ×1.027 |
| core | extended | ×1.031 | ×1.052 | ×1.015 | ×1.072 |
| core | contextual | ×1.011 | ×1.112 | ×0.999 | ×1.037 |

## Evaluation limits

- Labels came from UD, UniDic, or the model that developed the policies and labeled
  `review-v1` and WSD. They received no manual review from a Japanese speaker.
- The second ranking fix (decision 0040) was tuned on compound-start-v1. It lacks
  independent confirmation.
- The name dataset was selected for hiragana homographs in the dictionary. The
  elevated 91/95 false-positive rate measures a difficult name sample and does not
  estimate the rate in ordinary text.
- v1 informed rule development. The fresh-v1 data was frozen before running the
  policies, but the promotion decision used its results and is not independently
  confirmed.
- There was one run per dataset. Document-level confidence intervals are in
  `report.json`.
- The name filter depends on SudachiDict's `人名` subtype. After filtering, Kolobok
  retained 25 of 66 distinct names that the analyzer did not tag as names.
- Time and memory were measured only on the busy native host with Kolobok. WASM
  was outside the measurement.
- Dictionary coverage was limited to Kolobok and NYARS. Text results beyond the
  material measured here were unverified.

## Reproduction

```sh
python3 -B scripts/reader-baseline.py --store data/kolobok --dataset <dataset.jsonl> \
  --frequency ../docs/datasets/jiten-frequency/jiten-global-2026-10-21.zip \
  --context <system.dic> --context-edition core --context-version 20261015 --baseline --output <new-directory>
python3 -B scripts/promotion-summary.py docs/evaluation/horizon-3/2026-11-01/promotion
python3 -B scripts/horizon3-perf.py --store data/kolobok --dataset ../docs/datasets/sdk-eval-v1.jsonl \
  --frequency ../docs/datasets/jiten-frequency/jiten-global-2026-10-21.zip --context <system.dic> \
  --only reader_extended,reader_contextual --output <new-directory>
cargo run --release --features sudachi --example horizon3_order_diff -- extended weighted_tie data/kolobok <dataset.jsonl> \
  ../docs/datasets/jiten-frequency/jiten-global-2026-10-21.zip <system.dic>
```

Expect exit code zero, a summary matching the table, and `reader_*_baseline`
variants in each report.
