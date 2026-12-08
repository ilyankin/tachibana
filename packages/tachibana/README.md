# `@ilyankin/tachibana`

[![npm](https://img.shields.io/npm/v/%40ilyankin%2Ftachibana.svg)](https://www.npmjs.com/package/@ilyankin/tachibana)
[![CI](https://github.com/ilyankin/tachibana/actions/workflows/ci.yml/badge.svg)](https://github.com/ilyankin/tachibana/actions/workflows/ci.yml)
[![License](https://img.shields.io/npm/l/%40ilyankin%2Ftachibana.svg)](#license)

Offline Japanese dictionary engine for browsers, powered by WebAssembly, SQLite on OPFS (`opfs-sahpool`), Web Workers, transparent multi-tab coordination, and optional Sudachi morphological ranking.

No `Cross-Origin-Opener-Policy` / `Cross-Origin-Embedder-Policy` headers required.

## Install

```sh
npm install @ilyankin/tachibana
```

## Quick start

```ts
import { Tachibana } from "@ilyankin/tachibana";

const db = await Tachibana.open();

// Install any Yomitan v3 dictionary or frequency ZIP (persisted in OPFS).
await db.install(zipFile, {
  onProgress: (p) => console.log(p.phase, p.processed_bytes, p.total_bytes),
});

// Tap lookup using JavaScript UTF-16 string indices by default.
const result = await db.lookupReaderCards({
  text: "😀パンを食べました",
  position: 5, // index of '食'
});

console.log(result.cards[0]?.word.term); // "食べる"
```
## Vite configuration

Exclude `@ilyankin/tachibana` from Vite's dev pre-bundler so `import.meta.url` keeps pointing at the Worker and `.wasm` assets:

```ts
// vite.config.ts
import { defineConfig } from "vite";

export default defineConfig({
  optimizeDeps: {
    exclude: ["@ilyankin/tachibana"],
  },
});
```

If a custom bundler or strict CSP requires hosting the Worker or `.wasm` at explicit URLs, pass `workerUrl` and `wasmUrl` to `Tachibana.open({ workerUrl, wasmUrl })`.

## Multi-tab coordination

`opfs-sahpool` holds exclusive file handles per OPFS directory. In `"opfs"` mode (the default), `Tachibana.open()` elects one leader tab via the Web Locks API (`navigator.locks`) to own the Dedicated Worker, and follower tabs proxy calls transparently over `BroadcastChannel`:

- Mutations (`install`, `delete`, `rename`, `setEnabled`, `setOrder`, `configure`, Sudachi changes) emit `onChange` events across all open tabs.
- When the leader tab closes or crashes, a standby tab acquires the lock, starts its Worker on the same OPFS directory, and replays in-flight read queries automatically.
- For ephemeral demos, tests, or environments without OPFS (such as non-HTTPS origins), open with `{ storage: "memory" }`.

## Optional Sudachi analyzer

Dictionary lookup works immediately without Sudachi. To enable contextual ranking and `analyzeText`, stream a SudachiDict `system.dic` (or `.dic.gz`) once into OPFS:

```ts
// First visit: download (auto-decompresses .gz), cache in OPFS, and stream into WASM in 2 MiB chunks.
await db.installSudachi("https://cdn.example.com/sudachi/system_small.dic.gz", {
  onProgress: (p) => console.log(p.phase, p.loadedBytes, p.totalBytes),
});

// Subsequent visits: load directly from OPFS with zero network traffic.
if (await db.hasCachedSudachi()) {
  await db.loadCachedSudachi();
}

const analysis = await db.analyzeText({ text: "国家公務員です" });

// Free ~115 MB WASM memory when leaving the reader (keeps OPFS cache intact).
await db.unloadSudachi();
```

With the analyzer loaded, `lookupReaderCards` can return no cards while `token` names the tapped word, for example a
particle that the installed dictionaries do not list. Show `token.lemma` and `token.reading` instead of an empty result.

## Installed frequency ranking

Install a Yomitan frequency ZIP via `db.install(...)` and enable it on the engine:

```ts
await db.configure({
  frequency: { type: "Installed" },
});
```

## Structured errors and `bigint` fields

- Engine and lifecycle errors reject with `TachibanaError`, exposing `code`, `message`, `requestId`, and `conflict` (populated on `AlreadyInstalled` so the UI can prompt for `{ replace: err.conflict.dictionary_id }`).
- 64-bit contract fields (`request_id`, `entry_id`, `sequence`, `entry_count`, `size_bytes`, etc.) are represented as JavaScript `bigint` to preserve exact precision. Text offsets (`position`, `Span`) are `number`.

## Entrypoints

| Import | Contents |
|---|---|
| `@ilyankin/tachibana` | `Tachibana` client, `TachibanaError`, full TypeScript contract types |
| `@ilyankin/tachibana/worker` | Dedicated Web Worker script |
| `@ilyankin/tachibana/wasm` | Raw `wasm-bindgen --target web` bindings and `.wasm` binary |

## License

Dual-licensed under MIT OR Apache-2.0. Includes third-party notices for vendored Sudachi (`Apache-2.0`) and Unicode/kanji variant tables (`THIRD_PARTY_NOTICES.md`, `licenses/`).
