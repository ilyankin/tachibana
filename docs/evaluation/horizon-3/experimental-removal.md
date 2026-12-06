# Horizon 3 removal of `rendaku` and `boundary_ranking`

Report dated 2026-12-04. The [rules for closing experiments](../../engine-principles.md#evaluation-and-experiments)
led to the removal of both policies from the engine, including their code, the `experimental` contract field,
CLI flags, `eval` variants, tests, and help. The `experimental` group is gone from `JapaneseLookupOptions` and
`ReaderLookupConfig`. `CONTRACT_SCHEMA_VERSION` remains 1 because the contract had yet to be published.
On the held-out set, `rendaku` caused no first-card regressions. In real text, it fixed a handful of cases
and added irrelevant hits to the top three. `boundary_ranking` introduced errors on the same order as its
fixes, and most of its useful changes address one defect that a separate narrow rule can cover.

## Evidence

| Finding | Confidence | Source |
|---|---|---|
| `rendaku-v3` has 37 positive and 150 control cases from Tatoeba. SudachiDict core generated the labels and no human reviewed them | Verified | `rendaku-v3/protocol.json` |
| v3 positives, Kolobok (35 with entries), `contextual` vs. baseline: Top-1 0→8, Top-3 0→22, Hit@5 0→25, recall 0→35. Small and core agree | Verified | Run below, reports were not saved to the repository |
| v3 positives, Kolobok, `extended`: Top-1 0→1, Top-3 0→4, Hit@5 0→7, recall 0→35 | Verified | Same run |
| v3 positives, NYARS (11): `contextual` Top-1 0→10, Top-3 0→10. `extended` Top-1 0→4, Top-3 0→8 | Verified | Same run |
| v3 controls, Kolobok (134) and NYARS (63): Top-1 and Top-3 unchanged. Kolobok `contextual` Hit@5 122→123, recall 122→124 | Verified | Same run |
| `rendaku` probe: 248 939 Tatoeba sentences, 20 049 taps passing the rendaku gate, `reader(true, true)` with and without `rendaku` | Verified | Temporary example, never committed |
| The first card changes on 25 taps. Three improve clearly (`癖`, `心`, `開き`), 11 show a component above the whole compound (`裁判ざた` → `沙汰`, `足ざわり` → `触り`), and the rest swap one incorrect answer for another | Verified by manual review | Same probe |
| The top three change on 4 604 taps, almost always adding irrelevant hits such as `たった` on 2 655 taps on `だっ`, `手四` on 621 taps on `でし`, and `すっと` for `ずっと` | Verified | Same probe |
| `boundary_ranking` probe: 30 000 sentences, 166 027 taps, and 244 first-card changes | Verified | Temporary example, never committed |
| Of 244 changes, approximately 160 are fixes and approximately 77 are errors | Estimate from manual grouping | Same probe |
| Nearly all fixes concern one defect. Lookup reads hiragana with a particle as a katakana word (`彼はいつ` → `ハイツ`, `私はもっと` → `歯元`, `意志があると` → `アルト`) | Verified | Same probe |
| Errors include `いつも` → `無配`, `いい` → `苦杯`, `さん` → `蒸す`, and `この様に` → `この様` | Verified | Same probe |
| 1.0.0 acceptance for boundaries: Top-1 +3/−3, Hit@5 0/−3 on Kolobok `fresh-v1/boundaries` | Verified | [fresh-v1.md](fresh-v1.md) |

## Measurement conditions

- Code was `95ec726` for `rendaku-v3` (`sdk_dirty: false` in reports) and `5a429a9` for the probes. Release
  build, `--features sudachi,cli`, rustc 1.100.0, aarch64-apple-darwin.
- Kolobok 400k `2026.08.21.0-jp-ru-kolobok-400k-v1.0.1-tags-ru-v1`, ZIP SHA-256 `f0e8a6d8…c68b7`, and
  NYARS `nyars_yomitan_20261021.zip`, SHA-256 `38e10dbe…df89`.
- Jiten frequency data `Jiten 26-10-18`, SHA-256 `579e07a9…a226`, rank-based mode.
- `rendaku-v3` used SudachiDict core (SHA-256 `e815659f…6646`) and small. The probes used small.
- v3 datasets, SHA-256: `positive-kolobok` `2c8fb5a4…8e67`, `positive-nyars` `82f50324…c511`,
  `control-kolobok` `58dbcc24…8bf1`, and `control-nyars` `a4767d73…05af`.
- Probe inputs were Tatoeba `jpn_sentences_detailed.tsv.bz2` (SHA-256 `d0b6dc23…83fe`), a sentence export
  (SHA-256 `d5f06c00…0bde`), and 30 000 sentences for boundaries (SHA-256 `9512aa11…881a`).
- `eval` compared `reader_*_rendaku` with `reader_*_baseline` at a limit of 16. Other options appear under
  `variants.*.reader_options` in the reports.

## Why `rendaku` was removed

The policy caused no Top-1 or Top-3 regressions on v3, whose held-out positives cover positions with actual
rendaku. In ordinary text the gate, a voiced kana after kanji or katakana, triggers mainly on the copula
`だ`, `です`, and `でし` because the rule ignores parts of speech. Three first-card fixes on 20 049 taps
came with 11 losses of complete compounds and irrelevant top-three hits on 23% of taps. Adding an
analyzer POS condition would require selecting cases and measuring the new rule again before promotion.

## Why `boundary_ranking` was removed

The particle-capture signals are weak. The 1.0.0 acceptance run and the new probe both found substantial
errors alongside fixes. Almost all useful changes concern hits that convert hiragana to katakana and
start at the particle before the tap. The `UnsupportedNormalizedSpan` guard in `context::guards`
restores lexical order in these cases, so `ハイツ` wins. A separate rule for this defect will start
disabled and be evaluated on held-out data (rule 5).

## Limitations

- v3 labels are automatic and lack human review.
- One reviewer grouped the first-card changes from the probes.
- The v3 `eval` reports and probe outputs were in a temporary session directory and were not saved to the
  repository. Reproducing the table requires a new run on `95ec726` or `5a429a9`.

## Reproduction

The script regenerates v3 without overwriting an existing directory:

```sh
python3 -I scripts/tatoeba-rendaku-eval.py --system-dic <sudachidict_core system.dic>
```

A successful run exits with code zero and writes `protocol.json` with the same dataset hashes. Quality
measurements require a checkout at `95ec726`, which still has `jpdict eval --reader-profiles --rendaku`.
