# Horizon 3 Japanese lookup accuracy

> Archived. Versions and commands refer to the original runs. For new comparisons,
> use the [evaluation guide](evaluation/README.md).

Updated for release `1.0.0` (2026-11-15). This roadmap covers normalization, morphology, and ranking. Each stage
starts by testing a hypothesis and ends with a separate report on quality and runtime cost. Figures from earlier
reports are marked as historical. The expected effects of new rules require measurement.

The engine builds on Horizon 1 and 2 optimizations: `RuleTrie`, snapshot filters, `TermFilter`, `rules_mask`,
`score_int`, the binary `JPFI` frequency index, batch lookup, and analysis caching. This roadmap focuses on result
quality, with further compression of the frequency index conditional on demonstrated need.

## Stages

| Stage | Task | Status in 1.0.0 |
|---|---|---|
| 3.0 | Baseline, independent morphology gold data, and evaluation protocol | Closed (`README.md`, `review-v1-verified`) |
| 3.1 | Filter false katakana matches | Closed, included in `contextual` |
| 3.2 | Transformation costs | Closed (`WeightedTieBreak` in `reader()`, `WeightedEarly` removed) |
| 3.3 | Boundary ranking without context | Closed, `boundary_ranking` removed on 2026-12-04 ([report](evaluation/horizon-3/experimental-removal.md)) |
| 3.4 | Nested Sudachi A/B/C units | Closed, included in `contextual` |
| 3.6 | FST for frequencies if a need is confirmed | Closed, retained `JPFI` |

Evaluate filtering, path cost, and boundary changes separately to measure the contribution of each rule.

All release stages were closed by `1.0.0` (2026-11-15). Stages 3.1 (`filter_katakana_names`), 3.2 (`WeightedTieBreak`),
and 3.4 (`nested_units`) were promoted to the reader profiles `contextual` and `reader()`, along with the reading
tier for unchanged tokens (`reading_ranking`) and the particle pairs `ので`, `のだ`, `だが`, and `かも` (`particle_pairs`).
The unsuccessful early ordering `WeightedEarly` was removed. These policies stay disabled in
`JapaneseLookupOptions::default()`. After release `1.1.0`, kana expressions (`kana_expressions`) entered
`contextual` and `reader(true, _)`. [Release summary](horizon-3-remaining.md),
[acceptance report](evaluation/horizon-3/promotion.md), [stage 3.0 baseline](evaluation/horizon-3/README.md),
[review-v1 verification](evaluation/horizon-3/review-v1-verified/README.md), [kana expression evaluation](evaluation/horizon-3/kana-expression-v1/README.md).

The experimental policies `boundary_ranking` and `rendaku` were removed on 2026-12-04 along with the
`experimental` group. Stage 3.6 kept `JPFI` without migration. The FST reduced the payload by 24% while lookup
took about 44% longer and compressed bytes grew by 30%. [Removal report](evaluation/horizon-3/experimental-removal.md),
[FST measurements](evaluation/horizon-3/frequency-fst.md).

The sections below retain the original technical scope and criteria for stages 3.0–3.4 and 3.6.

## 3.0. Baseline and gold tests

The historical benchmarks use different configurations and samples.

| Status | Observation | Source |
|---|---|---|
| Confirmed in an earlier report | Variant C: FP `4/40` on the Kolobok negative set | EVALUATION.md:146 (historical path: `../../docs/EVALUATION.md#L146`) |
| Confirmed in an earlier report | On a set of `1046` queries, Top-1 was `70.3%` without Sudachi and `79.3%` with it | search-review-2026-10-25.md:16 (historical path: `../../hotaru/docs/search-review-2026-10-25.md#L16`) |
| Hypothesis | New rules reduce FP and boundary errors without an unacceptable recall loss | Evaluation of stages 3.1–3.4 |

