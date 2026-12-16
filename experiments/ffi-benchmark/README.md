# FFI transport benchmark harness

Run all commands from the repository root. Experimental fixtures, bindings, and measurement harnesses
live under `experiments/ffi-benchmark/` and stay out of the published `io.github.ilyankin:tachibana-kmp`
artifacts. Raw results and run manifests are written under `data/evaluation/ffi-benchmark/<run-id>/`
(gitignored).

## Prerequisites

1. Publish the mobile KMP artifacts to the local test repository before running `android-jna`:

   ```sh
   packages/kmp/gradlew -p packages/kmp -PmobileOnly=true -PreleaseBuild=true \
     publishKotlinMultiplatformPublicationToBridgeTestRepository \
     publishAndroidPublicationToBridgeTestRepository \
     publishIosArm64PublicationToBridgeTestRepository \
     publishIosSimulatorArm64PublicationToBridgeTestRepository
   ```

2. Connect a physical `arm64-v8a` Android device with USB debugging enabled for baseline hardware
   measurements. Pass `--allow-emulator` only for non-hardware smoke verification of the harness.

## Commands

### Rust native (`LookupSession`) and `HostSession` controls

```sh
experiments/ffi-benchmark/run rust-control --verify
experiments/ffi-benchmark/run rust-control --verify --tamper-span   # must fail
experiments/ffi-benchmark/run rust-control --measure --repeat 2     # measures run-to-run noise
# Optional licensed Sudachi run:
experiments/ffi-benchmark/run rust-control --measure --sudachi /path/to/system.dic
```

### Desktop JVM comparison (`jvm-jna` vs `jvm-ffm`, JDK 25 + JMH)

Both variants execute `jvm/src/jmh/java/BridgeBenchmark.java` in separate JVM processes with
`--enable-native-access=ALL-UNNAMED` against the exact same hashed release native binaries
(`libtachibana_ffi` and `libffi_bench_fixture`).

```sh
experiments/ffi-benchmark/run jvm-jna --verify
experiments/ffi-benchmark/run jvm-ffm --verify
experiments/ffi-benchmark/run jvm-jna --measure
experiments/ffi-benchmark/run jvm-ffm --measure
```

Notes on Java FFM generator compatibility:
- `uniffi-bindgen-java 0.5.0` fails to compile against `uniffi_bindgen 0.32.0` due to a `toml 0.9`
  vs `toml 1.x` type mismatch in `uniffi_bindgen::interface::rename`. `0.5.2` (with
  `uniffi_bindgen 0.32.2`) compiles and passes wire checksums against our unmodified `0.32.0`
  libraries.
- `uniffi-bindgen-java 0.5.2` omits the `uniffi.tachibana.` external package qualifier for
  `Option<Box<InstallConflict>>` in `FfiException.java` and
  `FfiConverterOptionalTypeInstallConflict.java`; `run` applies a narrow two-file import patch
  and records it in `manifest.json`.
- Java FFM maps Rust unsigned integers (`u32`/`u64`) to signed `int`/`long`, omits Kotlin default
  arguments (all 14 fields of `JapaneseLookupOptions` and all 8 fields of `ResolveRequest` must be
  passed explicitly), and emits unannotated nullable references by default.

### Android OxiKT/JNA baseline (`android-jna`), Mozilla UniFFI 0.33 (`android-jna-033`, `android-jni-033`), and PanamaPort (`android-panama`)

```sh
experiments/ffi-benchmark/run android-jna --verify --tamper-span    # must fail
experiments/ffi-benchmark/run android-jna --verify
experiments/ffi-benchmark/run android-jna --measure
experiments/ffi-benchmark/run android-jna-033 --verify --minify
experiments/ffi-benchmark/run android-jni-033 --verify --minify
experiments/ffi-benchmark/run android-panama --verify --minify
# Optional licensed Sudachi run (directory must contain only system.dic):
experiments/ffi-benchmark/run android-jna --measure --sudachi-dir /private/sudachi-dir
```

### Paired reporting and decision

See [results.md](results.md) for the recorded Pixel 9 + JDK 25 paired measurements, sensitivity checks,
upstream generator bugs, and per-platform transport decision.

```sh
python3 -m unittest discover -s experiments/ffi-benchmark -p "test_report.py" -v
python3 experiments/ffi-benchmark/report.py --pair RUN_A1 RUN_B1 --pair RUN_A2 RUN_B2 ...
```

## Fixture scope

`fixtures/cases.json` pins:
- Synthetic boundary cases in `rust-fixture/` (`noop`, `add_i64`, strings of 16/256/4,096 code points
  with Japanese and emoji, byte arrays of 1 KiB/64 KiB/1 MiB, batches of 1/1,000/10,000 records,
  and opaque handle creation/release).
- Deterministic reader cases (`emoji_verb`, `sentence_verb`, `multi_reading`, `large_articles`,
  `empty_emoji`, `styles.css` resource, `term_meta`, `analyze_text`, `lookup_japanese_at`).
- Unavailable analyzer-on cases are explicitly recorded in each run's `manifest.json` when no
  licensed `system.dic` is supplied.
