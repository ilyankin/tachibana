import { TachibanaError } from "./error.js";
import type { StorageMode, SudachiProgress } from "./protocol.js";

/** Reusable 2 MiB chunk size for streaming `system.dic` between OPFS and WASM linear memory. */
const CHUNK_BYTES = 2 * 1024 * 1024;
const PROGRESS_THROTTLE_MS = 100;
const DIC_FILE = "system.dic";
const META_FILE = "meta.json";

interface SudachiMeta {
  bytes: number;
  complete: boolean;
}

/** Supported input sources for `installSudachi`. */
export type SudachiSource =
  | string
  | URL
  | Blob
  | Uint8Array
  | ArrayBuffer;

/** Options for `installSudachi`. */
export interface SudachiInstallOptions {
  /**
   * Decompression applied while streaming the source:
   * - `"auto"` (default): decompresses gzip when a URL/File name ends in `.gz` or response `Content-Type` is gzip.
   * - `"gzip"`: always pipes the stream through `DecompressionStream("gzip")`.
   * - `"none"`: treats the bytes as raw `system.dic`.
   */
  decompression?: "auto" | "gzip" | "none";
  /** Whether to persist `system.dic` in OPFS for instant reload on future visits (default `true` in OPFS mode). */
  persist?: boolean;
  /** Optional progress callback receiving download, write, and load counters. */
  onProgress?: (progress: SudachiProgress) => void;
}

/** Minimal interface matching `SudachiUpload` from `tachibana-wasm`. */
export interface SudachiUploadSink {
  push_chunk(chunk: Uint8Array): void;
  free(): void;
}

function sudachiDirName(directory: string): string {
  return `${directory}-sudachi`;
}

async function getSudachiDir(
  directory: string,
  create: boolean,
): Promise<FileSystemDirectoryHandle | null> {
  if (typeof navigator === "undefined" || !navigator.storage?.getDirectory) {
    return null;
  }
  try {
    const root = await navigator.storage.getDirectory();
    return await root.getDirectoryHandle(sudachiDirName(directory), { create });
  } catch {
    return null;
  }
}

async function readMeta(dir: FileSystemDirectoryHandle): Promise<SudachiMeta | null> {
  try {
    const handle = await dir.getFileHandle(META_FILE);
    const file = await handle.getFile();
    const parsed = JSON.parse(await file.text()) as Partial<SudachiMeta>;
    if (parsed.complete === true && typeof parsed.bytes === "number" && parsed.bytes > 0) {
      return { bytes: parsed.bytes, complete: true };
    }
    return null;
  } catch {
    return null;
  }
}

async function writeMeta(dir: FileSystemDirectoryHandle, meta: SudachiMeta): Promise<void> {
  const handle = await dir.getFileHandle(META_FILE, { create: true });
  const sync = await (
    handle as FileSystemFileHandle & {
      createSyncAccessHandle(): Promise<FileSystemSyncAccessHandle>;
    }
  ).createSyncAccessHandle();
  try {
    const bytes = new TextEncoder().encode(JSON.stringify(meta));
    sync.truncate(0);
    sync.write(bytes, { at: 0 });
    sync.flush();
  } finally {
    sync.close();
  }
}

async function removeEntryQuiet(dir: FileSystemDirectoryHandle, name: string): Promise<void> {
  try {
    await dir.removeEntry(name);
  } catch {
    // Missing file is fine.
  }
}

/** Returns `true` when a complete `system.dic` is cached in OPFS for `directory`. */
export async function hasCachedSudachiOpfs(directory: string): Promise<boolean> {
  const dir = await getSudachiDir(directory, false);
  if (!dir) return false;
  const meta = await readMeta(dir);
  if (!meta) return false;
  try {
    const dicHandle = await dir.getFileHandle(DIC_FILE);
    const file = await dicHandle.getFile();
    return file.size === meta.bytes;
  } catch {
    return false;
  }
}

/** Deletes any cached `system.dic` and metadata from OPFS for `directory`. */
export async function deleteCachedSudachiOpfs(directory: string): Promise<void> {
  const dir = await getSudachiDir(directory, false);
  if (!dir) return;
  await removeEntryQuiet(dir, META_FILE);
  await removeEntryQuiet(dir, DIC_FILE);
}

