import assert from "node:assert/strict";
import test from "node:test";

import { TachibanaError } from "../../dist/error.js";
import { loadCachedSudachiFromOpfs, streamSudachiSource } from "../../dist/sudachi-opfs.js";

/** OPFS with one directory whose files read or write at most `limit` bytes in total. */
function stubOpfs(t, { readLimit = Infinity, writeLimit = Infinity } = {}) {
  const files = new Map();
  const fileHandle = (name) => ({
    getFile: async () => new Blob([files.get(name)]),
    createSyncAccessHandle: async () => ({
      getSize: () => files.get(name).byteLength,
      read(view, { at }) {
        const end = Math.min(at + view.byteLength, files.get(name).byteLength, readLimit);
        const bytes = files.get(name).subarray(at, Math.max(at, end));
        view.set(bytes);
        return bytes.byteLength;
      },
      write(bytes, { at }) {
        const isDictionary = name === "system.dic";
        const accepted = bytes.subarray(0, isDictionary ? Math.max(0, writeLimit - at) : bytes.byteLength);
        const next = new Uint8Array(Math.max(files.get(name).byteLength, at + accepted.byteLength));
        next.set(files.get(name));
        next.set(accepted, at);
        files.set(name, next);
        return accepted.byteLength;
      },
      truncate: (size) => files.set(name, files.get(name).slice(0, size)),
      flush() {},
      close() {},
    }),
  });
  const directory = {
    async getFileHandle(name, options) {
      if (!files.has(name)) {
        if (!options?.create) throw new DOMException("missing", "NotFoundError");
        files.set(name, new Uint8Array());
      }
      return fileHandle(name);
    },
    removeEntry: async (name) => void files.delete(name),
  };
  const root = { getDirectoryHandle: async () => directory };
  const original = Object.getOwnPropertyDescriptor(globalThis, "navigator");
  Object.defineProperty(globalThis, "navigator", {
    configurable: true,
    value: { storage: { getDirectory: async () => root } },
  });
  t.after(() => Object.defineProperty(globalThis, "navigator", original));
  return files;
}

class Upload {
  bytes = [];
  freed = false;
  push_chunk(chunk) {
    this.bytes.push(...chunk);
  }
  free() {
    this.freed = true;
  }
}

test("a cached Sudachi dictionary that reads short is rejected", async (t) => {
  const files = stubOpfs(t, { readLimit: 2 });
  files.set("system.dic", new Uint8Array([1, 2, 3, 4]));
  files.set("meta.json", new TextEncoder().encode('{"bytes":4,"complete":true}'));
  const upload = new Upload();
  await assert.rejects(
    loadCachedSudachiFromOpfs("dir", () => upload),
    (err) => err instanceof TachibanaError && err.code === "CorruptData",
  );
  assert.equal(upload.freed, true);
});

test("a Sudachi dictionary that OPFS stores only in part is not marked complete", async (t) => {
  const files = stubOpfs(t, { writeLimit: 3 });
  await assert.rejects(
    streamSudachiSource(new Uint8Array([1, 2, 3, 4]), {}, "opfs", "dir", () => new Upload()),
    (err) => err instanceof TachibanaError && err.code === "Storage",
  );
  assert.equal(files.has("meta.json"), false);
});

test("a Sudachi dictionary round-trips through the OPFS cache", async (t) => {
  stubOpfs(t);
  const upload = await streamSudachiSource(new Uint8Array([1, 2, 3, 4]), {}, "opfs", "dir", () => new Upload());
  assert.deepEqual(upload.bytes, [1, 2, 3, 4]);
});