The [reader profile baseline](evaluation/horizon-3/README.md#2026-11-01-measurement) is recorded separately from
the historical benchmarks. For stage 3.0, record the following data and conditions before changing the algorithms.

1. Record the commit, dataset and dictionary hashes, installation revision, frequency dictionary, SudachiDict edition
   and version, platform, features, and all lookup options, including limits and `forward_span_chars`.
2. Compare `Extended` and `Contextual` on the same data and dictionary installations. List the option differences
   between profiles. Report each dictionary separately, accounting for the dependence between mappings of the same
   text to different dictionaries.
3. Separate tuning data from the new final sample by document. Also control for lemma overlap for paradigms.
   Freeze the final data before tuning. Allow multiple correct answers in disputed cases. See the data splitting
   protocol (historical path: `../../docs/EVALUATION.md#%D1%80%D0%B0%D0%B7%D0%B4%D0%B5%D0%BB%D0%B5%D0%BD%D0%B8%D0%B5-%D0%B2%D1%8B%D0%B1%D0%BE%D1%80%D0%BE%D0%BA`).
4. Before implementing each stage, record the target cases, acceptable recall loss, and time and memory budgets.
   Use the known set for regression tests and new data for generalization.

Report Top-1 for in-dictionary and all positive cases, Top-3, candidate recall, span accuracy, false positives
across the returned list, and fixes and regressions by case. For corpus changes, report paired differences and
confidence intervals by document. Measure session open, cold requests, warm p50/p95, candidate counts, limits
reached, and memory separately. Count synthetic forms separately from natural text, and publish native and
WebAssembly measurements separately.

### J-UniMorph paradigms

Use gold data from a pinned release or independently verified tables. Record the source, license, and hash of
each fixture. The test case generator must derive expected forms independently of the SDK deinflection rules.

Cover `Ichidan`, `Godan`, `Suru`, `Kuru`, and `IAdjective` from
[`InflectionClass`](../src/language/deinflect.rs#L19). For Godan, include the endings
`-う/-く/-ぐ/-す/-つ/-ぬ/-ぶ/-む/-る`, and check `行く`, `問う`, `ある`, honorifics, and `いい` separately.
First map cells in the source to the supported rule groups and list exceptions.

Each gold form in a supported paradigm must return its original lemma with a derived path that has a compatible
`InflectionClass`. A direct match suffices for the original dictionary form. Mark unsupported constructions
explicitly. Add negative morphotactic cases and checks for limits and preservation of the original UTF-8 and
UTF-16 coordinates. The fixture matrix defines coverage.

Place direct tests of the crate-internal `deinflect::generate` next to the module. Test public behavior through
the `tests/cases/forms.md` tables and integration tests. See the [test README](../tests/README.md) for
registration and execution.

## 3.1. False KatakanaToHiragana matches

The earlier report forbids `トム → 富む`, `サラ → 皿`, `ハナ → 花`, and `タマ → 玉`
(EVALUATION.md:146, historical path: `../../docs/EVALUATION.md#L146`). A verb-class-only filter affects
`富む` and leaves the nouns. Demotion also leaves the FP count unchanged because
[`evaluate_negative`](../src/eval.rs#L905) checks the entire list for a forbidden answer.

Hypothesis: analyzer signals can reject some false normalization paths. Without context, a name and a stylistic
spelling can coincide, as when `ハナ` denotes `花`. Length and the absence of a hiragana ending alone are
insufficient to establish the correct interpretation.

Files: `src/language/normalize.rs`, `src/japanese_lookup.rs`, `src/context.rs`, `src/context/pos.rs`.

- Keep generation of explainable paths separate from precision policy. Preserve the existing `Recall` candidate
  pool and evaluate the new filtering as an opt-in reader policy first.
- Account for direct matches and alternative paths to the same entry. Keep entries with an independent valid path.
  Test nouns and verbs.
- Compare a contextual filter for `名詞, 固有名詞` with a more cautious policy that does not use an analyzer.
  The `名詞, 普通名詞` tag does not establish a proper noun. If the policy uses length, define the unit
  and handling of small kana, long vowels, and combining marks.
- Filter before the final hit limit so valid answers can fill the open slots. The context filter requires analysis
  before selection. Reuse the existing session cache.

Check whether the old negative set can reach `0/40` in each profile separately. Accept the filter only after
checking positive cases of stylistic katakana, halfwidth spellings, inflections, and direct matches. Report FP
and recall losses on the new sample. If the data cannot distinguish a name from an ordinary word, record
remaining errors and the chosen policy for ambiguity. Moving a forbidden answer down the list still counts
as a false positive.

## 3.2. Transformation costs

`PathLength` (formerly `Legacy`) retains separate comparison stages. Preliminary
[candidate sorting](../src/japanese_lookup.rs#L297) considers length, kana conversion direction, and step count.
Within a span, [lookup_ranked](../src/japanese_lookup.rs#L498) first compares dictionary, kana conversion
direction, match type, score, auxiliary depth for `FrequencyGuarded`, and frequency. Step count is compared
later. Replacing the counter with a weight sum changes that comparison alone, leaving the priority of longer spans intact.

Hypothesis: operation-specific costs work better than equal cost per step. Initial tuning weights follow.

| Current API operations | Initial weight |
|---|---|
| `HalfwidthKatakana`, `CombiningVoicing`, `Nfkc` | 1 |
| `IterationMarks`, `KanjiVariant` | 5 |
| `EmphaticSequence`, `ProlongedSound` | 15 |
| `HiraganaToKatakana`, `KatakanaToHiragana` | 25 |
| `Inflection::SoundChange`, `Inflection::NContraction` | 15 |
| Other deinflection steps | 1 |

For `Nfkc`, test technical equivalences separately from expansions such as `㍿ → 株式会社`.
See [`NormalizationRule`](../src/language/normalize.rs#L68) for the complete list.

Files: `src/language/normalize.rs`, `src/language/deinflect.rs`, `src/japanese_lookup.rs`.

- Compare costs at the position of the existing counters and at an earlier position within one dictionary and span.
  Before promotion, record the order relative to direct spelling, `MatchKind`, score, frequency, and
  `auxiliary_depth`. Keep the existing `SourceOrder` for reproducibility and make experimental ordering opt-in.
- When selecting minimum path cost, account for alternatives before deduplication.
  [normalize::stage](../src/language/normalize.rs#L159) currently keeps the first result for the same word.
  For deinflection, state equivalence must include span, class, and constraints on subsequent rules.
- Sum weights along each path and take the minimum among valid equivalent paths. This matches the `min` and `+`
  operations of the tropical semiring. Preserve an explainable chain for the selected path, deterministic ties,
  generation budgets, and reporting of limits reached.

Measure the independent effect on spelling cases and corpus text, with no unexplained recall loss. Test
`國`, `㍿`, fullwidth Latin letters, combining marks, and normalization chains with conjugation from
[spelling.md](../tests/cases/spelling.md). Changes to the priority of direct and derived matches require
explicit gold labels. Stage 3.1 filtering remains separate from path cost.

## 3.3. Boundary ranking without context

Particle capture examples appear in EVALUATION.md:144 (historical path: `../../docs/EVALUATION.md#L144`)
(`はやめて`, `はながーい`) and search-review:12 (historical path: `../../hotaru/docs/search-review-2026-10-25.md#L12`)
(`ふとうしろ`). Include all-hiragana text in testing. The historical Top-1 gap between profiles has yet to
be attributed to particles.

[`forward_span_chars`](../src/japanese_lookup.rs#L64) sets the minimum length at which a hit starting at the tap
outranks a hit starting to its left. Candidate length and word joins inside the span remain unconstrained.

Files: `src/language/japanese.rs`, `src/japanese_lookup.rs`, `tests/forward_spans.rs`, `tests/cases/tap.md`.

- Measure capture on the left separately from crossing a possible boundary on the right. Use leading hiragana and
  script switches as signals. Avoid unconditional rejection based on either signal.
- Compare the suspicious span with an alternative hit that lookup actually found. Define protections for direct
  dictionary expressions and productive prefixes. Check acceptable answers for `と金`, `目の前`, and `火の粉`,
  tapping each component.
- Apply preferences before consuming the final hit budget. Keep other spans when only the order changes.
  Removal requires separate justification and a recall check.

Report fixes and regressions on hiragana and mixed-script text, with separate figures for taps at the start of
a word and inside it. Check direct expressions, short words, and the interaction with `forward_span_chars`.
On new data, measure Top-1, span accuracy, recall, and latency against the stage 3.0 baseline. Closing the
historical gap with Sudachi remains a hypothesis.

## 3.4. Nested Sudachi A/B/C units

The adapter uses Mode::C for primary analysis (historical path: `../src/sudachi.rs#L107`). The current dependency's
`Morpheme::split_into` (historical path: `../../02-language/sudachi-rs/sudachi/src/analysis/morpheme.rs#L415`)
extracts available nested units without retokenizing. `split` is deprecated. Split availability depends on the
lexeme and dictionary edition. Test the baseline with a pinned SudachiDict small and measure any edition switch
separately.

Files: `src/sudachi.rs`, `src/context.rs`, `src/context/boundaries.rs`, `src/japanese_lookup.rs`,
`src/lookup.rs`, `src/contract/reader.rs`, context and reader contract tests.

- Preserve the primary ordered C analysis and add a separate A/B nesting structure. Keep overlapping parent and
  child tokens out of the existing flat list because [Context::new](../src/context/boundaries.rs#L19) chooses the
  first covering token. Document compatibility of the `ContextAnalyzer` extension with custom analyzers and mocks.
- Extract submorphemes with `split_into` and reuse buffers. Preserve original UTF-8 spans, unsplit tokens, and
  OOV tokens. Cache the complete result for repeated taps in the same text.
- Check which dictionary components disappear before context ranking.
  [Reranking takes place after hit selection](../src/japanese_lookup.rs#L393). If needed, reserve candidates with
  analyzer-supported spans before the final limit, respecting budgets and reporting truncation.
- Check priority of whole words and nested components separately at word starts and inside words. Preserve
  protection for verb chains. The current [interior tap test](../tests/context_ranking.rs#L125) promotes the nested
  word, so unconditional C priority would change that behavior.

For labeled cases, the expected component must be present in the limited list and rank as expected after grouping
hits into cards. The expectation depends on entry availability and hit budget, since a one-hit limit can only
guarantee one card. Test multiple dictionaries, matching entries, coordinates, OOV, missing A/B splits, caching,
and additional allocation cost.

## 3.6. FST for frequencies if a need is confirmed

[`FrequencyDictionary`](../src/frequency.rs#L175) already uses a string arena and a compact table. The snapshot
stores a binary `JPFI`. The installed index is [read from SQLite and decompressed](../src/storage/sqlite.rs#L470)
into owned bytes. Compare both representations on one pinned dictionary to measure FST size and memory savings.

Files if the gain is confirmed: `src/frequency.rs`, `src/storage/sqlite.rs`, import and storage tests.

- Compare JPFI and FST on disk size, decompressed bytes, steady-state and peak memory, and open and lookup times.
  Measure WebAssembly linear heap memory separately from native RSS.
- Design an unambiguous encoding of the term/reading pair. If using `\0` as a delimiter, define handling of that
  byte in source strings. Preserve reading normalization and [fallback to entries without a reading](../src/frequency.rs#L454).
- `fst::Map::get` (historical path: `../../04-storage-search/fst/src/map.rs#L133`) returns `u64`, while the current
  `order_key` is an `i64`, including negative keys for occurrence-based frequencies. Test reversible encoding,
  value bounds, and comparison order.
- Document the existing storage structure. FST can read its buffer without reconstructing an entry table.
  Copying from SQLite, decompression, and buffer ownership remain separate costs.

Acceptance requires identical rank-based and occurrence-based lookup and fallback results, errors on corrupt data,
and memory savings in the target environment with acceptable open and lookup latency. The stage remains deferred
until a need is confirmed.

## Design references

The papers give methods for testing hypotheses. SDK results require separate experiments. This list is open.

- Normalization: JLexNorm (historical path: `../../docs/papers/jlexnorm-2021.pdf`),
  Japanese Text Normalization (historical path: `../../docs/papers/japanese-normalization-2025.pdf`).
- Path costs: Weighted Automata Algorithms (historical path: `../../docs/papers/weighted-automata-2009.pdf`),
  SLP3 Appendix D (historical path: `../../docs/textbooks/slp3-appendix-d-spelling.pdf`), Foma (historical path: `../../docs/papers/foma-2009.pdf`).
- Segmentation: Sudachi (historical path: `../../docs/papers/sudachi-2018.pdf`),
  CRF for Japanese morphological analysis (historical path: `../../docs/papers/japanese-crf-2004.pdf`).
- Gold data and frequency indexes: J-UniMorph (historical path: `../../docs/papers/j-unimorph-2024.pdf`),
  Minimal Acyclic Finite-State Automata (historical path: `../../docs/papers/minimal-automata-2000.pdf`).
