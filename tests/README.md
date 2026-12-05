# Test Tachibana

Run from the repository root with the toolchain in [`rust-toolchain.toml`](../rust-toolchain.toml).

| What to run | Command |
|---|---|
| Markdown lookup cases | `cargo test --locked --features eval --test cases` |
| One case by input | `cargo test --locked --features eval --test cases -- 食べなかった` |
| One Rust test module | `cargo test --locked --features eval,uniffi --test it contract_compatibility::` |
| Workspace tests | `cargo test --workspace --all-features --locked` |
| CLI integration | `cargo test --locked -p tachibana-cli --test it cli::` |
| Script tests | `python3 -m unittest discover -s scripts/tests` |
| WASM under Node | `scripts/cargo-wasm.sh test --test wasm --features typescript --locked` |

For WASM, install the [build tools](../docs/platforms.md), the
`wasm32-unknown-unknown` target, and the `wasm-bindgen-test-runner` version from
`Cargo.lock`. The suite covers byte imports, memory VFS, lookup, cleanup, integrity,
and dictionary training with the pure-Rust codec.

[CI](../.github/workflows/ci.yml) checks native feature profiles on Linux, macOS, and
Windows, plus WebAssembly, cross-builds for Android and iOS, and the Cargo package.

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

## Markdown cases

The parser uses the existing Russian headings and column names. Keep them when
adding rows. Each table follows a level-two heading and starts with a header row
and separator. Use a blank cell or `—` for no value. A literal pipe inside a cell
is unsupported. Test names include the file, line, and first cell. To fill
unanswered `?` cells, run with `CASES_UPDATE=1` and review the diff.

### Inflections

[`cases/forms.md`](cases/forms.md) searches the entire input against the synthetic
dictionary in `Словарь`. `Шаги` lists the expected inflections from the lemma
outward. For `食べさせられたくなかった`, expect
`Causative → Passive → Desiderative → Negative → Past`. The harness also checks
that the reverse analysis forms a continuous chain from input to term or reading.

`Правила` picks the group required for the match. The harness tests the case
with the group on and off.

| Column value | Group |
|---|---|
| `расширенные` | `extended` |
| `основы` | `stem` |
| `связки` | `connective` |
| `вспомогательные` | `auxiliary` |
| `кансай` | `kansai` |

`Не находит` expects zero hits with every group enabled. `Не объясняет целиком`
allows partial hits but rejects a full-span analysis of the specified lemma.

### Spelling

[`cases/spelling.md`](cases/spelling.md) searches the whole query with
`NormalizationOptions::default()`. `Нормализация` lists steps such as
`HalfwidthKatakana → KatakanaToHiragana`. `Шаги` records inflection, `Первая карточка`
records the first term, and `v3` records whether the frozen `context_retrieval_v3()`
profile finds it (`да` or `нет`). The dictionary's optional `Оценка` column sets
the article score.

A normalization case must need normalization to find its expected match. For a
match that also works without normalization, use `Запасной путь` to check that
the alternate kana form is present and the expected card stays first.
`Не находит` expects zero hits. The `Почему` column identifies invisible
voicing marks such as U+3099 and U+FF9E.

### Taps

[`cases/tap.md`](cases/tap.md) uses the shared dictionary plus a separate dictionary
for each section. In `Текст`, wrap the tapped scalar in `［］`. `Разбор` lists
space-separated tokens as `surface/lemma/normalized:POS1.POS2.POS3`. Missing
lemma and normalized fields inherit the preceding value. Missing POS levels
default to `*`. Append `?` for OOV. The surfaces must concatenate to the input.

`Без разбора` and `Первая карточка` record the first card without and with
analysis as `term (highlight)`. `Выражение` is `да` when
`DictionaryExpressionAtStart` put an expression first. The harness compares the
hit set, spans, and transformations across both calls.

Tables without `Разбор` compare the full order with and without
`forward_span_chars = 2`. Use [`context_ranking.rs`](context_ranking.rs) for
analyzer errors, guards, or gaps in token coverage.

### Frequency ranking

[`cases/ranking.md`](cases/ranking.md) builds a rank-based frequency profile from
`Частота` (lower means more frequent). It compares the first card under
`Frequency` and `FrequencyGuarded`, the latter's inflection steps, and a hit
that must still appear in `Тоже в списке`.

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
The frozen replay `replays_frozen_context_boundaries_v2_pools` reports which
stored candidate pools changed.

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
  "./reader_taps-$build" data/kolobok "$corpus" "$dic" "$frequency" --cards digest
done
```

For a latency-only change, the lookup and card digests must each match across
builds. Use `dump` to locate a differing tap. Use `time 10` to measure latency
and alternate builds across runs. Compare p50 and p95. Use `--profile extended`
to measure the path without an analyzer.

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

## Hotaru fixture tests

Run the reader fixture in the Hotaru checkout. Set `HOTARU_LOOKUP_ROOT` to the
`main` directory of a flow-test cache with Kolobok and Jitendex installed. Set
`HOTARU_SUDACHI_CORE` to the app's `system_core.dic`.

```sh
RUSTUP_TOOLCHAIN=1.100.0 \
HOTARU_LOOKUP_ROOT="$lookup_root" \
HOTARU_SUDACHI_CORE="$system_dic" \
cargo test --release --manifest-path engine/Cargo.toml --locked --test fixture_lookups -- --ignored
```
