# Vendored Sudachi

[`tachibana-sudachi`](../../crates/tachibana-sudachi/) builds against the local
copy of WorksApplications/sudachi.rs at `1c21940` (version `0.7.1-a1`).
The patches support Android and `wasm32-unknown-unknown` without a sibling checkout.

| Path | Contents |
|---|---|
| `sudachi/src/` | Patched upstream sources. Comments mark Tachibana changes with `tachibana:`. |
| `sudachi/Cargo.toml` | Standalone manifest with explicit workspace values and runtime dependencies. |
| `resources/` | Configuration, character definitions, unknown-word data, and rewrite rules compiled into the crate. |
| [`LICENSE`](LICENSE) | Upstream Apache-2.0 license. |
| `patches/` | Android, 32-bit, and WASM patch files. |

| Patch | Change |
|---|---|
| `0001-android-and-32-bit-targets.patch` | Use the built-in plugin path on Android and a seed that fits 32-bit pointers. Based on [upstream PR 358](https://github.com/WorksApplications/sudachi.rs/pull/358). |
| `0002-wasm32.patch` | Generate dictionary signatures without libc time functions and skip shared-library plugins on WASM. See [upstream issue 312](https://github.com/WorksApplications/sudachi.rs/issues/312). |

## Update the copy

1. From the Tachibana repository root, replace the vendored `sudachi/src` and
   `resources` with files from the new upstream commit.
2. Apply the patches with `git apply --directory=third_party/sudachi-rs third_party/sudachi-rs/patches/*.patch`.
   Rebase any patch that no longer applies. Drop patch 0001 if upstream includes its changes.
3. Compare dependencies with the upstream manifest. Update the commit reference
   here, in `sudachi/Cargo.toml`, and in [third-party notices](../../THIRD_PARTY_NOTICES.md).
4. Run `cargo test -p tachibana-sudachi` and
   `scripts/cargo-wasm.sh clippy -p tachibana-sudachi -- -D warnings`.
