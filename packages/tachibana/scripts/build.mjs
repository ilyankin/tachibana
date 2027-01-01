#!/usr/bin/env node
// Builds crates/tachibana-wasm -> wasm/ (via wasm-bindgen + optional wasm-opt), copies license notices, and runs tsc.

import { execFileSync } from "node:child_process";
import { copyFileSync, mkdirSync, rmSync, statSync } from "node:fs";
import { homedir } from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const pkgDir = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const repoRoot = path.resolve(pkgDir, "../..");
const wasmOutDir = path.join(pkgDir, "wasm");
const wasmOnly = process.argv.includes("--wasm-only");
const requireWasmOpt = process.env.REQUIRE_WASM_OPT === "1";
// Faster lookup and import for a larger bundle that needs a browser with WebAssembly SIMD. Not what the package ships.
const speed = process.env.TACHIBANA_WASM_SPEED === "1";
const profile = speed ? "wasm-speed" : "wasm-release";
// Without the paths of the build machine, the same sources give the same module in any directory.
const cargoHome = process.env.CARGO_HOME ?? path.join(homedir(), ".cargo");
// With the rust-src component, panic locations of std name the local toolchain instead of /rustc/<commit>.
const rustc = (...args) => execFileSync("rustc", args, { cwd: repoRoot, encoding: "utf8" });
const rustSrc = path.join(rustc("--print", "sysroot").trim(), "lib/rustlib/src/rust");
const rustCommit = rustc("-vV").match(/^commit-hash: (\S+)$/m)[1];
process.env.RUSTFLAGS = [
  process.env.RUSTFLAGS,
  `--remap-path-prefix=${repoRoot}=/tachibana`,
  `--remap-path-prefix=${cargoHome}=/cargo`,
  `--remap-path-prefix=${rustSrc}=/rustc/${rustCommit}`,
  speed && "-C target-feature=+simd128",
]
  .filter(Boolean)
  .join(" ");

function run(cmd, args, cwd = repoRoot) {
  execFileSync(cmd, args, { cwd, stdio: "inherit" });
}

function hasCommand(cmd) {
  try {
    execFileSync(cmd, ["--version"], { stdio: "ignore" });
    return true;
  } catch {
    return false;
  }
}

// 1. Compile tachibana-wasm with the selected WebAssembly profile.
run(path.join(repoRoot, "scripts/cargo-wasm.sh"), [
  "build",
  "-p",
  "tachibana-wasm",
  "--profile",
  profile,
  "--locked",
]);

// 2. Generate clean ES module + TypeScript declarations with wasm-bindgen --target web.
rmSync(wasmOutDir, { recursive: true, force: true });
mkdirSync(wasmOutDir, { recursive: true });
const rawWasm = path.join(
  repoRoot,
  `target/wasm32-unknown-unknown/${profile}/tachibana_wasm.wasm`,
);
run("wasm-bindgen", ["--target", "web", "--out-dir", wasmOutDir, rawWasm]);
rmSync(path.join(wasmOutDir, ".gitignore"), { force: true });
rmSync(path.join(wasmOutDir, "package.json"), { force: true });

// 3. Optimize the final .wasm binary with wasm-opt when available (mandatory when REQUIRE_WASM_OPT=1).
const bgWasm = path.join(wasmOutDir, "tachibana_wasm_bg.wasm");
if (hasCommand("wasm-opt")) {
  const before = statSync(bgWasm).size;
  const level = speed ? ["-O3", "--enable-simd"] : ["-Oz"];
  run("wasm-opt", [
    ...level,
    "--enable-bulk-memory",
    "--enable-nontrapping-float-to-int",
    "--enable-sign-ext",
    "--enable-mutable-globals",
    "-o",
    bgWasm,
    bgWasm,
  ]);
  const after = statSync(bgWasm).size;
  console.log(
    `wasm-opt ${level[0]}: ${(before / 1024 / 1024).toFixed(2)} MiB -> ${(after / 1024 / 1024).toFixed(2)} MiB`,
  );
} else if (requireWasmOpt) {
  throw new Error("REQUIRE_WASM_OPT=1 is set but wasm-opt was not found on PATH");
} else {
  const size = statSync(bgWasm).size;
  console.log(
    `wasm-opt not found (skipping post-optimization); tachibana_wasm_bg.wasm is ${(size / 1024 / 1024).toFixed(2)} MiB`,
  );
}

// 4. Copy required license and third-party notice files into the npm package directory.
const licensesDir = path.join(pkgDir, "licenses");
mkdirSync(licensesDir, { recursive: true });
for (const file of ["LICENSE-MIT", "LICENSE-APACHE", "THIRD_PARTY_NOTICES.md"]) {
  copyFileSync(path.join(repoRoot, file), path.join(pkgDir, file));
}
copyFileSync(
  path.join(repoRoot, "third_party/sudachi-rs/LICENSE"),
  path.join(licensesDir, "sudachi-LICENSE"),
);
copyFileSync(
  path.join(repoRoot, "third_party/kanji-variants/kanji-processor-LICENSE"),
  path.join(licensesDir, "kanji-processor-LICENSE"),
);
copyFileSync(
  path.join(repoRoot, "third_party/kanji-variants/unicode-license.txt"),
  path.join(licensesDir, "unicode-license.txt"),
);

// 5. Compile TypeScript wrapper.
if (!wasmOnly) {
  const tscBin = path.join(pkgDir, "node_modules/.bin/tsc");
  run(tscBin, ["-p", "tsconfig.json"], pkgDir);
}
