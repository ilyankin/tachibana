# FFI transport comparison and per-platform decision

## Decision

Keep the published SDK on **OxiKT 1.5.0 / UniFFI `=0.32.0` / JNA `5.19.1` (Android) + C interop (iOS)** for now.
Do not change production transports inside this change; require a separate migration decision before adopting any
alternative.

| Platform | Production baseline | Candidate evaluated | Recommendation | Reason |
|---|---|---|---|---|
| Android (`minSdk 24`, `compileSdk 37`) | OxiKT 1.5.0 / UniFFI `0.32.0` / JNA `5.19.1` | `uniffi-bindgen-java 0.5.2` + PanamaPort `Core:v0.1.5` | **Reject** | Crashes with `SIGSEGV` inside ART `libart.so` (`dalvik.system.DexFile.openInMemoryDexFiles`) on Pixel 9 Android 17 (API 37); fails with `VerifyError` on API 31 (pre-API 33 `VarHandle`); excludes API 24–25 (requires JNA fallback); pulls 8 non-SDK/hidden-API transitive libraries. |
| Android (`minSdk 24`, `compileSdk 37`) | OxiKT 1.5.0 / UniFFI `0.32.0` / JNA `5.19.1` | Mozilla `uniffi-bindgen-kotlin-jni 0.33.0` (experimental) | **Defer (re-evaluate when upstream matures)** | Strong hardware wins on Pixel 9 (**1.29x–15.6x** faster than Mozilla JNA 0.33; **2.14x–58.0x** faster than OxiKT 0.32; cold `.so` load **3.26 ms** vs **13.3–17.2 ms**; **-483 KB** native arm64 size vs OxiKT), but blocked against unmodified `tachibana` by upstream `E0639` on external `#[non_exhaustive]` structs (140 errors, see [repro-non-exhaustive](mozilla-033/repro-non-exhaustive/README.md)), emits 354 Rust 2024 `E0133` warnings, and is marked experimental by Mozilla. |
| Android (`minSdk 24`, `compileSdk 37`) | OxiKT 1.5.0 / UniFFI `0.32.0` / JNA `5.19.1` | Mozilla `uniffi_bindgen 0.33.0` (stock Kotlin/JNA) | **Track for next major UniFFI bump** | Clean build and full parity without workarounds; **1.70x–3.65x** faster than OxiKT 1.5.0 on Pixel 9 in the 6 of 9 workloads where all 5 pairs agree (`ffiLoadSelected`, `ffiLookupWords` and `ffiTermMeta` are inconclusive), with **2.5x–4.8x** fewer allocations and **-364 KB** native size (drops `liboxikt_runtime.so`), but loses KMP/iOS unified generation and requires a major `tachibana` UniFFI bump (`0.32.0` → `0.33.0`). |
| Desktop JVM (JDK 25) | OxiKT 1.5.0 / UniFFI `0.32.0` / JNA `5.19.1` | `uniffi-bindgen-java 0.5.2` (standard `java.lang.foreign`) | **Retain OxiKT for KMP; consider FFM only for a dedicated JDK 22+ JVM-only artifact** | Real reader speedups (**1.66x–39.5x**, end-to-end tap **2.06x** faster, 57% fewer bytes allocated), but **0.83x** slower on large record batches (`1,000` records), requires `--enable-native-access`, needs a 2-file post-generation patch for `Option<Box<InstallConflict>>`, loses Kotlin defaults/unsigned types/nullability, and JVM publication is not yet part of the mobile SDK release. |

## Test environment and provenance

All raw manifests and samples live locally under `data/evaluation/ffi-benchmark/` (gitignored). Paired validation and
aggregation were verified with `experiments/ffi-benchmark/report.py` (`test_report.py`: 7/7 tests pass).

