/// <reference lib="webworker" />
/**
 * Dedicated Web Worker entry point for `@ilyankin/tachibana`.
 *
 * Binds `self.onmessage` synchronously at module load so early messages sent immediately after
 * `new Worker(...)` are queued rather than dropped while WebAssembly initializes.
 */

import initWasm, { type ArchiveSource, SudachiUpload, WasmEngine } from "../wasm/tachibana_wasm.js";
import { TachibanaError } from "./error.js";
import { ImportWorkerPool, serveImport, type ImportWorkerInit } from "./import-workers.js";
import type {
  RpcMethod,
  StorageMode,
  SudachiProgress,
  WorkerInboundMessage,
  WorkerInitConfig,
  WorkerInitResult,
  WorkerOutboundMessage,
} from "./protocol.js";
import {
  deleteCachedSudachiOpfs,
  hasCachedSudachiOpfs,
  loadCachedSudachiFromOpfs,
  streamSudachiSource,
  type SudachiInstallOptions,
  type SudachiSource,
} from "./sudachi-opfs.js";

let engine: WasmEngine | null = null;
let storageMode: StorageMode = "opfs";
let storageDirectory = "tachibana";
let queue: Promise<void> = Promise.resolve();

function post(message: WorkerOutboundMessage, transfer?: Transferable[]): void {
  if (transfer && transfer.length > 0) {
    self.postMessage(message, transfer);
  } else {
    self.postMessage(message);
  }
}

function createGenerationId(): string {
  return typeof crypto !== "undefined" && typeof crypto.randomUUID === "function"
    ? crypto.randomUUID()
    : `${Date.now()}-${Math.random().toString(36).slice(2)}`;
}

async function handleInit(config: WorkerInitConfig): Promise<WorkerInitResult> {
  storageMode = config.storage;
  storageDirectory = config.directory;

  if (config.wasmUrl) {
    await initWasm({ module_or_path: config.wasmUrl });
  } else {
    await initWasm();
  }

  if (config.storage === "opfs") {
    if (typeof navigator === "undefined" || !navigator.storage?.getDirectory) {
      throw new TachibanaError(
        "OpfsUnavailable",
        "Origin Private File System (OPFS) is unavailable in this context (requires HTTPS or localhost inside a Web Worker)",
      );
    }
    engine = await WasmEngine.open_opfs(config.directory, config.initialCapacity);
    if (config.autoLoadSudachi && (await hasCachedSudachiOpfs(config.directory))) {
      const upload = await loadCachedSudachiFromOpfs(
        config.directory,
        (totalBytes) => new SudachiUpload(totalBytes),
      );
      engine.load_sudachi(upload);
    }
  } else {
    engine = WasmEngine.open_memory();
  }

  const status = engine.status() as { contract_schema_version: number };
  return {
    workerGeneration: createGenerationId(),
    contractSchemaVersion: status.contract_schema_version,
  };
}

function requireEngine(): WasmEngine {
  if (!engine) {
    throw new TachibanaError("WorkerClosed", "Worker has not been initialized");
  }
  return engine;
}

function archiveSource(source: unknown): ArchiveSource {
  if (source instanceof Blob) {
    // Synchronous, because the ZIP reader inside WebAssembly cannot wait for a promise.
    const reader = new FileReaderSync();
    return {
      size: source.size,
      read: (start, end) => new Uint8Array(reader.readAsArrayBuffer(source.slice(start, end))),
    };
  }
  if (source instanceof Uint8Array || source instanceof ArrayBuffer) {
    const bytes = source instanceof Uint8Array ? source : new Uint8Array(source);
    return { size: bytes.byteLength, read: (start, end) => bytes.subarray(start, end) };
  }
  throw new TachibanaError(
    "InvalidArgument",
    "Expected dictionary archive as Blob, File, Uint8Array, or ArrayBuffer",
  );
}