function makeProgressEmitter(onProgress?: (progress: SudachiProgress) => void) {
  let lastEmit = 0;
  let lastPhase: SudachiProgress["phase"] | null = null;
  return (progress: SudachiProgress, force = false) => {
    if (!onProgress) return;
    const now = Date.now();
    if (
      force ||
      progress.phase !== lastPhase ||
      progress.phase === "done" ||
      now - lastEmit >= PROGRESS_THROTTLE_MS
    ) {
      lastEmit = now;
      lastPhase = progress.phase;
      onProgress(progress);
    }
  };
}

/**
 * Streams a cached `system.dic` from OPFS into a freshly allocated WASM `SudachiUpload`
 * in 2 MiB chunks, keeping peak RAM close to the dictionary size (~120 MB for SudachiDict small).
 */
export async function loadCachedSudachiFromOpfs<T extends SudachiUploadSink>(
  directory: string,
  createUpload: (totalBytes: number) => T,
  onProgress?: (progress: SudachiProgress) => void,
): Promise<T> {
  const dir = await getSudachiDir(directory, false);
  if (!dir) {
    throw new TachibanaError("Storage", "No cached Sudachi dictionary found in OPFS");
  }
  const meta = await readMeta(dir);
  if (!meta) {
    throw new TachibanaError("Storage", "Cached Sudachi dictionary is missing or incomplete");
  }
  const handle = await dir.getFileHandle(DIC_FILE);
  const sync = await (
    handle as FileSystemFileHandle & {
      createSyncAccessHandle(): Promise<FileSystemSyncAccessHandle>;
    }
  ).createSyncAccessHandle();

  const emit = makeProgressEmitter(onProgress);
  const totalBytes = sync.getSize();
  if (totalBytes !== meta.bytes) {
    sync.close();
    throw new TachibanaError(
      "CorruptData",
      `Cached Sudachi size mismatch (expected ${meta.bytes} bytes, found ${totalBytes})`,
    );
  }

  const upload = createUpload(totalBytes);
  try {
    const buffer = new Uint8Array(Math.min(CHUNK_BYTES, Math.max(totalBytes, 1)));
    let offset = 0;
    while (offset < totalBytes) {
      const toRead = Math.min(buffer.byteLength, totalBytes - offset);
      const view = toRead === buffer.byteLength ? buffer : buffer.subarray(0, toRead);
      const bytesRead = sync.read(view, { at: offset });
      if (bytesRead <= 0) {
        throw new TachibanaError(
          "CorruptData",
          `Cached Sudachi dictionary ends at byte ${offset} of ${totalBytes}`,
        );
      }
      upload.push_chunk(bytesRead === view.byteLength ? view : view.subarray(0, bytesRead));
      offset += bytesRead;
      emit({ phase: "loading", loadedBytes: offset, totalBytes });
    }
    emit({ phase: "done", loadedBytes: totalBytes, totalBytes }, true);
    return upload;
  } catch (err) {
    upload.free();
    throw err;
  } finally {
    sync.close();
  }
}

function shouldDecompressGzip(
  mode: "auto" | "gzip" | "none",
  hintName?: string,
  contentType?: string | null,
): boolean {
  if (mode === "gzip") return true;
  if (mode === "none") return false;
  if (hintName && hintName.toLowerCase().endsWith(".gz")) return true;
  if (contentType && /gzip/i.test(contentType)) return true;
  return false;
}