| Item | Value / SHA-256 (prefix) |
|---|---|
| Commit (`HEAD` during paired runs) | `322bdd04a2f3` (`codex/readme-live-demo`) |
| Rust toolchain | `1.100.0` (`rust-toolchain.toml`, `RUSTUP_TOOLCHAIN` unset) |
| Android hardware | Physical Google Pixel 9 (`tokay`, `arm64-v8a`, Android 17 / API 37, 4 KB pages, build `CP3A.261005.005`, non-rooted unlocked clocks, zero suppressed benchmark errors) |
| Additional Android ART checks | Android 15 emulator (API 35, `arm64-v8a`, `PAGESIZE=16384`); Android 12 emulator (API 31, `arm64-v8a`) |
| Desktop JVM host | macOS Sequoia (`arm64`), JDK `25.0.5.1` (`Java HotSpot(TM) 64-Bit Server VM`), JMH `1.37` (`-prof gc`), `--enable-native-access=ALL-UNNAMED` |
| Android NDK & release Rust flags | NDK `29.0.14206865` (API 24 clang), `-C link-arg=-Wl,-z,max-page-size=16384 -C opt-level=s -C panic=abort`, `lto="thin"`, `codegen-units=1`, AOT `cmd package compile -m speed` |
| Input fixtures | `fixtures/cases.json` (`bb83449620696e4a`), `fixtures/rust-reference.json` (`253e1919186c9319`) |
| Lockfiles & patches | root `Cargo.lock` (`750f02b9bc7f8d75`), `rust-fixture/Cargo.lock` (`a8d4e91cb38546bf`), `bindgen-java/Cargo.lock` (`dc81a97ef6a39f6b`), `mozilla-033/Cargo.lock` (`bbfaa96e969a79ea`), `mozilla-033/uniffi-033.patch` (`daca6a85aa3c8e85`) |
| Shared desktop JVM binaries | `libtachibana_ffi.dylib` (`a1ddb6ca4e77db8c`), `libffi_bench_fixture.dylib` (`556543be5cef9119`) |
| Shared Android 0.32 binary (`android-jna` & `android-panama`) | `lib/arm64-v8a/libtachibana_ffi.so` (`e9889471b971501f`) |
| Android 0.33 binaries | `android-jna-033`: `libtachibana_ffi.so` (`3564d51b8a7b`); `android-jni-033`: `libtachibana_jni_033.so` (`5f1447f9d99e`) |

### Coverage gaps and unavailable lanes

- **Sudachi analyzer-on (`system.dic`):** Unavailable in this environment (no licensed `system.dic` present under `data/`). All reader benchmarks ran with `analyzer_status = unavailable` (analyzer off).
- **Physical Android API 26 hardware:** Not available; pre-API 33 ART behavior for PanamaPort was verified on an Android 12 (API 31) `arm64-v8a` emulator, where `UniffiBackpressureCleaner` already failed with `VerifyError` due to `VarHandle` (API 33+).
- **Thermal throttling handling:** During the initial 5-block Pixel 9 sweep, two runs (`pixel9-p5-android-jna` and `pixel9-disp4`) recorded `thermalThrottleSleepSeconds = 180`. After a >10-minute cooldown, both runs were repeated (`pixel9-p5r-android-jna` and `pixel9-disp4r`) with `thermalThrottleSleepSeconds = 0`. All paired tables below use the 5 clean, zero-throttle alternating pairs.

## Per-platform, per-variant, per-workload results

Metrics keep measurement kinds separate:
- `rust-control` reports individual call latency `p50` / `p95` / `p99` (`n = 500` samples per workload).
- AndroidX Benchmark `1.5.0` reports batch-iteration medians (`50` runs per benchmark per pair) aggregated across `5` alternating pairs (`order_alternated = true`, `thermal_throttled_pairs = 0`).
- JMH reports batch average time per operation (`1` fork, `2` warmup, `3` measurement iterations of `500 ms` per pair) aggregated across `5` alternating pairs (`order_alternated = true`).

### Android (`arm64-v8a`, Pixel 9, Android 17 / API 37)