async function handleRpc(
  id: string,
  method: RpcMethod,
  args: unknown[],
): Promise<{ value: unknown; transfer?: Transferable[] }> {
  const eng = requireEngine();

  switch (method) {
    case "install": {
      const [source, request] = args;
      const archive = archiveSource(source);
      await eng.ensure_import_capacity();
      const workers = new ImportWorkerPool();
      try {
        const installed: unknown = await eng.install_from_source(
          archive,
          request,
          (progress: unknown) => {
            post({ kind: "progress", id, progress });
          },
          workers,
        );
        return { value: installed };
      } finally {
        workers.close();
      }
    }
    case "list":
      return { value: eng.list() };
    case "delete":
      eng.delete(String(args[0]));
      return { value: undefined };
    case "rename":
      eng.rename(String(args[0]), (args[1] as string | undefined) ?? undefined);
      return { value: undefined };
    case "setEnabled":
      eng.set_enabled(String(args[0]), Boolean(args[1]));
      return { value: undefined };
    case "setOrder":
      eng.set_order(args[0] as string[]);
      return { value: undefined };
    case "collectGarbage":
      eng.collect_garbage();
      return { value: undefined };
    case "configure":
      eng.configure(args[0]);
      return { value: undefined };
    case "verifyIntegrity":
      return { value: eng.verify_integrity() };
    case "status":
      return { value: eng.status() };
    case "metadata":
      return { value: eng.metadata(args[0]) };
    case "lookupExact":
      return { value: eng.lookup_exact(args[0]) };
    case "lookupAt":
      return { value: eng.lookup_at(args[0]) };
    case "lookupJapanese":
      return { value: eng.lookup_japanese(args[0]) };
    case "lookupJapaneseAt":
      return { value: eng.lookup_japanese_at(args[0]) };
    case "resolve":
      return { value: eng.resolve(args[0]) };
    case "loadSelected":
      return { value: eng.load_selected(args[0]) };
    case "releaseResolution":
      eng.release_resolution(args[0]);
      return { value: undefined };
    case "lookupWords":
      return { value: eng.lookup_words(args[0]) };
    case "analyzeText":
      return { value: eng.analyze_text(args[0]) };
    case "resolveFormOf":
      return { value: eng.resolve_form_of(args[0]) };
    case "loadArticle":
      return { value: eng.load_article(args[0]) };
    case "loadArticles":
      return { value: eng.load_articles(args[0]) };
    case "loadResource": {
      const bytes = eng.load_resource(args[0]);
      if (bytes instanceof Uint8Array) {
        return { value: bytes, transfer: [bytes.buffer] };
      }
      return { value: null };
    }
    case "termMeta":
      return { value: eng.term_meta(args[0]) };
    case "tags":
      return { value: eng.tags(args[0]) };
    case "installSudachi": {
      const [source, rawOpts] = args as [SudachiSource, Omit<SudachiInstallOptions, "onProgress">?];
      const opts: SudachiInstallOptions = {
        ...rawOpts,
        onProgress: (progress: SudachiProgress) => {
          post({ kind: "progress", id, progress });
        },
      };
      const upload = await streamSudachiSource(
        source,
        opts,
        storageMode,
        storageDirectory,
        (totalBytes) => new SudachiUpload(totalBytes),
      );
      eng.load_sudachi(upload);
      return { value: eng.status() };
    }
    case "loadCachedSudachi": {
      const upload = await loadCachedSudachiFromOpfs(
        storageDirectory,
        (totalBytes) => new SudachiUpload(totalBytes),
        (progress: SudachiProgress) => {
          post({ kind: "progress", id, progress });
        },
      );
      eng.load_sudachi(upload);
      return { value: eng.status() };
    }
    case "unloadSudachi":
      eng.unload_sudachi();
      return { value: undefined };
    case "deleteSudachi":
      eng.unload_sudachi();
      if (storageMode === "opfs") {
        await deleteCachedSudachiOpfs(storageDirectory);
      }
      return { value: undefined };
    case "hasCachedSudachi":
      return {
        value: storageMode === "opfs" ? await hasCachedSudachiOpfs(storageDirectory) : false,
      };
    case "pauseStorage":
      eng.pause_storage();
      return { value: undefined };
  }
}

async function processMessage(msg: WorkerInboundMessage): Promise<void> {
  try {
    if (msg.kind === "init") {
      const value = await handleInit(msg.config);
      post({ kind: "res", id: msg.id, ok: true, value });
      return;
    }
    const { value, transfer } = await handleRpc(msg.id, msg.method, msg.args);
    post({ kind: "res", id: msg.id, ok: true, value }, transfer);
  } catch (err) {
    if (err instanceof WebAssembly.RuntimeError) {
      // A trap leaves the module in an undefined state. Report it as a crash, so that the page starts another worker.
      engine = null;
      setTimeout(() => {
        throw err;
      });
      return;
    }
    post({
      kind: "res",
      id: msg.id,
      ok: false,
      error: TachibanaError.fromUnknown(err).toPayload(),
    });
  }
}

// Register synchronously before any async work so early messages are never dropped.
self.onmessage = (event: MessageEvent<WorkerInboundMessage | ImportWorkerInit>) => {
  const msg = event.data;
  if (msg.kind === "importWorker") {
    serveImport(msg);
    return;
  }
  queue = queue.then(() => processMessage(msg));
};
