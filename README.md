# Tachibana

Офлайн-библиотека на Rust для импорта словарей Yomitan v3 в SQLite и поиска японских слов.
Поддерживает точный поиск, поиск по позиции в тексте, деинфлексию и контекстное ранжирование
с подключаемым анализатором. Один движок используется в Rust, CLI, KMP/Swift и браузерном WebAssembly.

## Быстрый старт

Из корня репозитория с Rust из [rust-toolchain.toml](rust-toolchain.toml) и архивом словаря:

```sh
cargo run -p tachibana-cli -- import dictionary.zip data/dictionaries
cargo run -p tachibana-cli -- list data/dictionaries
cargo run -p tachibana-cli -- lookup data/dictionaries 食べる
```

`list` показывает установленный словарь, а `lookup` — статью, если она есть в архиве.
Для установок внутреннего `jp-dictionary` создайте новый каталог и повторите импорт.

## Подключение из Rust

Подключение из другого Cargo-проекта:

```toml
[dependencies]
tachibana = "1.0"
```

Для контекстного ранжирования можно подключить [анализатор Sudachi](docs/api.md#контекстное-ранжирование)
из репозитория.

По умолчанию включены features `import` и `zstd-c`. Остальные включаются явно:

| Feature | Что добавляет |
|---|---|
| `import` | `Importer`, `HostInstaller`, чтение частотных ZIP |
| `zstd-c` | импорт со сжатием C libzstd, включает `import`; не собирается для браузера |
| `uniffi` | derive UniFFI на типах контракта для Kotlin и Swift |
| `typescript` | объявления TypeScript для типов контракта |
| `eval` | корпусная оценка `eval`, включает `import` |

Хост, который только читает готовую установку, отключает default features: остаются поиск, статьи,
ресурсы, установленные частотные словари и контракт читателя.

```rust,no_run
use tachibana::{Engine, Importer, ImportOptions};

fn main() -> Result<(), tachibana::Error> {
    // Выполнить один раз. Без `ImportOptions::replace` каждый импорт создаёт отдельный словарь.
    let installed = Importer::open("data/dictionaries")?.import_file(
        "dictionary.zip",
        &ImportOptions::default(),
    )?;
    println!("{}", installed.dictionary_id);

    // Эти операции доступны и в другом процессе, без исходного ZIP.
    let engine = Engine::open("data/dictionaries")?;
    let session = engine.session()?;
    let result = session.lookup_exact("食べる", 20)?;
    for hit in result.hits {
        let entry = session.load_article(&hit.entry)?;
        println!("{} [{}]: {:?}", entry.term(), entry.reading(), entry.meanings());
    }
    Ok(())
}
```

## Где что находится

| Часть | Код | Документация |
|---|---|---|
| Импорт и SQLite | [`src/import/`](src/import/), [`src/storage/`](src/storage/) | [Установки и снимки](docs/storage.md) |
| Поиск и морфология | [`src/japanese_lookup.rs`](src/japanese_lookup.rs), [`src/language/`](src/language/), [`src/context/`](src/context/) | [Поиск и контракт хоста](docs/api.md) |
| Хосты и платформы | [`src/contract/`](src/contract/), [`examples/browser-worker/`](examples/browser-worker/) | [Браузер и расширения](docs/platforms.md) |
| CLI | [`crates/tachibana-cli/`](crates/tachibana-cli/) | [Командная строка](docs/cli.md) |
| Sudachi | Адаптер в [`crates/tachibana-sudachi/`](crates/tachibana-sudachi/), исходники и патчи в [`third_party/sudachi-rs/`](third_party/sudachi-rs/) | [Обновление копии Sudachi](third_party/sudachi-rs/README.md) |
| Проверки и решения | [`tests/`](tests/), [`docs/`](docs/) | [Запуск тестов](tests/README.md), [оценка качества](docs/evaluation/README.md), [решения](docs/decisions/README.md), [правила движка](docs/engine-principles.md), [работа с репозиторием](AGENTS.md) |

## Лицензия

[MIT](LICENSE-MIT) или [Apache-2.0](LICENSE-APACHE). Условия включённых материалов
перечислены в [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
