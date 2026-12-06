# Horizon 3 experimental rendaku (連濁) policy

The policy was removed on 2026-12-04 after evaluation on the held-out `rendaku-v3` dataset. The reproduction
commands in this historical report require a checkout from before removal. [Removal report](experimental-removal.md).

Report dated 2026-11-01 for the owner and the stages 3.3–3.4 reviewer. The `rendaku` policy was added as an
opt-in experiment after a finding on `review-v1`. In `越前ガニ`, the particle `が` ranked first because `ガニ`
did not map to `カニ`. The datasets below have automatic labels from UD and UniDic without human review.
The report shows the direction of the effect and leaves acceptance to further evaluation.

The policy finds a word missing from the dictionary in its voiced spelling: `ガニ` → `カニ` → `かに` → `蟹`.
There were no regressions on control sets (132 and 39 Kolobok tokens with a voiced initial that are not
rendaku). On positives it adds the word to the returned list (recall of 10 of 10 and 2 of 2, up from 0),
and the motivating `ガニ` now ranks first. Rendaku hits rarely take first place because they rank below
direct-spelling hits. In `extended` this gives Hit@5 on only 1 of 10 positives, and in `contextual` it gives
Top-3 on 6 of 10. The rule was revised four times based on controls, so v1 and v2 are tuning data for
the final rule.

## Evidence

| Finding | Confidence | Source |
|---|---|---|
| The policy is disabled by default: `JapaneseLookupOptions::rendaku = false`, CLI `--rendaku`, field `ContractJapaneseLookupOptions.rendaku` | Verified | `src/japanese_lookup.rs`, `src/contract/requests.rs`, `src/bin/jpdict/args.rs` |
| New `Rendaku` normalization code (cost 15), added to `contract-codes-v1.json` | Verified | `src/language/normalize.rs`, `src/language/cost.rs`, `tests/fixtures/contract-codes-v1.json` |
| For `ガニ` in asdc:042:15, the first hit is `カニ` (Kolobok, NYARS, extended) or `蟹` (contextual), span 117..123, with small and core | Verified | `2026-11-01/review-v1-model-rendaku/{small,core}/{kolobok,nyars}/report.json` |
| The other 58 (Kolobok) and 23 (NYARS) `review-v1-model` excerpts with dictionary entries stay unchanged | Verified | Same reports |
| v1 positives, Kolobok (10): recall 0→10, Hit@5 0→1 (`extended`), Top-3 0→6 and Hit@5 0→8 (`contextual`), Top-1 unchanged | Verified | `2026-11-01/rendaku-v1-tap-demotion/*/positive-kolobok/report.json` |
| v1 positives, NYARS (2): Top-1, Top-3, Hit@5, and recall are 0→1, 0→1, 0→2, 0→2 in both profiles | Verified | `.../positive-nyars/report.json` |
| v1 controls, Kolobok (132) and NYARS (56): no regressions, Kolobok recall 122→123 | Verified | `.../control-{kolobok,nyars}/report.json` |
| v2 positives, Kolobok (2): recall 0→2, Hit@5 0→1 (`extended`), Top-3 0→2 (`contextual`) | Verified | `2026-11-01/rendaku-v2-tap-demotion/*/positive-kolobok/report.json` |
| v2 controls, Kolobok (39) and NYARS (18): unchanged | Verified | `.../control-{kolobok,nyars}/report.json` |
| Speed and memory: p95 ×1.002 (`extended`) and ×0.990 (`contextual`), RSS ×1.001 and ×0.994, candidates ×1.002 | Verified | `2026-11-01/perf/rendaku-kolobok/report.json` |
| Results agree on small and core | Verified | All reports |
| Gold labels came from automatic UD/UniDic conversion | Verified | `reviewer: ud_unidic_alignment_no_manual_review` |
| Benefit outside these two datasets and on other dictionaries | Unverified | Requires fresh data and manual review |

## Rule

A rendaku candidate is built for a `span` that meets all of these conditions.

- Contains at least two kana characters (hiragana, katakana, or `ー`).
- Starts with a voiced character from `がぎぐげござじずぜぞだぢづでどばびぶべぼ` or its katakana counterpart.
- Follows kanji, katakana, or `ー` in the text.

The rule excludes preceding hiragana, which can be a particle (`の` before `ガニ`), and one-character spans,
which are usually particles themselves (`本が`). It replaces the first character with its unvoiced counterpart
(`ガニ` → `カニ`), records a `NormalizationStep` with the `Rendaku` rule, and passes the result through other
enabled normalizations (`カニ` → `かに`). Two conditions set the hit order.

1. Within a span group, rendaku hits follow direct-spelling hits (`voiced_back` in group sorting).
2. If a direct-spelling hit of at least two characters contains the tap, all rendaku hits go to the end of the
   list (`demote_voiced_back`). If no such hit exists, as when the only direct hit is the particle `ガ`, order
   still follows span length, so the two-character `ガニ` outranks `ガ`.

## Rule revisions

Each revision responded to v1 controls where a correct short word was displaced. This made v1 a tuning dataset
for the final rule. The v2 run began with the first removal revision (after `rendaku-v1-fixed`), and its
`がん` and `ごと` regressions were visible when choosing the next version.

