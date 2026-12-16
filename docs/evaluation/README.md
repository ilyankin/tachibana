# Evaluate lookup and reader words

Run the commands from the repository root. Choose a command based on the question
you want to answer.

| Question | Command |
|---|---|
| Did the search find the right entry, and where did it rank? | [`eval`](#run-lookup-evaluation) |
| Which word and highlight did the reader show after grouping, filtering and lemma recovery? | [`eval-words`](#compare-reader-words) |
| Which fields changed between two builds? | [`eval-words --parity-output`](#compare-every-reader-field) |

For a concrete example, see [why the reader highlighted 引いて行く instead of 引いて](reader-lexical-cleanup.md).
The [release checks](reader-release-checks.md) cover earlier boundary changes and API compatibility.
Use the [rule inventory](reader-rules.md) to trace a result back to the code.

Pin the dictionary ZIP, installed snapshot, and any frequency data or analyzer dictionary
used in the run. Each JSONL case records its source document, text, tap position, acceptable
answers, and dictionary metadata. The [fixtures](../../tests/fixtures/eval/README.md) require
matching dictionary names, revisions, and SHA-256 hashes.

## Split the data

- Tune on `tuning` and report results on `held_out`. Group cases by their source document.
  If there are no document boundaries, record what you grouped by.
- Use disjoint sets of document IDs and normalized text. For `unimorph`, split
  by lemma as well. The [dataset loader](../../src/eval.rs) checks for overlap.
- Accept multiple answers when the text is ambiguous. Track gaps in dictionary coverage,
  span errors, missing candidates, and ranking errors separately.

## Run lookup evaluation

```sh
cargo run --release --locked -p tachibana-cli -- eval --help
cargo run --release --locked -p tachibana-cli -- eval data/dictionaries evaluation.jsonl --output evaluation-report.json
```

Use the installation named in the JSONL metadata. For context ranking, build the CLI with
`--features sudachi` and pass `--context system.dic`. For frequency ranking, pass
`--frequency frequency.zip` with the data used by the comparison run.

Compare Top-1, Top-3, Hit@5, candidate recall, span accuracy, and false positives on the same
inputs. Include denominators. Report cold and warm latency separately, with the device, OS,
and warm-up conditions for latency and memory runs. Save the report with the commit, working
tree status, input hashes, build mode, and lookup settings.

## Compare reader words

1. Check the evaluator with synthetic Yomitan dictionaries. The tests cover a recovered auxiliary,
   a missing word with a highlighted token, two senses in one word and identical rows in different dictionaries.

   ```sh
   cargo test --locked --features eval --test it word_evaluation::
   cargo test --locked -p tachibana-cli --test it eval_words_scores
   ```

2. Build the CLI and check the installation. Set `TACHIBANA_SUDACHI_DICTIONARY` to your
   `system.dic` path. For the example below the store must contain the Kolobok archive
   pinned in [the contrast cases](../../tests/fixtures/eval/reader-contrast-kolobok.jsonl).

   ```sh
   cargo build --release --locked -p tachibana-cli --features sudachi
   target/release/tachibana list data/kolobok
   test -r "$TACHIBANA_SUDACHI_DICTIONARY"
   ```

3. Save a baseline in a fresh directory. The alternate profiles each change one setting
   in Contextual. Omit the analyzer and both policy flags for Extended alone.
   Add the same `--frequency` archive to both runs when testing frequency ranking.

   ```sh
   reports=$(mktemp -d)
   run_words() {
     target/release/tachibana eval-words data/kolobok tests/fixtures/eval/reader-contrast-kolobok.jsonl \
       --context "$TACHIBANA_SUDACHI_DICTIONARY" --without-particle-filter --normalized-spelling \
       --check-utf16 "$@"
   }
   run_words --output "$reports/before.json"
   ```

4. Rebuild after your change and compare the same cases. A repeat with the same binary
   should give empty change lists. Inspect case IDs in `previous` for cross-build changes
   and `comparisons` for changes between profiles. Inspect the corresponding `cases[].positions`
   for the first grouped word, visible articles, token, highlight and limits.

   ```sh
   cargo build --release --locked -p tachibana-cli --features sudachi
   run_words --compare-with "$reports/before.json" --output "$reports/after.json"
   jq '.previous[] | {variant, split, shown_top_1, negative_correct}' "$reports/after.json"
   ```

5. Confirm the guard rejects a different hit limit. The following command should fail
   with `word evaluation options differ`. Use matching limits to resume the comparison.

   ```sh
   run_words --limit 1 --compare-with "$reports/before.json"
   ```

### Read the word report

In `reader-words-v1`, `eval-words` runs only the v2 host (`measured_call: "HostSession::lookup_words"`)
and stores its results directly in top-level `variants`, `comparisons`, and `previous`.
`--compare-with` also reads `reader-cards-v1` (no `schema` field), `reader-cards-v2`
(using `native_v2.variants` when present) and `reader-cards-v3`.

Use the original JSONL file when comparing against a saved report. The evaluator hashes the exact
file bytes. Even renaming `card_labels` to `reader_labels` changes the hash and triggers
`word dataset or verified cases differ`. If you need the renamed dataset, rerun both builds
on the same file with field names both builds accept.

| Tap field | Interpretation |
|---|---|
| `hit_found` | A direct hit had both the expected row and its own accepted span. |
| `word_rank` | Rank after grouping and ruby, before filtering or recovery. |
| `resolved_rank` | Native rank after selection, matched by retained entry and displayed span. |
| `shown_rank` | Rank matched against the actual loaded articles and displayed span. A mismatch with native `resolved_rank` stops the run. |
| `replay_diverged` | The untimed replay disagreed with the measured response. Ignore direct and pre-filter fields for this tap. |

Ranks start at one. A missing rank means no match at that stage. The v1 host has no
`resolved_rank`. Inspect the native `context_status` for failed analysis and
`lemma_hits_exhausted` for recovery truncation. Filter `cases[].positions` by `replay_diverged`
to locate discrepancies, including interior taps. The evaluator excludes these observations
from direct-hit, grouped-word, lost and recovered scores. The measured words still count.

Use `by_split.held_out` for held-out results. The contrast fixtures contain tuning examples only.
The [word evaluator](../../src/eval/words.rs) lists excluded unverified IDs. A zero denominator
appears as `n/a` in the CLI. Only the primary tap contributes to case scores.

For position scores use `start_top_1`, `interior_top_1` and `labeled_top_1`. Each
counts loaded matches on verified positives with an accepted span and dictionary
coverage. A byte offset at the start of any accepted span counts as a start.
All other labeled offsets lie strictly inside the accepted spans. A primary tap
can be interior. The older `all_character_top_1` only covers cases with an
explicit `position_span`. Old reports have no observations for the new metrics.

In each position, `first_word` records the first group before selection.
Use `shown[0].term` when present or `first_loaded_word()` in Rust to inspect the
first loaded word. The two can differ after filtering or recovery.

| Question | Measures |
|---|---|
| Did a direct returned hit match an accepted article and span? | `hit_recall` uses each hit's own span. `grouped_span_miss` counts matches lost among these successes when grouping chooses another span. |
| Did the grouped word survive loading? | `word_recall` and `shown_recall` require the displayed span. `lost` is conditional on a matching word, `recovered` on its absence. |
| What did the first word show? | `article_top_1` checks any visible article on that word. `shown_top_1` also requires a matching span. `shown_top_3` counts words, including all their sections. |
| Did the first word repeat a row? | `repeated_article_top_1` counts primary taps with duplicate snapshot, bank and row keys in the first word. Different senses on separate rows stay distinct. |
| Was the correct range selected? | `shown_span` checks the leading word. `highlight_span` also credits a highlighted analyzer token with no words. |
| Was the empty result justified? | `incorrect_empty` uses positives with known entries. `correct_empty` uses strict empty negatives. `forbidden_hit` checks any rank on explicitly constrained cases. |
| Was the right sense or spelling first? | `sense_top_1` checks the first visible article of the first word. `spelling_top_1` checks its headword. Each uses only its explicit labels. |

Direct hits exclude linked `FormOf` targets. Use `eval` for link traversal, expanded recall probes
and document bootstrap estimates. Word latency times the UTF-8 word calls, including labeled
interior taps. The v2 timer covers host resolution, loading, wire conversion and response
size checks. A separate native session on matching snapshots replays the decision with tracing.
The evaluator compares both selections and loaded words before scoring direct and grouped hits.
Tracing, UTF-16 replay and scoring run outside the timer.
For performance measurements use an isolated benchmark to avoid cache effects from extra calls.

If a snapshot fails to match, check the archive hash, title and revision. If comparison fails,
check dataset bytes, dictionary order, frequency, analyzer hash, profiles and tap positions.
A completed report can still contain quality regressions. Review the lists before accepting a change.

## Compare every reader field

Add `--parity-output` to both [word runs](#compare-reader-words) to catch changes below the first word,
including tags, article content, duplicate rows and interior taps. Choose a new file each time. The TSV and
its diff can contain full dictionary entries. Keep both in a private directory outside Git.

```sh
run_words --output "$reports/baseline.json" --parity-output "$reports/baseline.tsv"
# Rebuild the CLI with the change under review.
run_words --compare-with "$reports/baseline.json" --output "$reports/candidate.json" \
  --parity-output "$reports/candidate.tsv"
python3 scripts/compare-reader-parity.py "$reports/baseline.tsv" "$reports/candidate.tsv" > "$reports/changes.jsonl"
```

Exit 0 means identical records. Exit 1 lists differences by profile, case, UTF-8 byte and field path.
Exit 2 means the comparison failed. Discard partial output and check the manifests, digests and tap order.
A missing `before` or `after` field means the value was added or removed. JSON null is a value.

Each line contains a SHA-256 digest, a tab and compact JSON. The first line (`schema: "reader-parity-v2"`)
pins the inputs, resolved profiles and expected tap count. Each tap preserves ordered arrays from
direct lookup (`direct.hits`), pre-filter groups (`grouped.words`), and loaded words (`reader.words`).
The script also compares two `reader-parity-v1` snapshots (`reader.cards`). If the schemas differ,
regenerate both snapshots with the same schema. Editing only the header leaves incompatible rows.
Dictionary slots follow manifest order. Bank and row identify entries within each slot.
Request IDs are omitted. Extra reads can warm caches, so collect performance numbers in a separate
run without capture or replay.

## Record a run

- Use [`reader-baseline.py`](../../scripts/reader-baseline.py) to run `tachibana eval`
  and save the report, log, and input hashes. Build the CLI with
  `cargo build --release --locked -p tachibana-cli`. Add `--features sudachi`
  for context ranking.
- Use [`horizon3-perf.py`](../../scripts/horizon3-perf.py) to compare native lookup
  latency and peak process memory. Build its runner with
  `cargo build --release --locked -p tachibana-cli --example horizon3_perf`.
  Add `--features sudachi` to measure a context profile.

Run either script with `python3` from the repository root. Pass `--store`,
`--dataset`, and a new directory with `--output`. Use `--help` for profile
and input options.

## Earlier reader audits

These reports describe successive development builds. Their comparisons overlap.
Use the [final cleanup](reader-lexical-cleanup.md) for the last changes before 2.0.

The [boundary selection report](reader-boundary-selection.md) covers the earlier ordering, display paths,
paired results and regressions in rejected rules.
The [post-refactoring audit](post-audit.md) compares both builds on fresh texts and traces boundary and display errors.
The [reader refactoring report](reader-refactoring.md) records paired checks, rejected
policies and remaining losses. The [reader layer audit](reader-layers.md) maps the rules inherited from v1, tests
new sentences and lists proposed changes in implementation order.

The [reader recovery report](reader-recovery.md) compares the recovery fixes across four
regression matrices and a separate sample of 278 new sentences.

The [third independent audit](reader-independent.md) covers 321 new texts, including
a controlled comparison of katakana prefixes in names and a release checklist.

The [component and past-tense review](reader-components.md) repeats all three matrices and
checks seven disputed automatic labels separately.
The [boundary and recovery report](reader-boundaries.md) covers both regression matrices
and a second independent sample of 266 sentences on 2026-12-15.

Earlier checks ran on macOS with Sudachi. The [selection audit](reader-selection.md)
accounts for all 96 rank changes between grouping and display in the migration baseline.
The [follow-up](reader-selection.md#follow-up-on-senses-and-spans) separates article order,
progressive spans and dictionary coverage from word rank.
The [held-out check](held-out-reader.md) measures the changes on 230 new prose sentences
and 40 targeted examples, including first-article accuracy and interior taps.

## Archive

The [Horizon 3 plan](../horizon-3-roadmap.md), [release notes](../horizon-3-remaining.md),
[reports and datasets](horizon-3/), and the
[KMP FFI transport benchmark report](../../experiments/ffi-benchmark/results.md) record past experiments.
Their versions, commands, and paths refer to those runs.