| Platform | Variant | Workload | Metric kind | Median (µs) | Spread (5 pairs) | Allocs / op | Status / notes |
|---|---|---|---|---:|---:|---:|---|
| Android Pixel 9 | `rust-control` (`LookupSession`) | `resolve` | single-sample p50 (`n=500`) | 31.45 | p95=33.94, p99=58.47 | n/a (native) | Native Rust lower bound |
| Android Pixel 9 | `rust-control` (`LookupSession`) | `load_selected` | single-sample p50 (`n=500`) | 17.58 | p95=17.82, p99=43.17 | n/a (native) | Native Rust lower bound |
| Android Pixel 9 | `rust-control` (`LookupSession`) | `lookup_words` | single-sample p50 (`n=500`) | 52.16 | p95=64.53, p99=81.99 | n/a (native) | Native Rust lower bound |
| Android Pixel 9 | `rust-control` (`LookupSession`) | `lookup_japanese_at` | single-sample p50 (`n=500`) | 23.76 | p95=23.93, p99=45.70 | n/a (native) | Native Rust lower bound |
| Android Pixel 9 | `rust-control` (`LookupSession`) | `term_meta` | single-sample p50 (`n=500`) | 19.21 | p95=19.33, p99=19.49 | n/a (native) | Native Rust lower bound |
| Android Pixel 9 | `rust-control` (`LookupSession`) | `load_resource` | single-sample p50 (`n=500`) | 1.87 | p95=1.91, p99=1.91 | n/a (native) | Native Rust lower bound |
| Android Pixel 9 | `rust-control` (`HostSession`) | `analyze_text` | single-sample p50 (`n=500`) | 0.33 | p95=0.33, p99=0.37 | n/a (native) | Contract v2, no FFI |
| Android Pixel 9 | `rust-control` (`HostSession`) | `load_resource` | single-sample p50 (`n=500`) | 2.44 | p95=2.48, p99=2.52 | n/a (native) | Contract v2, no FFI |
| Android Pixel 9 | `rust-control` (`HostSession`) | `lookup_japanese_at` | single-sample p50 (`n=500`) | 25.11 | p95=25.27, p99=25.55 | n/a (native) | Contract v2, no FFI |
| Android Pixel 9 | `rust-control` (`HostSession`) | `term_meta` | single-sample p50 (`n=500`) | 20.47 | p95=20.67, p99=21.04 | n/a (native) | Contract v2, no FFI |
| Android Pixel 9 | `rust-control` (`HostSession`) | `resolve` | single-sample p50 (`n=500`) | 37.07 | p95=41.63, p99=64.45 | n/a (native) | Contract v2, no FFI |
| Android Pixel 9 | `rust-control` (`HostSession`) | `load_selected` | single-sample p50 (`n=500`) | 25.55 | p95=26.45, p99=49.28 | n/a (native) | Contract v2, no FFI |
| Android Pixel 9 | `rust-control` (`HostSession`) | `lookup_words` | single-sample p50 (`n=500`) | 61.28 | p95=63.52, p99=84.51 | n/a (native) | Contract v2, no FFI |
| Android Pixel 9 | `rust-control` (`HostSession`) | `tap_e2e` | single-sample p50 (`n=500`) | 68.11 | p95=72.39, p99=96.23 | n/a (native) | Resolve + load + release |
| Android Pixel 9 | `android-jna` (OxiKT 1.5.0 / 0.32) | `ffiAnalyzeText` | AndroidX batch median | 60.80 | 30.5% | 343 | Production baseline |
| Android Pixel 9 | `android-jna` (OxiKT 1.5.0 / 0.32) | `ffiLoadResource` | AndroidX batch median | 80.33 | 140.3% | 317 | Production baseline |
| Android Pixel 9 | `android-jna` (OxiKT 1.5.0 / 0.32) | `ffiLookupJapaneseAt` | AndroidX batch median | 93.43 | 9.3% | 356 | Production baseline |
| Android Pixel 9 | `android-jna` (OxiKT 1.5.0 / 0.32) | `ffiTermMeta` | AndroidX batch median | 121.67 | 152.7% | 401 | Production baseline |
| Android Pixel 9 | `android-jna` (OxiKT 1.5.0 / 0.32) | `ffiResolve` | AndroidX batch median | 123.43 | 23.1% | 451 | Production baseline |
| Android Pixel 9 | `android-jna` (OxiKT 1.5.0 / 0.32) | `ffiLoadSelected` | AndroidX batch median | 145.80 | 160.6% | 549 | Production baseline |
| Android Pixel 9 | `android-jna` (OxiKT 1.5.0 / 0.32) | `ffiLookupWords` | AndroidX batch median | 203.50 | 123.3% | 745 | Production baseline |
| Android Pixel 9 | `android-jna` (OxiKT 1.5.0 / 0.32) | `publicTapEndToEnd` | AndroidX batch median | 1803.63 | 29.5% | 1532 | Suspend facade (`1` thread) |
| Android Pixel 9 | `android-jna` (OxiKT 1.5.0 / 0.32) | `publicEmptyTapCleanup` | AndroidX batch median | 966.94 | 10.7% | 773 | Suspend facade (`1` thread) |
| Android Pixel 9 | `android-jna-033` (Mozilla JNA 0.33) | `ffiAnalyzeText` | AndroidX batch median | 16.74 | 8.9% | 72 | **3.65x** vs OxiKT |
| Android Pixel 9 | `android-jna-033` (Mozilla JNA 0.33) | `ffiLoadResource` | AndroidX batch median | 24.42 | 12.4% | 90 | **3.18x** vs OxiKT |
| Android Pixel 9 | `android-jna-033` (Mozilla JNA 0.33) | `ffiLookupJapaneseAt` | AndroidX batch median | 53.32 | 12.4% | 129 | **1.75x** vs OxiKT |
| Android Pixel 9 | `android-jna-033` (Mozilla JNA 0.33) | `ffiTermMeta` | AndroidX batch median | 64.63 | 152.2% | 182 | Inconclusive: paired ratios 0.80x–3.92x, pair 2 slower |
| Android Pixel 9 | `android-jna-033` (Mozilla JNA 0.33) | `ffiResolve` | AndroidX batch median | 71.87 | 8.5% | 168 | **1.70x** vs OxiKT |
| Android Pixel 9 | `android-jna-033` (Mozilla JNA 0.33) | `ffiLoadSelected` | AndroidX batch median | 195.51 | 71.8% | 269 | Inconclusive: paired ratios 0.71x–1.98x, pair 3 slower |
| Android Pixel 9 | `android-jna-033` (Mozilla JNA 0.33) | `ffiLookupWords` | AndroidX batch median | 111.05 | 154.8% | 241 | Inconclusive: paired ratios 0.75x–3.78x, pair 3 slower |
| Android Pixel 9 | `android-jna-033` (Mozilla JNA 0.33) | `publicTapEndToEnd` | AndroidX batch median | 1099.86 | 28.3% | 547 | **1.72x** vs OxiKT |
| Android Pixel 9 | `android-jna-033` (Mozilla JNA 0.33) | `publicEmptyTapCleanup` | AndroidX batch median | 487.85 | 24.7% | 163 | **1.98x** vs OxiKT |
| Android Pixel 9 | `android-jni-033` (Mozilla JNI 0.33*) | `ffiAnalyzeText` | AndroidX batch median | 1.08 | 18.7% | 7 | **15.60x** vs JNA 0.33; **58.01x** vs OxiKT |
| Android Pixel 9 | `android-jni-033` (Mozilla JNI 0.33*) | `ffiLoadResource` | AndroidX batch median | 4.09 | 9.6% | 6 | **6.11x** vs JNA 0.33; **19.43x** vs OxiKT |
| Android Pixel 9 | `android-jni-033` (Mozilla JNI 0.33*) | `ffiLookupJapaneseAt` | AndroidX batch median | 36.16 | 9.9% | 82 | **1.47x** vs JNA 0.33; **2.53x** vs OxiKT |
| Android Pixel 9 | `android-jni-033` (Mozilla JNI 0.33*) | `ffiTermMeta` | AndroidX batch median | 35.68 | 9.2% | 87 | **1.81x** vs JNA 0.33; **3.63x** vs OxiKT |
| Android Pixel 9 | `android-jni-033` (Mozilla JNI 0.33*) | `ffiResolve` | AndroidX batch median | 55.32 | 9.9% | 120 | **1.29x** vs JNA 0.33; **2.23x** vs OxiKT |
| Android Pixel 9 | `android-jni-033` (Mozilla JNI 0.33*) | `ffiLoadSelected` | AndroidX batch median | 58.77 | 9.4% | 230 | **3.33x** vs JNA 0.33; **2.49x** vs OxiKT |
| Android Pixel 9 | `android-jni-033` (Mozilla JNI 0.33*) | `ffiLookupWords` | AndroidX batch median | 95.10 | 9.1% | 221 | **1.21x** vs JNA 0.33; **2.14x** vs OxiKT |
| Android Pixel 9 | `android-jni-033` (Mozilla JNI 0.33*) | `publicTapEndToEnd` | AndroidX batch median | 595.64 | 12.9% | 417 | **1.65x** vs JNA 0.33; **2.84x** vs OxiKT |
| Android Pixel 9 | `android-jni-033` (Mozilla JNI 0.33*) | `publicEmptyTapCleanup` | AndroidX batch median | 171.71 | 47.6% | 62 | **3.35x** vs JNA 0.33; **6.04x** vs OxiKT |
| Android Pixel 9 | `android-panama` (`Core:v0.1.5`) | All reader workloads | failed (crash) | — | — | — | `SIGSEGV (SEGV_MAPERR)` in `libart.so` (`DexFile.openInMemoryDexFiles` ← `JavaNioAccess.<clinit>`) on API 37 |
| Android API 31 (emu) | `android-panama` (`Core:v0.1.5`) | All reader workloads | failed (verify) | — | — | — | `VerifyError` in `UniffiBackpressureCleaner$CleanableRef.clean()` (`VarHandle` requires API 33+) |
| Android API 35 16KB (emu) | `android-panama` (`Core:v0.1.5`) | `BridgeParityTest` | parity only | — | — | — | Passed unminified + R8 minified + tamper rejection (non-hardware emulator; no hardware timing claimed) |