| Rule version | Behavior | Kolobok v1 `extended` controls | Kolobok v2 `extended` controls | Directories in `2026-11-01/` |
|---|---|---|---|---|
| 0 | Put rendaku hits after direct-spelling hits in the same group | Top-1 −1, Top-3 −5, span −3 | Not run | `rendaku-v1` |
| 1 | Remove rendaku hits on spans longer than the longest direct-spelling hit | Top-1 −1, Top-3 −4, span −1 | Top-3 −2, Hit@5 −1, span −1 | `rendaku-v1-fixed`, `rendaku-v2` |
| 2 | Demote rendaku-only spans when a direct-spelling hit of at least two characters starts at the same position | Top-3 −2 | Top-3 −1 | `rendaku-v1-demote`, `rendaku-v2-demote` |
| 3 | Demote individual hits using the same condition | 0 (`contextual` Top-1 −2: `ビール`, `ゾーン`) | 0 | `rendaku-v1-hit-demotion`, `rendaku-v2-hit-demotion` |
| 4 (final) | Use any qualifying direct-spelling hit that contains the tap | 0 | 0 | `rendaku-v1-tap-demotion`, `rendaku-v2-tap-demotion` |

## Data

[ud-rendaku-eval.py](../../../scripts/ud-rendaku-eval.py) generates the datasets. See `rendaku-v1/protocol.json` and
`rendaku-v2/protocol.json` for descriptions and hashes. Sources are UD Japanese GSD train and PUD test for v1,
and GSD dev and test for v2. A positive is a token of at least two kana with a voiced start preceded by kanji,
katakana, or `ー`, whose UniDic lemma reading equals the token with an unvoiced start (`ガキ` / `かき`).
Controls are other tokens meeting the same surface conditions (`です`, `だけ`, `ぶり`). Selection uses ascending
SHA-256 and takes at most one case per document and lemma.

| Dataset | Source | Positives in pool → selected | Controls in pool → selected | Excluded due to preceding hiragana |
|---|---|---:|---:|---:|
| v1 | GSD train, PUD test | 21 → 10 | 1116 → 150 | 2159 |
| v2 | GSD dev, test | 2 → 2 | 147 → 43 | 251 |

The v1 positive lemmas are 牡蠣, くらい, 便り, 頃, 付け, 通り, 作り, 竹, 付ける, 蛸. Most are suffixes such as
`ごろ`, `づけ`, and `どおり`, whose voiced forms already have their own entries. Cases like `ガニ`, where
the dictionary lacks the voiced spelling, are rare in UD.

## Final revision results

Small and core give the same results. Where separate hit results are shown, the order is `extended` / `contextual`.

| Dataset | Dictionary | Cases with entries | Change |
|---|---|---:|---|
| v1 positives | Kolobok | 10 | recall 0→10, Hit@5 0→1 / 0→8, Top-3 0→0 / 0→6, Top-1 0 |
| v1 positives | NYARS | 2 | Top-1 0→1, Top-3 0→1, Hit@5 0→2, recall 0→2, span 1→2 |
| v1 controls | Kolobok | 132 | recall 122→123, no regressions |
| v1 controls | NYARS | 56 | unchanged |
| v2 positives | Kolobok | 2 | recall 0→2, Hit@5 0→1 / 0→2, Top-3 0→0 / 0→2 |
| v2 controls | Kolobok | 39 | unchanged |
| v2 controls | NYARS | 18 | unchanged |
| ASDC (`review-v1-model`) | Kolobok, NYARS | 59, 23 | one case, `ガニ`: Top-1, Top-3, Hit@5, recall, span False→True |

Speed and memory (perf/rendaku-kolobok, `2026-11-01/perf/rendaku-kolobok/report.json`, small, 7 rounds) fit
within the p95 (+20%) and RSS (+10%) budgets. Measurements were native only, on a busy host (load 3–4).

## Limitations

- UD and UniDic supplied automatic labels without human review. The definition only covers rendaku when the lemma
  reading equals the unvoiced form of the token, leaving out other cases such as changes in spelling.
- The positive sets are small: 10 and 2 for Kolobok, 2 for NYARS v1. No intervals are reported for them.
- The rule was tuned on v1 with v2 results visible during tuning, so an independent check is still needed.
  `ガニ` in `review-v1` motivated the experiment.
- The 150 and 43 control tokens consist mostly of common words such as `です`, `だっ`, `できる`, and `だけ`,
  with limited variety in words with voiced starts.
- Rendaku rarely moves high in `extended` (Hit@5 on 1 of 10). The gain shows up in recall and in `contextual`.
- The rule excludes a preceding hiragana character (`お|ばあさん`), which affected 2159 tokens in v1.
- Measurements cover Kolobok and NYARS on native only.

## Reproduction

```sh
python3 -B scripts/ud-rendaku-eval.py --version v1   # Generate a new dataset without overwriting an existing directory
python3 -B scripts/ud-rendaku-eval.py --version v2
python3 -B scripts/reader-baseline.py --store data/kolobok \
  --dataset docs/evaluation/horizon-3/rendaku-v1/positive-kolobok.jsonl \
  --frequency ../docs/datasets/jiten-frequency/jiten-global-2026-10-21.zip \
  --context <system.dic> --context-edition core --context-version 20261015 --rendaku --output <output-directory>
python3 -B scripts/rendaku-summary.py docs/evaluation/horizon-3/2026-11-01/rendaku-v1-tap-demotion
cargo test --locked --test it rendaku::
```

On success, the generator exits with code zero and writes `protocol.json`, the summary matches the results
table, and all 11 `rendaku::` tests pass.
