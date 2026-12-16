# Browser worker example

> For JavaScript and TypeScript websites without a Rust toolchain, use the prebuilt
> [`@ilyankin/tachibana`](../../packages/tachibana/README.md) npm package instead.

The worker installs Yomitan ZIPs into OPFS and looks up Japanese text at UTF-16 offsets.
Run one worker per OPFS directory. This example uses `tachibana`, the npm default,
and does not coordinate with other tabs. Use a separate origin when testing both clients.
[`src/lib.rs`](src/lib.rs) exposes the Rust API. [`worker.js`](worker.js) handles messages.

## Build and run

Install the [WASM build tools](../../docs/platforms.md) and the `wasm-bindgen-cli`
version that matches `wasm-bindgen` in `Cargo.lock`. Run the commands from the
repository root.

1. Build the crate.

   ```sh
   scripts/cargo-wasm.sh build -p browser-worker --release
   ```

2. Generate the bindings beside the worker. The `pkg/` directory will contain
   the JavaScript module, WebAssembly binary, and TypeScript declarations.

   ```sh
   wasm-bindgen --target web --out-dir examples/browser-worker/pkg \
     target/wasm32-unknown-unknown/release/browser_worker.wasm
   ```

3. Start the worker from a page served over HTTPS or localhost. Pass a Yomitan ZIP
   as `zipFile`. The worker queues the lookup behind the import.

   ```js
   const worker = new Worker(new URL("./worker.js", import.meta.url), { type: "module" });
   worker.postMessage({ id: 1, type: "install", file: zipFile });
   worker.postMessage({ id: 2, type: "lookup", text: "日本へ行く", position: 0 });
   worker.onmessage = ({ data }) => console.log(data.id, data.result ?? data.error);
   ```
