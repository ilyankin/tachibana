# Tachibana

Tachibana is an offline Rust engine for Japanese dictionary lookup. It imports Yomitan v3
dictionaries into SQLite and finds the dictionary form, reading, and source span of a word
at a position in Japanese text.

Tap **食** in 食べました:

```text
0..15: 食べました → 食べる [たべる]
    食べました → 食べる (PolitePast, v1)
```

[CLI quickstart](#cli-quickstart) · [Use from Rust](#use-from-rust) ·
[Browser worker](examples/browser-worker/README.md) · [Kotlin and Swift](docs/api.md#host-contract)

## CLI quickstart

Download the **Jitendex for Yomitan** ZIP from the [Jitendex downloads page](https://jitendex.org/pages/downloads.html).
Save it as `data/jitendex-yomitan.zip`. Any Yomitan v3 ZIP with an entry for `食べる` also works.
Run these commands from the repository root with [Rust 1.100.0](rust-toolchain.toml).

```sh
cargo run --release --locked -p tachibana-cli -- import data/jitendex-yomitan.zip data/readme-demo
cargo run --release --locked -p tachibana-cli -- --quiet search-at data/readme-demo 0 '食べました。'
```

The first command creates a SQLite installation in `data/readme-demo`. The second looks up
the word at UTF-8 byte offset `0` using that installation. See the [CLI reference](docs/cli.md)
for JSON output and [context ranking](docs/api.md#context-ranking) for Sudachi setup.

## Use from Rust

If your application sits beside the Tachibana checkout, add this dependency to its
`Cargo.toml`. The example opens the installation from the quickstart.

```toml
[dependencies]
tachibana = { path = "../tachibana" }
```

```rust,no_run
use tachibana::{CancellationToken, Engine, JapaneseLookupOptions, Utf8Offset};

fn main() -> Result<(), tachibana::Error> {
    let engine = Engine::open("../tachibana/data/readme-demo")?;
    let session = engine.session()?;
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

## Documentation

| Topic | Guide |
|---|---|
| Lookup, Cargo features, bindings | [API](docs/api.md) |
| Installations and snapshots | [Storage](docs/storage.md) |
| WebAssembly and extensions | [Platforms](docs/platforms.md) |
| Tests and lookup quality | [Tests and CI](tests/README.md), [Evaluation](docs/evaluation/README.md) |
| Contributing | [AGENTS.md](AGENTS.md), [Engine rules](docs/engine-principles.md), [Architecture decisions](docs/decisions/README.md) |
| Sudachi | [Adapter crate](crates/tachibana-sudachi/), [Vendored source and patches](third_party/sudachi-rs/README.md) |

## License

Tachibana is available under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE).
See the [third-party notices](THIRD_PARTY_NOTICES.md) and [Jitendex dictionary terms](https://jitendex.org/pages/legal.html).
