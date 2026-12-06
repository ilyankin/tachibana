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
0..15: 食べました → 食べる [たべる]
    食べました → 食べる (PolitePast, v1)
```

[Use from Rust](#use-from-rust) · [Use from the browser (npm)](#use-from-the-browser-npm) ·
[CLI quickstart](#cli-quickstart) · [Kotlin and Swift](https://github.com/ilyankin/tachibana/blob/v1.0.2/docs/api.md#host-contract)

## Use from Rust

From your Cargo project, add Tachibana with Rust 1.100 or newer.

```sh
cargo add tachibana@1.0.2
```

Save a [Jitendex for Yomitan](https://jitendex.org/pages/downloads.html) ZIP as
`dictionary.zip` in the project directory. Run this example there to import it
into `data/dictionaries` and print `食べる [たべる]`. For subsequent lookups,
open the existing installation with `Engine::open`.

```rust,no_run
use tachibana::{CancellationToken, Engine, ImportOptions, Importer, JapaneseLookupOptions, Utf8Offset};

fn main() -> Result<(), tachibana::Error> {
    let store = "data/dictionaries";
    Importer::open(store)?.import_file("dictionary.zip", &ImportOptions::default())?;
    let session = Engine::open(store)?.session()?;
    let text = "食べました。";
    let found = session.lookup_japanese_at(
        text,
        Utf8Offset::new(text, 0)?,
        &JapaneseLookupOptions::default(),
        &CancellationToken::default(),
    )?;

    if let Some(hit) = found.hits.first() {
        let entry = session.load_article(&hit.hit.entry)?;
        println!("{} [{}]", entry.term(), entry.reading());
    }
    Ok(())
}
```

## Use from the browser (npm)

Install the prebuilt WebAssembly package (OPFS SQLite without COOP/COEP headers, Dedicated Web
Worker, transparent multi-tab coordination, TypeScript declarations, and optional Sudachi):

```sh
npm install @ilyankin/tachibana
```

```ts
import { Tachibana } from "@ilyankin/tachibana";

const db = await Tachibana.open();
await db.install(zipFile);

const result = await db.lookupReaderCards({ text: "食べました", position: 0 });
console.log(result.cards[0]?.word.term); // "食べる"
```

See the [`@ilyankin/tachibana` README](https://github.com/ilyankin/tachibana/blob/main/packages/tachibana/README.md)
for Vite setup, multi-tab events, installed frequency ranking, and chunked Sudachi OPFS caching.

## CLI quickstart

Download the prebuilt `tachibana` archive for your platform from
[GitHub Releases](https://github.com/ilyankin/tachibana/releases/tag/v1.0.2) (includes
Sudachi context ranking; no Rust toolchain required). Or install from source with
[Rust 1.100.0](https://github.com/ilyankin/tachibana/blob/v1.0.2/rust-toolchain.toml):

```sh
cargo install --git https://github.com/ilyankin/tachibana --tag v1.0.2 --locked --features sudachi tachibana-cli
```

Download the **Jitendex for Yomitan** ZIP from the [Jitendex downloads page](https://jitendex.org/pages/downloads.html)
and save it as `data/jitendex-yomitan.zip` (any Yomitan v3 ZIP with an entry for `食べる` works).

```sh
tachibana import data/jitendex-yomitan.zip data/readme-demo
tachibana --quiet search-at data/readme-demo 0 '食べました。'
```

The first command creates a SQLite installation in `data/readme-demo`. The second looks up
the word at UTF-8 byte offset `0` using that installation. See the [CLI reference](https://github.com/ilyankin/tachibana/blob/v1.0.2/docs/cli.md)
for JSON output and [context ranking](https://github.com/ilyankin/tachibana/blob/v1.0.2/docs/api.md#context-ranking) for Sudachi setup.

## Documentation

| Topic | Guide |
|---|---|
| Lookup, Cargo features, bindings | [API](https://github.com/ilyankin/tachibana/blob/v1.0.2/docs/api.md) |
| Installations and snapshots | [Storage](https://github.com/ilyankin/tachibana/blob/v1.0.2/docs/storage.md) |
| WebAssembly and browser npm package | [`@ilyankin/tachibana`](https://github.com/ilyankin/tachibana/blob/main/packages/tachibana/README.md), [Platforms](https://github.com/ilyankin/tachibana/blob/main/docs/platforms.md) |
| Tests and lookup quality | [Tests and CI](https://github.com/ilyankin/tachibana/blob/v1.0.2/tests/README.md), [Evaluation](https://github.com/ilyankin/tachibana/blob/v1.0.2/docs/evaluation/README.md) |
| Contributing | [AGENTS.md](https://github.com/ilyankin/tachibana/blob/v1.0.2/AGENTS.md), [Engine rules](https://github.com/ilyankin/tachibana/blob/v1.0.2/docs/engine-principles.md), [Architecture decisions](https://github.com/ilyankin/tachibana/blob/v1.0.2/docs/decisions/README.md) |
| Sudachi | [Adapter crate](https://github.com/ilyankin/tachibana/tree/v1.0.2/crates/tachibana-sudachi), [Vendored source and patches](https://github.com/ilyankin/tachibana/blob/v1.0.2/third_party/sudachi-rs/README.md) |

## License

Tachibana is available under [MIT](https://github.com/ilyankin/tachibana/blob/v1.0.2/LICENSE-MIT) or [Apache-2.0](https://github.com/ilyankin/tachibana/blob/v1.0.2/LICENSE-APACHE).
See the [third-party notices](https://github.com/ilyankin/tachibana/blob/v1.0.2/THIRD_PARTY_NOTICES.md) and [Jitendex dictionary terms](https://jitendex.org/pages/legal.html).
