# Changelog

All notable changes to `tachibana` are documented in this file.

## [1.0.0] - 2026-12-04

First public release of `tachibana` (developed previously under the internal name `jp-dictionary`).

### Highlights

- **Workspace & crates.io packaging**:
  - `tachibana` (root crate): published offline Japanese dictionary engine depending only on crates.io (`import` and `zstd-c` enabled by default; reader-only build with `--no-default-features`).
  - `crates/tachibana-sudachi`: `SudachiAnalyzer` over the patched Sudachi copy in `third_party/sudachi-rs` (Android, 32-bit targets, and `wasm32-unknown-unknown`), attached via `Engine::with_context_analyzer` or `HostEngine::with_context_analyzer`.
  - `crates/tachibana-cli` (`tachibana` binary): CLI for `import`, `verify`, `list`, `lookup`, `at`, `search`, `search-at`, `reader`, `resolve`, `analyze`, and corpus `eval`.
  - `examples/browser-worker`: dedicated browser worker storing Yomitan installations in OPFS via `sqlite-wasm-rs` and `sqlite-wasm-vfs`.
- **Yomitan import & immutable SQLite storage**:
  - Atomic snapshot-based dictionary installations (`snapshots/<uuid>/dictionary.sqlite3`) with `PRAGMA application_id` (`0x54414341` / `0x54414449`) and `PRAGMA user_version` (`SCHEMA_VERSION = 1`, failing with `Error::SchemaVersion` / `ContractErrorCode::SchemaVersion` on mismatch).
  - Source-preserving model (`YomitanArchive`, `Entry`, `TermEntry` with `Box<RawValue>` exact score text without `serde_json/arbitrary_precision`, `Metadata`, `FormOf`, `Pitch`, `Tag`, `TermMeta`, resource blobs).
  - Per-snapshot zstd dictionary training and compression (`zstd` 0.14 on native, pure-Rust `structured-zstd` decoding everywhere and pure-Rust encoding in WebAssembly), duplicate installation conflict reporting (`AlreadyInstalled` / `InstallConflict`), custom titles, and `verify_integrity` checks.
- **Japanese lookup, normalization & deinflection**:
  - Exact and tap-position lookup (`lookup_exact`, `lookup_at`, `lookup_japanese`, `lookup_japanese_at`) with typed UTF-8 and UTF-16 coordinates (`Utf8Offset`, `Utf16Offset`, `DualSpan`).
  - Bounded deinflection (`MorphologyGroups`: `extended`, `stem`, `connective`, `auxiliary`, `kansai`), keigo circumfixes, colloquial contractions, weighted path tie-breaking (`TransformationRanking::WeightedTieBreak`), orthographic normalization (`NormalizationRule` with fast NFKC range checks), guarded frequency priors (`FrequencyMode`, `FrequencySource`), and bounded `FormOf` resolution.
- **Contextual ranking**:
  - Analyzer-backed reranking (`ContextPolicies`: `filter_katakana_names`, `nested_units`, `reading_ranking`, `particle_pairs`, `kana_expressions` ([report](docs/evaluation/horizon-3/kana-expression-v1/README.md)), `particle_capture` ([report](docs/evaluation/horizon-3/particle-capture/README.md))) with UniDic POS guards (`ContextFallback`) and promotions (`ContextPromotion`).
- **Host contract v1 (`CONTRACT_SCHEMA_VERSION = 1`)**:
  - `HostEngine`, `HostSession`, and `HostInstaller` with `#[non_exhaustive]` request/response DTOs, `new`/`with_*` builders, cooperative cancellation by `request_id`, ruby-guided card ordering, golden fixtures (`contract-v1.json`, `contract-codes-v1.json`, `option-presets.json`), TypeScript declarations (`typescript`), and UniFFI bindings (`uniffi`, `package_name = "uniffi.tachibana"`).
