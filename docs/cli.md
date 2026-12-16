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

Both commands below look up 食 in the same sentence. The dumpling emoji takes
four UTF-8 bytes or two UTF-16 code units.

```sh
tachibana reader data/dictionaries 4 '🍡食べました。'
tachibana reader data/dictionaries --utf16 2 '🍡食べました。'
```

| Coordinates | Position of 食 | Highlight for 食べました |
|---|---:|---|
| UTF-8 bytes (default) | 4 | `4..19` |
| UTF-16 code units (`--utf16`) | 2 | `2..7` |

Use the same units for `--ruby START..END=READING`. The end is exclusive.

- Pass `--context <system.dic>` to rank words with Sudachi and get `decision.token`.
  Choose `--context-mode automatic` for dictionary fallback, `required` to fail
  when analysis is unavailable, or `disabled` to skip analysis.
- Use `--max-words <N>` to limit the words shown after grouping and recovery.
- Add `--explain` to run a second native lookup for diagnostics.

With `--format json`, read the result of `HostSession::lookup_words` from
`result.response` (`LookupWordsResponse`, host contract v2). The original text is
in `result.text`. Check `result.budgets` for `word_cap`, `word_cap_reached` and
`retrieval_limits_reached`. With `--explain`, see `result.diagnostics` for selected
fields from the explanation.

### Compare reader results

In `eval-words`, `--limit` and `--word-hits` limit the hits available **before**
grouping. Several hits can contribute to one displayed word.

`eval-words` writes `reader-words-v1` reports. You can pass these or older
`reader-cards-v1` through `reader-cards-v3` reports to `--compare-with`.
The [migration guide](migration-v2.md#evaluation-scripts) lists the old field names
that still work in reports and datasets.

### Frequency data and Sudachi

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
