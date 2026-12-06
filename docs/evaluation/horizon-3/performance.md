# Horizon 3 policy latency and memory

The 2026-11-01 benchmark covers native performance for the project owner and reviewers of items 3.1–3.4.
It completes the native portion of [the remaining benchmark work](../../horizon-3-remaining.md), including
warming up each text, alternating variants, timing session open and cold and warm lookups separately, and
measuring memory. The tables retain measurements for `*_weighted_early` taken before `WeightedEarly` was
removed. The [ranking report](ranking-experiments.md) covers result quality and awaits manual annotation.
Profile selection is part of that quality review. This report uses native benchmark measurements from
the JSON in `2026-11-01/perf/`.

## Summary

All eight experimental policy variants met the [protocol targets](remaining-experiments.md) of up to +20%
p95 and +10% RSS on the median. Median warm p95 ratios relative to the control ranged from 0.985 to 1.039,
and peak RSS ratios ranged from 0.995 to 1.005. The slowest variant was `contextual_weighted_tie` on Kolobok
(×1.039 and ×1.035 in two runs). Paired median RSS differed from the controls by at most 0.5%. The policies
reorder or discard paths that lookup has already found. Every variant generated the same number of
candidates as its control. The SudachiDict core runs exercised available nested splits and included
`contextual + boundaries`. Median p95 ratios ranged from 0.987 to 1.019 and RSS ratios from 0.999 to 1.003.
The worst round reached ×1.084 for p95 and ×1.021 for RSS.

These figures cover latency and memory on 360 v1 texts in a native build. Wasm performance remains
unmeasured and result quality on independent data remains unverified. The quality review will determine
whether each policy joins a profile, stays experimental, or is dropped.

## Evidence

| Finding | Confidence | Source |
|---|---|---|
| Median p95 and RSS met the budgets for every policy on both dictionaries and in the second Kolobok run | Confirmed | `2026-11-01/perf/*/report.json`, `summary.*.p95_ratio_median`, `rss_ratio_median` |
| In one round of the first Kolobok run, p95 for `contextual_weighted_tie` reached ×1.234 and RSS for the extended variants reached ×1.16–1.19 | Confirmed | `perf/kolobok/report.json`, `summary.*.p95_ratio_max`, `rss_ratio_max` |
| The second run did not reproduce the outliers. Its worst p95 ratio was 1.063 and worst RSS ratio was 1.030 | Confirmed | `perf/kolobok-repeat/report.json` |
| The RSS outlier came from one control round at 92 MiB. Typical RSS was 109 MiB | Confirmed | `perf/kolobok/report.json`, `runs.reader_extended[*].peak_rss_bytes` contained 107, 92, 109, 109, 109, 109, and 109 MiB |
| The p95 outlier came from one round at 1292 µs for `contextual_weighted_tie`. Its other rounds took 1028–1127 µs | Confirmed | `runs.reader_contextual_weighted_tie[*].warm_p95_ms` |
| Host activity caused the outliers. Load average was about 3.5–4 across the runs | Hypothesis | `perf/*/manifest.json`, `load_average_*`. The sandbox blocked `ps`, so the benchmark did not inspect host processes |
| Every policy generated the same number of candidates as its control | Confirmed | `summary.*.candidates_ratio` was 1.000 for all variants |
| On core, all eight policies met the budgets on both the median and worst round. The `nested` p95 ratio was ×0.997 on Kolobok and ×1.007 on NYARS | Confirmed | `perf/core/{kolobok,nyars}/report.json`. Dictionary hash `e815659f…` matches the one pinned in the ranking run manifests |
| `contextual + boundaries` also met the budgets on small. p95 was ×1.016 on Kolobok and ×0.991 on NYARS. RSS was ×0.999 and ×1.000, respectively | Confirmed | `perf/small-contextual-boundaries/*/report.json` |
| The core analyzer used more memory than small. Contextual RSS was 231.8 MiB on core and 173.6 MiB on small | Confirmed | `perf/core/kolobok/report.json`, `perf/kolobok/report.json`, `summary.reader_contextual.peak_rss_bytes` |
| The weighted modes returned fewer hits than the controls (2546 vs. 2587 on Kolobok, 1240 vs. 1269 on NYARS) | Confirmed | `summary.*.hits_returned`. This is consistent with choosing the lowest cost per article, span, and `MatchKind` |
| The benchmark covers native lookups on a fixed set of texts | Confirmed | See Benchmark limitations below |

## Method

