# Horizon 3 evaluation on fresh UD sentences

Measurements from 2026-11-01 for the owner and the stages 3.1–3.4 acceptance reviewer. The policies were
tested on data unavailable during design, using gold labels generated automatically from UD Japanese GSD and
PUD and UniDic annotations. The results guide acceptance, which still requires manual
[review-v1](review-v1/README.md) labeling. See [performance.md](performance.md) for speed and memory and
[ranking-experiments.md](ranking-experiments.md) for prior v1 results. Every figure comes from JSON in
`2026-11-01/fresh-v1/`.

## Results at a glance

Three of the four policies had an effect on new data. The personal-name filter removes false katakana matches
without losing any correct answers on 150 katakana words per dictionary. Nested A/B/C units with SudachiDict core
fix the first answer in 8 of 200 cases on Kolobok and 9 of 200 on NYARS without regressions. Small results
stay unchanged as expected. WeightedTieBreak adds 0 to 3 Top-3 cases with no losses or Top-1 changes. Boundary
preferences give 3 fixes and 3 regressions on Kolobok and no overall gain on NYARS, falling short of promotion.

Nested units matter most to the application. `hotaru` pins core 20261015, and switching from small to core
reduces control Top-1 (Kolobok 175 → 171, NYARS 181 → 173 out of 200). Nesting raises it to 179 and 182,
respectively. Manual labeling is needed before the final decision because these conclusions draw on automatic gold
labels and one fresh dataset.

## Evidence

| Finding | Confidence | Source |
|---|---|---|
| The dataset was frozen before policy runs: 719 cases per dictionary, 5 categories, inputs pinned by hash | Verified | `fresh-v1/protocol.json` |
| Gold labels come from automatic UD/UniDic conversion and lack manual review | Verified | `reviewer: ud_unidic_alignment_no_manual_review` in each case |
| Name filter: FP 91/95 → 38/95 (Kolobok, small), 35/95 → 10/95 (NYARS), with no losses on 150 positives | Verified | `2026-11-01/fresh-v1/{small,core}/names-*`, `katakana-*` |
| Across unique names, FP 63 → 25 out of 66 (Kolobok) and 27 → 10 out of 66 (NYARS) | Verified | Post hoc count below |
| Selection inflates baseline FP of 91/95 relative to ordinary text | Verified | Name selection rule in `protocol.json` |
| Nested units on core: Top-1 +8/−0 and +9/−0, confidence intervals above zero | Verified | `core/nested-*`, `paired_comparisons` |
| Nested units leave small metrics unchanged | Verified | `small/nested-*` |
| WeightedTieBreak: Top-3 +2/−0 and +3/−0 in contextual, +0 and +1 in extended, Top-1 unchanged | Verified | `small/inflection-*`, pairs read from `cases[].outcomes` |
| Boundaries: Top-1 +3/−3 and Hit@5 0/−3 on Kolobok, Top-1 +1/−0 on NYARS | Verified | `*/boundaries-*` |
| Selection by lemma and document avoids duplicates except for names. `ジョン` appears 12 times | Verified | Name deduplication key error, see Limitations |
| UniDic and Sudachi are independent enough to avoid repeating each other's errors | Assumption | Both analyze Japanese and use related dictionary sources |

## Data and method

The sources are UD Japanese GSD train (7050 sentences, CC BY-SA 4.0) and UD Japanese PUD test (1000 sentences,
CC BY-SA 3.0). Selection excluded 649 sentences with text already present in any earlier JSONL dataset in the
collection (1292 distinct texts). Selection uses ascending SHA-256 of
`horizon3-fresh-v1:<category>:<document>:<token>`, with at most one case per document and lemma.

| Category | What it tests | Pool | Selected |
|---|---|---:|---:|
| names | Katakana personal names (UniDic `固有名詞-人名`) as negatives. Any hit with the exact name span counts as FP | 108 | 95 |
| katakana | Ordinary katakana words as positives, checking loss of correct answers | 2839 | 150 |
| boundaries | Words beginning in hiragana immediately after a particle, at risk of left-side particle capture | 1627 | 102 |
| nested | Taps on internal components of long-unit words (LUWs) | 10437 | 200 |
| inflection | Inflected verbs and adjectives with auxiliary chains | 2375 | 172 |

Names that are dictionary headwords are excluded. Eligible names must have a hiragana counterpart among
dictionary terms or readings, so a false match is possible. Positive cases require an exact lemma/reading pair in
both dictionaries, excluding words without an entry. For nested cases, the component, compound suffix, and whole
compound are accepted where an entry exists. The run used `reader-baseline.py` with all four flags on small and core,
for 20 runs (5 categories × 2 dictionaries × 2 editions).

## Results by policy

### 3.1. Personal-name filter

| Edition | Dictionary | FP before → after (95 names) | Paired change, 95% CI | Positive katakana words |
|---|---|---|---|---|
| small | Kolobok | 91 → 38 | −53 [−0.663, −0.453] | Top-1, Top-3, recall, span unchanged across 150 cases |
| small | NYARS | 35 → 10 | −25 [−0.358, −0.179] | unchanged across 150 cases |
| core | Kolobok | 91 → 37 | −54 [−0.663, −0.473] | unchanged across 150 cases |
| core | NYARS | 35 → 10 | −25 [−0.358, −0.179] | unchanged across 150 cases |

