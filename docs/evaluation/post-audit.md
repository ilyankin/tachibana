# Reader audit after the refactoring · 2026-12-15

The [boundary selection follow-up](reader-boundary-selection.md) reruns these cases and records later changes.
This historical audit describes the earlier build.

The refactoring clarified where to inspect a failed tap and preserved the measured
outputs. It consolidated token geometry, particle spellings and regular verb endings.
The [rule inventory](reader-rules.md) still describes 56 families. Counting moved
functions as removed exceptions would overstate the change.

Keep the standalone profile. Test contextual boundary errors and display span
selection separately before changing defaults. The strongest new evidence comes from
白いくつ and 青いくつ, where both analyzers lower a correct standalone result, and
from separate trips after a predicate, where a longer path hides the intended span.

## Evidence and confidence

| Finding | Confidence | Evidence |
| --- | --- | --- |
| Same lookup and reader cases before and after, including the new failures | Verified on the paired sample | Local archive, check.log and parity.log |
| Core helps more inside corpus targets than at starts | Measured on covered targets | [Tap ledger](post-audit-taps.tsv), gsd7 rows |
| A promotion can outlive its original winner | Verified in code and a synthetic test | [Selection](../../src/resolution.rs), [path test](../../src/resolution/reader_resolution.rs) |
| A stale promotion caused a sample error | Unconfirmed | No primary tap recorded both expression and nested promotions. The ledger alone cannot establish winner identity. |
| A general boundary check could replace individual word vetoes | Hypothesis | ctrl7-00 through ctrl7-12. Require independent counterexamples before shipping. |

## Where decisions still cross layers

- [Lexical ranking](../../src/japanese_lookup/lexical_ranking.rs) orders paths within a span.
  [Retrieval](../../src/japanese_lookup/retrieval.rs) still uses analyzer units, discards
  some katakana candidates and reserves slots under a limit. This changes membership
  before [context reranking](../../src/context.rs), which only permutes hits.
  Keep budget decisions here. Compare equal pools when testing a ranking change.
- [Lookup](../../src/japanese_lookup.rs) promotes nested units after reranking.
  The same outranks_units predicate protects longer compounds during reservation
  and promotion. Keep that shared predicate. Give final ordering one owner and
  track the promoted hit through ruby and grouping. Selection currently derives
  expression_first from promotion history, which also gates polite filtering.
- [Grouping](../../src/resolution/grouping.rs) preserves every path but initializes
  the display span from the first hit for a term and reading. Ruby may change it.
  Changing the preferred path can change highlighting without losing an article.
  Test article identity and display bounds independently.
- [Eligibility](../../src/resolution/eligibility.rs) and [recovery](../../src/resolution/recovery.rs)
  have separate modules. Selection still interleaves rejection, dictionary probes,
  prepending and particle filtering. A covering group suppresses fragment recovery.
  Recovery calls back into auxiliary filtering. Retrieval and context also import
  the observer from resolution. Move the observer contract to diagnostics and
  separate probe requests from eligibility decisions before adding another fallback.
- [Alignment](../../src/context/alignment.rs) shares geometric facts across ranking,
  selection and [result construction](../../src/result.rs). [Particle spellings](../../src/language/particles.rs)
  distinguish grammatical and expression usage. [Regular endings](../../src/language/inflection.rs)
  are shared with reverse conjugation. These are useful shared facts.
  [Motion](../../src/context/boundaries.rs) still checks 風邪, 引く and written 行く.
  [Fragment rules](../../src/resolution/grammar.rs) still single out 非 with reading ひ,
  limit a noun cut to one trailing kanji and require three katakana on each side
  of a name split. The [earlier removal trials](reader-refactoring.md) measured
  losses from blanket removal. This audit does not establish necessity for each rule.

## Measure starts and interior taps separately

The [ledger](post-audit-taps.tsv) records six primary configurations. Each cell
below counts strict loaded Top-1 results over covered positions. Starts and
interiors have separate denominators. A longer compound can fail a short label.

| Dictionary and profile | Corpus starts | Corpus interiors | Authored starts | Authored interiors |
| --- | ---: | ---: | ---: | ---: |
| Kolobok Extended | 78/93 | 86/182 | 26/34 | 29/87 |
| Kolobok Small | 78/93 | 156/182 | 26/34 | 42/87 |
| Kolobok Core | 79/93 | 165/182 | 26/34 | 42/87 |
| NYARS Extended | 83/93 | 123/182 | 9/15 | 15/28 |
| NYARS Small | 84/93 | 167/182 | 8/15 | 17/28 |
| NYARS Core | 85/93 | 173/182 | 8/15 | 17/28 |

