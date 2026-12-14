# Changelog

## 2.0.0

Breaking Rust, host-contract, CLI, and browser-client release. SQLite storage `SCHEMA_VERSION` is
unchanged; existing 1.x dictionary directories open without reimport. See
[the 2.0 migration guide](docs/migration-v2.md) and
[decision 0011](docs/decisions/0011-host-contract-v2.md).

- **Native lookup API.** Added `LookupSession::at`, `at_utf8`, `at_utf16`, `search`, `prepare`,
  and `analyze` with lazy `PositionQuery`, `TextQuery`, `Resolution`, `Word`, `OwnedResolution`,
  `OwnedWord`, `LoadedResolution`, `LoadedWord`, `DictionarySection`, `LookupOutcome`,
  `ContextMode`, `ContextStatus`, `LimitReason`, and `diagnostics::Explanation`. Selection
  consolidates words by `(term, reading)` and entries by `EntryRef` before reading article bodies,
  eliminating duplicate rows across and within loaded words while preserving all evidence spans.
  `LimitReason::LemmaHits` now reports recovery truncation explicitly.
- **API naming cleanup.** Renamed `Importer` → `Catalog`, `contract::HostInstaller` →
  `contract::HostCatalog`, `Metadata` → `DictionaryMetadata`, `search::*::truncated()` →
  `is_truncated()`, and `HostSession::articles` → `load_articles`.
- **Narrowed crate-root exports.** Moved low-level exact, prefix, morphological, normalization,
  context-ranking, and `FormOf` types into `tachibana::search`. Gated experimental policy knobs
  (`ContextPolicies::normalized_spelling`, `ContextPolicies::split_pairs`,
  `NormalizationOptions::hiragana_to_katakana_min_chars`) behind `feature = "eval"`.
- **Host contract v2.** Incremented `CONTRACT_SCHEMA_VERSION` to `2`. Removed v1
  `lookup_reader`, `lookup_reader_cards`, `reader_options`, `ReaderLookupProfile`,
  `ReaderLookupOptions`, `ReaderLookupRequest`, `ReaderLookupResponse`, and `ReaderCardsResponse`.
  Added `HostSession::resolve`, `load_selected`, `release_resolution`, and `lookup_words` with
  session-scoped `ResolutionId` handles, flattened `SelectedWord` / `WordDetails` DTOs, explicit
  `CancellationToken` parameters, closed input schemas, open response codes, and explicit
  session/response budgets (32 resolutions, 4 MiB retained, 1,024 IDs per batch, 16 MiB
  uncompressed JSON response).
- **CLI and evaluation.** Migrated `tachibana reader` to `--context-mode`, `--max-words`, and
  `--explain`. Renamed `tachibana eval-cards` to `eval-words` (module `eval::cards` →
  `eval::words`). It emits `reader-words-v1` over the single v2 host lookup, with `shown_*`
  metrics (formerly `card_*`), `shown` and `positions` per case (formerly `cards` and `taps`), and
  `reader_labels` / `position_span` in datasets (formerly `card_labels` / `tap_span`). Earlier
  dataset fields and `reader-cards-v1` to `-v3` reports still load through `--compare-with`. The
  `reader_taps` example flag `--cards` is now `--words`.
- **Browser package (`@ilyankin/tachibana` 0.3.0 / `tachibana-wasm` 0.3.0).** Replaced
  `lookupReader` and `lookupReaderCards` with `resolve`, `loadSelected`, `releaseResolution`, and
  `lookupWords` (with camelCase ergonomic `*Input` options). Multi-tab coordination negotiates RPC
  and host contract v2 on the shared OPFS lock, binds handles to worker generations, and refuses
  cross-generation handle replay.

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
