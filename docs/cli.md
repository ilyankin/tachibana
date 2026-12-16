# CLI reference

## Install

Download a prebuilt archive from
[GitHub Releases](https://github.com/ilyankin/tachibana/releases) (built with Sudachi
support; verify with `SHA256SUMS.txt`), or install from Git with Rust 1.100 or newer:

```sh
cargo install --git https://github.com/ilyankin/tachibana --tag v2.0.0 --locked --features sudachi tachibana-cli
```

From a local checkout, replace `tachibana` below with
`cargo run --release --locked -p tachibana-cli --features sudachi --`.

## Commands

Use a Yomitan v3 ZIP containing the example entries and a fresh directory or a compatible
installation.

```sh
tachibana import dictionary.zip data/dictionaries
tachibana list data/dictionaries
tachibana lookup data/dictionaries 食べる
tachibana search data/dictionaries 食べました
tachibana search-at data/dictionaries --utf16 2 '🍡食べました。'
tachibana verify data/dictionaries
```

| Command | Purpose |
|---|---|
| `import`, `list`, `verify` | Install dictionaries, list dictionary and snapshot IDs, and check integrity. Pass `--replace` with a dictionary ID to update it. |
| `lookup`, `at` | Match an entire query or find exact spans at a position. |
| `search`, `search-at` | Search with normalization, deinflection, and FormOf. |
| `resolve` | Follow FormOf links after an exact lookup. The SDK's `resolve` selects words at a position. |
| `reader` | Load words and definitions at a position. |
| `analyze` | Inspect Sudachi tokens using a system dictionary. |
| `eval`, `eval-words` | [Evaluate lookup hits or loaded words](evaluation/README.md). |

In the `search-at` example, UTF-16 offset 2 points to 食 after the emoji. The same
position is UTF-8 byte offset 4. Spans are half-open. An offset inside a character
or surrogate pair is invalid.

## Reader lookup and Sudachi

`tachibana reader <store> <offset> <text>` calls `HostSession::lookup_words` (host contract v2).
Use `--context-mode automatic|disabled|required` to control morphological analysis, `--max-words <N>`
to cap displayed words after grouping and recovery, and `--ruby START..END=READING` for book ruby.
The position and ruby range both use UTF-8 bytes by default or UTF-16 code units with `--utf16`.
`--explain` runs another native lookup and includes selected fields from the explanation.
Supply `--context <system.dic>` for analyzer-backed ranking and `decision.token`.
JSON output puts the `LookupWordsResponse` in `result.response` beside `result.text`, `result.budgets`
(`word_cap`, `word_cap_reached`, `retrieval_limits_reached`), and optional `result.diagnostics`.

In `eval-words`, `--limit` and `--word-hits` control pre-grouping retrieval hit budgets rather than
display word caps. `eval-words` emits `reader-words-v1` and accepts `reader-words-v1` and the earlier `reader-cards-v1`,
`-v2` and `-v3` reports in `--compare-with`. Datasets and reports with the earlier field names (`card_labels`,
`tap_span`, `card_*`, `cards`, `taps`) still load.

Use `--frequency <zip>` to load frequency data. In `search`, `search-at`, `reader`,
and `eval`, `--frequency-mode rank|occurrence` overrides the ZIP's `frequencyMode`.
If neither specifies a mode, the CLI reports that it skipped frequency ranking on
stderr. For `eval-words --frequency`, a missing mode stops the run. If the ZIP is already installed, the CLI uses its SQLite index.

Prebuilt release binaries include Sudachi support. When building from source, pass
`--features sudachi` (`cargo build --release -p tachibana-cli --features sudachi`).
`tachibana analyze <system.dic> <text>` prints Mode C tokens with spans, surface forms,
lemmas, normalized forms, readings, UniDic levels, OOV and inflection flags. Add
`--units` for nested A/B units. This command only needs the Sudachi dictionary.

## Help

Use `-h` for a summary or `--help` for defaults, flag dependencies, and examples.

```sh
tachibana --help
tachibana search-at --help
tachibana help eval
tachibana --version
```

The CLI validates flag dependencies before opening inputs. Use `--` to pass a query
that starts with a dash, as in `tachibana lookup data/dictionaries -- --help`.

## Text and JSON

Text is the default. Put `--format text|json` and `--quiet` (`-q`) before or after an
application command. Put global flags before the `help` subcommand.

```sh
tachibana --format json --quiet lookup data/dictionaries 猫
```

- Success writes one JSON document to stdout with `schema_version`, `command`, and `result`.
  For multiple queries, `result` is an array in input order. For `help` and `version`,
  it is a string. Articles include source glossary data, an exact string `score`, and
  UTF-8 and UTF-16 spans where applicable.
- Failure exits with code 1 and leaves stdout empty. Stderr contains `schema_version`,
  `command`, and `error: { code, message, request_id }`. An invalid offset argument
  gives `InvalidArguments`. An offset inside a surrogate pair gives `InvalidPosition`.
- `--quiet` hides timing and preserves errors. A closed output pipe exits successfully.
  `eval --output` and `eval-words --output` write reports without the CLI envelope.
  Keep `eval-words --parity-output` local because it can include dictionary articles.

Text output projects each glossary item separately. It uses marked translations
when it recognizes the markup and falls back to a general text extract.
