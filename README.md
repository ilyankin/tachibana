# Tachibana

Офлайн-движок на Rust для поиска японских слов по позиции в тексте. Импортирует словари Yomitan v3
в SQLite и возвращает словарную форму, чтение и диапазон совпадения в исходной строке.

Тап по первому символу в **食**べました。

```text
0..15: 食べました → 食べる [たべる]
    食べました → 食べる (PolitePast, v1)
```

[Попробовать CLI](#попробовать-cli) · [Подключить из Rust](#подключить-из-rust) ·
[Браузер и WebAssembly](examples/browser-worker/README.md) · [Контракт KMP и Swift](docs/api.md#общий-контракт-интеграции)

## Попробовать CLI

Запускайте команды из корня checkout с [Rust 1.100.0](rust-toolchain.toml). Возьмите ZIP
**Jitendex for Yomitan** со [страницы загрузок](https://jitendex.org/pages/downloads.html)
и сохраните его целиком как `data/jitendex-yomitan.zip`.

```sh
cargo run --release --locked -p tachibana-cli -- import data/jitendex-yomitan.zip data/readme-demo
cargo run --release --locked -p tachibana-cli -- --quiet search-at data/readme-demo 0 '食べました。'
```

Первая команда импортирует словарь в SQLite. Вторая ищет с позиции `0` в UTF-8 и показывает
`食べました → 食べる [たべる]` среди совпадений. После импорта поиск работает офлайн и читает
только установку `data/readme-demo`.

Для примера подойдёт и другой Yomitan v3 ZIP со статьёй `食べる`. Для поиска с контекстным ранжированием
можно отдельно подключить [Sudachi и его системный словарь](docs/api.md#контекстное-ранжирование).
Другие команды, включая режим JSON для хостов, описаны в [справке CLI](docs/cli.md).

## Подключить из Rust

Если каталог вашего приложения находится рядом с checkout `tachibana`, добавьте в свой `Cargo.toml`
локальную зависимость. Пример использует установку из быстрого старта.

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

[Справка по API](docs/api.md) описывает поиск, позиции UTF-8 и UTF-16 и настройки Cargo.
[Справка по хранилищу](docs/storage.md) объясняет, как обновляются установки и снимки.

## Разработка

- [Тесты и CI](tests/README.md) · [протокол оценки](docs/evaluation/README.md)
- [Правила движка](docs/engine-principles.md) · [архитектурные решения](docs/decisions/README.md) · [AGENTS.md](AGENTS.md)
- [Адаптер Sudachi](crates/tachibana-sudachi/) · [исходники и патчи Sudachi](third_party/sudachi-rs/) ·
  [обновление локальной копии](third_party/sudachi-rs/README.md)

## Лицензия

Код Tachibana распространяется по [MIT](LICENSE-MIT) или [Apache-2.0](LICENSE-APACHE).
Условия сторонних материалов перечислены в [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
Для словаря действуют [условия Jitendex](https://jitendex.org/pages/legal.html).
