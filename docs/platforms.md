# Браузер и расширения

Движок собирается для `wasm32-unknown-unknown` без feature `zstd-c`:

```toml
[target.'cfg(target_family = "wasm")'.dependencies]
tachibana = { version = "1.0", default-features = false, features = ["import"] }
sqlite-wasm-rs = { version = "0.6", features = ["wasm-bindgen"] }
sqlite-wasm-vfs = { version = "0.3", features = ["sahpool"] }
```

- SQLite для браузера даёт `sqlite-wasm-rs`, его подключает rusqlite. Feature `wasm-bindgen` передаёт SQLite часы,
  паузу и случайные числа браузера; без неё приложение должно реализовать их само.
- `sqlite-wasm-rs` компилирует SQLite из C: нужны `clang` с целью wasm32 и `llvm-ar`
  (`rustup component add llvm-tools`). `ar` из macOS собирает пустой архив, и линковка падает на `sqlite3_*`.
  [`scripts/cargo-wasm.sh`](../scripts/cargo-wasm.sh) подставляет оба инструмента.
- Установка хранится в OPFS через VFS `opfs-sahpool` из `sqlite-wasm-vfs`. Этот VFS работает только в dedicated
  worker и только в защищённом контексте (HTTPS или `localhost`), поэтому весь движок живёт в одном воркере, а страница
  общается с ним через `postMessage`. Рабочий пример: [`examples/browser-worker`](../examples/browser-worker/README.md).
- В Chrome (Manifest V3) запускайте dedicated worker из [offscreen-документа](https://developer.chrome.com/docs/extensions/reference/api/offscreen).
  Для WebAssembly добавьте `'wasm-unsafe-eval'` в [политику CSP страниц расширения](https://developer.chrome.com/docs/extensions/reference/manifest/content-security-policy).
  В Firefox воркер создаёт фоновая страница расширения.
- Sudachi в браузере открывается из байтов: `SudachiAnalyzer::from_bytes` принимает `system.dic`, прочитанный из OPFS.
- Цель `wasm32-wasip1` не проверялась. Для неё крейт берёт обычный bundled SQLite из C, и сборке нужен wasi-sdk.
