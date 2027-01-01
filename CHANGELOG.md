# Changelog

## 2.1.1

Tachibana 2.1.1 fixes wrong words in lookups with Sudachi and makes the browser client recover from crashes.
Existing code and installations keep working. The matching packages are `io.github.ilyankin:tachibana-kmp` 2.1.1
and `@ilyankin/tachibana` 0.4.1. KMP 2.1.0 was not published, so KMP 2.1.1 also brings the changes of 2.1.0.

- **Android libraries for Java 17.** The Kotlin classes no longer require the JDK that published them (Java 21 in 2.0.0).
- The CLI release binaries no longer contain directory names of the machine that built them.
- **Faster word lookups.** `lookup_words` and `load_selected` no longer format each response only to check its size.
- **Less memory for imports in the browser.** The worker reads a `Blob` or `File` archive in parts.
- **Browser client recovers from crashes.** After an out-of-memory crash, the next call starts another worker instead of
  waiting forever. Calls to a tab that the system suspended reject with `LeaderDisconnected` after about 15 seconds.
- A Sudachi dictionary that OPFS stored or read only in part is rejected.
- **Symbols for native crashes on Android.** `libtachibana_ffi.so` now has a build ID and keeps its symbol table in the
  AAR. An app build with the NDK strips the APK copy and adds the names to `native-debug-symbols.zip`.
- **Fewer false words in lookups with Sudachi.** `ふたり` in `ふたりどこ` no longer becomes `フタリド`, `シーカー` no longer
  becomes `敷く` or `歯科`, and `データ` no longer becomes `出る` or `カード` `角`. A tap on `か` finds the verb that Sudachi cuts after
  it: `構う` in `おまえみたいのかまってる`, `貸す` in `彼にかして`, `買う` in `本かってきた`.

## 2.1.0

Tachibana 2.1 makes lookups and dictionary imports faster. Existing code and installations keep working.
The matching packages are `io.github.ilyankin:tachibana-kmp` 2.1.0 and `@ilyankin/tachibana` 0.4.0.

- **Faster lookups and article loading.** Existing installations need no reimport, but only newly imported
  dictionaries use the faster article format. Tachibana 2.0.0 and
  `@ilyankin/tachibana` 0.3.0 cannot open dictionaries imported by this version.
- **Faster imports.** Importing a large term dictionary takes about a third of the time in native builds and in the
  browser. Term banks are prepared on up to three extra threads, or two extra Web Workers for the duration of the import.
  The progress callback still runs on the calling thread, and the browser package still needs no COOP or COEP headers.
- `Glossary::raw_json` is deprecated. Use `raw_json_str` for the JSON text or `try_raw_json` for a `RawValue`.

## 2.0.0

Tachibana 2.0 brings Japanese reader lookup into the Rust engine. Rust, Kotlin, Swift,
and browser clients can use the same word selection, highlighting, and article grouping.

**Breaking changes affect the Rust API, host contract, CLI, and browser client.**
Keep your existing 1.x dictionary directory. The SQLite schema is unchanged, so you
can open it directly without reimporting your dictionaries.

### What's new

- **Choose when to load definitions.** Resolve a tap to get the selected words and
  highlight first, then load only the entries the reader opens. For a popup that
  shows definitions immediately, use a single eager lookup.
- **Reuse a passage across taps.** Call `session.prepare(text)?` once to reuse
  coordinate mapping and analysis. Sudachi remains optional. Automatic mode falls
  back to dictionary lookup if analysis fails and reports the failure in the result.
- **See why a word appeared.** The reader groups hits by term and reading, removes
  duplicate dictionary entries, and retains alternative spans and transformations.
  Use `.explain()?` in Rust or `--explain` in the CLI to inspect ranking and filtering.
- **Measure what readers see.** `eval-words` scores loaded words separately for taps
  at the start of a word and taps inside it. It also checks whether the displayed
  rank matches the selection made before loading definitions.

### Migrating from 1.x

