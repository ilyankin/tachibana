# Test Tachibana

Run from the repository root with the toolchain in [`rust-toolchain.toml`](../rust-toolchain.toml).

| What to run | Command |
|---|---|
| [Examples (all features)](../examples/) | `cargo check --locked -p tachibana --examples --all-features` |
| [Examples (reader-only)](../examples/) | `cargo check --locked -p tachibana --examples --no-default-features` |
| [Host v2 and UniFFI](bindings/check.sh) | `bash tests/bindings/check.sh` on macOS with Swift, JDK 21, Kotlin and `JNA_JAR` set to the JNA 5.17.0 JAR |
| [Reader explanations](reader_trace.rs) | `cargo test --locked --features eval,uniffi --test it reader_trace::` |
| [Reader word evaluation](../docs/evaluation/README.md#compare-reader-words) | `cargo test --locked --features eval --test it word_evaluation::` |
| [Native reader selection](../src/resolution/reader_resolution.rs) | `cargo test --locked -p tachibana --all-features --lib reader_resolution::` |
| [Lazy body reads](../src/engine/lazy_body.rs) | `cargo test --locked -p tachibana --all-features --lib lazy_body` |
| [Query modes and display limits](reader_queries.rs) | `cargo test --locked --features eval,uniffi --test it reader_queries::` |
| [Prepared text and direct tap parity](prepared_text.rs) | `cargo test --locked --features eval,uniffi --test it prepared_text::` |
| [Coordinate map and analysis reuse](../src/engine/reader_context.rs) | `cargo test --locked -p tachibana --all-features --lib alternating_prepared_documents` |
| [Query type and lifetime checks](../src/query.rs) | `cargo test --locked -p tachibana --doc` |
| [Pinned and detached loads](reader_loading.rs) | `cargo test --locked --features eval,uniffi --test it reader_loading::` |
| [V1 reader snapshots](reader_parity.rs) | `cargo test --locked --features eval,uniffi --test it reader_parity::` |
| Markdown lookup cases | `cargo test --locked --features eval --test cases` |
| One case by input | `cargo test --locked --features eval --test cases -- 食べなかった` |
| One Rust test module | `cargo test --locked --features eval,uniffi --test it contract_compatibility::` |
| [SemVer 2.0 API baseline](fixtures/api-v2/README.md) | `python3 scripts/check-api-baseline.py check --rust --wire --uniffi` (and `--ts` after npm build) |
| Workspace tests | `cargo test --workspace --all-features --locked` |
| CLI integration | `cargo test --locked -p tachibana-cli --test it cli::` |
| Script tests | `python3 -m unittest discover -s scripts/tests` |
| WASM under Node | `scripts/cargo-wasm.sh test --test wasm --features typescript --locked` |
| WASM bindings crate | `scripts/cargo-wasm.sh test -p tachibana-wasm --lib --locked` |
| Browser npm unit + E2E | `npm --prefix packages/tachibana run test`; add `-- --project=chromium` to `test:e2e` for one browser |
| Browser npm lint, module and package checks | `npm --prefix packages/tachibana run lint`, `check:wasm` and `check:package` after a build |

For WASM, install the [build tools](../docs/platforms.md), the
`wasm32-unknown-unknown` target, and the `wasm-bindgen-test-runner` version from
`Cargo.lock`. The suite covers byte imports, memory VFS, lookup, cleanup, integrity,
and dictionary training with the pure-Rust codec.

[CI](../.github/workflows/ci.yml) checks native feature profiles on Linux, macOS, and
Windows, plus WebAssembly, the `@ilyankin/tachibana` npm build and Playwright E2E
suite in Chromium, Firefox and WebKit (OPFS, multi-tab failover, Vite bundle), cross-builds for Android and iOS, and the Cargo
package.

## Test layout

| Binary | Entry point | Coverage |
|---|---|---|
| `it` | [`it.rs`](it.rs) | Rust integration tests for lookup, storage, limits, and the host contract |
| `cases` | [`cases/main.rs`](cases/main.rs) | One test per Markdown table row |
| `wasm` | [`wasm.rs`](wasm.rs) | Browser-target contract, storage, and import under Node |

Register native integration modules in `it.rs`. Cargo auto-discovery is off so
it links the library once per integration binary. [`common/`](common/) provides
synthetic Yomitan ZIPs and table parsing. Append `-- --list` to list tests and use the
full module-qualified name with `--exact`.

The [contract fixtures](fixtures/) pin wire values, exact scores, spans, and
error codes. The [evaluation fixtures](fixtures/eval/README.md) are checked in,
so schema and split tests run without external dictionaries.

## Compare reader selection with v1

Run the selection, lazy loading and parity suites above. The [v1 snapshots](fixtures/reader-parity/v1-sha256.txt)
preserve direct-lookup digests and v1 baseline history. `tests/reader_parity.rs` verifies those
direct digests alongside v2 selection, deduplicated words, `LemmaHits` reporting, token-scoped
cancellation, and `Automatic` fallback parity.

The native tests in `src/resolution/reader_resolution.rs` compare native selection and word loading
against both eager (`HostSession::lookup_words`) and lazy (`resolve` + `load_selected`) host v2
calls in a separate session. For 国際連合, each 国際 row keeps both the recovered span and the
nested unit span on one consolidated word. For やってみてーな。, both みる rows survive. A match can
move to a different dictionary section without losing its original rank. The native session must
read zero article bodies during selection.

The [body counter](../src/engine/lazy_body.rs) checks duplicate IDs, invalid references, damaged
bodies and retries independently of response equality.

## Markdown cases

The parser uses the existing English headings and column names. Keep them when
adding rows. Each table follows a level-two heading and starts with a header row
and separator. Use a blank cell or `—` for no value. A literal pipe inside a cell
is unsupported. Test names include the file, line, and first cell. To fill
unanswered `?` cells, run with `CASES_UPDATE=1` and review the diff.

### Inflections

[`cases/forms.md`](cases/forms.md) searches the entire input against the synthetic
dictionary in `Dictionary`. `Steps` lists the expected inflections from the lemma
outward. For `食べさせられたくなかった`, expect
`Causative → Passive → Desiderative → Negative → Past`. The harness also checks
that the reverse analysis forms a continuous chain from input to term or reading.

Use `Rules` to name the group required for the match (`extended`, `stem`,
`connective`, `auxiliary`, or `kansai`). The harness tests the case with the
group on and off.

`No matches` expects zero hits with every group enabled. `No full-span analysis`
allows partial hits but rejects a full-span analysis of the specified lemma.

### Spelling

[`cases/spelling.md`](cases/spelling.md) searches the whole query with
`NormalizationOptions::default()`. `Normalization` lists steps such as
`HalfwidthKatakana → KatakanaToHiragana`. `Steps` records inflection, `First word`
records the first term, and `v3` records whether the frozen `context_retrieval_v3()`
profile finds it (`yes` or `no`). The dictionary's optional `Score` column sets
the article score.

A normalization case must need normalization to find its expected match. For a
match that also works without normalization, use `Fallback` to check that
the alternate kana form is present and the expected word stays first.
`No matches` expects zero hits. The `Why` column identifies invisible
voicing marks such as U+3099 and U+FF9E.

### Taps

[`cases/tap.md`](cases/tap.md) uses the shared dictionary plus a separate dictionary
for each section. In `Text`, wrap the tapped scalar in `［］`. `Analysis` lists
space-separated tokens as `surface/lemma/normalized:POS1.POS2.POS3`. Missing
lemma and normalized fields inherit the preceding value. Missing POS levels
default to `*`. Append `?` for OOV. The surfaces must concatenate to the input.

`Without analysis` and `First word` record the first word without and with
analysis as `term (highlight)`. `Expression` is `yes` when
`DictionaryExpressionAtStart` put an expression first. The harness compares the
hit set, spans, and transformations across both calls.

Tables without `Analysis` compare the full order with and without
`forward_span_chars = 2`. Use [`context_ranking.rs`](context_ranking.rs) for
analyzer errors, guards, or gaps in token coverage.

### Frequency ranking

[`cases/ranking.md`](cases/ranking.md) builds a rank-based frequency profile from
`Frequency` (lower means more frequent). It compares the first word under
`Frequency` and `FrequencyGuarded`, the latter's inflection steps, and a hit
that must still appear in `Also listed`.

## Full Kolobok tests

The regular `it` suite creates its own Yomitan ZIPs for frequency, pitch, and
kanji metadata. Run the three ignored tests when checking the full Kolobok
archive, SQLite import, or compressed snapshot size.

1. Save the full `jp-ru-kolobok-400k-v1.0.1-yomitan.zip` from the
   [v1.0.1 release](https://github.com/ganqqwerty/jp-ru-kolobok-dictionary/releases/tag/v1.0.1)
   under `data/`, or set `TACHIBANA_TEST_KOLOBOK` to the path of an existing copy.
   The full ZIP has SHA-256 `f0e8a6d8823398401994d0c7738aee4dca83b225bf276f9b08282cafbbac68b7`.
2. From the repository root, run `cargo test --release --locked --features eval --test it -- --ignored --test-threads=1`.
   Expect three passing tests.

For retrieval-quality comparisons, use the [evaluation guide](../docs/evaluation/README.md).
The separate [frozen replay](../crates/tachibana-sudachi/tests/context_ranking.rs) reports
which stored candidate pools changed. It requires installations in `data/kolobok` and
`data/nyars`. Point `TACHIBANA_SUDACHI_DICTIONARY` at SudachiDict small 20261015 and
`TACHIBANA_DATASETS_DIR` at the directory containing `context-retrieval-v3`,
`context-boundaries-v2` and `jiten-frequency/jiten-global-2026-10-21.zip`.

```sh
cargo test --locked -p tachibana-sudachi --test it replays_frozen_context_boundaries_v2_pools -- --ignored
```

## Compare tap output before and after a change

Build [`reader_taps`](../crates/tachibana-sudachi/examples/reader_taps.rs) on both
revisions with `cargo build --release --locked -p tachibana-sudachi --example reader_taps`.
Copy the two binaries to a separate directory as `reader_taps-base` and
`reader_taps-new`. Use the same installation for both because snapshot IDs are
part of the digest.

Supply a SudachiDict small `system.dic`, the Jiten frequency ZIP, and a corpus.
The [particle-capture report](../docs/evaluation/horizon-3/particle-capture/README.md)
describes the Tatoeba reference slice.

```sh
for build in base new; do
  "./reader_taps-$build" data/kolobok "$corpus" "$dic" "$frequency" digest
  "./reader_taps-$build" data/kolobok "$corpus" "$dic" "$frequency" --words digest
done
```

For a latency-only change, the resolution and loaded-word digests must each match across
builds. Use `dump` to locate a differing tap. Use `time 10` to measure latency
and alternate builds across runs. Compare p50 and p95. Use `--profile extended`
to measure resolution without an analyzer. The harness still needs `system.dic` to generate taps.

## Feature builds

```sh
cargo check --no-default-features --locked
cargo check --no-default-features --features typescript --locked
cargo check --no-default-features --features import,uniffi --locked
cargo test --no-default-features --features eval --locked
```

The first two commands check a reader-only build. The third checks UniFFI derives.
The last tests pure-Rust imports and compression. Both `it` and `cases` require
`eval`.

## Fuzzing

[`fuzz/`](../fuzz/) is a standalone `cargo-fuzz` package excluded from the workspace.
Targets cover untrusted Yomitan ZIP archives (`yomitan_archive`), UTF-8/UTF-16
coordinate round-trips (`text_coordinates`), and normalization/deinflection lookup
(`japanese_lookup`). Run with nightly Rust and `cargo-fuzz`:

```sh
cargo +nightly fuzz run yomitan_archive -- -max_total_time=60
cargo +nightly fuzz run text_coordinates -- -max_total_time=60
cargo +nightly fuzz run japanese_lookup -- -max_total_time=60
```

[A weekly workflow](../.github/workflows/fuzz.yml) runs each target for ten minutes and prints a failing input as base64.
