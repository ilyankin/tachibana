# Horizon 3 particle capture in normalized hits

The 2026-12-04 report evaluates `context.particle_capture`, introduced as opt-in under Rule 5. The
boundary probe found that tapping `いつ` in `彼はいつ` returned `ハイツ`. The normalized match
`は` + `いつ` → `ハイツ` ranked first and the `UnsupportedNormalizedSpan` guard restored lexical
ordering. With the policy enabled, a hit of this kind no longer overrides the analyzer's suggestion.
The first card changed at 438 of 308,169 taps on the held-out Tatoeba slice. Claude rated 425 changes as
fixes, 12 as neutral, and 1 as a regression. Corpus datasets gained +3/−0 Top-1 and +3/−0 Top-3 in each
SudachiDict edition (small and core). Slice 4 informed tuning of the final rule, so the final rule ran on
held-out UD Japanese GSD before promotion to `contextual`, with 99 fixes, 10 neutral changes, and
0 regressions at 107,389 taps. The policy is part of `contextual` and `reader(true, _)` as of 1.2.0.
See the [boundary experiment removal report](../experimental-removal.md).

## Evidence

| Fact | Confidence | Location |
|---|---|---|
| A top normalized hit with a full particle token of any kind at either edge of its span, including sentence-final `ね` and `よ`, does not restore lexical ordering | Confirmed | `captures_particle` in `src/context/guards.rs` |
| Exceptions apply if the headword spells the particle at the same edge (`二度と`) or the analyzer normalized the particle itself (`しー` in `肉々しー`) | Confirmed | Same source, `guards::tests` |
| Tatoeba slice 4 has 54,735 sentences and 308,169 taps, with 438 first-card changes | Confirmed | `changes-slice-4.jsonl` |
| Of the 438 changes, 425 are better, 12 neutral, and 1 worse (`とーまった`, `止まる` → `待つ`) | Single annotator (Claude) | `verdict` in the same file |
| Largest groups of fixes are `ハイツ` → `いつ` 75, `歯元` → `もっと` 64, `アルト` → `有る` 42, `逸れる` → `それ` 29, and `来る` → `これ` 24 | Confirmed | Same file |
| Neutral changes include 7 with the same headword and narrower span (`返せって` → `返す`), 3 between incorrect answers, and 2 for `メガネをはずして` where the answer matched the kanji spelling | Confirmed | Same file |
| Corpus sets compare `reader_contextual` and `reader_contextual_particle_capture` on Kolobok and NYARS. In each of small and core, Top-1 is +3/−0 (Kolobok `aux-particle`, `fresh-boundaries`, and `particle-pair`), Top-3 is +3/−0, and recall stays unchanged | Confirmed | `summary.tsv` |
| Top-1 and Top-3 are unchanged on `compound-start-v1`, `kana-expression-v1`, and `sdk-eval-guarded-v2` | Confirmed | `summary.tsv` |
| UD Japanese GSD train, dev, and test (8,100 sentences, 107,389 taps) yielded 109 first-card changes, with 99 better, 10 neutral, and 0 worse | Single annotator (Claude) | `changes-gsd.jsonl` |
| Tatoeba slices 1–3 informed rule tuning. Slice 4 was held out for `ad394e4` and used in the ablation that produced the final rule | Confirmed | Rule tuning and condition ablation below |

## Conditions

- Code at commit `7233b68`, with `sdk_dirty: false` in the `eval` reports. The `eval` numbers for
  `ad394e4` and `6a9dff6` match. Release build with `--features sudachi,cli`, rustc 1.100.0,
  aarch64-apple-darwin.
- Kolobok 400k ZIP sha256 `f0e8a6d8…c68b7`, NYARS `nyars_yomitan_20261021.zip` sha256
  `38e10dbe…df89`, and rank-based Jiten frequencies `Jiten 26-10-18` sha256 `579e07a9…a226`.
- SudachiDict small sha256 `c5e2bb99…716a` (probe and `eval`) and SudachiDict core sha256
  `e815659f…6646` (`eval`).
- Profile `JapaneseLookupOptions::reader(true, true)` with and without the policy. The limit is 16 in
  `eval` and 3 in the probe.
- Tatoeba source `jpn_sentences_detailed.tsv.bz2`, sha256 `d0b6dc23…83fe`. All sentences were extracted by
  `bzcat … | cut -f3 | LC_ALL=C sort`, producing 248,939 lines with sha256 `d5f06c00…0bde`.
  The 30,000 boundary-probe sentences (sha256 `9512aa11…881a`) were removed. The remainder was split
  by line number into four slices. The slice indexed by `k` takes rows where `n % 4 == k` for
  `k` = 0, 1, 2, 3.
- Slice 4 (`k = 3`) contains 54,735 sentences, sha256 `b3c4986b…47e4`, with no sentence shared
  with slices 1–3.

## Rule tuning

The first version detected a particle at a span edge. Each revision used errors from a new slice, which
then became tuning data.

1. In `sdk-eval-guarded-v2` (NYARS), `肉々しー` lost `肉々しい` because Sudachi tags `しー` as a
   particle. The revision added the exception for dictionary normalization of the particle.
2. Slice 1 (`k = 0`) returned `度` for `２度と`. The revision excepted headwords that spell the particle.
3. Slice 2 (`k = 1`) returned `言う` for `ハッキリ言って` and `辞める` for `タバコをやめて`. The revision
   excepted `て` and `ば` after a tapped verb other than `する`.
