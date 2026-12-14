# Evaluate lookup and reader cards

Run these commands from the repository root. Use `eval` to inspect lookup hits and
`eval-cards` to measure the popup after grouping, filtering, and lemma recovery.
Last exercised on macOS with Sudachi on 2026-12-14.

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

## Compare reader cards

1. Check the evaluator with synthetic Yomitan dictionaries. The tests cover a recovered auxiliary,
   a missing card with a highlighted token, two senses in one card and identical rows in different dictionaries.

   ```sh
   cargo test --locked --features eval --test it card_evaluation::
   cargo test --locked -p tachibana-cli --test it eval_cards_scores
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
   run_cards() {
     target/release/tachibana eval-cards data/kolobok tests/fixtures/eval/reader-contrast-kolobok.jsonl \
       --context "$TACHIBANA_SUDACHI_DICTIONARY" --without-particle-filter --normalized-spelling \
       --check-utf16 "$@"
   }
   run_cards --output "$reports/before.json"
   ```

4. Rebuild after your change and compare the same cases. A repeat with the same binary
   should give empty change lists. Inspect case IDs in `previous` for cross-build changes
   and `comparisons` for changes between profiles. Inspect the corresponding `cases[].taps`
   for the first grouped word, visible articles, token, highlight and limits.

   ```sh
   cargo build --release --locked -p tachibana-cli --features sudachi
   run_cards --compare-with "$reports/before.json" --output "$reports/after.json"
   jq '.previous[] | {variant, split, card_top_1, negative_correct}' "$reports/after.json"
   ```

5. Confirm the guard rejects a different hit limit. The following command should fail
   with `card evaluation options differ`. Use matching limits to resume the comparison.

   ```sh
   run_cards --limit 1 --compare-with "$reports/before.json"
   ```

### Read the migration report

In `reader-cards-v2`, the CLI now summarizes `native_v2.variants` by default.
`native_v2.measured_call` identifies the host v2 operation. Its absence on earlier reports
means that the timer covered native resolution and loading. Top-level `variants` retain
the v1 reference for paired comparisons.
Use `native_v2.versus_host` for paired changes in this run. Each section has its own
`comparisons` across profiles and `previous` across builds. A report without a schema is
a v1 baseline. It supports host comparisons only.

| Tap field | Interpretation |
|---|---|
| `hit_found` | A direct hit had both the expected row and its own accepted span. |
| `word_rank` | Rank after grouping and ruby, before filtering or recovery. |
| `resolved_rank` | Native rank after selection, matched by retained entry and displayed span. |
| `card_rank` | Rank matched against the actual loaded articles and displayed span. A mismatch with native `resolved_rank` stops the run. |
| `replay_diverged` | The untimed replay disagreed with the measured response. Ignore direct and pre-filter fields for this tap. |

Ranks start at one. A missing rank means no match at that stage. The v1 host has no
`resolved_rank`. Inspect the native `context_status` for failed analysis and
`lemma_hits_exhausted` for recovery truncation. Filter `cases[].taps` by `replay_diverged`
to locate discrepancies, including interior taps. The evaluator excludes these observations
from direct-hit, grouped-word, lost and recovered scores. The measured cards still count.

Use `by_split.held_out` for held-out results. The contrast fixtures contain tuning examples only.
The [card evaluator](../../src/eval/cards.rs) lists excluded unverified IDs. A zero denominator
appears as `n/a` in the CLI. Only the primary tap contributes to case scores.

| Question | Measures |
|---|---|
| Did a direct returned hit match an accepted article and span? | `hit_recall` uses each hit's own span. `grouped_span_miss` counts matches lost among these successes when grouping chooses another span. |
| Did the word survive card construction? | `word_recall` and `card_recall` require the displayed span. `lost` is conditional on a matching word, `recovered` on its absence. |
| What did the first card show? | `article_top_1` checks any visible article on that card. `card_top_1` also requires a matching span. `card_top_3` counts cards, including all their sections. |
| Did the first card repeat a row? | `repeated_article_top_1` counts primary taps with duplicate snapshot, bank and row keys in the first card. Different senses on separate rows stay distinct. |
| Was the correct range selected? | `card_span` checks the leading card. `highlight_span` also credits a highlighted analyzer token with no cards. |
| Was the empty result justified? | `incorrect_empty` uses positives with known entries. `correct_empty` uses strict empty negatives. `forbidden_hit` checks any rank on explicitly constrained cases. |
| Was the right sense or spelling first? | `sense_top_1` checks the first visible article of the first card. `spelling_top_1` checks its headword. Each uses only its explicit labels. |

Direct hits exclude linked `FormOf` targets. Use `eval` for link traversal, expanded recall probes
and document bootstrap estimates. Card latency times the UTF-8 card calls, including labeled
interior taps. The v2 timer covers host resolution, loading, wire conversion and response
size checks. A separate native session on matching snapshots replays the decision with tracing.
The evaluator compares both selections and loaded cards before scoring direct and grouped hits.
Tracing, UTF-16 replay and scoring run outside the timer.
For performance measurements use an isolated benchmark to avoid cache effects from extra calls.

If a snapshot fails to match, check the archive hash, title and revision. If comparison fails,
check dataset bytes, dictionary order, frequency, analyzer hash, profiles and tap positions.
A completed report can still contain quality regressions. Review the lists before accepting a change.

## Compare every reader field

Add `--parity-output` to both [card runs](#compare-reader-cards) to catch changes below the first card,
including tags, article content, duplicate rows and interior taps. Choose a new file each time. The TSV and
its diff can contain full dictionary entries. Keep both in a private directory outside Git.

```sh
run_cards --output "$reports/v1.json" --parity-output "$reports/v1.tsv"
# Rebuild the CLI with the change under review.
run_cards --compare-with "$reports/v1.json" --output "$reports/candidate.json" \
  --parity-output "$reports/candidate.tsv"
python3 scripts/compare-reader-parity.py "$reports/v1.tsv" "$reports/candidate.tsv" > "$reports/changes.jsonl"
```

Exit 0 means identical records. Exit 1 lists differences by profile, case, UTF-8 byte and field path.
Exit 2 means the comparison failed. Discard partial output and check the manifests, digests and tap order.
A missing `before` or `after` field means the value was added or removed. JSON null is a value.

Each line contains a SHA-256 digest, a tab and compact JSON. The first line pins the inputs, resolved
profiles and expected tap count. Each tap preserves ordered arrays from direct lookup, grouped words
and final cards. Dictionary slots follow manifest order. Bank and row identify entries within each slot.
Request IDs are omitted. The three v1 calls share a session and run separately. Extra reads can warm
caches, so collect performance numbers in a separate run without capture or replay.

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

## Archive

The [Horizon 3 plan](../horizon-3-roadmap.md), [release notes](../horizon-3-remaining.md),
and [reports and datasets](horizon-3/) record past experiments. Their versions, commands,
and paths refer to those runs.
