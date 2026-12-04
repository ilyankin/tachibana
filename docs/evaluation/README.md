# Evaluate lookup quality

Pin the dictionary ZIP, installed snapshot, and any frequency data or analyzer dictionary
used in the run. Each JSONL case records its source document, text, tap position, acceptable
answers, and dictionary metadata. The [fixtures](../../tests/fixtures/eval/README.md) require
matching dictionary names, revisions, and SHA-256 hashes.

## Split the data

- Tune on `tuning` and report results on `held_out`. Group cases by their source document.
  If there are no document boundaries, record what you grouped by.
- Use disjoint sets of document IDs and normalized text. For `unimorph`, split
  by lemma as well. The [dataset loader](../../src/eval.rs) checks for overlap.
- Accept multiple answers when the text is ambiguous. Track gaps in dictionary coverage,
  span errors, missing candidates, and ranking errors separately.

## Run and compare

```sh
cargo run --release --locked -p tachibana-cli -- eval --help
cargo run --release --locked -p tachibana-cli -- eval data/dictionaries evaluation.jsonl --output evaluation-report.json
```

Use the installation named in the JSONL metadata. For context ranking, build the CLI with
`--features sudachi` and pass `--context system.dic`. For frequency ranking, pass
`--frequency frequency.zip` with the data used by the comparison run.

Compare Top-1, Top-3, Hit@5, candidate recall, span accuracy, and false positives on the same
inputs. Include denominators. Report cold and warm latency separately, with the device, OS,
and warm-up conditions for latency and memory runs. Save the report with the commit, working
tree status, input hashes, build mode, and lookup settings.

## Record a run

- Use [`reader-baseline.py`](../../scripts/reader-baseline.py) to run `tachibana eval`
  and save the report, log, and input hashes. Build the CLI with
  `cargo build --release --locked -p tachibana-cli`. Add `--features sudachi`
  for context ranking.
- Use [`horizon3-perf.py`](../../scripts/horizon3-perf.py) to compare native lookup
  latency and peak process memory. Build its runner with
  `cargo build --release --locked -p tachibana-cli --example horizon3_perf`.
  Add `--features sudachi` to measure a context profile.

Run either script with `python3` from the repository root. Pass `--store`,
`--dataset`, and a new directory with `--output`. Use `--help` for profile
and input options.

## Archive

The [Horizon 3 plan](../horizon-3-roadmap.md), [release notes](../horizon-3-remaining.md),
and [reports and datasets](horizon-3/) record past experiments. Their versions, commands,
and paths refer to those runs.