4. Slice 3 (`k = 2`) had 348 changes, rated 327 better, 16 neutral, and 5 worse (`ノシをつけて`,
   `クジを引いて`, `ニコッと笑いながら`, and `一人にしないで` twice). The revision extended the exception
   to any verb immediately before the particle, correcting `クジを引いて` and `ニコッと笑いながら`.

Slice 4 ran once after the rule was frozen at `ad394e4`, with 434 changes, 423 better, 10 neutral, and
1 worse. An ablation on all four slices then removed the inflection exception from step 3 (commit
`6a9dff6`).

## Condition ablation

The probe disabled one condition at a time, ran each variant on all four slices (1,228,028 taps), and
compared it with `ad394e4` (`ablation.tsv`). The exception for headwords that spell the particle
prevents 448 errors. The inflection exception changed only 17 taps and required checking the literal
`為る` for the light verb. Some of its results were errors, such as `しがない` for `ない` in
`タクシーがなければ`. Most involved taps on verbs inside expressions written with katakana. For instance,
a tap on `言っ` in `ハッキリ言って` returned `はっきり言う` under the exception, while the same phrase
written in hiragana returned `言う`. Using results on spellings that required no normalization as the
reference, removing the exception yielded 5 improvements, 2 regressions (`クジを引いて` and
`ニコッと笑いながら` with taps on the first word), and 10 neutral changes. The exception was removed.
The exception for dictionary normalization of the particle also changes 17 taps, roughly evenly in each
direction. It stayed because removing it loses `肉々しい` on labeled `sdk-eval-guarded-v2`.

The rule read the particle type through `particle()`, which returns `None` for types not named by other
rules, including sentence-final `ね` and `よ`, and `の` tagged as `準体助詞`. As a result, `なったね`
still returned `菜種`. Starting at `7233b68`, the rule accepts any particle type (row v6 in
`ablation.tsv`). Across four slices, it caused 28 changes, of which 17 improved (`なったね` → `成る`
8 times, and `しって` → `知る` among them), 5 worsened (`いらっしゃ～い` twice, `ばぁか`, `な～んの`,
and `ケチをつけ` tapped on `ケチ`), and 6 were neutral.

Slice 4 informed both changes, leaving no held-out slice for the final rule in this experiment. On
slice 4, the final rule differs from `ad394e4`, the version tested on held-out data, at four taps.
Two are neutral changes and two are fixes for `なったね`.

## Promotion to `contextual`

Since slice 4 became tuning data, the pre-promotion probe ran on previously unused UD Japanese GSD text
(`../docs/datasets/UD_Japanese-GSD`, ordered `# text = ` lines from train, dev, and test files, 8,100
sentences, sha256 `7f0f58e7…6806`). The source is Wikipedia and news articles, a different genre from
Tatoeba. The run used the above conditions at commit `822271c`, with a fresh Kolobok import (snapshot
`8280fd7b…`).

The first card changed at 109 of 107,389 taps, with 99 fixes. These include `アルト` → `有る` (29),
`して` tapped on `し` (`多とする`, `諭す`, and others → `する`, 29), `ブリニ` → `振り` (7),
`歯元` or `ガモット` → `もっと` (5), `ハイツ` → `いつ` (3), and 26 others. Most of the 26 replace
a false kanji reading with katakana, as in `ヒット`, `シーズン`, and `コーナー`. The 10 neutral changes
include names where both answers are wrong (`ミッキー`, `ぬーとぴあ`, `おおつた`), `について` tapped at
`つい` (`途に就く` → `付く`, 3 times), `デモ` (`出物` → `でも`), `いいかと` (`二価` → `いいか`),
and the typo `パ—マ`. There were zero regressions. Latency stayed unchanged across 34,722 taps in
`examples/reader_taps.rs` (four rounds, alternating builds, including response serialization). The median
p50 stayed at 0.161 ms for lookup and 0.415 ms for cards before and after promotion.

## Evaluation limits

- Claude labeled changes from sentence text as the sole annotator, without native-speaker review.
- The probe compares first hits only. `eval` covers lower ranks and recall and found recall unchanged.
- The probe ran with Kolobok and SudachiDict small. NYARS and core were covered by corpus datasets only.
- Known remaining errors include taps on `ノシ` in `ノシをつけて` (slice 3), and taps on the first word
  of `クジを引いて` and `ニコッと笑いながら` (slices 1–3).

## Reproduction

Run the corpus variants as follows.

```sh
cargo build --release --features sudachi,cli --locked
./target/release/jpdict eval data/kolobok docs/evaluation/horizon-3/fresh-v1/boundaries-kolobok.jsonl \
  --reader-profiles --particle-capture --context <system.dic> --frequency ../jiten_freq_global.zip --output <report.json>
```

On commit `7233b68`, success means the report contains `reader_contextual` and
`reader_contextual_particle_capture` and their `in_dictionary` comparison matches `summary.tsv`.
Starting with 1.2.0, `reader_contextual` includes the policy and `reader_contextual_particle_capture`
adds only this policy to the baseline, as with other ablation variants.

For the probe, copy `probe.rs` to `examples/particle_capture_probe.rs`, build slice 4 using the
conditions above, and run the probe.

```sh
cargo run --release --features sudachi,cli --locked --example particle_capture_probe -- \
  data/kolobok <slice-4.txt> <sudachidict_small system.dic> ../jiten_freq_global.zip > <changes.jsonl>
```

On success, `<changes.jsonl>` matches `changes-slice-4.jsonl` without the `verdict` field, and stderr
contains 308,169 `tap` lines.
