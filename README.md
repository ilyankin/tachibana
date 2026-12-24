# Tachibana

[![crates.io](https://img.shields.io/crates/v/tachibana.svg)](https://crates.io/crates/tachibana)
[![npm](https://img.shields.io/npm/v/%40ilyankin%2Ftachibana.svg)](https://www.npmjs.com/package/@ilyankin/tachibana)
[![Maven Central](https://img.shields.io/maven-central/v/io.github.ilyankin/tachibana-kmp.svg)](https://central.sonatype.com/artifact/io.github.ilyankin/tachibana-kmp)
[![docs.rs](https://docs.rs/tachibana/badge.svg)](https://docs.rs/tachibana)
[![CI](https://github.com/ilyankin/tachibana/actions/workflows/ci.yml/badge.svg)](https://github.com/ilyankin/tachibana/actions/workflows/ci.yml)
[![License](https://img.shields.io/crates/l/tachibana.svg)](#license)

Tachibana is a Rust library for adding **offline Japanese dictionary lookup** to reading apps and browser extensions.
Give it a sentence and the position of a tap. It returns matching words and the range to highlight.

[![Try it live](docs/images/try-it-live.svg)](https://ilyankin.github.io/tachibana/)

For **はし**, the demo switches from 橋 (bridge) to 箸 (chopsticks).
Then it traces **食べたくなかった** (didn’t want to eat) back to **食べる** (to eat).

[![Switching from 橋 to 箸 changes the definition and example. Transformation shows 食べたくなかった → 食べたくない → 食べたい → 食べる.](docs/images/playground.gif)](https://ilyankin.github.io/tachibana/)

| Where you want to use Tachibana | Start here |
|---|---|
| Terminal | [Try the prebuilt CLI](#cli-quickstart) |
| Rust app | [Add the crate](#use-from-rust) |
| Browser | [Install the WebAssembly package](#use-from-the-browser-npm) |
| Android or iOS (Kotlin Multiplatform) | [Add the Maven Central dependency](#use-from-kotlin-multiplatform-maven-central) |
| Swift or custom native host | [Build a UniFFI adapter](docs/migration-v2.md#kotlin-and-swift-adapter-example) |

Already using 1.x? Keep your installed dictionaries. The SQLite format is unchanged.
See the [migration guide](docs/migration-v2.md) and [2.0 release notes](CHANGELOG.md#200).

## Try a lookup

Download [Jitendex for Yomitan](https://jitendex.org/pages/downloads.html) and save the ZIP as `dictionary.zip`.
Leave it zipped. You can also use another Yomitan v3 term dictionary that contains 食べる.

Each example imports the dictionary into a local SQLite database. Once it’s installed, you can look up words offline.
In all four examples, 食 starts at UTF-16 offset 9.

### CLI quickstart

Download the [CLI for your platform](https://github.com/ilyankin/tachibana/releases/tag/v2.1.0),
extract the archive and put `tachibana` on your `PATH`. You can also [build it from source](docs/cli.md#install).
Run these commands from the directory containing the dictionary ZIP.

```sh
tachibana import dictionary.zip data/readme-demo
tachibana --quiet reader data/readme-demo --utf16 9 '昨日、友達と寿司を食べました。'
```

Look for `highlight: 9..14 «食べました»` and `食べる [たべる]` in the output.
The range starts at 食 and excludes the final punctuation. Without `--utf16`, the CLI counts UTF-8 bytes
and the same word spans `27..42`. See the [CLI reference](docs/cli.md) for JSON output and `--explain`.

### Use from Rust

Create a new Cargo project with Rust 1.100 or newer. In the project directory, add Tachibana.

```sh
cargo add tachibana@2.1.0
```

Place `dictionary.zip` next to `Cargo.toml`. Save this example as `src/main.rs` and run `cargo run`. It prints `食べる [たべる]`.

```rust,no_run
use tachibana::{Catalog, Engine, ImportOptions};

fn main() -> Result<(), tachibana::Error> {
    let store = "data/dictionaries";
    Catalog::open(store)?.import_file("dictionary.zip", &ImportOptions::default())?;
    let session = Engine::open(store)?.session()?;
    let loaded = session.at_utf16("昨日、友達と寿司を食べました。", 9).load()?;

    if let Some(entry) = loaded.first() {
        println!("{} [{}]", entry.word().term(), entry.word().reading());
    }
    Ok(())
}
```

On subsequent runs, skip the `Catalog` import and open the existing store with `Engine::open`.
The [Rust examples](examples/) cover lazy loading, prepared passages and multiple dictionaries.

### Use from the browser (npm)

```sh
npm install @ilyankin/tachibana
```

In this example, `zipFile` is the `File` selected in a file input. The package runs in a Web Worker
and stores dictionaries in the browser’s origin private file system (OPFS).

```ts
import { Tachibana } from "@ilyankin/tachibana";

const db = await Tachibana.open();
try {
  await db.install(zipFile); // Skip this on later visits to the same store.
  const text = "昨日、友達と寿司を食べました。";
  const result = await db.lookupWords({ text, position: text.indexOf("食") });
  console.log(result.words[0]?.term); // 食べる
} finally {
  await db.close();
}
```

The [browser guide](packages/tachibana/README.md) covers Vite, sharing dictionaries across tabs
and [loading definitions on demand](packages/tachibana/README.md#lazy-article-loading).

### Use from Kotlin Multiplatform (Maven Central)

Add the dependency to `commonMain` in your Gradle build (Android `arm64-v8a` / `armeabi-v7a` / `x86_64`, `iosArm64`, and `iosSimulatorArm64`):

```kotlin
commonMain.dependencies {
    implementation("io.github.ilyankin:tachibana-kmp:2.1.0")
}
```

Open one client per installation directory and reuse it across taps. On Android, `Tachibana.open(context)` and `importUri(context, uri)` handle storage paths and Storage Access Framework URIs.

```kotlin
import io.github.ilyankin.tachibana.Tachibana

val client = Tachibana.open(storeDir)
try {
    client.dictionaries.importFile(zipPath) // Skip this on later launches for the same store.
    val text = "昨日、友達と寿司を食べました。"
    val first = client.withResolution(text, text.indexOf('食')) { it.loadFirst() }
    println(first?.term) // 食べる
} finally {
    client.close()
}
```

The [Kotlin Multiplatform guide](packages/kmp/README.md) covers Android `abiFilters`, `withReader` snapshots, `TachibanaSudachi`, and Gradle requirements.

## How lookup works

Tachibana tries word boundaries around the selected position and looks for matching entries
in your installed dictionaries. Its deinflection rules let it find 食べる from 食べました.
For matches covering the same span, the default ranking considers dictionary installation order first.

### When to add Sudachi

The examples above work without a morphological analyzer. If several entries match, you can use
the surrounding sentence to help decide which one to show first. Attach [Sudachi](crates/tachibana-sudachi)
or your own `ContextAnalyzer` and enable [context ranking](docs/api.md#context-ranking).
Reranking changes the order of the matches and leaves their highlight ranges intact.

The prebuilt CLI includes the Sudachi adapter. To use it, supply a Sudachi system dictionary (`system.dic`).

### Check a result

If a lookup returns no words, check that you imported a term dictionary. A frequency list alone
has no definitions. If the highlight starts in the wrong place, check the [offset units](docs/cli.md).

A lookup can find the right entry and still highlight too much text. For example, the reader may
highlight [引いて行く when the intended selection is 引いて](docs/evaluation/reader-lexical-cleanup.md).
The [evaluation guide](docs/evaluation/README.md) shows how to check word ranking and highlight boundaries separately.

## Documentation

| Topic | Guide |
|---|---|
| Rust API and Cargo features | [Rustdoc](https://docs.rs/tachibana/2.1.0/tachibana/), [API guide](docs/api.md) |
| Upgrading clients and host bindings | [Migration to 2.0](docs/migration-v2.md), [Host contract](docs/api.md#host-contract) |
| Installations and snapshots | [Storage](docs/storage.md) |
| WebAssembly and browser npm package | [`@ilyankin/tachibana`](packages/tachibana/README.md), [Platforms](docs/platforms.md) |
| Kotlin Multiplatform (Android & iOS) | [`io.github.ilyankin:tachibana-kmp`](packages/kmp/README.md) |
| Reader behavior and known limitations | [Rule inventory](docs/evaluation/reader-rules.md), [Highlight regressions](docs/evaluation/reader-lexical-cleanup.md) |
| Tests and lookup quality | [Tests and CI](tests/README.md), [Evaluation](docs/evaluation/README.md) |
| Contributing | [AGENTS.md](AGENTS.md), [Engine rules](docs/engine-principles.md), [Architecture decisions](docs/decisions/README.md) |
| Sudachi | [Adapter crate](crates/tachibana-sudachi), [Vendored source and patches](third_party/sudachi-rs/README.md) |

## License

Tachibana is available under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE).
See the [third-party notices](THIRD_PARTY_NOTICES.md) and [Jitendex dictionary terms](https://jitendex.org/pages/legal.html).
