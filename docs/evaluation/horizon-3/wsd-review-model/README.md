# WSD contexts, model labels, and profile baseline

This 2026-11-01 report records the baseline for stage 3.5 review. `claude-sonnet-5-5` labeled all 12
contexts in `wsd-review.jsonl` by sentence meaning before consulting the dictionaries. The model is named
in `reviewer`, status remains `pending`, and `label_source` is `model`. The `wsd-pilot.py` exporter
required human confirmation before accepting the file.

The profiles do not disambiguate senses from context. Kolobok Top-1 is 8 of 12. All 5 phrases written
with kanji pass, and 3 of 7 kana phrases pass (`手紙をかく`, `席からたつ`, `友達にあう`). The other four
return the most frequent reading (`書く`, `立つ`, `会う`) regardless of the sentence. `extended` and
`contextual` give the same results, and the Horizon 3 policies leave all answers unchanged. These
measurements provide a baseline for a future sense reranker.

## Evidence

| Fact | Confidence | Location |
|---|---|---|
| All 12 rows are labeled, with hash `d90091cf…fa268` | Confirmed | `labels.jsonl` |
| Kolobok has entries for all 12 cases, with Top-1 8, Top-3 10, Hit@5 11, recall 12, and exact span 12 | Confirmed | `../2026-11-01/wsd-review-model/{small,core}/kolobok/report.json` |
| Kolobok Top-1 misses are `礼儀をかく` → `書く`, `時間がたつ` → `立つ`, `事故にあう` → `会う`, and `サイズがあう` → `会う` | Confirmed | Same reports, `cases[].outcomes` |
| NYARS has entries for 8 of 12 cases, with Top-1 5, Top-3 7, and Hit@5 8. In three `あう` contexts, the first hit `あう` is outside the accepted lemmas | Confirmed | `.../nyars/report.json` |
| NYARS has no accepted entries for `欠く`, `立つ` in two contexts, or the cases `礼儀をかく` and `席からたつ` | Confirmed | `eval/wsd-nyars.jsonl`, `accepted_entries` |
| Small and core give identical results | Confirmed | Four reports |
| The name filter, nested units, `WeightedTieBreak`, and boundary ranking leave Top-1 unchanged | Confirmed | Four reports |
| Model labels agree with the judgment of a native Japanese speaker | Unverified | Requires manual review |

## Annotation

Each context accepts one lemma, reading, and span for the word. Sentence meaning determines the choice for
`手紙をかく` → `書く`, `礼儀をかく` → `欠く`, `時間がたつ` → `経つ`, `席からたつ` → `立つ`,
`友達にあう` → `会う`, `事故にあう` → `遭う`, and `サイズがあう` → `合う`. The spelling determines
the word in the five phrases with kanji. The list and rationale were in `scripts/label-wsd-review.py`.
`wsd-pilot.py export` matched dictionary entries by exact lemma and reading, independent of text lookup.
The export ran on a temporary copy marked `verified` to meet the exporter's requirement. Status was reset to
`pending` in the `eval/` datasets.

## Evaluation limits

- The same model wrote the diagnostic phrases, selected the words and answers, and developed the policies.
- The scores describe these 12 contexts only. The sample is too small to estimate intervals or general
  performance on Japanese text.
- Labels assume a single ordinary reading. The annotation for `席からたつ` excludes the plausible `発つ`.
- The benchmark ran once without latency measurement.

## Reproduction

The `wsd-review.jsonl` queue, labeling and export scripts, and raw reports were removed in 1.2.0 with the
[pilot](../wsd-pilot.md). This file at commit `9a97035` records the reproduction commands. The `eval/`
datasets and `labels.jsonl` remain available.
