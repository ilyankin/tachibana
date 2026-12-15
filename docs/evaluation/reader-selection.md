# Reader selection audit, 2026-12-15

Selection preserved all 58 recoveries and six promotions. It no longer dropped the accepted word
at 18 positions or moved it down at 14 positions. These 96 observations cover **17 case IDs**.
Counts include repeated taps, analyzer editions and profiles.

## Compare the two stages

`word_rank` measures the first accepted entry and span before filtering. `shown_rank` measures
the loaded result. A dash means no match. The table groups all observations with identical
outcomes. The last two columns show the loaded rank on `7d9d374` and with the selection fix.

| Case | Evidence | Observations | Grouped | Before | After |
|---|---|---:|---:|---:|---:|
| eval-0211 | なれ → 成る, imperative | 6 | 3 | – | 3 |
| eval-0235 | やれ → やる, imperative | 6 | 3 | – | 3 |
| eval-0280 | 海へいこー → 行く, volitional | 6 | 6 | – | 6 |
| eval-0247 | たかーい → 高い | 4 | 2 | 3 | 2 |
| eval-0278 | たゝかう → 戦う | 4 | 1 | 2 | 1 |
| eval-0292 | はやーい → 早い or 速い, Small only | 2 | 2 | 3 | 2 |
| eval-0295 | たのしーい → 楽しい | 4 | 1 | 3 | 1 |
| masu | まし → ます, both characters | 8 | – | 1 | 1 |
| desu | でし → です, both characters | 8 | – | 1 | 1 |
| topic | は in トムはいつも遅い, particle filter on | 4 | 11 | 1 | 1 |
| topic | Same tap with the particle filter disabled | 2 | 11 | 10 | 10 |
| guarded-v2-0011 | 属す → 属する | 6 | – | 1 | 1 |
| guarded-v2-0057 | 備わる | 6 | – | 1 | 1 |
| guarded-v2-0060 | 動く | 6 | – | 1 | 1 |
| guarded-v2-0112 | 付き添う | 6 | – | 1 | 1 |
| guarded-v2-0176 | 抜け出す | 6 | – | 1 | 1 |
| guarded-v2-0178 | さまよう → さ迷う | 6 | – | 1 | 1 |
| guarded-v2-0199 | 囁く | 6 | – | 1 | 1 |

The seven `eval-*` cases use [Kolobok](../../tests/fixtures/eval/sdk-eval-v1.jsonl).
The [contrast cases](../../tests/fixtures/eval/reader-contrast-kolobok.jsonl) test auxiliary recovery
and particle ranking. The [NYARS cases](../../tests/fixtures/eval/sdk-eval-guarded-v2-nyars.jsonl)
recover the accepted dictionary entry at a labeled boundary through the analyzer's lemma or normalized form.

## Why the ranks changed

- **Isolated imperatives.** Sudachi assigns なれ a pronoun reading and やれ an interjection reading.
  Both UniMorph cases ask for the imperative. Keep a direct one-step imperative covering the whole
  input behind the existing alternatives. In Small, 先生になれ！ and 早くやれ！ still lead with verbs.
  なれは誰ぞ。 and やれ、困った。 still exclude the competing imperatives.
- **Crossing token.** In みんなで海へいこー！ the interjection へい spans bytes 15–21. The volitional
  starts inside it and ends beyond it at bytes 18–27. Keep this analysis even when no dictionary
  entry covers the entire interjection. 行く remains sixth. The rule does not promote it over the
  five higher candidates. へい、お待ち！ still leads with へい.
- **Short grammatical tokens.** A one-character た or は could separate a leading word from its
  normalized readings. Keep contiguous, uninflected matches on the same leading span for a single
  iteration-mark or long-vowel normalization on spellings of at least three characters. Literal
  たかーい and はやーい keep first place. The highlights for 戦う and 楽しい expand from bytes 12–15
  to 12–24 and 9–15 to 9–24 respectively. In 新幹線ははやーい, the labels accept both 早い and 速い.
  Returning the accepted group second does not resolve the preferred spelling.

See [selection rules](../../src/resolution/grammar.rs) and
[regression tests](../../tests/particle_homophones.rs). The tests use fixed analyses so that a
dictionary update cannot silently remove the triggering tokenization.

## Measured effects

The [paired scores](reader-selection.tsv) cover all 54 combinations of run, profile and split.
Each cell gives successes or events over eligible cases. An arrow marks a count change at the same
denominator. A zero denominator appears as `n/a`.

The table below shows default Contextual on `sdk-eval-v1`, one vote per primary tap. Both editions have the same
held-out word scores. These cases informed the fix, so this is a regression check on a known
sample. See the [later checks on new sentences](reader-boundaries.md) for separate results.

| Split and edition | Top 1 | Top 3 | Recall | Word span | Highlight |
|---|---|---|---|---|---|
| Held-out, Small | 130→131/152 | 142→144/152 | 145→148/152 | 140→141/160 | 145→146/160 |
| Held-out, Core | 130→131/152 | 142→144/152 | 145→148/152 | 140→141/160 | 144→145/160 |
| Tuning, Small | 142→143/152 | 150/152 | 150/152 | 147→148/160 | 153→154/160 |
| Tuning, Core | 142→143/152 | 148/152 | 150/152 | 145→146/160 | 151→152/160 |

