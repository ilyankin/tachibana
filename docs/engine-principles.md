# Engine rules

See [architecture decisions](decisions/README.md) for design history and [AGENTS.md](../AGENTS.md)
for development commands.

## Lookup and ranking

- Keep source conventions where they are interpreted. Read conjugation tags in the
  [deinflector](../src/language/deinflect.rs), UniDic parts of speech in
  [context POS](../src/context/pos.rs), and Jitendex markup in the [content module](../src/content.rs).
  Keep generic Yomitan lookup independent of dictionary names.
- Return lightweight references from lookup. Load the article body only when the caller
  selects a hit. See [`LookupSession`](../src/engine.rs) and the [host contract](decisions/0006-host-contract.md).
- Keep the hit set, spans, and transformations intact during context reranking. Use
  [`word_hits`](../src/japanese_lookup.rs) to add hits for selected words while preserving the
  first `limit` hits and their order. See the [ranking decision](decisions/0010-context-reranking.md)
  and [tap cases](../tests/cases/tap.md).
- Attach analyzers through [`ContextAnalyzer`](../src/context.rs). Keep dictionary lookup
  available without an analyzer. Let dictionary data take precedence when adding analyzer
  tags to [reader cards](../src/contract/analysis.rs). Keep Sudachi in its [adapter crate](../crates/tachibana-sudachi/).

## Evaluation and experiments

- Add each experimental policy disabled. Enable it in a profile in a separate change
  after testing on held-out documents. Keep tuning data for regression tests.
- Check the target metric, candidate recall, false positives, latency, and memory.
  Record the commit, input hashes, Cargo features, and settings. See the [evaluation guide](evaluation/README.md).
- When rejecting an experiment, remove its implementation, evaluator variants, regression tests,
  and option docs. Keep its results and test conditions in the [evaluation archive](evaluation/README.md#archive).
- Compare the full lookup output on the same inputs for changes that target only latency or memory.

## Host contract

- Use typed UTF-8 and UTF-16 offsets. Validate scalar boundaries and surrogate pairs.
  Return both ranges in [`DualSpan`](../src/contract/coordinates.rs).
- Keep the contract version for additive changes. Match Serde and UniFFI defaults on new
  input fields. Use `Option<…>` with `None` for a new enum field. Allow for unknown response
  enum values in clients. Bump the version and update fixtures for incompatible changes.
- Keep extensible Rust options and configs `#[non_exhaustive]`. Run the
  [compatibility tests](../tests/contract_compatibility.rs) against the
  [JSON](../tests/fixtures/contract-v1.json) and [code](../tests/fixtures/contract-codes-v1.json) fixtures.
- Keep lookup, article grouping, and tag resolution in the SDK. The client formats
  [reader cards](../src/contract/reader.rs) and localizes the UI.

## Storage and platforms

- Write the new snapshot before publishing it in one catalog transaction. Keep open
  sessions on their original snapshots. Bump `SCHEMA_VERSION` when the schema changes.
  Reimport incompatible installations. See [storage](storage.md) and [installation tests](../tests/installation.rs).
- Share the lookup engine across native, WebAssembly, and CLI. Keep SQLite and I/O choices
  at the platform boundary. Decode article bodies with pure-Rust [`structured-zstd`](../src/storage/codec.rs).