async function resolveSourceStream(
  source: SudachiSource,
  decompression: "auto" | "gzip" | "none",
): Promise<{ stream: ReadableStream<Uint8Array>; totalBytes: number }> {
  if (typeof source === "string" || source instanceof URL) {
    const urlStr = source.toString();
    const res = await fetch(urlStr);
    if (!res.ok) {
      throw new TachibanaError(
        "DownloadFailed",
        `Failed to fetch Sudachi dictionary (${res.status} ${res.statusText})`,
      );
    }
    if (!res.body) {
      throw new TachibanaError("DownloadFailed", "Fetch response had no readable body");
    }
    const contentLength = Number(res.headers.get("content-length") ?? "0") || 0;
    const isGzip = shouldDecompressGzip(decompression, urlStr, res.headers.get("content-type"));
    if (isGzip) {
      return {
        stream: res.body.pipeThrough(new DecompressionStream("gzip")),
        totalBytes: 0,
      };
    }
    return { stream: res.body, totalBytes: contentLength };
  }

  if (source instanceof Blob) {
    const fileName = "name" in source && typeof source.name === "string" ? source.name : undefined;
    const isGzip = shouldDecompressGzip(decompression, fileName, source.type);
    const base = source.stream();
    if (isGzip) {
      return {
        stream: base.pipeThrough(new DecompressionStream("gzip")),
        totalBytes: 0,
      };
    }
    return { stream: base, totalBytes: source.size };
  }

  const bytes = source instanceof Uint8Array ? source : new Uint8Array(source);
  if (decompression === "gzip") {
    const blob = new Blob([bytes as BlobPart]);
    return {
      stream: blob.stream().pipeThrough(new DecompressionStream("gzip")),
      totalBytes: 0,
    };
  }
  const stream = new ReadableStream<Uint8Array>({
    start(controller) {
      for (let offset = 0; offset < bytes.byteLength; offset += CHUNK_BYTES) {
        controller.enqueue(bytes.subarray(offset, Math.min(offset + CHUNK_BYTES, bytes.byteLength)));
      }
      controller.close();
    },
  });
  return { stream, totalBytes: bytes.byteLength };
}

/**
 * Streams `source` into OPFS (when `storage === "opfs"` and `persist !== false`) and returns a
 * populated `SudachiUpload` ready to hand to `WasmEngine.load_sudachi`.
 */
export async function streamSudachiSource<T extends SudachiUploadSink>(
  source: SudachiSource,
  options: SudachiInstallOptions,
  storage: StorageMode,
  directory: string,
  createUpload: (totalBytes: number) => T,
): Promise<T> {
  const decompression = options.decompression ?? "auto";
  const persist = storage === "opfs" && options.persist !== false;
  const emit = makeProgressEmitter(options.onProgress);
  const { stream, totalBytes } = await resolveSourceStream(source, decompression);

  if (persist) {
    const dir = await getSudachiDir(directory, true);
    if (!dir) {
      throw new TachibanaError("OpfsUnavailable", "OPFS directory is unavailable for Sudachi cache");
    }
    // Remove metadata first so an interrupted download is never mistaken for a complete dictionary.
    await removeEntryQuiet(dir, META_FILE);
    const dicHandle = await dir.getFileHandle(DIC_FILE, { create: true });
    const sync = await (
      dicHandle as FileSystemFileHandle & {
        createSyncAccessHandle(): Promise<FileSystemSyncAccessHandle>;
      }
    ).createSyncAccessHandle();

    let written = 0;
    try {
      sync.truncate(0);
      const reader = stream.getReader();
      try {
        for (;;) {
          const { done, value } = await reader.read();
          if (done) break;
          if (!value || value.byteLength === 0) continue;
          const accepted = sync.write(value, { at: written });
          if (accepted !== value.byteLength) {
            throw new TachibanaError(
              "Storage",
              `OPFS stored ${accepted} of ${value.byteLength} bytes of the Sudachi dictionary; the storage may be full`,
            );
          }
          written += value.byteLength;
          emit({ phase: "writing", loadedBytes: written, totalBytes });
        }
      } finally {
        reader.releaseLock();
      }
      sync.flush();
    } finally {
      sync.close();
    }
    await writeMeta(dir, { bytes: written, complete: true });
    return await loadCachedSudachiFromOpfs(directory, createUpload, options.onProgress);
  }

  // Non-persistent / memory mode: stream directly into WASM staging buffer.
  const upload = createUpload(totalBytes);
  try {
    const reader = stream.getReader();
    let loaded = 0;
    try {
      for (;;) {
        const { done, value } = await reader.read();
        if (done) break;
        if (!value || value.byteLength === 0) continue;
        upload.push_chunk(value);
        loaded += value.byteLength;
        emit({ phase: "loading", loadedBytes: loaded, totalBytes });
      }
    } finally {
      reader.releaseLock();
    }
    emit({ phase: "done", loadedBytes: loaded, totalBytes: loaded }, true);
    return upload;
  } catch (err) {
    upload.free();
    throw err;
  }
}
