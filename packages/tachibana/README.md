# `@ilyankin/tachibana`

[![npm](https://img.shields.io/npm/v/%40ilyankin%2Ftachibana.svg)](https://www.npmjs.com/package/@ilyankin/tachibana)
[![CI](https://github.com/ilyankin/tachibana/actions/workflows/ci.yml/badge.svg)](https://github.com/ilyankin/tachibana/actions/workflows/ci.yml)
[![License](https://img.shields.io/npm/l/%40ilyankin%2Ftachibana.svg)](#license)

Look up Japanese words offline in a browser. A Web Worker runs Tachibana’s
WebAssembly build. SQLite keeps the dictionaries in the browser’s origin private
file system (OPFS). You can add Sudachi for context ranking.

You can serve the package without `Cross-Origin-Opener-Policy` or
`Cross-Origin-Embedder-Policy` headers.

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

// Use the same index you would pass to JavaScript’s string.slice().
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

## Import workers

To import a dictionary with more than 1 MB of term banks, the worker starts up to two more workers and stops them when
the import ends. They parse and compress term banks; the first worker alone reads and writes the database.

| Condition | Effect |
|---|---|
| No COOP or COEP headers | Works. The workers exchange messages and share no memory. |
| Custom `workerUrl` | The extra workers load the same script. Its URL must stay valid during the import, so revoke a `blob:` URL later. |
| `navigator.hardwareConcurrency` is 1, CSP forbids the workers, or they fail | The first worker imports the dictionary alone. |

The worker reads a `Blob` or `File` in parts, so prefer them to `Uint8Array` for large archives. An unreadable file, for
example one that changed on disk after the user picked it, fails with `InvalidArchive`.

A Kolobok import took 3.8 s instead of 7.5 s in Chromium on an Apple Silicon Mac, and the peak memory of the page's
process grew from about 450 MB to 500 MB.

## Multi-tab coordination

SQLite’s `opfs-sahpool` needs exclusive access to its files. In the default
`"opfs"` mode, one tab owns the worker. Other tabs send requests to it through
`BroadcastChannel`. The tabs choose an owner using the Web Lock
`tachibana:leader:<directory>`.

If Web Locks or `BroadcastChannel` is unavailable, each client starts its own worker.
Use one tab per directory in that case. For tests or environments without OPFS,
open with `{ storage: "memory" }`.

| Event | What happens |
|---|---|
| A tab connects | The peers check `RPC_PROTOCOL_VERSION = 2` and `HOST_CONTRACT_SCHEMA_VERSION = 2`. A mismatch raises `UnsupportedContractVersion` before the worker receives the request. |
| A tab changes the catalog or configuration | All tabs receive `onChange` for `install`, `delete`, `rename`, `setEnabled`, `setOrder`, `configure` and Sudachi changes. |
| The owner closes or crashes | A standby tab takes the lock and opens the same directory. The client retries reads such as `lookupWords`, `resolve` and `analyzeText`. For `loadSelected` or `releaseResolution`, [resolve again](#lazy-article-loading). |
| The worker crashes, for example out of memory | Calls in flight reject with `WorkerClosed`. In OPFS mode the next call starts another worker with the same dictionaries; repeat `configure` and load Sudachi again. In memory mode the dictionaries are lost: calls keep rejecting until you open another client or call `cancelImport()`. |
| The owner tab stops answering for about 15 s, for example because the system suspended it | Calls in flight in other tabs reject with `LeaderDisconnected`. A write can still complete when the owner resumes, so check `list()` before repeating it. |

## Storage eviction

A browser may delete the dictionaries of a site when it runs out of space, and Safari also after a period without
visits. Ask it to keep them from the page, not from a worker:

```ts
const kept = await navigator.storage.persist();
```

Firefox shows the user a permission prompt. Call it after the first `install`, when the request makes sense to them.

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

## Upgrading from `0.3.x`

`0.4.0` needs no code changes and opens dictionaries installed by `0.3.0`. Reinstall a dictionary to load its articles faster. `0.3.0` cannot open dictionaries installed by `0.4.0`, so reload older tabs after deploying the update.

## Migrating from `0.2.x`

`0.3.0` adopts Tachibana host contract v2 (`schema_version: 2`). Replace `lookupReader` with `resolve` + `loadSelected` + `releaseResolution`, and replace `lookupReaderCards` with `lookupWords`. See [the v2 migration guide](https://github.com/ilyankin/tachibana/blob/main/docs/migration-v2.md).

## License

Dual-licensed under MIT OR Apache-2.0. Includes third-party notices for vendored Sudachi (`Apache-2.0`) and Unicode/kanji variant tables (`THIRD_PARTY_NOTICES.md`, `licenses/`).
