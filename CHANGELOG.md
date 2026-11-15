# Changelog

All notable changes to `jp-dictionary` are documented in this file.

## [1.0.0] - 2026-11-15

First stable `1.0.0` release of `jp-dictionary`.

### Highlights

- **Yomitan import & immutable SQLite storage**: atomic snapshot-based dictionary installations with source preservation (`Entry`, `TermEntry`, `Metadata`, `FormOf`, resource blobs), per-snapshot zstd dictionary compression (C zstd and pure-Rust fallback for WebAssembly), shared read locks across non-writable installations, strict metadata/row validation, and `verify` integrity checks.
- **Japanese lookup & morphology**: exact and text-position lookup, UTF-8 / UTF-16 dual coordinate mapping, orthographic normalization (`NormalizationRule`), inflection/deinflection chains (`Inflection`, `InflectionClass`, `-kucha`, `-zuru`, long-vowel and variation-selector handling), frequency priors (`FrequencyMode`, `FrequencySource`), and bounded `form_of` resolution.
- **Contextual ranking & Sudachi integration**: optional Sudachi morphological analysis (`sudachi` feature) with zero-width nested unit restoration, UniDic POS guards (`ContextFallback`), expression/nested-unit promotions (`ContextPromotion`), and reader profiles (`Automatic`, `Extended`, `Contextual`, `Recall`).
- **Stable host contract v1 (`CONTRACT_SCHEMA_VERSION = 1`)**: `HostRuntime` / `HostSession` with cooperative request cancellation (`request_id` / `CancellationToken`), golden contract fixtures (`contract-v1.json`, `contract-codes-v1.json`, `option-presets.json`), and optional TypeScript (`typescript`) and UniFFI (`uniffi`) schema bindings.
- **CLI & corpus evaluation (`cli`, `eval`)**: `jpdict` commands (`import`, `verify`, `list`, `lookup`, `search`, `search-at`, `reader`, `resolve`, `analyze`, `eval`) with UTF-8/UTF-16 display, terminal control escaping, and reproducible corpus evaluation.
- **Release fixes**: synchronized `ContextPromotion::NestedUnitsAtTap` into `tests/fixtures/contract-codes-v1.json`, fixed private intra-doc links in rustdoc so `RUSTDOCFLAGS="-D warnings" cargo doc` passes cleanly across all feature sets, and scoped CI formatting check to `cargo fmt -- --check`.