\* `android-jni-033` required stripping `#[non_exhaustive]` in the disposable `build/engine-src/` copy to bypass upstream `E0639` on external structs.
Note on Android unlocked-clock variance: On non-rooted Pixel 9, occasional runs of JNA variants migrated to a lower-frequency core cluster. Run-to-run spread exceeds 100% on 4 `android-jna` workloads and 2 `android-jna-033` workloads; `android-jni-033` stayed within 9–48%. A speedup counts as conclusive only when the candidate is faster in all 5 pairs; every `android-jni-033` comparison meets this, `android-jna-033` vs OxiKT fails it on 3 workloads.

### Android cold start and packaging (`arm64-v8a`, Pixel 9)

Cold-start medians across 15 fresh-process samples per variant (3 per pair × 5 pairs):

| Variant | `library_load` (ms) | `engine_open` (ms) | `first_lookup` (ms) | `total_cold` (ms) | `arm64-v8a` engine + transport `.so` | Bench APK size |
|---|---:|---:|---:|---:|---:|---:|
| `android-jna` (OxiKT 1.5.0 / 0.32) | 13.33 | 5.74 | 5.75 | 1644.0 | 6,999,128 B (`libtachibana_ffi` + `liboxikt_runtime` + `libjnidispatch`) | 47,544,087 B (3 ABIs) |
| `android-jna-033` (Mozilla JNA 0.33) | 17.24 | 3.67 | 5.07 | 1653.5 | 6,634,864 B (`libtachibana_ffi` + `libjnidispatch`) | 33,458,033 B (`arm64-v8a`) |
| `android-jni-033` (Mozilla JNI 0.33) | **3.26** | 5.16 | 6.20 | 1646.3 | **6,515,736 B** (`libtachibana_jni_033` only) | 33,230,094 B (`arm64-v8a`) |
| `android-panama` (`Core:v0.1.5`) | crashed (API 37) | — | — | — | 6,471,496 B (`libtachibana_ffi` only, bit-for-bit match with `android-jna`) | n/a (adds 8 PanamaPort DEX artifacts) |