Across 66 unique names (post hoc count from the same reports), false positives occur for 63 before filtering
and 25 after on Kolobok (24 after for core), and for 27 before and 10 after on NYARS. Remaining false positives
have two causes. Sudachi omitted or used a different subtype in the first group, so the `人名` gate did not
fire: `オサト → お里`, `ミナ → 皆`, `ハヤテ → 疾風`, `トッコ → 独鈷`. In the second group the
`KatakanaToHiragana` path is removed, but another path keeps the hit: `ジョン → 煎`, `リー → Ｒｅ：`, `セム → ＳＥＭ`.
The filter addresses the first cause alone.

### 3.2. WeightedTieBreak

| Edition | Dictionary | Profile | Top-1 | Top-3 | Hit@5, recall |
|---|---|---|---|---|---|
| small, core | Kolobok | extended | 106 → 106 | 141 → 141 | unchanged |
| small, core | Kolobok | contextual | 108 → 108 | 145 → 147 | unchanged |
| small, core | NYARS | extended | 100 → 100 | 133 → 134 | unchanged |
| small, core | NYARS | contextual | 101 → 101 | 137 → 140 | unchanged |

Of 172 cases, 2 rise into Top-3 on Kolobok contextual, 3 on NYARS contextual, and 1 on NYARS extended. None
drop out. Top-1, Hit@5, recall, and exact span stay the same in every case with small and core, based on paired
flags in `cases[].outcomes`. The small effect is consistent with the v1 result (+1 Kolobok Top-3).

### 3.3. Boundary preferences

Kolobok Top-1 was 51/102 → 51/102 (+3/−3, CI [−0.049, +0.049]), Top-3 was 81 → 79, and Hit@5 was 0/−3
(CI [−0.069, 0.000]). NYARS Top-1 was 49 → 50 (+1/−0), and exact span was 92 → 94. First-answer fixes were
`アルト → 有る`, `遥かに → 遥か`, and `一緒に → 一緒`. Regressions were `割と → 割る`, `子供 → 弧度`, and
`如何 → 以下`. These shortened the first hit, as when span `割と` [9, 18] became `割る` [9, 15], and moved the
correct answer out of the top five. Extended runs without an analyzer, so small and core give the same figures.

### 3.4. Nested units

| Edition | Dictionary | Top-1 control → nested | Paired change, CI | Top-3 | Exact span |
|---|---|---|---|---|---|
| small | Kolobok | 175 → 175 | 0 | 193 → 193 | 182 → 182 |
| small | NYARS | 181 → 181 | 0 | 193 → 193 | 187 → 187 |
| core | Kolobok | 171 → 179 | +8/−0 [+0.015, +0.070] | 191 → 193 | 179 → 186 |
| core | NYARS | 173 → 182 | +9/−0 [+0.020, +0.075] | 192 → 193 | 179 → 188 |

Main-list recall stays at 194/200. Core control Top-1 is lower than on small (Kolobok 175 → 171,
NYARS 181 → 173), and nested units lift the result above the small control.

## Acceptance conclusions

The recommendations use automatic gold labels. The owner decides after manual review.

- Promote the name filter to contextual based on the FP reduction and absence of losses. Verify on `review-v1`
  and determine whether analyzers without the `人名` subtype need a separate flag.
- Enable nested units for core and retain the existing small behavior. SUW gold labels favor components, so
  confirm the effect with manual labels.
- WeightedTieBreak is eligible for promotion, with a small Top-3 effect of about 1–2%.
- Keep boundary preferences out of the profile. Any further revision should preserve valid longer words and
  adverbs such as `割と`.

## Limitations

- Gold lemmas, POS, and boundaries come from automatic UD conversion. UniDic and Sudachi may share errors.
- The name set requires a dictionary counterpart, so the inflated 91/95 FP measures filtering on hard names.
  Ordinary-text error rates require a separate sample.
- Name deduplication used an 8-character prefix after the tap in place of the name specified in `protocol.json`.
  The frozen dataset was kept as is. `ジョン` accounts for 12 of 95 cases, `ルイ` for 6, and `トム` for 4.
  The post hoc count of unique names supports the same conclusion.
- Positive cases require an entry in both dictionaries and exclude words without entries.
- A single dataset combines PUD translated news with GSD Wikipedia and blogs. The report gives no breakdown by domain.
- Latency and memory were outside this measurement.

## Reproduction

```sh
python3 -B -I scripts/ud-fresh-eval.py           # Generate a new dataset without overwriting an existing directory
python3 -B scripts/reader-baseline.py --store data/kolobok \
  --dataset docs/evaluation/horizon-3/fresh-v1/nested-kolobok.jsonl \
  --frequency ../docs/datasets/jiten-frequency/jiten-global-2026-10-21.zip \
  --context <system.dic> --context-edition core --context-version 20261015 \
  --filter-katakana-names --transformation-costs --boundary-ranking --nested-context \
  --output /private/tmp/fresh-nested-kolobok
python3 -B scripts/fresh-eval-summary.py docs/evaluation/horizon-3/2026-11-01/fresh-v1
```

A successful run exits with code zero, writes `report.json`, `manifest.json`, and `run.log` to the output
directory, and produces a summary matching the tables above. Dataset generation uses
`docs/datasets/UD_Japanese-GSD/` and `docs/datasets/context-holdout-sources/raw/pud/` from the parent collection
and two Yomitan archives from its root.
