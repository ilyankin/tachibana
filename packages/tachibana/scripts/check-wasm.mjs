#!/usr/bin/env node
// Checks the built wasm/tachibana_wasm_bg.wasm: required browser features, imports, embedded paths and size.
// `--update` rewrites the list of imports after a reviewed change.

import { execFileSync } from "node:child_process";
import { readFileSync, writeFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { gzipSync } from "node:zlib";

const pkgDir = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const wasmFile = path.join(pkgDir, "wasm/tachibana_wasm_bg.wasm");
const importsFile = path.join(pkgDir, "tests/wasm-imports.txt");
const wasm = readFileSync(wasmFile);
const failures = [];

// WebAssembly 2.0 without SIMD keeps the package working in Safari before 16.4.
try {
  execFileSync("wasm-tools", ["validate", "--features=wasm2,-simd", wasmFile], { stdio: "inherit" });
} catch (err) {
  if (err.code !== "ENOENT") {
    failures.push("the module is invalid or needs more than WebAssembly 2.0 without SIMD");
  } else if (process.env.REQUIRE_WASM_TOOLS === "1") {
    failures.push("REQUIRE_WASM_TOOLS=1 is set but wasm-tools was not found on PATH");
  } else {
    console.log("wasm-tools not found (skipping the check of required browser features)");
  }
}

// What the module can reach outside its sandbox. wasm-bindgen appends a hash of the crate version to each name.
const imports = WebAssembly.Module.imports(new WebAssembly.Module(wasm))
  .map(({ name }) => name.replace(/_[0-9a-f]{16}$/, "").replace(/^(__wbindgen_generic)_.*$/, "$1"))
  .sort();
const actual = [...new Set(imports)].join("\n") + "\n";
if (process.argv.includes("--update")) {
  writeFileSync(importsFile, actual);
} else {
  const known = readFileSync(importsFile, "utf8");
  if (actual !== known) {
    const before = new Set(known.trimEnd().split("\n"));
    const after = new Set(actual.trimEnd().split("\n"));
    const added = [...after].filter((name) => !before.has(name)).map((name) => `+${name}`);
    const removed = [...before].filter((name) => !after.has(name)).map((name) => `-${name}`);
    failures.push(
      `imports changed: ${[...added, ...removed].join(" ")}; after review run scripts/check-wasm.mjs --update`,
    );
  }
}

for (const prefix of ["/home/", "/Users/"]) {
  if (wasm.includes(prefix)) failures.push(`the module contains a path of the build machine under ${prefix}`);
}

const MIB = 1024 * 1024;
for (const [label, size, limit] of [
  ["size", wasm.byteLength, 5 * MIB],
  ["gzip size", gzipSync(wasm, { level: 9 }).byteLength, 2 * MIB],
]) {
  console.log(`${label}: ${(size / MIB).toFixed(2)} of ${(limit / MIB).toFixed(2)} MiB`);
  if (size > limit) failures.push(`${label} is over the limit`);
}

for (const failure of failures) console.error(`error: ${failure}`);
process.exitCode = failures.length > 0 ? 1 : 0;