Bench APK sizes are not comparable across rows: the `android-jna` APK packages three ABIs, the 0.33 variants only `arm64-v8a`. Compare the per-ABI `.so` column instead.

All tested Android APKs (`android-jna`, `android-jna-033`, `android-jni-033`, `android-panama`) passed `zipalign -c -P 16 4` and `0x4000` ELF `LOAD` alignment checks on `arm64-v8a`.

### Desktop JVM (JDK `25.0.5.1`, macOS `arm64`, 5 alternating JMH pairs)

Both variants loaded the exact same `libtachibana_ffi.dylib` (`a1ddb6ca4e77db8c`) and `libffi_bench_fixture.dylib` (`556543be5cef9119`).

| Platform | Workload | `rust-control` p50 (µs) | `jvm-jna` avg (µs) | `jvm-jna` spread | `jvm-jna` B/op | `jvm-ffm` avg (µs) | `jvm-ffm` spread | `jvm-ffm` B/op | Speedup (JNA/FFM) |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|
| macOS arm64 / JDK 25 | `readerGenAnalyzeText` | 0.12 | 19.729 | 3.9% | 10,040 | 0.498 | 3.4% | 1,329 | **39.49x** |
| macOS arm64 / JDK 25 | `readerGenLoadResource` | 1.21 | 22.990 | 10.3% | 10,925 | 2.267 | 12.6% | 1,329 | **10.04x** |
| macOS arm64 / JDK 25 | `readerGenResolveAndRelease` | 16.38 | 63.120 | 5.9% | 25,915 | 23.785 | 2.1% | 8,848 | **2.64x** |
| macOS arm64 / JDK 25 | `readerGenTermMeta` | 10.04 | 36.595 | 15.6% | 14,562 | 13.950 | 3.4% | 6,591 | **2.62x** |
| macOS arm64 / JDK 25 | `readerGenLookupJapaneseAt` | 11.29 | 37.385 | 6.4% | 14,464 | 14.826 | 6.6% | 5,495 | **2.54x** |
| macOS arm64 / JDK 25 | `readerGenLoadSelected` | 11.71 | 45.092 | 2.5% | 21,606 | 19.238 | 5.7% | 13,745 | **2.30x** |
| macOS arm64 / JDK 25 | `readerKotlinTapEndToEnd` | 29.50 | 163.480 | 9.3% | 54,803 | 79.460 | 9.8% | 23,771 | **2.06x** |
| macOS arm64 / JDK 25 | `readerGenLookupWords` | 27.79 | 63.281 | 8.3% | 19,708 | 37.555 | 4.0% | 13,361 | **1.66x** |
| macOS arm64 / JDK 25 | `synthNoop` | — | 3.407 | 8.6% | 1,999 | 0.006 | 2.0% | 0 | **535.03x** |
| macOS arm64 / JDK 25 | `synthAddI64` | — | 3.979 | 11.4% | 1,976 | 0.007 | 3.9% | 0 | **595.71x** |
| macOS arm64 / JDK 25 | `synthHandleLifecycle` | — | 14.268 | 5.2% | 7,872 | 0.063 | 2.0% | 144 | **225.09x** |
| macOS arm64 / JDK 25 | `synthEchoString16` | — | 14.796 | 9.6% | 7,874 | 0.397 | 9.7% | 1,425 | **39.05x** |
| macOS arm64 / JDK 25 | `synthEchoRecords1` | — | 16.076 | 10.1% | 9,082 | 1.081 | 7.0% | 3,313 | **15.29x** |
| macOS arm64 / JDK 25 | `synthPrebuiltString256` | — | 11.959 | 20.9% | 9,254 | 1.147 | 2.9% | 3,913 | **10.41x** |
| macOS arm64 / JDK 25 | `synthEchoString256` | — | 17.762 | 12.0% | 11,561 | 2.291 | 21.6% | 6,706 | **7.62x** |
| macOS arm64 / JDK 25 | `synthEchoBytes1K` | — | 18.299 | 14.0% | 9,311 | 3.089 | 3.9% | 1,626 | **5.92x** |
| macOS arm64 / JDK 25 | `synthChecksumString256` | — | 11.281 | 9.4% | 5,165 | 2.631 | 10.0% | 2,825 | **4.28x** |
| macOS arm64 / JDK 25 | `synthEchoString4096` | — | 39.147 | 12.8% | 63,904 | 32.495 | 4.2% | 92,203 | **1.21x** |
| macOS arm64 / JDK 25 | `synthEchoBytes64K` | — | 176.951 | 5.0% | 72,908 | 167.004 | 3.0% | 66,249 | **1.05x** |
| macOS arm64 / JDK 25 | `synthEchoRecords1000` | — | 496.804 | 10.4% | 1,271,483 | 592.851 | 8.1% | 2,087,744 | **0.83x** (slower) |

