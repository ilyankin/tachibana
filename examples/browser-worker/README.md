# Пример: движок в браузерном воркере

Крейт показывает, как веб-страница или расширение браузера держит словари Yomitan в OPFS и ищет слово по тапу.
Rust-часть лежит в [`src/lib.rs`](src/lib.rs), воркер на JavaScript — в [`worker.js`](worker.js).

## Сборка

Нужны те же инструменты, что для wasm-сборки самого движка (раздел «Браузер и расширения» в [README](../../README.md)),
и `wasm-bindgen-cli` той же версии, что `wasm-bindgen` в `Cargo.lock`.

1. Соберите крейт из корня репозитория:

   ```sh
   scripts/cargo-wasm.sh build -p browser-worker --release
   ```

2. Сгенерируйте JavaScript-обвязку рядом с воркером:

   ```sh
   wasm-bindgen --target web --out-dir examples/browser-worker/pkg \
     target/wasm32-unknown-unknown/release/browser_worker.wasm
   ```

   В `pkg/` появятся `browser_worker.js`, `browser_worker_bg.wasm` и объявления TypeScript.

3. Запустите воркер со страницы как модуль:

   ```js
   const worker = new Worker(new URL("./worker.js", import.meta.url), { type: "module" });
   worker.postMessage({ id: 1, type: "install", file: zipFile });
   worker.postMessage({ id: 2, type: "lookup", text: "日本へ行く", position: 0 });
   worker.onmessage = ({ data }) => console.log(data.id, data.result ?? data.error);
   ```

   Страницу отдавайте по HTTPS или с `localhost`: OPFS работает только в защищённом контексте.
