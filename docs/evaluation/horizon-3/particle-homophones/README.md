# Particle homophones in reader cards

The 2026-12-09 report evaluates `context.drop_particle_homophones`, introduced as opt-in under the experiment rule
of the [engine rules](../../../engine-principles.md#evaluation-and-experiments). NYARS has no entries for particles
and the copula, so a tap on `が` showed `蛾`, a tap on `に` showed `二`, and a tap on `て` showed `手`. With the
policy, a reader tap on a particle or an auxiliary that no card spells drops the cards that read the token as another
word. On held-out Tatoeba text (214,768 taps) the first card changed at 66,084 NYARS taps. A sample of 150 has 149
fixes and 1 neutral change. Kolobok lists the particles, so the first card changed at only 33 taps, with 25 fixes,
5 neutral changes and 3 regressions. Latency did not change.

## Evidence

| Fact | Confidence | Location |
|---|---|---|
| The rule runs only in the reader flow with context ranking, on a tapped token that is a particle or an auxiliary, and keeps every card when one spells the token (kana, `KANJI_SPELLINGS` such as `等` for `など`) | Confirmed | `drop_particle_homophones` in `src/contract/analysis.rs` |
| Held-out Tatoeba rows `n % 12 == 7`: 20,745 sentences, 214,768 taps | Confirmed | Conditions below |
| NYARS: 68,077 card lists change, 66,084 first cards change, empty responses rise from 60,698 to 118,935 | Confirmed | `compare.py` output |
| Largest NYARS groups: `歯` → none on `は` 13,824, `二` on `に` 7,651, `手` on `て` 6,437, `蛾` on `が` 6,090, `多` on `た` 4,025, `十` on `と` 2,931, `クーニャ島` on `だ` 2,650 | Confirmed | Same output |
| Of 150 sampled NYARS changes, 149 are better and 1 neutral (`雨が降る` over `にわか雨` + `が` starts inside a token and is dropped) | Single annotator (Claude) | `sample-tatoeba-nyars.jsonl` |
| Kolobok: 90 card lists change, 33 first cards change: 25 better, 5 neutral, 3 worse | Single annotator (Claude) | `changes-tatoeba-kolobok.jsonl` |
| The 3 Kolobok regressions follow Sudachi errors: `よん` in 「四」は「よん」 tagged as an auxiliary loses `四`, `え～と` loses `ええと`, `よっ` read as `よる` loses the particle `よ` | Confirmed | Same file, `verdict: worse` |
| The 57 Kolobok taps with the same first card lose lower homophones (`ませる` under `ませんでした`, `弟子` on `です`) | Confirmed | Same file, `verdict: first card unchanged` |
| Reader latency over 62,665 GSD taps stays at p50 0.38–0.42 ms and p95 1.13–1.21 ms with and without the policy, on both dictionaries | Confirmed | `reader_taps time`, two rounds per build |

## Conditions

- Code at commit `62e2fb7`. The held-out run used a build of the same rule before a clippy-only rewrite
  (`iter().any` to `contains`). Release build, rustc 1.100.0, aarch64-apple-darwin.
- Kolobok `jp-ru-kolobok-400k-v1.0.1-yomitan.zip` sha256 `f0e8a6d8…68b7`, NYARS `nyars_yomitan_20261021.zip`
  sha256 `38e10dbe…df89`, Jiten frequencies sha256 `579e07a9…a226`, SudachiDict small sha256 `c5e2bb99…716a`.
- Profile `ReaderLookupProfile::Contextual` (`reader(true, true)`) with `drop_particle_homophones` off and on.
- Tatoeba `jpn_sentences_detailed.tsv.bz2` sha256 `d0b6dc23…83fe`, extracted as in the
  [particle-capture report](../particle-capture/README.md#conditions) (248,939 lines, sha256 `d5f06c00…0bde`).
  Held-out rows are `awk 'NR % 12 == 7'`: 20,745 sentences, sha256 `624140f1…b894`.
- A tap is every analyzer token except symbols and blanks, as in `crates/tachibana-sudachi/examples/reader_taps.rs`.

## Rule tuning

1. UD Japanese GSD (8,100 sentences, sha256 `7f0f58e7…6806`, 172,919 taps) shaped the first rule (`c371b03`).
   It removed `等` for `など` and kept `田堵` over `た` + `と` until the kanji spellings and the written-form
   check were added. At `c371b03` the card lists changed at 32 Kolobok taps and 42,086 NYARS taps.
2. Tatoeba rows `n % 12 == 6` plus UD Japanese PUD (21,745 sentences, 239,689 taps) found three errors:
   `何てこった` dropped on `て`, `じゃぁ` not matching `じゃあ`, and `銅貨` over `どう` + `か` left first.
   Commit `62e2fb7` keeps a word from before the tap only when it is written as in the text, is an inflected form,
   or writes the tapped token without starting on an inflected word, and folds small vowels. The two rules differ at
   668 NYARS taps of this set, mostly removing more homophones (`銅貨`, `底荷`, `邦画`) and keeping
   `間もなく`, `滅多に` and `に取って`.
3. Rows `n % 12 == 7` ran once after the rule was frozen. Their results are in [Evidence](#evidence).

## Promotion to `contextual`

The policy is part of `contextual` and `reader(true, _)` from the commit after this report. `eval::presets::reader_baseline`
keeps it off. It changes only reader cards, so `jpdict eval`, which scores lookup hits, has no variant for it.

## Evaluation limits

- Claude labeled changes from sentence text as the sole annotator, without native-speaker review. NYARS was labeled
  on a random sample of 150 (`random.seed(11)`), Kolobok in full.
- The probe compares card lists and the first card. It does not score lower ranks against gold answers.
- An empty card list is counted as better than a homophone. A host has to show the analyzer token for it.
- Known errors follow analyzer errors (`よん`, `え～と`, `よっ`) and cards that start inside a token
  (`雨が降る` over `にわか雨`).

## Reproduction

Build `reader_taps` and run it with the policy off and on for each installation. `--lines` must cover the corpus.
Without `--drop-particle-homophones` the profile decides; before the promotion that was off.

```sh
cargo build --release --locked -p tachibana-sudachi --example reader_taps
target/release/examples/reader_taps data/nyars holdout.txt <system.dic> <jiten.zip> --cards --lines 100000 \
  --drop-particle-homophones false dump | python3 -I docs/evaluation/horizon-3/particle-homophones/slim.py > nyars-off.jsonl
target/release/examples/reader_taps data/nyars holdout.txt <system.dic> <jiten.zip> --cards --lines 100000 \
  --drop-particle-homophones true dump | python3 -I docs/evaluation/horizon-3/particle-homophones/slim.py > nyars-on.jsonl
python3 -I docs/evaluation/horizon-3/particle-homophones/compare.py holdout.txt nyars-off.jsonl nyars-on.jsonl changes.jsonl
```

On success the first line of `compare.py` matches the NYARS and Kolobok rows of [Evidence](#evidence), and
`changes.jsonl` for Kolobok matches `changes-tatoeba-kolobok.jsonl` without the `verdict` field.