[`scripts/horizon3-perf.py`](../../../scripts/horizon3-perf.py) runs the `examples/horizon3_perf.rs` example
(historical path `../../../examples/horizon3_perf.rs`). Each run includes 7 rounds with 3 warmup passes
and 5 timed repetitions per text, across 360 texts per dictionary.

- Each variant runs in its own process. The driver reads peak RSS for that process via `wait4`. RSS
  includes the installation, the Jiten frequency dictionary, and SudachiDict small `20261015`.
- The driver rotates variant order by the round number and reverses it on odd rounds, so each variant
  runs in different positions.
- The time for each text is the median of its five repetitions after warming up that text. The driver
  computes p50 and p95 across the 360 per-text values.
- Each ratio pairs a variant and its control from the same round. The controls are `reader_extended` for
  extended variants and `reader_contextual` for contextual variants. The report gives the median, minimum,
  and maximum of the seven ratios.
- The cold lookup is the process's first lookup, before warmup. The driver records session opening as
  `session_open_ms` and records the time to open the analyzer and frequency ZIP separately as `engine_open_ms`.

The report sets `within_p95_budget` and `within_rss_budget` to true only when the worst paired ratios are at
most 1.20 and 1.10, respectively. Under this stricter rule, the reported outliers caused three variants to
exceed the RSS budget and one to exceed the p95 budget in the first Kolobok run.

## Results

Ratios to the controls. Parentheses show the second Kolobok run. Ranges give the minimum and maximum
across rounds.

| Policy | Kolobok p95 | Kolobok RSS | NYARS p95 | NYARS RSS |
|---|---|---|---|---|
| extended + WeightedTieBreak | 1.008 (1.006) | 1.001 (1.000) | 1.006 | 0.999 |
| extended + WeightedEarly | 1.003 (1.021) | 1.000 (0.995) | 1.008 | 1.001 |
| extended + boundaries | 1.010 (0.994) | 1.002 (0.999) | 1.010 | 0.999 |
| contextual + name filter | 1.015 (1.008) | 0.999 (1.001) | 0.985 | 1.001 |
| contextual + WeightedTieBreak | 1.039 (1.035) | 0.999 (0.999) | 0.985 | 1.005 |
| contextual + WeightedEarly | 1.012 (1.000) | 0.998 (1.002) | 0.994 | 1.005 |
| contextual + nested A/B/C | 1.011 (1.005) | 1.000 (1.000) | 0.985 | 0.999 |

In the first Kolobok run, `reader_extended` measured p50 0.285 ms, p95 1.044 ms, and RSS 108.9 MiB.
`reader_contextual` measured p50 0.289 ms, p95 1.043 ms, and RSS 173.8 MiB. On NYARS, the same controls
measured p50 0.121 and 0.123 ms, p95 0.814 and 0.802 ms, and RSS 109.0 and 173.3 MiB, respectively.
The analyzer accounts for the difference in RSS between the two profiles (about 65 MiB). Variants
within each profile used the same memory. Cold first lookups took 1.0–1.3 ms on Kolobok and 0.86–1.12 ms
on NYARS, with all variants within those ranges.

These ranges show the variants with the greatest spread in the first run. The first four rows exceeded
a budget in the worst round (RSS ×1.16–1.19 for three extended variants and p95 ×1.234 for the fourth
variant). The fifth row stayed within both budgets.

| Run | Policy | p95 min–max | RSS min–max |
|---|---|---|---|
| Kolobok | extended + WeightedTieBreak | 0.958–1.038 | 0.971–1.193 |
| Kolobok | extended + WeightedEarly | 0.970–1.047 | 0.977–1.165 |
| Kolobok | extended + boundaries | 0.952–1.047 | 0.999–1.164 |
| Kolobok | contextual + WeightedTieBreak | 0.952–1.234 | 0.804–1.002 |
| NYARS | extended + WeightedEarly | 0.921–1.133 | 0.997–1.006 |

In the second Kolobok run, the worst p95 ratio was 1.063 (`contextual + name filter`) and the worst RSS
ratio was 1.030 (`contextual + WeightedEarly`). Within each variant, p95 typically varied by 3–14% across
rounds (`warm_p95_round_spread`). The largest spread was 26% for `contextual + WeightedTieBreak` in the
first Kolobok run.

### SudachiDict core and `contextual + boundaries`

