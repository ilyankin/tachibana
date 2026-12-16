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
experiments/ffi-benchmark/run rust-control --measure
# Optional licensed Sudachi run:
experiments/ffi-benchmark/run rust-control --measure --sudachi /path/to/system.dic
```

### Android OxiKT/JNA baseline (`android-jna`)

```sh
experiments/ffi-benchmark/run android-jna --verify --tamper-span    # must fail
experiments/ffi-benchmark/run android-jna --verify
experiments/ffi-benchmark/run android-jna --measure
# Optional licensed Sudachi run (directory must contain only system.dic):
experiments/ffi-benchmark/run android-jna --measure --sudachi-dir /private/sudachi-dir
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
