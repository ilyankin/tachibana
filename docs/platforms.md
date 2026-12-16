# Browser and extension builds

## JavaScript and TypeScript (`@ilyankin/tachibana`)

For websites and web apps, install the prebuilt WebAssembly package [`@ilyankin/tachibana`](../packages/tachibana/README.md) without a Rust toolchain:

```sh
npm install @ilyankin/tachibana
```

A dedicated worker runs SQLite and grows the OPFS file pool as needed.
You can serve the package without COOP or COEP headers. See the browser guide for
[sharing a database across tabs](../packages/tachibana/README.md#multi-tab-coordination)
and [loading Sudachi in chunks](../packages/tachibana/README.md#optional-sudachi-analyzer).
The package includes TypeScript declarations.

## Rust WebAssembly hosts

For `wasm32-unknown-unknown` Rust crates, use Tachibana with default features disabled. Add
`import` if the application installs dictionary ZIPs.

```toml
[target.'cfg(all(target_family = "wasm", target_os = "unknown"))'.dependencies]
tachibana = { version = "2.0", default-features = false, features = ["import"] }
sqlite-wasm-rs = { version = "0.6", features = ["wasm-bindgen"] }
sqlite-wasm-vfs = { version = "0.3", features = ["sahpool"] }
```

Browser SQLite comes from `sqlite-wasm-rs` through rusqlite. Its `wasm-bindgen`
feature supplies clocks, sleep, and randomness. Without it, the host supplies them.

Install the target with `rustup target add wasm32-unknown-unknown`.
Build with a `clang` that targets wasm32 and `llvm-ar` from `rustup component add llvm-tools`.
The macOS system `ar` can leave an empty archive and cause unresolved `sqlite3_*`
symbols. [`scripts/cargo-wasm.sh`](../scripts/cargo-wasm.sh) selects both tools.

## Store dictionaries in OPFS

Use the `opfs-sahpool` VFS from `sqlite-wasm-vfs` in a dedicated worker on HTTPS
or localhost. Keep the engine in that worker and use `postMessage` from the page.
See the [worker example](../examples/browser-worker/README.md).

| Host | Where to start the worker |
|---|---|
| Web page | The page or its JavaScript module |
| Chrome Manifest V3 | An [offscreen document](https://developer.chrome.com/docs/extensions/reference/api/offscreen). Add `'wasm-unsafe-eval'` to the [extension page CSP](https://developer.chrome.com/docs/extensions/reference/manifest/content-security-policy). |
| Firefox extension | The background page |

To use Sudachi in the worker, read `system.dic` from OPFS and pass its bytes to
`SudachiAnalyzer::from_bytes`.

`wasm32-wasip1` uses bundled C SQLite and needs wasi-sdk. This target is untested.
