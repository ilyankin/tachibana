# Horizon 3 closeout for release 1.0.0

> Archived. Versions and commands refer to the original runs. For new comparisons,
> use the [evaluation guide](evaluation/README.md).

Sections 1–3 record the state at release `1.0.0` (2026-11-15). Section 4 covers changes through `1.2.0`
(2026-12-04). In `1.0.0`, stages 3.1, 3.2, and 3.4 entered the `contextual` and `reader()` profiles.
Stage 3.3 and `rendaku` stayed opt-in under `experimental`, and stage 3.6 closed with `JPFI` retained.
Release `1.2.0` removed the full `experimental` group. An external native-speaker review remained
available after release as an additional QA session.

The [ranking report](evaluation/horizon-3/ranking-experiments.md) and
[profile acceptance report](evaluation/horizon-3/promotion.md) give the final measurements and limitations.
The [roadmap](horizon-3-roadmap.md) gives the full requirements.

## 1. Verification and acceptance for stages 3.0–3.4

- [x] Checked [60 frozen excerpts](evaluation/horizon-3/review-v1/README.md) against Jisho.org, Kolobok, and NYARS
  ([review-v1-verified](evaluation/horizon-3/review-v1-verified/README.md)). In `asdc:039:19` (`離れ`), the verb
  `離れる` was excluded for the nominal context. The other 59 analyses were confirmed. On Kolobok, `contextual`
  beats `extended` (`57/59` vs. `56/59` on small and core). With `--rendaku` it reaches `58/59` on Kolobok and `24/24` on NYARS.
- [x] Ran automatic evaluation on fresh UD GSD/PUD sentences ([fresh-v1](evaluation/horizon-3/fresh-v1.md)).
  The name filter reduces FP from `91/95` to `37–38/95` on Kolobok and from `35/95` to `10/95` on NYARS,
  with no losses on 150 katakana words. Nested units on core give `+8/−0` and `+9/−0` Top-1. `WeightedTieBreak`
  adds `+2` and `+3` to Top-3 with no regressions. Boundary ranking gives `+3/−3` Top-1 and `0/−3` Hit@5 and stayed in `experimental`.
- [x] Checked all six data categories: personal names (`fresh-v1/names`, `sdk-eval-v1`), stylistic katakana
  (`fresh-v1/katakana`, [hira-katakana-v1](evaluation/horizon-3/hira-katakana-v1/README.md)), halfwidth katakana and
  spelling transformations (`tests/cases/spelling.md`, `tests/cases/forms.md`, `tests/katakana_names.rs`),
  boundaries and particle pairs (`fresh-v1/boundaries`, `compound-start-v1`, `particle-pair-v1`), and nested components
  (`fresh-v1/nested`, `compound-start-v1`).
- [x] Mapped accepted `review-v1-verified` answers to the Kolobok (`59/60`) and NYARS (`24/60`) snapshots and ran
  `jpdict eval --reader-profiles`.
- [x] Ran paired comparisons for each policy on Kolobok and NYARS with small and core (`fresh-v1.md`,
  `ranking-experiments.md`), and tested the combined `1.0.0` profiles ([promotion.md](evaluation/horizon-3/promotion.md),
  runs in `evaluation/horizon-3/2026-11-03/promotion/`).

| Stage | Decision for 1.0.0 | Result |
|---|---|---|
| 3.1, personal-name filter | Included in `contextual` | Closed (FP fell on both dictionaries, `0` losses across `150` katakana cases and `0/40` FP on v1) |
| 3.2, cost | `WeightedTieBreak` in `reader()` | Closed (`WeightedTieBreak` accepted with no regressions, `WeightedEarly` rejected and removed) |
| 3.3, boundaries | Kept in `experimental.boundary_ranking` | Closed (`+3/−3` Top-1 and `0/−3` Hit@5 fell short of promotion) |
| 3.4, A/B/C | Included in `contextual` | Closed (`+12/−0` Top-1 on `fresh-nested` with core in the final build, compound-start priority preserved by `outranks_units`) |

- [x] Implemented and evaluated rendaku (`experimental.rendaku` / `--rendaku`) on `rendaku-v1`, `rendaku-v2`, and
  `review-v1-verified`. It fixes `越前ガニ` in Kolobok and NYARS with no regressions on controls. For `1.0.0` it stayed
  disabled by default under `experimental.rendaku`. [Report](evaluation/horizon-3/rendaku.md).
