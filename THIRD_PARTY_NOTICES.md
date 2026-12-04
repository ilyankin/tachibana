# Third-Party Notices and Data Attribution

`jp-dictionary` is dual-licensed under `MIT OR Apache-2.0` (`LICENSE-MIT`, `LICENSE-APACHE`).
This repository also incorporates third-party data, patches, and Rust crate dependencies subject to their respective licenses.

## 1. Embedded Runtime Data (compiled into `jp-dictionary`)

- **`kanji-processor` (`1.0.2`)** — MIT License, Copyright (c) 2024 Lyroxide.
  - Used in [`src/language/kanji_variants.rs`](src/language/kanji_variants.rs).
  - License text: [`third_party/kanji-variants/kanji-processor-LICENSE`](third_party/kanji-variants/kanji-processor-LICENSE).
- **Unicode Character Database / Unihan (`18.0`, `kJapaneseNewVariant`)** — Unicode License v3, Copyright (c) 1991-2026 Unicode, Inc.
  - Used in [`src/language/kanji_variants.rs`](src/language/kanji_variants.rs).
  - License text: [`third_party/kanji-variants/unicode-license.txt`](third_party/kanji-variants/unicode-license.txt).

## 2. Modified Upstream Dependencies

- **`WorksApplications/sudachi.rs`** (`Apache-2.0`, used only by the `jp-dictionary-sudachi` crate, not by the published library)
  - A copy of commit `1c21940` with the patches `0001-android-and-32-bit-targets.patch` and `0002-wasm32.patch` applied lives in [`third_party/sudachi-rs/`](third_party/sudachi-rs/README.md), together with its `LICENSE`.
  - The patches adapt plugin loading and 32-bit/WASM targets for Android and `wasm32-unknown-unknown`; the changed lines are marked `jp-dictionary:`, and the original copyright and Apache-2.0 terms are kept.

## 3. Test and Reference Data (not compiled into the library)

- **`j-unimorph` (`paradigms.tsv`)** — Creative Commons Attribution 4.0 International (`CC-BY-4.0`).
  - Used only in integration tests ([`tests/paradigms.rs`](tests/paradigms.rs)) and fixture scripts ([`scripts/junimorph-fixture.py`](scripts/junimorph-fixture.py)).
  - License text and provenance: [`third_party/j-unimorph/LICENSE.txt`](third_party/j-unimorph/LICENSE.txt), [`third_party/j-unimorph/README.md`](third_party/j-unimorph/README.md).

## 4. Cargo Crate Dependencies

Runtime and optional feature dependencies are declared in [`Cargo.toml`](Cargo.toml) and pinned in [`Cargo.lock`](Cargo.lock), including:

- Permissive `MIT` / `Apache-2.0` crates (`rusqlite`, `serde`, `serde_json`, `sha2`, `structured-zstd`, `zip`, `unicode-normalization`, `uuid`, `tempfile`, `tsify`, `wasm-bindgen`, etc.; `clap` only in the `jpdict` CLI).
- `BSD-3-Clause` / `BSD-2-Clause` (`zstd` / `zstd-safe` / `zstd-sys`, enabled by the `zstd-c` feature, which is on by default).
- `Zlib` (`foldhash`, `zlib-rs`) and `ISC` (`libloading` via Sudachi in `jp-dictionary-sudachi` on non-WASM targets).
- `MPL-2.0` (`uniffi`, enabled only by the optional `uniffi` feature; file-level weak copyleft covering the UniFFI crate files).

When distributing compiled binaries, WebAssembly bundles, or applications that enable the corresponding features, retain the applicable third-party copyright and license notices (for example via `cargo-about` / `cargo-license` or your application's Open Source Licenses screen).
External Yomitan dictionaries and Sudachi UniDic dictionary files (`system.dic`) loaded at runtime are governed by their own licenses.
