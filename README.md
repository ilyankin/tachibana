# Tachibana

[![crates.io](https://img.shields.io/crates/v/tachibana.svg)](https://crates.io/crates/tachibana)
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

[Use from Rust](#use-from-rust) · [CLI quickstart](#cli-quickstart) ·
[Browser worker](https://github.com/ilyankin/tachibana/blob/v1.0.1/examples/browser-worker/README.md) · [Kotlin and Swift](https://github.com/ilyankin/tachibana/blob/v1.0.1/docs/api.md#host-contract)

## Use from Rust

From your Cargo project, add Tachibana with Rust 1.100 or newer.

```sh
cargo add tachibana@1.0.1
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

## CLI quickstart

Download the prebuilt `tachibana` archive for your platform from
[GitHub Releases](https://github.com/ilyankin/tachibana/releases/tag/v1.0.1) (includes
Sudachi context ranking; no Rust toolchain required). Or install from source with
[Rust 1.100.0](https://github.com/ilyankin/tachibana/blob/v1.0.1/rust-toolchain.toml):

```sh
cargo install --git https://github.com/ilyankin/tachibana --tag v1.0.1 --locked --features sudachi tachibana-cli
```

Download the **Jitendex for Yomitan** ZIP from the [Jitendex downloads page](https://jitendex.org/pages/downloads.html)
and save it as `data/jitendex-yomitan.zip` (any Yomitan v3 ZIP with an entry for `食べる` works).

```sh
tachibana import data/jitendex-yomitan.zip data/readme-demo
tachibana --quiet search-at data/readme-demo 0 '食べました。'
```

The first command creates a SQLite installation in `data/readme-demo`. The second looks up
the word at UTF-8 byte offset `0` using that installation. See the [CLI reference](https://github.com/ilyankin/tachibana/blob/v1.0.1/docs/cli.md)
for JSON output and [context ranking](https://github.com/ilyankin/tachibana/blob/v1.0.1/docs/api.md#context-ranking) for Sudachi setup.

## Documentation

| Topic | Guide |
|---|---|
| Lookup, Cargo features, bindings | [API](https://github.com/ilyankin/tachibana/blob/v1.0.1/docs/api.md) |
| Installations and snapshots | [Storage](https://github.com/ilyankin/tachibana/blob/v1.0.1/docs/storage.md) |
| WebAssembly and extensions | [Platforms](https://github.com/ilyankin/tachibana/blob/v1.0.1/docs/platforms.md) |
| Tests and lookup quality | [Tests and CI](https://github.com/ilyankin/tachibana/blob/v1.0.1/tests/README.md), [Evaluation](https://github.com/ilyankin/tachibana/blob/v1.0.1/docs/evaluation/README.md) |
| Contributing | [AGENTS.md](https://github.com/ilyankin/tachibana/blob/v1.0.1/AGENTS.md), [Engine rules](https://github.com/ilyankin/tachibana/blob/v1.0.1/docs/engine-principles.md), [Architecture decisions](https://github.com/ilyankin/tachibana/blob/v1.0.1/docs/decisions/README.md) |
| Sudachi | [Adapter crate](https://github.com/ilyankin/tachibana/tree/v1.0.1/crates/tachibana-sudachi), [Vendored source and patches](https://github.com/ilyankin/tachibana/blob/v1.0.1/third_party/sudachi-rs/README.md) |

## License

Tachibana is available under [MIT](https://github.com/ilyankin/tachibana/blob/v1.0.1/LICENSE-MIT) or [Apache-2.0](https://github.com/ilyankin/tachibana/blob/v1.0.1/LICENSE-APACHE).
See the [third-party notices](https://github.com/ilyankin/tachibana/blob/v1.0.1/THIRD_PARTY_NOTICES.md) and [Jitendex dictionary terms](https://jitendex.org/pages/legal.html).
