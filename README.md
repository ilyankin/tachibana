# Tachibana

[![crates.io](https://img.shields.io/crates/v/tachibana.svg)](https://crates.io/crates/tachibana)
[![npm](https://img.shields.io/npm/v/%40ilyankin%2Ftachibana.svg)](https://www.npmjs.com/package/@ilyankin/tachibana)
[![docs.rs](https://docs.rs/tachibana/badge.svg)](https://docs.rs/tachibana)
[![CI](https://github.com/ilyankin/tachibana/actions/workflows/ci.yml/badge.svg)](https://github.com/ilyankin/tachibana/actions/workflows/ci.yml)
[![License](https://img.shields.io/crates/l/tachibana.svg)](#license)

Tachibana is an offline Rust engine for Japanese dictionary lookup. It imports Yomitan v3
dictionaries into SQLite and finds the dictionary form, reading, and source span of a word
at a position in Japanese text.

Tap **食** in 食べました:

```text
highlight: 0..15 «食べました»

#1 食べる [たべる] 0..15 «食べました»
    食べました → 食べる (PolitePast, v1)
```

[Use from Rust](#use-from-rust) · [Use from the browser (npm)](#use-from-the-browser-npm) ·
[CLI quickstart](#cli-quickstart) · [Kotlin and Swift](docs/migration-v2.md#kotlin-and-swift-adapter-example) ·
[Migrating to 2.0](docs/migration-v2.md)

Upgrading from 1.x? Keep your existing dictionary directory. Tachibana 2.0 changes the
reader API and host contract while keeping the SQLite schema. See the
[release notes](CHANGELOG.md#200) for breaking changes and known highlighting limits.

## Use from Rust

From your Cargo project, add Tachibana with Rust 1.100 or newer.

```sh
cargo add tachibana@2.0.0
```

Save a [Jitendex for Yomitan](https://jitendex.org/pages/downloads.html) ZIP as
`dictionary.zip` in the project directory. Run this example there to import it
into `data/dictionaries` and print `食べる [たべる]`. For subsequent lookups,
open the existing installation with `Engine::open`.

```rust,no_run
use tachibana::{Catalog, Engine, ImportOptions};

fn main() -> Result<(), tachibana::Error> {
    let store = "data/dictionaries";
    Catalog::open(store)?.import_file("dictionary.zip", &ImportOptions::default())?;
    let session = Engine::open(store)?.session()?;
    let loaded = session.at_utf16("食べました。", 0).load()?;

    if let Some(entry) = loaded.first() {
        println!("{} [{}]", entry.word().term(), entry.word().reading());
    }
    Ok(())
}
```

See [`examples/`](examples/) for lazy loading, prepared passages, morphology, custom analyzers,
multiple dictionaries, and decision diagnostics.

## Use from the browser (npm)

Install the prebuilt WebAssembly package (OPFS SQLite without COOP/COEP headers, Dedicated Web
Worker, transparent multi-tab coordination, TypeScript declarations, and optional Sudachi):

```sh
npm install @ilyankin/tachibana
```

```ts
import { Tachibana } from "@ilyankin/tachibana";

// zipFile is a Yomitan v3 term dictionary selected in a file input.
const db = await Tachibana.open();
await db.install(zipFile); // Skip this step on later visits to the same OPFS store.

const result = await db.lookupWords({ text: "食べました", position: 0 });
console.log(result.words[0]?.term); // "食べる"
await db.close();
```

See the [`@ilyankin/tachibana` README](packages/tachibana/README.md)
for lazy `resolve`/`loadSelected`/`releaseResolution` loading, Vite setup, multi-tab events,
installed frequency ranking, and chunked Sudachi OPFS caching.

## CLI quickstart

Download the prebuilt `tachibana` archive for your platform from
[Tachibana 2.0.0](https://github.com/ilyankin/tachibana/releases/tag/v2.0.0).
The CLI includes Sudachi support. Supply your own `system.dic` to enable it.
Alternatively, install from source with
[Rust 1.100.0](rust-toolchain.toml):

```sh
cargo install --git https://github.com/ilyankin/tachibana --tag v2.0.0 --locked --features sudachi tachibana-cli
```

Download the **Jitendex for Yomitan** ZIP from the [Jitendex downloads page](https://jitendex.org/pages/downloads.html)
and save it as `data/jitendex-yomitan.zip` (any Yomitan v3 ZIP with an entry for `食べる` works).

```sh
tachibana import data/jitendex-yomitan.zip data/readme-demo
tachibana --quiet reader data/readme-demo 0 '食べました。'
```

The first command creates a SQLite installation in `data/readme-demo`. The second resolves and
loads dictionary words at UTF-8 byte offset `0` using that installation. See the
[CLI reference](docs/cli.md) for JSON output and `--explain`, and
[context ranking](docs/api.md#context-ranking) for Sudachi setup.

## Documentation

| Topic | Guide |
|---|---|
| Rust API and Cargo features | [Rustdoc](https://docs.rs/tachibana/2.0.0/tachibana/), [API guide](docs/api.md) |
| Upgrading clients and host bindings | [Migration to 2.0](docs/migration-v2.md), [Host contract](docs/api.md#host-contract) |
| Installations and snapshots | [Storage](docs/storage.md) |
| WebAssembly and browser npm package | [`@ilyankin/tachibana`](packages/tachibana/README.md), [Platforms](docs/platforms.md) |
| Reader behavior and known limitations | [Rule inventory](docs/evaluation/reader-rules.md), [Highlight regressions](docs/evaluation/reader-lexical-cleanup.md) |
| Tests and lookup quality | [Tests and CI](tests/README.md), [Evaluation](docs/evaluation/README.md) |
| Contributing | [AGENTS.md](AGENTS.md), [Engine rules](docs/engine-principles.md), [Architecture decisions](docs/decisions/README.md) |
| Sudachi | [Adapter crate](crates/tachibana-sudachi), [Vendored source and patches](third_party/sudachi-rs/README.md) |

## License

Tachibana is available under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE).
See the [third-party notices](THIRD_PARTY_NOTICES.md) and [Jitendex dictionary terms](https://jitendex.org/pages/legal.html).