- [x] Added the particle pairs `ので`, `のだ`, `だが`, and `かも` to `contextual` under `context.particle_pairs`.
  The owner reviewed 36 disputed cases (`evaluation/horizon-3/2026-11-03/pairs/changed-cases.tsv`) and chose the
  expression. The crossing-hit rejection rule was removed as redundant. The `aux-particle-v1` labels for taps on
  `の` in `ので` and `のだ` are historical.
- [x] Completed the review of other engines. Candidate generation stayed the same, and `mid_word_tap` is needed
  for 40 of 320 cases in `sdk-eval-v1`. Both `kansai` hits are in the pool, and `recall` puts the longer hit first.

## 2. Performance and end-to-end verification for 1.0.0

- [x] Measured with per-text warm-up and rotated variant order (`scripts/horizon3-perf.py`,
  [report](evaluation/horizon-3/performance.md)). Also measured `PRAGMA locking_mode = EXCLUSIVE` on snapshots
  (`6–9%` lower warm p50).
- [x] Measured session open, cold request, warm p50/p95, candidate counts, limits reached, and memory per configuration.
  Frequency archive open was measured separately (`~46 ms` / `48 MiB` from a snapshot compared with `~470 ms` /
  `100 MiB` when parsing the ZIP).
- [x] Checked the budget (+20% p95 and +10% RSS) on SudachiDict small and core. All policies fit within budget,
  including `contextual + boundaries`.
- [x] The `contextual` profile includes the name filter, nested A/B/C units with priority for long dictionary
  compounds at the start of a tap, the reading tier for unchanged tokens, and particle pairs (`ので`, `のだ`,
  `だが`, `かも`). Both `reader()` profiles use `WeightedTieBreak`. `boundaries` and `rendaku` stayed in `experimental`.
- [x] Completed the end-to-end client check (`hotaru/engine`) and WebAssembly tests (`tests/wasm.rs` via `scripts/cargo-wasm.sh`).

## 3. Results for 1.0.0

All Horizon 3 stages for `1.0.0` closed. Stages 3.1, 3.2, and 3.4 run by default in the reader profiles.
Stage 3.3 and `rendaku` are opt-in under `experimental`. Stage 3.6 kept `JPFI` after the FST prototype
increased lookup time by 44% and compressed size by 30%.

## 4. After 1.0.0

- [x] Kana expressions with a kanji headword (`kana_expressions`) entered `contextual` and `reader(true, _)`. A tap
  on `い` in `いつも` gives `何時も`, and a tap on `な` in `なんでもない` gives `何でもない`. Models labeled
  `kana-expression-v1`. After the dataset was frozen, Claude reviewed misses and corrected 25 labels. No human
  reviewed the labels. Top-1 for `reader_contextual` on Kolobok small rose from 444 to 718 of 781. The report gives
  the figures, held-out Tatoeba checks, and remaining misses, mostly Sudachi analysis errors.
  [Report](evaluation/horizon-3/kana-expression-v1/README.md).
- [x] Removed both experimental policies, `boundary_ranking` (stage 3.3) and `rendaku`, along with the contract's
  `experimental` group. `rendaku` caused no Top-1 regressions on held-out `rendaku-v3`. On 20 049 Tatoeba taps,
  it improved the first card 3 times and added irrelevant hits to the top three on 4 604 taps. Boundary ranking
  produced about 160 fixes and about 77 errors on 166 027 taps.
  [Report](evaluation/horizon-3/experimental-removal.md).
- [x] Added `context.particle_capture` to `contextual` and `reader(true, _)`. A normalized hit that captures a preceding
  particle no longer displaces the analyzer's word (`ハイツ` → `いつ` in `はいつ`). On the Tatoeba slice, 308 169 taps
  gave 425 fixes, 12 neutral changes, and 1 error. On held-out UD Japanese GSD, 107 389 taps gave 99 fixes, 10
  neutral changes, and 0 errors. Top-1 changed by +3/−0 on the corpus sets.
  [Report](evaluation/horizon-3/particle-capture/README.md).
- [x] Added `context.drop_particle_homophones` to `contextual` and `reader(true, _)`. A reader tap on a particle or an
  auxiliary that no dictionary lists drops its homophones (`蛾` for `が` in NYARS); the response can then have no
  cards and names the token. On held-out Tatoeba, 214 768 taps changed the first card 66 084 times on NYARS (149 of
  150 sampled are fixes) and 33 times on Kolobok (25 fixes, 5 neutral, 3 errors after Sudachi errors).
  [Report](evaluation/horizon-3/particle-homophones/README.md).