## Sensitivity checks

### Release `panic=abort` vs `panic=unwind`

Measured on `libtachibana_ffi.so` across all 3 Android ABIs (`-C opt-level=s`, `lto="thin"`, `codegen-units=1`, `max-page-size=16384`, stripped with NDK `llvm-strip --strip-unneeded`), plus runtime crash check in a disposable UniFFI test APK on Pixel 9 invoking a test-only `panic!("intentional_test_only_panic")`:

| ABI | `panic=abort` stripped | `panic=unwind` stripped | Delta (`unwind - abort`) | `panic=abort` unstripped | `panic=unwind` unstripped |
|---|---:|---:|---:|---:|---:|
| `arm64-v8a` | 6,468,104 B | 6,992,768 B | **+524,664 B (+8.1%)** | 12,932,072 B | 13,907,952 B |
| `armeabi-v7a` | 5,126,084 B | 5,472,964 B | **+346,880 B (+6.8%)** | 10,850,160 B | 11,452,040 B |
| `x86_64` | 7,185,224 B | 7,718,464 B | **+533,240 B (+7.4%)** | 13,106,024 B | 13,960,008 B |

Runtime behavior on Pixel 9:
- **`panic=unwind`:** UniFFI catches the Rust panic and delivers `uniffi.panic_probe.InternalException: intentional_test_only_panic` into Kotlin `try/catch`; the process survives (`OK (1 test)`).
- **`panic=abort`:** Immediate native abort (`Fatal signal 6 (SIGABRT)`, `Abort message: 'intentional_test_only_panic'`); Kotlin cannot catch it and the app process terminates.

Trade-off: keeping `panic=abort` in production saves ~347–533 KB per ABI (~1.4 MB across 3 ABIs) and relies on `#![forbid(unsafe_code)]` + `Error`/`?` discipline so external inputs never panic; switching to `panic=unwind` is a ~7–8% per-ABI size cost if host apps require Kotlin-catchable panic containment.

### R8 minification and dispatcher concurrency (Pixel 9, `android-jna`, `thermal=0`)

