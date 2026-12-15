# Tachibana 2.0 SemVer baseline

Run the baseline comparison against the working tree:

```sh
python3 scripts/check-api-baseline.py check --rust --wire --uniffi
python3 scripts/check-api-baseline.py check --ts
cargo test --locked --features eval,uniffi --test it contract_compatibility::
```

Run `--ts` after building the npm package (`node packages/tachibana/scripts/build.mjs`).

## Frozen surfaces

| File | Surface | Source |
|---|---|---|
| `rust-api.json` | Rust public exports, inherent methods, trait signatures (required vs default), struct fields, and `#[non_exhaustive]` enums across `reader`, `import`, `zstd-c`, `typescript`, `uniffi`, and `public-all` | `RUSTC_BOOTSTRAP=1 cargo rustdoc -- -Z unstable-options --output-format json` (`eval` is `#[doc(hidden)]` and excluded) |
| `wire-and-reasons.json` | `CONTRACT_SCHEMA_VERSION`, `RPC_PROTOCOL_VERSION`, `diagnostics::Stage`, `diagnostics::Reason::as_str()`, wire code enums, wire DTO defaults, `option-presets-v2`, and `uniffi(default)` attributes | Live Rust types via `contract_compatibility::v2_api_baseline_wire_and_reasons` plus `packages/tachibana/src/protocol.ts` |
| `client-declarations.json` | Generated WASM TypeScript (`tachibana_wasm.d.ts`), `@ilyankin/tachibana` (`dist/*.d.ts`), and UniFFI Kotlin/Swift declarations (`tests/bindings`) | `wasm-bindgen` + `tsify`, `tsc`, and `uniffi-bindgen` |
| `v1-breaks.md` | Deliberate `1.x -> 2.0.0` breaks kept separate from 2.x compatibility checks | Reviewed Task 12 migration surface |

## Compatibility rules

| Change | Result |
|---|---|
| Remove or rename an export, inherent method, field, variant, wire code, reason code, or client declaration | Fails |
| Change a method/function/trait signature, generic list, constant value, wire default, or `CONTRACT_SCHEMA_VERSION` | Fails |
| Add a required method or required associated item to an existing public trait | Fails |
| Add a variant to an exhaustive enum or a field to an exhaustive struct with no private fields | Fails |
| Toggle `#[non_exhaustive]` on a baseline struct or enum | Fails |
| Add a new public export, inherent method, default trait method, `#[non_exhaustive]` enum variant, optional/defaulted wire field, or additive diagnostic reason code | Passes |

## Updating the baseline

Never update `tests/fixtures/api-v2/` automatically in tests or CI. Baseline updates belong in an explicit, reviewed
commit when freezing a new `2.x` minor surface (or a future major version):

```sh
python3 scripts/check-api-baseline.py update --all
git diff tests/fixtures/api-v2/
```

Review every removed or modified line in `git diff tests/fixtures/api-v2/` before merging. Breaking diffs require a
major version bump and an entry in `CHANGELOG.md`.
