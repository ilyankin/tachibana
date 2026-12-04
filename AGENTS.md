# Repository Guidelines

## Project Structure & Module Organization

`tachibana` is a Rust 2024 workspace for Yomitan import, SQLite storage, and Japanese lookup. The root crate is the published library; `src/lib.rs` exposes the API. `crates/tachibana-cli` provides the CLI (`tachibana`), `crates/tachibana-sudachi` the Sudachi analyzer over the patched copy in `third_party/sudachi-rs`, and `examples/browser-worker` the browser example; none of them is published. Keep parsing in `src/import/`, storage in `src/storage/`, morphology in `src/language/`, and context ranking in `src/context/`. Tests and helpers live in `tests/`; examples in `examples/`. `third_party/` holds reference data, licenses, and patches; `scripts/` contains build helpers.

## Build, Test, and Development Commands

Run from this directory with Rust 1.100.0, pinned in `rust-toolchain.toml` and `mise.toml`; use `mise exec --` when the shell overrides `RUSTUP_TOOLCHAIN`. Every dependency comes from crates.io or from this repository; the library needs no sibling checkout.

`.cargo/config.toml` sets `registry.global-min-publish-age = "7 days"`: `cargo update` and new dependencies skip crates.io releases younger than a week unless `Cargo.lock` already has them. `[lints.cargo] unused_dependencies` in `Cargo.toml` warns about a dependency that no target uses.

Validate incrementally: check compilation, run Clippy, then focused tests. Reserve full suites for cross-cutting changes or explicit requests. Reuse `target/` and existing flags; avoid routine `cargo clean` or `RUSTFLAGS` changes.

- `cargo check --workspace --all-targets --locked`: check types without linking.
- `cargo build --workspace`: build the library, the analyzer and the CLI.
- `cargo check --no-default-features --locked`: check the reader-only library.
- `cargo check --no-default-features --features import --locked`: check the pure-Rust import path.
- `cargo check --no-default-features --features import,uniffi --locked`: check the UniFFI derives of the contract.
- `cargo fmt --all -- --check`: check formatting against `rustfmt.toml`.
- `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings`: reject lint warnings.
- `cargo package -p tachibana --locked`: build the crates.io archive and compile the library from it.
- `cargo run --release -p tachibana-cli -- list data/kolobok`: inspect an existing imported installation.

Analyzer integration lives in `crates/tachibana-sudachi` (`cargo test -p tachibana-sudachi`); `cargo run -p tachibana-cli --features sudachi` builds the CLI with it. `third_party/sudachi-rs/README.md` explains how to update the patched copy. For WebAssembly tests, use `scripts/cargo-wasm.sh test --test wasm`; prerequisites are in `tests/README.md`.

## Coding Style & Naming Conventions

Use four-space indentation, `snake_case` for functions/modules, `PascalCase` for types, and `SCREAMING_SNAKE_CASE` for constants. Follow `rustfmt.toml`: code width defaults to 100 columns; wrap comments manually at 120. Preserve `#![forbid(unsafe_code)]` in `src/lib.rs`. Extend `src/error.rs::Error` and propagate failures with `?`; avoid new panic paths for external input. Reuse existing dependencies and borrowed views; retain UTF-8/UTF-16 offset newtypes. Use rust-analyzer MCP with this crate's workspace for semantic navigation.

## Testing Guidelines

Use Rust `#[test]` tests and `libtest-mimic` for Markdown cases. Register new integration modules in `tests/it.rs`; automatic discovery is disabled. Name tests descriptively, such as `reads_the_complete_kolobok_archive`.

Run one module with `cargo test --test it context_ranking::`, or matching table rows with `cargo test --test cases -- 食べなかった`. Add lookup regressions to `tests/cases/*.md`. `CASES_UPDATE=1` fills only `?` cells; review generated answers before accepting them. Follow `tests/README.md` for ignored dictionary/corpus tests. No coverage threshold is configured.

## Commit & Pull Request Guidelines

Follow the history's Conventional Commit pattern: `feat(sudachi): ...`, `fix(context): ...`, `test: ...`, or `build: ...`. PRs should explain behavior changes, link relevant issues, identify required data/features, and report verification results.

Verified 2026-10-31 against `Cargo.toml`, `rustfmt.toml`, `tests/README.md`, source layout, and Git history.