- **R8 minification (`pixel9-r8-on` vs `pixel9-p5r-android-jna`, declared `build_settings.r8_minify`; one unpaired run, order not alternated):** Warm FFI latencies are neutral within normal run-to-run variation (`0.88x–1.02x` across all 7 `ffi*` calls; `ffiResolve` 110.7 vs 125.3 µs, `ffiLoadSelected` 127.1 vs 127.4 µs, `ffiLookupWords` 170.4 vs 173.7 µs). All minified variants (`android-jna`, `android-jna-033`, `android-jni-033`, and `android-panama` on API 35) passed full parity, cancellation, and error-correlation checks.
- **Dispatcher thread pool (`pixel9-disp4r` with `4` threads vs `pixel9-p5r-android-jna` with `1` thread, declared `build_settings.dispatcher_threads`; one unpaired run, order not alternated):** Direct `ffi*` calls stay flat (`0.86x–1.00x`), while sequential coroutine taps slow down (`publicTapEndToEnd` **1662 µs → 3498 µs**, `0.47x`; `publicEmptyTapCleanup` **1050 µs → 1910 µs**, `0.55x`) due to thread-pool wakeup and core migration. Cancellation remains independent of blocked workers (verified by `CancellationTest` and the 32× undelivered cancellation + 33rd resolution replay inside `BridgeParityTest`).

## Facade handoff cost (Pixel 9, Task 8)

Question: why a public suspend tap costs several times more than the FFI calls inside it. The tap is
`session.resolve("🍣食べました", 2u).use { it.loadWords(it.words) }`. Each suspend call enters `withContext(dispatcher)`
in `NativeCall.kt`, so the tap switches to the worker and back twice. Raw data lives under
`data/evaluation/ffi-benchmark/handoff-8-*`; `thermal_status_end` and `thermalThrottleSleepSeconds` were 0 in every run.

### Tight benchmark loop (AndroidX Benchmark, `status=speed`, single-thread executor)

| Workload | Dispatches to worker | Median of 5 runs (µs) | Range (µs) |
|---|---:|---:|---:|
| `ffiResolve` + `ffiLoadSelected`, direct | 0 | 238 | 237–243 |
| `publicTapSingleHop`, one `withContext` around the tap | 1 | 519 | 501–545 |
| `publicTapEndToEnd`, current usage | 2 | 1916 | 1769–2491 |

`verifyDispatchCounts` checks the dispatch counts outside the timed loop. Runs: `handoff-8-1-run{1..5}`.
A Perfetto trace of 50 taps (`handoff-8-2-trace1`) shows wake-to-run latency of 41.5 µs p50 and 65.5 µs p95 per
handoff, 168 µs per tap. That is about 10% of the gap. The worker ran on mid cores at 600–730 MHz.

### Spaced taps from `Dispatchers.Main` (`TapOnMainTest`, release, R8 off, `status=speed`)

100 taps per variant and UI state, 300–500 ms apart (seed 83), alternating order, SDK default dispatcher.
Variant A is the current usage; variant B wraps the same calls in one `withContext(Dispatchers.IO)`.
Paired A − B is computed per round from `taps-main.json`.

| UI | A p50 (µs) | B p50 (µs) | Paired A − B p50 (µs) | Rounds where A is slower |
|---|---:|---:|---:|---:|
| Redraws every frame | 12461–13523 | 9115–10961 | 2822–3571 | 79–90% |
| Idle | 7209–7716 | 6373–6892 | 881–1241 | 66% |

Ranges cover `handoff-8-3-speed-run1` and `-run2`. Earlier runs at `status=verify` (`handoff-8-3-run1`, `-run2`)
gave the same picture, so AOT compilation does not explain the cost.

The trace of 60 variant-A taps with rendering (`handoff-8-3-speed-trace1`) shows:

- The resume on Main after `resolve` waits 1403 µs p50 when Main is inside `Choreographer#doFrame` (30 of 60 taps)
  and 227 µs otherwise.
- The worker runs on CPU for 6447 µs p50 per tap, against 238 µs for the same FFI work in the tight loop. It starts on
  little or mid cores (33 and 27 taps), never on the big core, at 955 MHz p50.

### Conclusion

- Each extra handoff from Main costs about 1 ms on an idle UI and about 3 ms while the UI renders. Main queue delay
  behind frame work causes most of the rendering-case difference.
- The SDK README documents the single-`withContext` pattern. A single-dispatch tap API would save the same time
  without caller discipline; it changes the public API and needs a separate API and ABI decision.