The same method used 7 rounds and 360 texts with SudachiDict core 20261015, SHA-256
`e815659f6ad6f6118725103d47d317d660276ff3a15f668f8fc123ec3c4e6646`. The controls were `reader_extended`
and `reader_contextual` on core. The table gives median ratios to the control, with minimum and maximum
ratios across rounds in parentheses.

| Policy | Kolobok p95 | Kolobok RSS | NYARS p95 | NYARS RSS |
|---|---|---|---|---|
| extended + WeightedTieBreak | 1.010 (0.978–1.084) | 1.003 | 0.987 (0.973–1.038) | 1.000 |
| extended + WeightedEarly | 1.010 (0.993–1.042) | 1.002 | 1.011 (0.956–1.032) | 1.002 |
| extended + boundaries | 1.001 (0.955–1.054) | 1.000 | 1.008 (0.964–1.016) | 0.999 |
| contextual + name filter | 1.003 (0.983–1.047) | 1.000 | 1.004 (0.966–1.043) | 1.000 |
| contextual + WeightedTieBreak | 1.008 (0.946–1.026) | 1.000 | 1.012 (0.977–1.026) | 1.001 |
| contextual + WeightedEarly | 0.997 (0.948–1.058) | 1.000 | 1.019 (0.972–1.031) | 1.000 |
| contextual + nested A/B/C | 0.997 (0.960–1.020) | 1.001 | 1.007 (0.978–1.023) | 1.001 |
| contextual + boundaries | 1.001 (0.978–1.024) | 1.000 | 0.993 (0.983–1.019) | 1.001 |

The highest RSS ratio across rounds was ×1.021 for `extended + WeightedTieBreak` on NYARS. On Kolobok,
the core controls measured p50 0.283 ms, p95 1.028 ms, and RSS 108.8 MiB for `reader_extended`, and
p50 0.282 ms, p95 1.035 ms, and RSS 231.8 MiB for `reader_contextual`. On NYARS, the same controls measured
p50 0.121 and 0.123 ms, p95 0.799 and 0.801 ms, and RSS 108.8 and 231.7 MiB, respectively. Host load average
during these runs ranged from 2.8 to 5.2.

On small, `--only` selected `contextual + boundaries` and its `reader_contextual` control, giving two variants
per run.

| Dictionary | p95 median (min–max) | RSS median (max) |
|---|---|---|
| Kolobok | 1.016 (0.981–1.042) | 0.999 (1.000) |
| NYARS | 0.991 (0.970–1.031) | 1.000 (1.005) |

On Kolobok, `contextual + boundaries` and its control both returned 2587 hits. On NYARS, both returned
1269. These runs measured performance only. Result quality for `contextual + boundaries` remains
unmeasured because `eval` lacks this variant.

## Interpretation

- The +20% p95 and +10% RSS budgets allow every policy by the median. `contextual + WeightedTieBreak`
  showed the largest median p95 increase, +3.9% and +3.5% in the two Kolobok runs and −1.5% on NYARS.
- On Kolobok, the 1–4% increases and ratios below 1 fall within typical round-to-round variation.
  Within a variant, p95 usually varied by 3–14%.
- The quality review already rejected `WeightedEarly`. Its measured performance leaves that decision in place.
- Peak RSS measures the whole process with the shared dictionaries and combines the policy's memory use with
  the analyzer's. Median ratios of 0.995–1.005 show no measurable increase from any policy.

## Benchmark limitations

- The benchmark ran on native macOS on Apple Silicon. WebAssembly latency and linear heap usage need
  separate measurement.
- Each dictionary used one set of 360 texts from the existing v1 dataset, which was available for tuning.
  The workload represents those texts. Here p95 is the 18th-slowest text out of 360.
- Host load average was 3.5–4.0 before and after the runs. The benchmark did not inspect other processes.
  The report gives the minimum and maximum alongside the median and includes a repeat run on Kolobok.
- The driver times one call to `HostSession::lookup_japanese_at`. Article loading and card assembly
  in `lookup_reader_cards*` are outside this measurement.
- The [core diagnostics](sudachi-core-diagnostics.json) verify one split example. Core provides modes B
  and A for `国家公務員`. Small leaves this token unsplit. The v1 datasets rarely exercise splits, so
  `nested` may cost more on natural Japanese text with long compounds.
- The core dictionary was stored in `/private/tmp/jpdict-uv-cache/`. Each run's `manifest.json` records
  its hash. If the directory has been cleared, download the dictionary again and verify the hash.

## SQLite settings for snapshot reads (2026-11-15)

