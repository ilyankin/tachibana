# Experimental katakana personal-name filter

Stage 3.1, 2026-11-01. The opt-in `filter_katakana_names` option requires an analyzer. Ordinary profiles
retain their previous behavior. The results below use the known v1 data. The new ASDC queue was still
unlabeled and did not inform the rule.

## Filter conditions

[`context/katakana.rs`](../../../src/context/katakana.rs) selects whole tokens that meet these conditions.

- POS is `名詞, 固有名詞, 人名`, and the analyzer knows the token (`oov = false`).
- The surface form matches the source text at the given UTF-8 span.
- The surface form, lemma, and normalized form consist of katakana with allowed voicing and length marks.
  Canonical forms in kanji, common nouns, geographic names, and unknown name subtypes retain their existing paths.

For such spans, the filter removes candidates whose chain contains `KatakanaToHiragana` before SQL lookup,
ranking, and the hit limit. Direct matches, other paths, and nested spans remain. Reader `Recall` ignores
the option. Context ranking shares the analysis cache, so the same text needs only one tokenization.

`candidates_generated` still counts all generated paths. `katakana_name_candidates_filtered` counts removed
paths separately, including those that may have had no dictionary match. Generation budgets stay the same,
and `limits_reached` continues to report exhaustion. Enabling the filter without an analyzer returns an
options error.

## Why the filter covers personal names only

The first variant matched `固有名詞` regardless of subtype. It removed forbidden answers but lost the positive
case `eval-0255`. In `早くﾀﾍﾞﾙなよ。`, SudachiDict small read `ﾀﾍﾞﾙ` as the place name `タベル`.
After filtering, lookup found `食べる` only on a shortened span, reducing Top-1 and recall.

The first variant's runs are stored separately for Kolobok (`2026-11-01/name-filter/kolobok/report.json`)
and NYARS (`2026-11-01/name-filter/nyars/report.json`). Each dictionary lost one Top-1 case. The updated
rule requires the subtype `人名` and keeps paths for geographic readings. The regression is covered by
`tests/katakana_names.rs`.

## Results

The Kolobok (`2026-11-01/personal-name-filter/kolobok/report.json`) and NYARS
(`2026-11-01/personal-name-filter/nyars/report.json`) reports use the same dataset, dictionary installations,
and frequency data across variants. Exact options and hashes are in the reports and adjacent `manifest.json` files.

| Dictionary | Top-1 before / after | Main list recall before / after | FP before / after |
|---|---|---|---|
| Kolobok | 278/304 → 278/304 | 302/304 → 302/304 | 4/40 → 0/40 |
| NYARS | 142/150 → 142/150 | 145/150 → 145/150 | 1/40 → 0/40 |

Every positive case retained Top-1, Top-3, Hit@5, both recall metrics, span accuracy, and lemma and reading
metrics. The `reader_extended` and `reader_contextual` controls match the original baseline on all aggregate
metrics. The gold labels, sample composition, and denominators are the same.

The single p50/p95 measurements do not establish a speedup. RSS covers the whole native process.
The result shows elimination of known false positives with v1 positive metrics preserved. Independent
verification requires human answers in a new dataset.

## Enable and verify

In Rust, set `JapaneseLookupOptions::filter_katakana_names = true` with an analyzer attached. In the reader
contract, set `ReaderLookupConfig::filter_katakana_names = true`. Older JSON configurations get `false`.

With the CLI's `sudachi` feature:

```sh
jpdict search-at data/kolobok --context /path/to/system.dic --filter-katakana-names 0 'トムが来た。'
jpdict eval data/kolobok ../docs/datasets/sdk-eval-v1.jsonl --reader-profiles \
  --context /path/to/system.dic --filter-katakana-names --output /private/tmp/name-filter.json
cargo test --locked --test it katakana_names::
```

Eval adds `reader_contextual_name_filtered` and retains the control variants. The tests check filtering and
preservation of direct and stylistic spellings, OOV and canonical forms, geographic readings, limits, caching,
coordinates, `Recall`, and analyzer errors. For a new reproducible run, pass `--filter-katakana-names` to
[`reader-baseline.py`](../../../scripts/reader-baseline.py) with a new output directory.