- The largest cost is still unexplained: 6.4 ms of worker CPU time per spaced tap. Low clocks and small cores account
  for at most about 3x. Cold caches after 300–500 ms of idle are a hypothesis, not a measurement. Callstack sampling
  (Perfetto `linux.perf`) would split this time between Rust and the Kotlin/JNA layer.

## Generator bugs, non-SDK dependencies, and ergonomic costs

1. **`uniffi-bindgen-kotlin-jni 0.33.0` (Mozilla JNI):**
   - **Blocker (`E0639`):** Generates struct-literal construction (`::tachibana::contract::* { ... }`) in the external JNI scaffolding crate, which Rust rejects for external `#[non_exhaustive]` structs (140 errors across `tachibana::contract`). Minimal 2-crate reproducer: [repro-non-exhaustive](mozilla-033/repro-non-exhaustive/README.md).
   - **Rust 2024 compatibility:** Emits 354 `E0133` (`unsafe_op_in_unsafe_fn`) warnings in generated scaffolding.
   - **Maturity:** Marked experimental in Mozilla UniFFI 0.33.0.
2. **`uniffi-bindgen-java 0.5.0` / `0.5.2` (JVM FFM & Android PanamaPort):**
   - **0.5.0 build failure:** Fails to compile against `uniffi_bindgen 0.32.0` (`toml 0.9` vs `1.2` mismatch in `uniffi_bindgen::interface::rename`). Version `0.5.2` + `uniffi_bindgen 0.32.2` compiles cleanly against unmodified `0.32.0` binaries.
   - **External `Option<Box<T>>` bug:** Omits the `uniffi.tachibana.` package import for `Option<Box<InstallConflict>>` in `FfiException.java` and `FfiConverterOptionalTypeInstallConflict.java` (worked around via 2-file post-generation patch).
   - **Android `android = true` `VarHandle` bug:** Blindly string-replaces `java.lang.invoke.VarHandle` → `com.v7878.invoke.VarHandle`, breaking `UniffiBackpressureCleaner.java:63` (`MethodHandles.lookup().findVarHandle` returns `java.lang.invoke.VarHandle`, which also fails ART verification on API < 33 with `VerifyError`).
   - **Kotlin ergonomics:** Maps Rust `u32`/`u64` to signed `int`/`long`; drops Kotlin default arguments (all 14 `JapaneseLookupOptions` and 8 `ResolveRequest` fields must be passed explicitly); omits nullability annotations by default.
3. **PanamaPort (`io.github.vova7878.panama:Core:v0.1.5`):**
   - **Android 17 ART crash:** `SIGSEGV (SEGV_MAPERR)` in `libart.so` (`nterp_helper` ← `dalvik.system.DexFile.openInMemoryDexFiles` ← `com.v7878.unsafe.DexFileUtils.openDexFile` ← `JavaNioAccess.<clinit>`) on Pixel 9 (both AOT `speed` and `verify`).
   - **Non-SDK / hidden-API dependencies:** Pulls `panama:Unsafe`, `panama:LLVM`, `panama:VarHandles`, `SunUnsafeWrapper` (triggers D8 invalid stack-map warning), `DexFile` (in-memory DEX synthesis), `AndroidMisc`, `SunCleanerStub`, and `R8Annotations`.
   - **API 24–25 gap:** Requires `minSdk 26`, forcing any `minSdk 24` SDK to ship and maintain a second JNA transport anyway.

## Reproducing

```sh
python3 -m unittest discover -s experiments/ffi-benchmark -p "test_report.py" -v
experiments/ffi-benchmark/run rust-control --verify
experiments/ffi-benchmark/run jvm-jna --verify && experiments/ffi-benchmark/run jvm-ffm --verify
experiments/ffi-benchmark/run android-jna --verify
experiments/ffi-benchmark/run android-jna-033 --verify --minify
experiments/ffi-benchmark/run android-jni-033 --verify --minify
experiments/ffi-benchmark/run android-panama --verify --minify   # passes on API 35; fails on API 31 & API 37
experiments/ffi-benchmark/run android-jna --measure --run-id handoff-8-1-run1
# Consumer app: build with -PappMinify=false, then compile it with speed before measuring.
adb shell cmd package compile -m speed -f io.github.ilyankin.consumer
adb shell am instrument -w -e tapOnMain true -e class io.github.ilyankin.consumer.TapOnMainTest#tapsFromMain io.github.ilyankin.consumer.test/androidx.test.runner.AndroidJUnitRunner
uv run --with perfetto python experiments/ffi-benchmark/analysis/handoff_8_3.py samples <run-dir>
```
