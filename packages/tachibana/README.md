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

Choose a Yomitan v3 term ZIP containing 食べる. Pass the selected `File` as `zipFile`
(or use a `Blob`, `Uint8Array` or `ArrayBuffer`). A frequency ZIP alone provides no definitions.

```ts
import { Tachibana } from "@ilyankin/tachibana";

const db = await Tachibana.open();

// Install once. On later visits, open the same OPFS directory and skip install.
await db.install(zipFile, {
  onProgress: (p) => console.log(p.phase, p.processed_bytes, p.total_bytes),
});

// One-call eager position lookup using JavaScript UTF-16 string indices by default.
const result = await db.lookupWords({
  text: "😀パンを食べました",
  position: 5, // index of '食'
});

console.log(result.words[0]?.term); // "食べる"
console.log(result.decision.highlight);  // UTF-8 and UTF-16 highlight span
```

Call `await db.close()` when the application is done with the client.

## Lazy article loading

Resolve a position without reading article bodies, load only the words the UI displays, and release the handle when done (including for empty selections):

```ts
const resolved = await db.resolve({
  text: "😀生と生",
  position: 2,
  maxWords: 5,
});

try {
  const firstIds = resolved.words.slice(0, 1).map((w) => w.id);
  const loaded = await db.loadSelected({
    resolutionId: resolved.resolution_id,
    wordIds: firstIds,
  });
  console.log(loaded.words[0]?.details.term);
} finally {
  await db.releaseResolution(resolved.resolution_id);
}
```

Resolve again after a worker restart, leader failover, catalog change, `collectGarbage`,
`configure` or a change to the loaded Sudachi analyzer. Handles belong to the session
that issued them. A replacement session rejects them with `ForeignResolution`.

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

Sharing requires both Web Locks and `BroadcastChannel`. Without either API, the client
starts an isolated worker. In that case use one tab per OPFS directory.

`opfs-sahpool` holds exclusive file handles per OPFS directory. In `"opfs"` mode (the default), `Tachibana.open()` elects one leader tab via the Web Locks API (`navigator.locks`, lock name `tachibana:leader:<directory>`) to own the Dedicated Worker, and follower tabs proxy calls transparently over `BroadcastChannel`:

- Peers negotiate `RPC_PROTOCOL_VERSION = 2` and `HOST_CONTRACT_SCHEMA_VERSION = 2`. Incompatible tabs from older or newer builds fail fast with `UnsupportedContractVersion` before dispatch.
- Mutations (`install`, `delete`, `rename`, `setEnabled`, `setOrder`, `configure`, Sudachi changes) emit `onChange` events across all open tabs.
- When the leader tab closes or crashes, a standby tab acquires the lock, starts its Worker on the same OPFS directory, and replays stateless read queries (`lookupWords`, `resolve`, `analyzeText`, etc.) automatically. Handle-dependent calls (`loadSelected`, `releaseResolution`) are never replayed on a replacement worker.
- For ephemeral demos, tests, or environments without OPFS (such as non-HTTPS origins), open with `{ storage: "memory" }`.

## Optional Sudachi analyzer

For contextual ranking and `analyzeText`, assign the selected SudachiDict `File`
to `dicFile`. Keep the `.gz` extension on compressed files for automatic decompression.
In OPFS mode, check the cache before selecting a new dictionary.

```ts
if (await db.hasCachedSudachi()) {
  await db.loadCachedSudachi();
} else {
  await db.installSudachi(dicFile);
}
const analysis = await db.analyzeText({ text: "国家公務員です" });
```

Alternatively, pass `autoLoadSudachi: true` to `Tachibana.open` to load the cached dictionary
when the worker starts. `await db.unloadSudachi()` detaches the analyzer and keeps the cache.

With Sudachi loaded, `lookupWords` and `resolve` can return `decision.outcome === "TokenOnly"`
when the dictionaries have no matching word. Show `decision.token.lemma` and the reading if available.

## Installed frequency ranking

Install a Yomitan frequency ZIP via `db.install(...)`. Configure the current worker
and repeat the configuration if a new worker takes over.

```ts
await db.configure({
  frequency: { type: "Installed" },
});
```

## Structured errors and `bigint` fields

- Engine and lifecycle errors reject with `TachibanaError`, exposing `code`, `message`, `requestId`, and `conflict` (populated on `AlreadyInstalled` so the UI can prompt for `{ replace: err.conflict.dictionary_id }`).
- 64-bit contract fields (`request_id`, `sequence`, `entry_id`, `entry_count`, `size_bytes`, etc.) are represented as JavaScript `bigint` to preserve exact precision. Text offsets and the `maxWords` display limit use `number`.

## Entrypoints

| Import | Contents |
|---|---|
| `@ilyankin/tachibana` | `Tachibana` client, `TachibanaError`, `RPC_PROTOCOL_VERSION`, `HOST_CONTRACT_SCHEMA_VERSION`, full TypeScript contract types |
| `@ilyankin/tachibana/worker` | Dedicated Web Worker script |
| `@ilyankin/tachibana/wasm` | Raw `wasm-bindgen --target web` bindings and `.wasm` binary |

## Migrating from `0.2.x`

`0.3.0` adopts Tachibana host contract v2 (`schema_version: 2`). Replace `lookupReader` with `resolve` + `loadSelected` + `releaseResolution`, and replace `lookupReaderCards` with `lookupWords`. See [the v2 migration guide](https://github.com/ilyankin/tachibana/blob/main/docs/migration-v2.md).

## License

Dual-licensed under MIT OR Apache-2.0. Includes third-party notices for vendored Sudachi (`Apache-2.0`) and Unicode/kanji variant tables (`THIRD_PARTY_NOTICES.md`, `licenses/`).
