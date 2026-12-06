# review-v1 dictionary verification for 1.0.0

All 60 excerpts from [review-v1](../review-v1/README.md) were checked against Jisho.org, Kolobok, and NYARS
(`annotation_status: "verified"`, `label_source: "dictionary_verified"`). The original unannotated files
in `review-v1` preserve the reproducible queue.

Verification narrowed the accepted answer for `asdc:039:19` (「旅館には「離れ」のあるところもございますので」)
to the noun `離れ` (`はなれ`), meaning “detached building” in context. It excluded the verb `離れる`.
The dictionaries confirmed the other 59 analyses.

## Verified facts

| Fact | Value | File |
|---|---|---|
| Rows checked | 60 of 60 (`32493f86…283e`) | `labels.jsonl` |
| Kolobok coverage | 59 of 60 (`道後温泉` / `道後` missing, `2978decb…0157`) | `eval/review-kolobok.jsonl` |
| NYARS coverage | 24 of 60 (`cbbc8d05…1344`) | `eval/review-nyars.jsonl` |
| Negative cases | 0 of 60 | `labels.jsonl` |
| Native-speaker review | Verification used Jisho.org and local dictionaries only | `labels.jsonl` |

## 1.0.0 evaluation

The release build for `1.0.0` ran `jpdict eval --reader-profiles --rendaku` with SudachiDict `small`
and `core` version `20261015` and the Jiten frequencies `jiten-global-2026-10-21`.

| Edition | Dictionary | With an entry | `extended` Top-1 / Top-3 / Rec | `contextual` Top-1 / Top-3 / Rec | `contextual + rendaku` Top-1 / Top-3 / Rec |
|---|---|---:|---|---|---|
| `small` | Kolobok | 59 | `56 / 58 / 58` | `57 / 57 / 58` | `58 / 58 / 59` |
| `core` | Kolobok | 59 | `56 / 58 / 58` | `57 / 57 / 58` | `58 / 58 / 59` |
| `small` | NYARS | 24 | `23 / 23 / 23` | `23 / 23 / 23` | `24 / 24 / 24` |
| `core` | NYARS | 24 | `23 / 23 / 23` | `23 / 23 / 23` | `24 / 24 / 24` |

With default profile settings, `contextual` scored `57` against `extended`'s `56` on Kolobok.
It corrected `できれば` (`asdc:014:10`) and the noun `離れ` (`asdc:039:19`), where `extended`
ranked the verb `離れる` first for the stem. It missed at the prefix `お` in `おねがいします`
(`asdc:085:16`), which Sudachi splits into `お | ねがい | し | ます`. The experimental `--rendaku`
flag also corrected `越前ガニ` (`asdc:042:15`).

## Reproduction

```sh
target/release/jpdict eval data/kolobok docs/evaluation/horizon-3/review-v1-verified/eval/review-kolobok.jsonl \
  --reader-profiles --context <system.dic> --frequency ../jiten_freq_global.zip --rendaku
target/release/jpdict eval data/nyars docs/evaluation/horizon-3/review-v1-verified/eval/review-nyars.jsonl \
  --reader-profiles --context <system.dic> --frequency ../jiten_freq_global.zip --rendaku
```
