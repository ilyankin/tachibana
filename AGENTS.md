# Working on tachibana

- The root Rust crate contains the library. Keep import in `src/import/`, SQLite storage in `src/storage/`,
  morphology in `src/language/`, and context ranking in `src/context/`. CLI, Sudachi, and WASM bindings are
  separate crates; the `@ilyankin/tachibana` npm package lives in `packages/tachibana/`.
- Preserve `#![forbid(unsafe_code)]`. Propagate external input failures via `Error` and `?`. Keep UTF-8 and
  UTF-16 offsets typed. Use rust-analyzer for type and reference searches when available.
- Keep articles lazy and context ranking a permutation of the existing hit pool. Keep Sudachi optional.
  For search, evaluation, storage, or host-contract changes, read the [engine rules](docs/engine-principles.md) and the
  relevant [decision](docs/decisions/README.md).
- For DTO changes, maintain matching serde and UniFFI defaults and update the contract fixtures as needed.
  Run `cargo test --locked --features eval,uniffi --test it contract_compatibility::`.
- Use the toolchain from `rust-toolchain.toml`. Unset `RUSTUP_TOOLCHAIN` if the shell environment overrides it.
  Follow `rustfmt.toml` and wrap comments at 120 columns.
- Start with `cargo check --workspace --all-targets --locked` and a focused test.
  Example: `cargo test --locked --features eval --test it context_ranking::`.
  Filter lookup tables with `cargo test --locked --features eval --test cases -- 食べなかった`.
  Register new integration modules in the owning crate's `tests/it.rs`.
  Add lookup regressions to `tests/cases/*.md`. `CASES_UPDATE=1` fills only unanswered cells. Review the output.
- For workspace-wide changes run `cargo fmt --all -- --check`,
  `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings` and
  `cargo test --workspace --all-features --locked`. See the [test guide](tests/README.md) for WASM and optional
  datasets. Verify manifest or package changes with `cargo package -p tachibana --locked`.
- Write active project docs in English. Lead with the command, result, or rule the reader needs.
  Use headings for tasks and tables for comparisons. Cut generic claims, rhetorical contrasts, and repeated summaries.
- Follow Conventional Commits. In a PR, explain behavior changes, required data or features, and checks run.
- Name release branches `release/<version>` and limit them to versions, the changelog, and docs. CI skips the Rust and
  KMP checks in their PRs. Push release tags only after the `main` run for the merge commit passes.
