# review-v1 model labels and Horizon 3 policy evaluation

In this 2026-11-01 report for review of stages 3.1–3.4, `claude-sonnet-5-5` labeled all 60
[review-v1](../review-v1/README.md) excerpts from the text and adjacent utterances before running lookup.
The `reviewer` field names the model, status remains `pending`, and `label_source` is `model`.
The labels complete dataset preparation. Acceptance requires an independent reference.

Each policy left all metrics unchanged across SudachiDict small and core, Kolobok, and NYARS. The set contains
60 everyday hotel-booking utterances, and the baseline profiles already score 57 of 59 on Kolobok Top-1. The
set contains zero personal names in katakana and therefore cannot measure the effect of the name filter in
stage 3.1. The results show zero regressions or gains on this sample.

## Evidence

| Fact | Confidence | Location |
|---|---|---|
| All 60 rows are labeled, with label hash `907d643c…670aa` | Confirmed | `labels.jsonl` |
| The model selected taps before lookup. It tapped 30 katakana characters in the `katakana_cue` stratum and 7 hiragana, 21 kanji, and 2 katakana characters in `general` | Confirmed | `labels.jsonl`, `tap_utf8` |
| 26 rows accept more than one span, including a compound and one of its parts | Confirmed | `accepted_spans` |
| The 60 excerpts contain zero katakana personal names and zero negative cases | Confirmed | `is_negative = false` in every row |
| Kolobok has entries for 59 of 60 excerpts and NYARS for 24 of 60 | Confirmed | `eval/coverage.json` |
| Kolobok has no entry for `道後温泉` or `道後` (asdc:009:7) | Confirmed | `eval/coverage.json` |
| NYARS has 86,927 terms, with no entries for examples such as `予定`, `宿泊`, `ぜひ`, and `バイキング` | Confirmed | Contents of `nyars_yomitan_20261021.zip` |
| All five policy variants left Top-1, Top-3, Hit@5, recall, and exact span unchanged across four runs | Confirmed | `../2026-11-01/review-v1-model/{small,core}/{kolobok,nyars}/report.json` |
| Kolobok Top-1 for `contextual` relative to `extended` is +1/−1 (`できれば` improves and `おねがい` regresses) | Confirmed | Same reports, `cases[].outcomes` |
| Model labels agree with the judgment of a native Japanese speaker | Unverified | Requires manual review |

## Annotation

Accept each span that a proficient reader would consider a useful lookup result at the tap. This may
include a compound and a component if both fit the context. Reject spans that cross a clear syntactic boundary.
Lemmas use dictionary forms, listing kanji and kana variants together, and readings use hiragana.
The tap and spans are specified by a substring with the marker `|`.
[`label-review-v1.py`](../../../../scripts/label-review-v1.py) computes byte offsets and checks that the span
contains the tap exactly once. [`review-labels-to-eval.py`](../../../../scripts/review-labels-to-eval.py)
matches accepted entries by exact (term, reading) equality, independent of lookup or result order. The
review-v1 protocol keeps excerpts without a dictionary entry in the set with no accepted entries.

The `reviewer_note` field records disputed decisions. For `ガニ` in `越前ガニ`, it accepts `ガニ` and
`越前ガニ`. For `ルーム` in `禁煙・喫煙ルーム`, it accepts `ルーム` and `喫煙ルーム`. For
`富士吉田`, it also accepts `富士`.

## Results

`reader-baseline.py` ran with all four flags in four runs covering SudachiDict small and core version 20261015
and the Kolobok and NYARS dictionaries.

| Edition | Dictionary | Excerpts with an entry | Top-1 `extended` | Top-1 `contextual` | Each policy compared with control |
|---|---|---:|---:|---:|---|
| small | Kolobok | 59 | 57 | 57 | Unchanged |
| small | NYARS | 24 | 23 | 23 | Unchanged |
| core | Kolobok | 59 | 57 | 57 | Unchanged |
| core | NYARS | 24 | 23 | 23 | Unchanged |

The only difference was between profiles on Kolobok. `contextual` corrected `できれば` (asdc:014:10, where
`extended` ranked `する` first) and regressed on `おねがいします` (asdc:085:16, with `お` first).

Kolobok Top-1 misses were `ガニ` in asdc:042:15 (both profiles converted `ガ` to `が` and ranked `が`
first), `おねがい` in asdc:085:16 (`contextual` only), and `できれ` in asdc:014:10 (`extended` only,
with the correct span).

## Acceptance implications

- 3.1, name filter. Evaluating the filter requires excerpts with katakana names. See [fresh-v1](../fresh-v1.md).
- 3.2, WeightedTieBreak. The cost left ranking unchanged in all 60 excerpts, with zero regressions.
- 3.3, boundary ranking. Zero regressions and zero gains. The fresh-v1 result remains 3 fixes and 3 regressions.
- 3.4, nested units with core. No effect here, versus +8/−0 and +9/−0 on fresh-v1. The cause remains unknown.
  One possibility is that the everyday utterances contain few long compounds.
- In the `ガニ → が` miss, katakana normalization returned a particle. The Horizon 3 policies leave that
  case open for separate review.

## Evaluation limits

- The same model implemented the policies and assigned the labels. It labeled the data before lookup and
  accepted compound variants in 26 rows, widening the set of correct answers.
- Model-selected taps favor typical words. Few rare or difficult cases reached the set.
- The domain is hotel booking in ASDC dialogues. The metrics apply to that domain only.
- NYARS covers 24 of 60 excerpts. Its metrics describe those 24 excerpts and cannot be compared directly
  with Kolobok's.
- Each setup ran once, with no latency or memory measurements.
- The false-positive rate is undefined because the set has zero negative cases.

## Reproduction

```sh
python3 -B scripts/label-review-v1.py --output docs/evaluation/horizon-3/review-v1-model
python3 -B scripts/review-labels-to-eval.py
python3 -B scripts/reader-baseline.py --store data/kolobok \
  --dataset docs/evaluation/horizon-3/review-v1-model/eval/review-kolobok.jsonl \
  --frequency ../docs/datasets/jiten-frequency/jiten-global-2026-10-21.zip \
  --context <system.dic> --context-edition core --context-version 20261015 \
  --filter-katakana-names --transformation-costs --boundary-ranking --nested-context \
  --output <new-directory>
```

On success, scripts exit with status zero, `labels.jsonl` contains 60 rows, `eval/coverage.json` reports
59 and 24 excerpts with entries, and each report shows the policy results matching the control. The scripts
refuse to overwrite output and label directories.