Follow the steps for the interfaces you use. The
[migration guide](https://github.com/ilyankin/tachibana/blob/main/docs/migration-v2.md)
includes Kotlin and Swift examples, request limits, and recovery steps.

#### Rust

Use Rust 1.100 or newer and update your dependency with `cargo add tachibana@2.0.0`.
Open your existing store with `Engine::open`. For a UTF-16 tap, call
`session.at_utf16(text, offset).load()?` to get definitions or
`session.at_utf16(text, offset).resolve()?` to defer loading. Use `at_utf8` for byte offsets.

| 1.x | 2.0 |
| --- | --- |
| `Importer` / `contract::HostInstaller` | `Catalog` / `contract::HostCatalog` |
| `Metadata` / `contract::Metadata` | `DictionaryMetadata` / `contract::DictionaryMetadata` |
| Low-level lookup, normalization, ranking, and FormOf traversal types at the crate root | Import them from `tachibana::search` |
| `truncated()` / `HostSession::articles` | `is_truncated()` / `HostSession::load_articles` |

The experimental `normalized_spelling`, `split_pairs`, and
`hiragana_to_katakana_min_chars` settings now require the `eval` feature.

#### Host bindings and browser clients

1. Upgrade the native library and regenerate bindings together. Send `schema_version: 2`
   for `resolve`, `lookup_words` and `load_selected`. For the browser, use `@ilyankin/tachibana` 0.3.0 with its matching
   worker and WASM bundle. Reload older tabs after deploying the update.
2. Replace `lookup_reader_cards` with `lookup_words` for eager loading. For lazy loading,
   replace `lookup_reader` with `resolve`, pass the selected word IDs to `load_selected`,
   and call `release_resolution` even if no words matched. Browser equivalents are
   `lookupWords`, `resolve`, `loadSelected`, and `releaseResolution`.
3. Keep resolution handles within the session that created them. Resolve again after
   a worker restart. Cancel the three versioned calls with a
   `CancellationToken`. Their `request_id` only correlates requests and responses.
   Pass just the handle to `release_resolution`.

#### CLI and evaluation scripts

- Replace `reader --profile` with `--context-mode automatic`, `disabled`, or `required`.
  Replace `--limit` and `--word-hits` with `--max-words` to cap displayed words after grouping.
- Rename `eval-cards` to `eval-words` and `eval::cards` to `eval::words`. Update report
  parsers for `reader-words-v1`, including `shown_*`, `shown`, and `positions` in place of
  `card_*`, `cards`, and `taps`. Write new datasets with `reader_labels` and `position_span`
  instead of `card_labels` and `tap_span`. Existing datasets still load, and `--compare-with` accepts
  `reader-cards-v1` through `reader-cards-v3` baselines.

To check the upgrade, run `tachibana verify data/dictionaries` and
`tachibana reader data/dictionaries 0 食べました`. Substitute your store path and
a word your dictionaries contain.

### Known highlighting limitation

In phrases such as 喉風邪引いて行った, the reader may highlight 引いて行った
when the intended action is 引いて. The entry for 引く still ranks first in the
[documented cases](https://github.com/ilyankin/tachibana/blob/v2.0.0/docs/evaluation/reader-lexical-cleanup.md).

## 1.1.0

- **Reader taps on particles.** The `Contextual` reader profile drops the homophones of a
  tapped particle or auxiliary that no installed dictionary lists, such as `蛾` for `が`
  and `二` for `に` in NYARS. Such a tap can return no cards; `token` and `highlight`
  still name the word, and hosts should show the token. Turn the policy off with
  `ReaderLookupOptions::drop_particle_homophones = Some(false)` or the CLI flag
  `reader --drop-particle-homophones false`. Dictionaries that list the particle, such as
  Kolobok, keep their cards. See the [evaluation](https://github.com/ilyankin/tachibana/blob/v1.1.0/docs/evaluation/horizon-3/particle-homophones/README.md).
- **Context ranking.** A tap on a particle keeps the particle ahead of a longer literal
  word that ends inside the next token or takes in a content word (`があ` in `基準があるが`,
  `はし` in `私はしない`). Expressions built on the adverbial copula `に` lead taps on
  their stem (`明らかにした` → `明らかにする`, `馬鹿にされた` → `馬鹿にする`), and `ようになる`
  no longer promotes the idiom `なるようになる`.
- **Host contract.** `ContextPolicies` and `ReaderLookupOptions` gain the optional
  `drop_particle_homophones` field. Serialized options without it take the default, and
  the UniFFI default matches serde.
- **Documentation.** Documented the `@ilyankin/tachibana` npm package, test commands,
  and the security scope.

## 1.0.2

- **Documentation and docs.rs.** Documented the full public Rust and host-contract API,
  enabled `#![warn(missing_docs)]` and `broken_intra_doc_links = "deny"`, configured
  `[package.metadata.docs.rs]` with `import`, `zstd-c`, `typescript`, and `uniffi`
  features (`doc_cfg`), and fixed crates.io README license links.
- **Packaging and build.** Trimmed raw kanji-variant generator inputs from the published
  crate while retaining their license texts, and fixed `build.rs` ref watching when Git
  packs refs (`git gc` / `git pack-refs`).
- **Linux CLI releases.** Built prebuilt Linux `x86_64` and `aarch64` CLI binaries with
  `cargo-zigbuild` targeting `glibc 2.28` (Ubuntu 20.04+, Debian 10+, RHEL 8+, Fedora 29+).

## 1.0.1

- **CLI binaries.** Prebuilt `tachibana` CLI archives with Sudachi support (`--features sudachi`)
  are published to GitHub Releases for macOS, Linux, and Windows, with `SHA256SUMS.txt` and
  bundled third-party notices.
- **Release build profile.** Added `[profile.release]` (`lto = "thin"`, `codegen-units = 1`,
  `strip = "symbols"`) for workspace binaries.
- **Documentation.** Documented unified Git dependency configuration for `tachibana` and
  `tachibana-sudachi` in [API](https://github.com/ilyankin/tachibana/blob/v1.0.1/docs/api.md#attach-sudachi)
  and updated the [CLI reference](https://github.com/ilyankin/tachibana/blob/v1.0.1/docs/cli.md)
  for prebuilt binaries.

## 1.0.0

First Tachibana release. The project previously used the internal name `jp-dictionary`.
Reimport dictionary ZIPs into a fresh installation when upgrading from `jp-dictionary`.

Consumers of the earlier GitHub TypeScript declarations must update `i64` and `u64`
fields from `number` to `bigint`. JSON still encodes these fields as integer literals.

- **Import and storage.** Import Yomitan v3 ZIPs into immutable SQLite snapshots.
  Check an installation with `verify_integrity` or `tachibana verify`. The importer
  keeps exact scores, source glossaries, and resources. Enable `import` for pure-Rust
  compression or use the default native `zstd-c`. See [storage](https://github.com/ilyankin/tachibana/blob/v1.0.0/docs/storage.md).
- **Lookup.** Search a whole query or a position in Japanese text. Lookup supports
  UTF-8 and UTF-16 offsets, normalization, deinflection, FormOf links, and frequency
  ranking. The [API reference](https://github.com/ilyankin/tachibana/blob/v1.0.0/docs/api.md) lists limits and defaults.
- **Reader integration.** Host contract v1 adds owned DTOs, cancellation by request ID,
  and ruby-aware reader cards. Use `uniffi` for Kotlin and Swift or `typescript`
  for type declarations. The optional [Sudachi adapter](https://github.com/ilyankin/tachibana/tree/v1.0.0/crates/tachibana-sudachi)
  supplies context ranking. Reader taps prefer exact `かな`, `よね`, `かよ`, and
  `かね` cards when the analyzer identifies both tokens as final particles. Within
  a clause, a tap on the case particle `で` can rank it ahead of `では`.
  `Automatic` skips analyzer-only options when the session has no analyzer.
- **Tools.** The [CLI](https://github.com/ilyankin/tachibana/blob/v1.0.0/docs/cli.md) imports dictionaries, runs lookups, and scores
  evaluation datasets. The [browser example](https://github.com/ilyankin/tachibana/blob/v1.0.0/examples/browser-worker/README.md)
  uses a dedicated worker and OPFS.
