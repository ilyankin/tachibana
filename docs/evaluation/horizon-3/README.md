# Horizon 3 reader lookup baseline

> Archived experiment. The old CLI names, revisions and local paths describe the original runs.
> Some revisions are absent from this repository. For Tachibana 2.0 use the [evaluation guide](../README.md).

Stage 3.0 compares the existing `Extended` and `Contextual` profiles before the lookup rules changed.
The earlier labeled data serve as a regression baseline. A new independent dataset with human review of senses
and negative cases is still pending. The [queue of 60 excerpts](review-v1/README.md) for that review was frozen
separately, with answers still unlabeled at this stage.

The raw reports from `2026-11-01/` and `2026-11-03/` (`report.json`, `run.log`, `manifest.json`) were removed
from the tree in 1.2.0. Paths to those files in the reports refer to commit `9a97035`.

See the reports on [ranking ablations for stages 3.2–3.4](ranking-experiments.md), [rendaku](rendaku.md),
[removal of rendaku and boundary ranking](experimental-removal.md), [particle capture](particle-capture/README.md),
[particle homophones](particle-homophones/README.md),
[profile promotion](promotion.md), the [WSD pilot](wsd-pilot.md), and the [FST measurements](frequency-fst.md).

## Recorded settings and metrics

`jpdict eval --reader-profiles` checks that the dataset matches the installed dictionary and runs
`reader_extended`. Since decision 0039, that name refers to the profile with promoted policies. Use
`reader_extended_baseline` (the `--baseline` flag or any experimental flag) for the profile from before
the decision. Earlier reports call that baseline `reader_extended`. The `--context` option adds
`reader_contextual`. Both profiles receive the same dictionary installations and frequency dictionary.
The report records exact settings in `variants.*.reader_options`. The reader policy sets the limit.
Historical A/B/C settings are preserved.

`--filter-katakana-names` with `--context` adds `reader_contextual_name_filtered`. The original
Extended and Contextual profiles remain as controls. The comparison records false positives across the
full list, lost positive answers, and removed paths in `katakana_name_candidates_filtered`.
`reader-baseline.py` accepts the same flag. Use a new report directory for each experiment.
The [name filter report](name-filter.md) describes the scope, first-variant regression, and current results.

`returned_candidate_recall_*` counts correct answers in the main limited list. The older
`candidate_recall_*` includes a separate diagnostic search for up to 1000 hits. `recall_probe_used`
records which cases use it. Main query timing excludes the probe. `limits_reached` and
`candidates_generated` help distinguish truncation from a missing morphological path. `session_open_ms`
excludes analyzer and frequency ZIP startup.

[`reader-baseline.py`](../../../scripts/reader-baseline.py) saves `report.json`, `run.log`, and `manifest.json`
with the commit, hashes for source, binary, dataset, frequency data, and SudachiDict, the Rust version,
platform, command, and process duration. On macOS and Linux, `wait4/getrusage` measures peak RSS of the
entire child process, including dictionary and analyzer loads. Frequency index size and WebAssembly
memory require separate measurements. An existing report directory is never overwritten.

## 2026-11-01 measurement

The figures come from the Kolobok (`2026-11-01/kolobok/report.json`) and NYARS
(`2026-11-01/nyars/report.json`) reports. They use the earlier labeled v1 data, separate from the
1046-query dataset mentioned in the roadmap.

| Dictionary and profile | Top-1 in-dict | Top-1 all positives | Main list recall | FP | p50 / p95, ms |
|---|---|---|---|---|---|
| Kolobok, Extended | 275/304 | 275/320 | 302/304 | 4/40 | 0.892 / 4.434 |
| Kolobok, Contextual | 278/304 | 278/320 | 302/304 | 4/40 | 0.392 / 1.366 |
| NYARS, Extended | 141/150 | 141/320 | 145/150 | 1/40 | 0.307 / 1.729 |
| NYARS, Contextual | 142/150 | 142/320 | 145/150 | 1/40 | 0.180 / 0.993 |

Context fixes 12 cases and regresses 9 on Kolobok. It fixes 1 case with no regressions on NYARS.
The different in-dictionary denominators reflect the availability of accepted entries. End-to-end metrics
retain all positive cases. Results for the same texts mapped to different dictionaries are dependent.

The complete process with frequency data and the analyzer reached peak RSS of about 172 MiB for each
dictionary. Exact byte counts and conditions are in the Kolobok (`2026-11-01/kolobok/manifest.json`) and
NYARS (`2026-11-01/nyars/manifest.json`) manifests. Each profile ran once in a fixed order, so the latency
comparison is descriptive. The data do not establish a general accuracy or speed improvement.

## Run the baseline

Run from the crate root with an existing Kolobok installation, the pinned dataset, Jiten frequency data,
and SudachiDict small 20261015 from the collection's research environment.

```sh
cargo build --release --features sudachi --locked --bin jpdict
uv run --no-project scripts/reader-baseline.py \
  --store data/kolobok --dataset ../docs/datasets/sdk-eval-v1.jsonl \
  --frequency ../docs/datasets/jiten-frequency/jiten-global-2026-10-21.zip \
  --context <system.dic> \
  --context-edition small --context-version 20261015 \
  --output /private/tmp/horizon3-kolobok-run
```

For NYARS, change `--store` to `data/nyars`, select
`../docs/datasets/frequency-guarded/sdk-eval-v1-nyars.jsonl`, and specify a new output directory.
Omitting `--context` measures only `Extended`. Run historical eval without `--reader-profiles`.
A successful run exits with code zero and writes the report and a manifest containing the report hash.

## Conditions for later stages

The known set is open for tuning, so its earlier `held_out` designation no longer establishes independent
generalization. Use a new set split by document and, for paradigms, by lemma. Allow acceptable alternatives
for disputed cases and record gold label changes separately from algorithm changes.

Keep the existing `Recall` behavior and direct matches for experimental katakana filtering. Use the
regression baseline to verify that positive cases and reference morphological paths remain covered.
Fixing a false positive requires removing the forbidden answer from the whole list. Define new positive
and negative cases of stylistic katakana in advance for the final check.

A single timing run describes one configuration. For performance acceptance, set a latency budget before
tuning and compare repeated sequential runs on an idle host. Measure native and WebAssembly memory
separately. Baseline figures do not establish a speedup.