This benchmark measured the effect of retaining a shared lock on snapshots with
`PRAGMA locking_mode = EXCLUSIVE` in `Reader::open` (`src/storage/sqlite.rs`). The run used the same
`scripts/horizon3-perf.py` driver and `examples/horizon3_perf.rs` example, with
`--only reader_extended,reader_contextual`, a copy of the Kolobok installation at `data/kolobok`,
360 `sdk-eval-v1` texts, Jiten frequencies, and SudachiDict small 20261015. It used a release build with
`sudachi` and `zstd-c`, rustc 1.100.0, macOS arm64, and commit `ccac3b6` with uncommitted changes.
Each variant ran three times for 7 rounds, alternating variant order. The table gives ratios of medians
to the binary with the setting disabled in the same series. A temporary environment variable in
`Reader::open` selected the settings. The crate has no such switch. To reproduce the `locking_mode`
series, use the existing `PRAGMA locking_mode=EXCLUSIVE` in `Reader::open` and remove it for the baseline.

| Setting | `reader_extended` p50 / p95 | `reader_contextual` p50 / p95 | Series |
|---|---|---|---|
| `mmap_size=256MB` (RSS +25 MiB) | 0.962 / 0.981 | 0.982 / 0.990 | 1 |
| `temp_store=MEMORY` | 0.978 / 0.968 | 0.992 / 1.003 | 1 |
| `cache_size=-65536` (RSS +6 MiB) | 0.985 / 0.987 | 0.990 / 0.990 | 1 |
| `locking_mode=EXCLUSIVE` | 0.929 / 0.962 | 0.936 / 0.973 | 1 |
| All three other settings combined | 0.970 / 0.978 | 0.965 / 1.001 | 1 |
| `locking_mode=EXCLUSIVE` | 0.916 / 0.963 | 0.938 / 0.972 | 2 |
| `immutable=1` (URI) | 0.934 / 0.976 | 0.932 / 0.970 | 2 |
| `locking_mode=EXCLUSIVE` | 0.939 / 0.947 | 0.926 / 0.982 | 3 |
| Explicit `BEGIN` per connection | 0.933 / 0.931 | 0.913 / 0.962 | 3 |
| `BEGIN` with EXCLUSIVE | 0.935 / 0.948 | 0.922 / 0.967 | 3 |
| `ANALYZE` on a copy of the snapshot (schema lacks `sqlite_stat1`) | 1.001 / 0.984 | 0.981 / 0.978 | Separate run |

All variants returned the same hit counts as baseline, 2503 and 2484. Across the three runs of each
variant, p50 varied by about 1% and p95 by about 2.5%. The p50 improvement from `locking_mode`, `immutable`,
and `BEGIN` (6–9%) exceeded that variation. The p95 improvement (2–7%) was near the noise floor, consistent
with the caveat above about changes of 1–4%. The other settings performed within baseline variation.

A separate benchmark tested a `lookup_ranked_batch` query change that called `jp_frequency` once per
subquery row instead of twice. On the two dictionaries, p50 ratios were ×0.977–0.985 and p95 ratios
were ×0.985–1.025. Results were identical on 28 `eval` datasets. The query change was reverted.

## Reproduction

Run from the crate root after `cargo build --release --features sudachi --locked --example horizon3_perf`.

```sh
python3 -B scripts/horizon3-perf.py \
  --store data/kolobok --dataset ../docs/datasets/sdk-eval-v1.jsonl \
  --frequency ../docs/datasets/jiten-frequency/jiten-global-2026-10-21.zip \
  --context ../09-experimental/context-ranking/.venv/lib/python3.12/site-packages/sudachidict_small/resources/system.dic \
  --context-edition small --context-version 20261015 \
  --output /private/tmp/horizon3-perf-kolobok
```

For NYARS, set `--store` to `data/nyars`, set `--dataset` to
`../docs/datasets/frequency-guarded/sdk-eval-v1-nyars.jsonl`, and choose a new output directory.
The `--only reader_contextual_boundaries` flag runs that variant and its control. The script refuses to
overwrite an existing directory. On success it exits with code 0 and writes `report.json`,
`manifest.json`, and `run.log`. The manifest records the commit, binary hash, and input hashes.
For core, supply its `system.dic` and `--context-edition core`.

This benchmark used base commit `1532bb7`. The only working tree additions were the new
`examples/horizon3_perf.rs` and `scripts/horizon3-perf.py` and the untracked `docs/horizon-3-remaining.md`.
