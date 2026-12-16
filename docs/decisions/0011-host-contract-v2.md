# 0011. Separate native reader queries from host contract v2

Active (2026-12-14). Supersedes [0006. Share a versioned host contract](0006-host-contract.md).

## Context

Under decision 0006, reader logic lived inside `HostSession::lookup_reader_cards`, shared option structs directly with
the Rust API, registered cancellation globally by `request_id`, and required a host that wanted lazy article loading
to reimplement filtering and lemma recovery. Clients could see different words, highlights, and duplicate articles
between `lookup_reader` and `lookup_reader_cards`.

The options were to keep extending `ReaderLookupOptions` on contract v1 or to move selection into native Rust and
expose an explicit v2 host contract over that single decision.

## Decision

1. **Single native decision.** Reader resolution lives in native Rust (`LookupSession::at`, `search`, `prepare`,
   `Resolution`, `LoadedResolution`, `diagnostics::Explanation`). Selection consolidates words by `(term, reading)`
   and entries by `EntryRef` before loading bodies, preserving each hit's original span and evidence.
2. **Separated transport DTOs.** Increment `CONTRACT_SCHEMA_VERSION` to `2`. Replace `lookup_reader`,
   `lookup_reader_cards`, `ReaderLookupProfile`, and `ReaderLookupOptions` with `ResolveRequest`, `ResolveResponse`,
   `LoadSelectedRequest`, `LoadSelectedResponse`, and `LookupWordsResponse`. Reject unknown request fields and
   mismatched `schema_version`; represent extensible response enums (`outcome`, `context_status`, `origins`,
   `limits_reached`) as stable strings so clients preserve unknown codes.
3. **Session-scoped resolution handles.** `HostSession::resolve` stores the selected decision in a bounded per-session
   registry (32 resolutions, 4 MiB serialized total) and returns an opaque `ResolutionId`. `load_selected` validates
   scoped `SelectedWordId` values (up to 1,024 per request, 16 MiB uncompressed JSON response cap) before touching
   SQLite and never accepts client-supplied spans or tags. `release_resolution` is idempotent for the owner; released
   handles return `StaleResolution`, foreign session or worker handles return `ForeignResolution`.
4. **Explicit cancellation tokens.** `resolve`, `lookup_words` and `load_selected` use `request_id` for correlation
   and a `CancellationToken` for cancellation. Reusing an ID across sessions cannot cancel another reader call.
   `release_resolution` takes only the handle.
5. **Narrowed Rust surface.** Keep core reader types at the crate root, move low-level retrieval options and hits into
   `tachibana::search`, keep transport DTOs in `tachibana::contract`, keep traces in `tachibana::diagnostics`, and gate
   experimental evaluation knobs behind `eval`.

## Consequences

- Lazy (`resolve` + `load_selected`) and eager (`lookup_words`) hosts produce identical decisions, highlights, and
  deduplicated sections.
- Clients must release handles returned by `resolve`, including empty selections, and handle `ResolutionCapacity`,
  `StaleResolution`, `ForeignResolution`, and `ResponseTooLarge`.
- Breaking Rust, CLI, WASM, and UniFFI changes require a major crate release (`2.0.0`) and a breaking npm release
  (`@ilyankin/tachibana` `0.3.0`). SQLite `SCHEMA_VERSION` does not change; existing dictionary installations require
  no reimport.
- Verified across synthetic parity suites, Kotlin and Swift UniFFI smoke runs (`tests/bindings/check.sh`), browser
  OPFS and multi-tab E2E tests, and all 15 real-dictionary evaluation runs (7,659 taps against Kolobok and NYARS).

See the [v2 contract fixtures](../../tests/fixtures/contract-v2.json),
[compatibility tests](../../tests/contract_compatibility.rs), [migration guide](../migration-v2.md), and
[host API](../api.md#host-contract).