Each held-out run retained 151/152 direct hits, 0/20 false positives, 0/17 forbidden hits,
0/152 unexpected empty results and 0/180 repeated articles in the leading word.
Across the matrix, the only changes in displayed word lists were the 32 observations above.
Full parity snapshots differed only in the reader response on those same 32 taps. All 7,659 native
ranks agreed with loaded ranks. No analysis replay diverged. The lookup
case outcomes matched before and after excluding elapsed time.

## Follow-up on senses and spans

The second comparison starts with the selection fix above. Only the first article changed
for scoring. NYARS `sense_top_1` rose from **4/9 to 5/9** in Contextual and both policy variants
with Sudachi Small and Core. These six observations represent one tuning example.
Extended stayed at 4/9. All word ranks, direct hits and grouped words stayed unchanged.

### Select the auxiliary sense

In やってみてーな, Sudachi reports やっ + conjunctive て + dependent-capable み.
For a kana verb in that position after a verb and て or で, the reader checks dictionary headers
for an explicit auxiliary verb tag on competing entries of the lemma or normalized spelling.
It orders those articles first within each dictionary section. The original hit ranks,
section order and alternative senses survive. See the [selection code](../../src/resolution.rs)
and [paired test](../../tests/particle_homophones.rs).

NYARS bank 2 now shows みる row 7404 (try) before 7403 (see), and 見る row 7398
before 7397. In 映画をみてーな the particle を leaves row 7403 first. The explicit kanji in
立って見る keeps row 7397 first. The [two-dictionary test](../../tests/reader_parity.rs)
compares eager and selective loading with the same request.

### Check the progressive span

The [tap cases](../../tests/cases/tap.md) treat ている as part of the displayed verb.
The frozen `guarded-v2-0003` accepts bytes 6–12 or 6–15. Its mismatch remains visible in
the historical control. The separate `progressive` tuning label requires 習う at bytes 6–21
(習っている). It passed at the primary tap in 18/18 profiles across both stores.
On the interior っ, Kolobok Extended puts って first and 習う second in all three runs.
All contextual variants return 習う first at both taps.

### Check meaning and reading

Both analyzer editions normalize ぶどう to 葡萄 in both contexts. Forcing that spelling
changes which example fails. The table gives the rank of the intended entry on Small and Core.

| Input | Kolobok Contextual | Kolobok normalized | NYARS Contextual | NYARS normalized |
|---|---:|---:|---:|---:|
| ぶどうを食べる。 | 2 | 1 | 1 | 1 |
| ぶどうを習う。 | 1 | 2 | 2 | 4 |

NYARS accepts the kana fruit entry. Its preferred spelling is scored separately.
Explicit 葡萄 and 武道 both lead in the new controls.

The original runs contain no separate target for 文. The following examples are new tuning
probes. The reading [ふみ](https://www.kanjipedia.jp/kotoba/0006182600) can mean a letter.
In the money example the target is the full word [一文](https://www.kanjipedia.jp/kanji/0000209400).

| Tap | Target | Kolobok Contextual | NYARS Contextual |
|---|---|---:|---:|
| この［文］を読む。 | 文 ぶん | 1 | no entry |
| 母に［文］を書く。 | 文 ふみ | 2 | no entry |
| 一［文］もない。 | 一文 いちもん | 5 | 1 |

NYARS has no standalone 文 among 94,389 bank rows. The two coverage gaps are excluded
from positive word recall. On Kolobok, explicit ruby `--utf16 --ruby 2..3=ふみ` moves
the letter reading to first place. In 一文, Sudachi splits 一 and 文. Kolobok Extended
returns 一文 first. Contextual prefers the tapped token 文. Ruby on the whole compound
leaves the shorter overlapping words in place under the [ruby rules](../../src/language/ruby.rs).

### Reproduce the follow-up

Use the current checkout's five JSONL files listed below and add
[reader-audit-kolobok](../../tests/fixtures/eval/reader-audit-kolobok.jsonl) and
[reader-audit-nyars](../../tests/fixtures/eval/reader-audit-nyars.jsonl) to both builds.
Use the same options as below and capture `--parity-output` for each word run.
The 21 paired runs per command covered 7,659 original and 126 additional tap observations.
All native and loaded ranks agreed. No replay diverged. Full reader differences were confined
to the six NYARS `try` observations. Lookup outcomes matched after excluding elapsed time.

## Repeat the original comparison

Use the [evaluation procedure](README.md#compare-reader-words) on the baseline and candidate
with identical stores and input bytes. The release runs used Rust 1.100.0 on macOS arm64,
`tachibana-cli --features sudachi`, Jiten Global 2026-10-21 and the JSONL files from `57b1947`.
The older contrast files use the accepted aliases `card_labels` and `tap_span`.

Run `eval` and `eval-words` on `sdk-eval-v1` with Kolobok and on each dictionary's
`sdk-eval-guarded-v2-*` and `reader-contrast-*` files. For each of the five inputs, use no
analyzer, Sudachi Small and Sudachi Core. Enable `--check-utf16` for all word runs. Add
`--without-particle-filter --normalized-spelling` for the two analyzer runs to include the
single-policy variants. Compare each candidate to its matching baseline with `--compare-with`.
Group positions by run, profile, case ID and UTF-8 offset before comparing ranks.
