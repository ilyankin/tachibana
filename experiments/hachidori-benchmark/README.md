# Compare lookup performance with Hachidori

Run these commands yourself from the repository root. They time tachibana against hoshidicts, the engine of
[Hachidori](https://github.com/bee-san/hachidori), natively and in Chromium. Last run end to end on 2026-12-24
(macOS 27, Apple M2 Pro).

Hachidori is GPL-3.0-or-later and is not copied into this repository. `setup.sh` clones it, and `native/runner.cpp`, which
links its engine, carries the same license.

## Before you start

| Need | Check |
|---|---|
| Rust from `rust-toolchain.toml` with `wasm32-unknown-unknown` and `llvm-tools` | `rustup target list --installed` |
| `wasm-bindgen` of the version in `Cargo.lock` | `wasm-bindgen --version` |
| CMake and a C++23 compiler | `cmake --version && c++ --version` |
| Node 22 or later | `node --version` |
| Two term archives and a rank-based frequency archive | see below |

By default the driver reads these from the parent directory of the repository. Pass `--dictionary <zip>` (twice) and
`--frequency <zip>` to use others; the report records their SHA-256.

- `jp-ru-kolobok-400k-v1.0.1-yomitan.zip`
- `nyars_yomitan_20261021.zip`
- `jiten_freq_global.zip`

## Run

1. Fetch the pinned Hachidori and build both engines. It takes several minutes and needs network access.

   ```sh
   experiments/hachidori-benchmark/setup.sh
   ```

   It worked if `experiments/hachidori-benchmark/work/native/hoshidicts-perf` and
   `experiments/hachidori-benchmark/work/wasm-speed/tachibana_wasm_bg.wasm` exist.

2. Prepare the machine: connect power, turn Low Power Mode off, close other programs, and wait for indexing and file
   sync to finish.

   ```sh
   pmset -g batt | head -1; pmset -g | grep lowpowermode; uptime
   ```

   Expect `AC Power`, `lowpowermode 0` and a load average below 2. The report stores all three.

3. Check the harness with one round. These numbers are not measurements.

   ```sh
   node experiments/hachidori-benchmark/bench.mjs --rounds 1 --browser-rounds 1 --passes 1 --out "$(mktemp -d)/smoke"
   ```

   The last line is the path of `report.md`.

4. Measure. About an hour on an M2 Pro.

   ```sh
   node experiments/hachidori-benchmark/bench.mjs
   ```

   The last line is the path of `report.md`; `report.json` beside it holds every sample. `--suite native` or
   `--suite browser` runs one half.

To compare with an earlier tachibana build in the same rounds, pass `--baseline <dir>`. The directory holds that
   build's `hachidori_perf` binary and its package WebAssembly in `shipped/`. Build it with the current
   `hachidori_perf.rs`: the query files changed when `retrieval-sentences` was added.

5. Check that the report can detect a difference before you trust a small one: the two hoshidicts rows of a native
   table differ only in the result limit. Their ratio range is the noise floor of that run. A difference between engines
   inside that range is not a result.

## What is compared

| | hoshidicts | tachibana |
|---|---|---|
| Native build | CMake Release, `-O3`, LTO | release profile, thin LTO, one codegen unit |
| Browser build | the threaded WasmFS module Hachidori commits | the npm package: `wasm-release` (`opt-level = "s"`) and `wasm-opt -Oz` |
| Browser storage | OPFS | OPFS `sahpool` |
| Lookup with bodies | `lookup` / `hdw_lookup` and `JSON.parse` | `load()` / `lookup_words` |
| Lookup without bodies | `glossary_text = false` (native only) | `resolve()` |
| Limits | 32 results as the extension ships, and 16 | reader profile, 16 |
| Input | 16 code points from the tapped character on, as Hachidori sends | the same 16 code points, or the whole line (see below) |
| Ranking with frequency | ascending by the Jiten dictionary | `FrequencyGuarded` by the same installed dictionary |

| Queries | Source | tachibana gets |
|---|---|---|
| `hachidori-hover` | Hachidori's own benchmark | the 16 code points |
| `retrieval-taps` | tapped positions of the collection's retrieval sets | the 16 code points |
| `retrieval-sentences` | the same taps in the same order | the line and the position of the tap in it |

A reader passes the sentence, so `retrieval-sentences` is the set closest to a real tap: tachibana also looks for words
that begin left of the tap. hoshidicts scans forward only and does less work there, so compare the two sentence rows of
tachibana with each other first. The difference between `retrieval-taps` and `retrieval-sentences` is the cost of the
context.

A third browser row builds tachibana with `opt-level = 3` and SIMD. It is not what the package ships.

The engines do not return the same results, so each table also counts how often the top word, reading and matched
length agree, and gives the time ratio over those queries only. Katakana and hiragana readings count as equal.

Not measured: the extension's and the package's messaging between threads, popup rendering, multiple term
dictionaries, Sudachi context ranking (Hachidori has no counterpart), Firefox, Windows and Linux.

## How the timing works

| Rule | Why |
|---|---|
| One warm-up pass, then measured passes | Fills file and SQLite caches; V8 moves hot WebAssembly from [Liftoff to TurboFan](https://v8.dev/docs/wasm-compilation-pipeline) |
| Query order shuffled from a fixed seed, the same for both engines | No engine gains from text order |
| A round runs every engine; the order alternates | Drift in temperature and load hits both ([random interleaving](https://google.github.io/benchmark/random_interleaving.html)) |
| One process or one fresh browser profile per engine and round | No shared allocator, code cache or storage |
| Ratios are paired within a round, with the range over rounds | Shows how much a ratio moves between repetitions |
| Cross-origin isolated page | `performance.now()` is [5 µs instead of 100 µs](https://developer.mozilla.org/en-US/docs/Web/API/Performance/now#security_requirements) |
| Full Chromium (`channel: "chromium"`) | Playwright's default headless shell is [a different binary](https://playwright.dev/docs/browsers#chromium-new-headless-mode) |

## Troubleshooting

| Symptom | Cause | Fix |
|---|---|---|
| `setup.sh` stops in `cargo-wasm.sh` with `no llvm-ar` | the rustup component is missing | `rustup component add llvm-tools` |
| `REQUIRE_WASM_OPT=1 is set but wasm-opt was not found` | the `binaryen` download failed | rerun `setup.sh` with network access |
| `Cannot find module .../playwright-core` | the npm package has no `node_modules` | rerun `setup.sh` |
| `already holds a report` | `--out` points at a finished run | choose a new directory |
| `the page is not cross-origin isolated` | the page was opened outside `bench.mjs` | run it through `bench.mjs` |
| Ratio ranges wider than the difference | the machine was busy | repeat step 2 and measure again |
