# Changelog

## 1.0.0 (2026-12-04)

First Tachibana release. The project previously used the internal name `jp-dictionary`.
Reimport dictionary ZIPs to use installations created under the old name.

- **Import and storage.** Import Yomitan v3 ZIPs into immutable SQLite snapshots.
  Check an installation with `verify_integrity` or `tachibana verify`. The importer
  keeps exact scores, source glossaries, and resources. Enable `import` for pure-Rust
  compression or use the default native `zstd-c`. See [storage](docs/storage.md).
- **Lookup.** Search a whole query or a position in Japanese text. Lookup supports
  UTF-8 and UTF-16 offsets, normalization, deinflection, FormOf links, and frequency
  ranking. The [API reference](docs/api.md) lists limits and defaults.
- **Reader integration.** Host contract v1 adds owned DTOs, cancellation by request ID,
  and ruby-aware reader cards. Use `uniffi` for Kotlin and Swift or `typescript`
  for type declarations. The optional [Sudachi adapter](crates/tachibana-sudachi/)
  supplies context ranking.
- **Tools.** The [CLI](docs/cli.md) imports dictionaries, runs lookups, and scores
  evaluation datasets. The [browser example](examples/browser-worker/README.md)
  uses a dedicated worker and OPFS.
