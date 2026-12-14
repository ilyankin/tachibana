# 0006. Share a versioned host contract

Superseded by [0011. Separate native reader queries from host contract v2](0011-host-contract-v2.md). Consolidates decisions 0006, 0035, and 0053.

## Context

Rust, Kotlin, Swift, browser, and CLI callers share the lookup engine and differ in
object ownership and text offsets. The options were per-adapter models or shared DTOs
over the Rust API.

## Decision

Use owned DTOs, typed input positions, and `DualSpan` for UTF-8 and UTF-16 output.
Share lookup option types with the Rust API. Register host requests by `request_id`
for cancellation across request stages. Return structured cards for the client to render.

## Consequences

Cross-language calls copy data. A caller can keep lookups small by loading only selected
articles. Additive input fields need matching Serde and UniFFI defaults. Incompatible
changes require a new contract version.

See the [v1 fixture](../../tests/fixtures/contract-v1.json),
[compatibility tests](../../tests/contract_compatibility.rs), and [host API](../api.md#host-contract).
