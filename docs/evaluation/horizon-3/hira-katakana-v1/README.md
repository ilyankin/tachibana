# Katakana normalization of short hiragana fragments

This directory records experiments on short hiragana fragments whose first lookup hit was displaced
by a katakana match from `hiragana_to_katakana`. It contains scripts, a control set, the V1–V6
experiment patch, and result tables. Based on these measurements, `hiragana_to_katakana` stays enabled
by default to find katakana entries. The optional `NormalizationOptions::hiragana_to_katakana_min_chars`
in `src/language/normalize.rs` sets the minimum fragment length. Evaluation in `src/eval.rs` uses
`HIRAGANA_TO_KATAKANA_MIN_CHARS` to test a threshold of `4`.

Paths under `<collection>/` are relative to the original `RustLanguageSDK` collection root.
The original run used `/tmp/claude-501/kata/` for the clone, binaries, and dictionary stores.
To rerun the experiment, build the commit below with the patch and substitute your paths in the commands.
`provenance.json` records the original command.

## Measurement conditions

`provenance.json` records the full conditions.

- Clean clone at commit `ccac3b6` with `kata-variants.patch` applied. Variants V1–V6 read
  `JP_KATA_VARIANT` and `JP_KATA_RANK` from the environment. The crate ships without the patch.
- rustc 1.100.0, release, features `sudachi` and `zstd-c`, macOS 27.0.1 arm64.
- Kolobok ZIP SHA-256 `f0e8a6d8…68b7`, NYARS ZIP `38e10dbe…df89`, rank-based Jiten frequencies
  `579e07a9…`, and SudachiDict small 20261015 with SHA-256 `c5e2bb99…716a`.
- Evaluation command `jpdict -q eval <store> <dataset> --reader-profiles --context <system.dic> --frequency <jiten.zip>`.

## Artifacts

| Path | Contents |
|---|---|
| `kata-variants.patch` | Katakana matching policy variants V1–V6 (SHA-256 `fefa75c2…eddc`, 15,594 bytes) |
| `hira-control-v1.jsonl` | 250 synthetic regression cases from high-frequency Jiten katakana headwords converted to hiragana and placed in `{w}`, `{w}をする`, `{w}がある`, or `{w}を見る`. The expected first hit is the katakana headword (SHA-256 `5a767561…d0bc`). |
| `provenance.json` | Commit, binaries, dictionaries, command, options, and datasets |
| `scripts/` | Control-set generation, evaluation on 28 datasets, summaries, and tap comparisons |
| `gsd/` | UD GSD annotation. [`prep.py`](gsd/prep.py) extracts sentences and reference spans, and [`analyze.py`](gsd/analyze.py) summarizes results. |
| `results/` | `control-results.txt` (control), `gsd-h2k-tables.txt` (GSD), `summary.md` and `summary-compact.txt` (variants across 28 datasets), `changed-*.tsv` (first-hit changes), `taps-compare.txt`, `hira-min-summary.txt` (minimum-length policy, option `--hiragana-min`), and `sets.tsv` (dataset list) |

## Large files outside the repository

Use the hashes to verify reproduced copies.

| File | Size | SHA-256 |
|---|---|---|
| `hira-control-v1-full.jsonl` (11,943 pairs) | 6.5 MB | `7987f005762712dfcdb0047b989f95af19e7e4db6a31a7718d2f2f5fde7fd9fe` |
| `hira-fresh-queue-v1.jsonl` (2,924 rows, `gold: null`, manual review queue) | 3.3 MB | `1a9fa0fb00e3b6c97f2fd7bd3a6dcb275c7a3a371a43735b64b1972718739dbd` |
| `eval-reports-raw.tar.gz` (raw `eval` reports by variant) | 3.6 MB | `b50f15762550222e1c8b069baa1f268ffd6c1bc240c4f4e37b2a36c25b769ad5` |

`scripts/build_hira_control.py` builds both control files from the top 8,000 katakana headwords in Jiten's
frequency list. It chooses one template per word for the `hira-control-v1.jsonl` sample using the SHA-256
of `hira-control-v1:<id>`. `scripts/fresh_tatoeba_scan.py` builds `hira-fresh-queue-v1.jsonl` from a
Tatoeba dump whose path and hash are recorded under `tatoeba_dump` in `provenance.json`. All rows are
provisional and marked `needs_review: true`.

## Minimum-length policy (`--hiragana-min`)

The `NormalizationOptions::hiragana_to_katakana_min_chars` option (default 0) skips katakana conversion
for hiragana fragments shorter than the configured character count. The `reader_extended_hira_min` and
`reader_contextual_hira_min` variants use the profile from before decisions 0039, 0041, and 0044
(`reader_baseline`) with a threshold of 4. The `hira-min-summary.txt` run on 2026-11-15 covered 28 Kolobok
and NYARS datasets and 2,566 cases. It used the working tree at `ccac3b6` with the owner's edits and
otherwise followed the above conditions.

| Profile | Top-1 | Top-3 | Span | FP | First-hit changes |
|---|---|---|---|---|---|
| extended | 1816 → 1818 | 2253 → 2259 | 2058 → 2062 | 131 → 131 | 38 |
| contextual | 1986 → 1988 | 2340 → 2344 | 2209 → 2213 | 131 → 131 | 24 |

Both profiles had two Top-1 improvements and zero regressions. Improvements were `アルト → 有る`,
`ブリニ → 振り`, and `キルト → と`. The experiment did not measure latency. The rule was specified
without fitting it to these datasets. All 2,566 cases appeared in earlier runs, so the numbers measure
regression behavior on reused data. See the [evaluation rules](../../../engine-principles.md#evaluation-and-experiments).