All 275 positive corpus positions retained the labeled word in each profile.
No false positives occurred on the 20 punctuation and four authored negatives per
profile. The negatives give little evidence about incidental substrings in names.
NYARS lacked exact term and reading labels for 19 of 34 authored positives.
A missing pair can have alternative spellings. Avoid comparing the two authored
columns across dictionaries as if they covered the same words.

On six authored katakana name components Kolobok improved from 12/20 to 20/20
taps with either analyzer. NYARS covered only パーク, with 3/3 in each profile.
These examples include ordinary token splits. They cannot isolate the name fallback.
Disabling the particle filter lost three NYARS first places per analyzer and
changed two lower Kolobok ranks per analyzer. Normalized spelling changed no
covered target rank here. See verified in the local archive.

## Diagnose the remaining misses

1. **Boundary conflict.** On probe7-33 白いくつ and controls ctrl7-02/08 青いくつ
   and 白いくつ, the tap on く yields 靴 first standalone, eighth with Kolobok
   and sixth with NYARS under both analyzers. Small reports いく and Core いくつ.
   Core records NestedUnitsAtTap and shows 行く or 生く. All nine shoe controls
   start correctly standalone, seven with either analyzer. 赤い, 黒い, 新しい,
   古い, 白い靴, 白の and この pass. Compare evidence for a complete preceding
   adjective before promoting a crossing unit. Include genuine いくつ questions
   and verbs as negatives. The current data do not isolate promotion as the cause.
2. **Display span.** In ctrl7-09 風邪を引いて行けなかった演劇祭だ, Kolobok Core
   has 引く paths at bytes 9..36, 9..24 and 9..18 in that order. The first
   includes DirectionalAway. The motion guard checks 行く while this potential
   form has lemma 行ける. Grouping shows 9..36 and the accepted article ranks
   first. Ctrl7-10/11 also extend 出して and 痛めて through the failed trip.
   Preserve the directional reading in ctrl7-12 そりを引いて行く. Probe7-15
   台車を引いて行く has a defensible longer reading despite its short label.
   Test path selection on contrastive intent labels before widening the guard.
3. **Reading and sense.** On gsd7-012 郡上白鳥, Core reports はくちょう and
   the corpus reading しろとり ranks third in both dictionaries. The place
   reading still needs independent validation. On probe7-30/31, Kolobok puts
   端 ahead of 橋 and 箸. Word boundaries alone cannot decide these senses.
4. **Tap intent.** On gsd7-055 生年月日, 年月日 outranks 月日. On probe7-09,
   軽い leads at 軽 and く. At て the grouped target disappears in both Core
   profiles, leaving て in Kolobok and no loaded word in NYARS. Score grammatical
   taps separately before treating every interior miss as a defect. Keep the
   strict ledger unchanged.

## Reproduce the comparison

The private archive data/evaluation/tachibana-2-post-audit.zip has SHA-256
576e045912b493c7ceffe9dbdd06fef524ae8c5204d98f938451bb2994fbde63.
It contains frozen JSONL, both executables, commands, reports and parity records.
The working tree at 7d9d374ff included local changes. Use hashes for binary
and input identities and resource-hashes for Sudachi Small, Core and Jiten in
that order. The current CLI used cargo build --release --locked -p tachibana-cli --features sudachi.
The baseline is the preserved pre-refactoring executable from the previous report.

The seeded pool excluded known normalized texts, GSD IDs and prior labeled lemmas
from the scanned local data. It required an exact pair in both dictionaries
for positive corpus labels. Of 115 selected UD Japanese GSD sentences, two
ambiguous targets were dropped before scoring, 太平 inside 太平洋 and リーブル
inside a name. The remaining 113 mainly test nouns and names. The 38 original
probes include inflections and allow repeated lemmas. The 13 controls were
written after observing failures and are excluded from the score table.
An inherited alternate 日本 label on 徳島 was removed after the preliminary
run. Both executables reran on the corrected inputs. Only corrected runs count.

Extract privately. In a fresh directory copy run.py, check.py, compare.py, jobs,
holdout, extra, all, the four JSONL inputs and both binaries. Restore execute
permissions locally. From the repository root with the original stores and
.envrc, set D to that directory. Run in order

    python3 "$D/run.py" base "$D/jobs"
    python3 "$D/run.py" finalruns "$D/jobs"
    python3 "$D/check.py" finalruns holdout extra
    python3 "$D/compare.py" finalruns jobs

The runner pairs eval and eval-words with UTF-16 checks, comparison and parity
output. Lookup comparison excludes latency. Reader comparison includes variants,
replay and resolved versus loaded ranks. The 7,560 main and 558 control observations
per build repeat profiles and variants. The ledger contains 2,706 primary taps.
Offsets are zero-based, spans half-open UTF-8 bytes and ranks one-based.
A dash means absent. Gap rows have no exact dictionary label. The first column
uses none for Extended. Preserve these texts as regression data for future trials.
