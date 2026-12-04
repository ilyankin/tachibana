# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

Команды сборки, стиль кода, правила тестов и коммитов лежат в `AGENTS.md`, здесь они не повторяются.

@AGENTS.md

Устройство API, CLI и хранения описывает `README.md`, таблицы тестов и запуск наборов приведены в `tests/README.md`. Цели движка и правила его развития, которым подчиняется любое изменение:

@docs/engine-principles.md

## Тесты: что не очевидно

- Интеграционные тесты собраны в бинарник `it` (`tests/it.rs`, по `mod` на файл), таблицы `tests/cases/*.md` собраны в бинарник `cases` с `harness = false` (`libtest-mimic`). Новый файл `tests/foo.rs` без строки в `tests/it.rs` не скомпилируется и не запустится.
- Имя теста в `it` начинается с модуля (`cargo test --test it installation::subprocess_worker -- --exact`). Без префикса фильтр даёт `0 passed`.
- Код каждой таблицы лежит рядом с ней (`tests/cases/forms.md` и `tests/cases/forms.rs`), общий разбор таблиц реализован в `tests/common/cases.rs`, синтетические архивы Yomitan готовятся в `tests/common/mod.rs`.
- Тесты на реальных данных помечены `#[ignore]` с причиной. Им нужны установки `data/kolobok`, `data/nyars`, ZIP Колобка в корне коллекции, частоты Jiten, словари из `../08-app-references` и SudachiDict small (путь из `TACHIBANA_SUDACHI_DICTIONARY`, его задаёт `.cargo/config.toml`). Запуск: `cargo test --release --workspace --all-features --locked -- --ignored --nocapture`. Их результат сообщай отдельно от основного набора.
- Тесты с настоящим Sudachi лежат в `crates/tachibana-sudachi/tests/`, тесты CLI — в `crates/tachibana-cli/tests/`; оба `it.rs` подключают общие помощники `tests/common/mod.rs` через `#[path]`.
- `scripts/cargo-wasm.sh` передаёт сборке SQLite `llvm-ar`, так как системный `ar` macOS собирает пустой архив из wasm-объектов и линковка падает на `sqlite3_*`.

## Архитектура

Корневой крейт собирает одну библиотеку для трёх сред: native (Rust, KMP/Swift через контракт), браузер `wasm32-unknown-unknown` и CLI `tachibana` (крейт `crates/tachibana-cli`). Отличия сред сидят в `Cargo.toml`: `rusqlite` с `bundled` на native и с `ffi-sqlite-wasm-rs` в wasm, C libzstd только под feature `zstd-c` (по умолчанию включена), а чтение статей всегда идёт через `structured-zstd` на чистом Rust.

Импорт и чтение разведены. `Importer` (`src/importer.rs`) разбирает ZIP Yomitan (`src/import/yomitan.rs`), пишет новый снимок `snapshots/<uuid>/dictionary.sqlite3` и одной транзакцией переключает активную версию в `catalog.sqlite3` (`src/storage/catalog.rs`). После импорта ZIP больше не нужен. Каталог и снимки хранят номер схемы в `PRAGMA user_version` (`SCHEMA_VERSION` в `src/storage.rs`) и не мигрируют: базу с другим номером SDK отвергает кодом `SchemaVersion`, и установку пересоздают импортом. В браузере файлы держит `HostStore` поверх VFS хоста (`src/installation.rs`).

Чтение: `Engine` (`src/engine.rs`) служит дешёвым описателем установки, а `LookupSession` закрепляет снимки, удерживая SQLite-читатели и разделяемую блокировку снимка, поэтому открытая сессия видит прежнюю версию после обновления словаря. Хиты возвращают `EntryRef`, тело статьи читает отдельный `load_article`.

Японский поиск по позиции в тексте (`LookupSession::lookup_japanese_at` → `japanese_lookup::lookup` в `src/japanese_lookup.rs`) проходит стадии по порядку:

1. `language::japanese::candidates` режет подстроки от места тапа и применяет нормализацию написания (`src/language/normalize.rs`).
2. `language::deinflect::generate` строит словарные формы по правилам `src/language/deinflect/rules.rs`, группы правил (`extended`, `stem`, `connective`, `auxiliary`, `kansai`) включает поле `JapaneseLookupOptions::morphology`.
3. Пакетные SQL-запросы к снимкам (`LookupSession::lookup_conditioned_batch`), затем словарное ранжирование `JapaneseRanking` и стоимость пути `language::cost`. Лимит `limit` считает хиты, `word_hits` после отбора добавляет хиты словарей, которых нет у уже выбранных слов, не меняя порядок первых `limit` хитов.
4. Необязательный переход по `FormOf` (`src/form_of.rs`).
5. С анализатором `context::rerank` (`src/context.rs`) только переставляет хиты пула: `boundaries` предлагает границы слова и, при `context.reading_ranking`, ставит запись с чтением неизменённого токена выше омонимов леммы, `guards` возвращают лексический порядок при недоверии (при `context.particle_capture`, она входит в `contextual`, — кроме нормализованного хита, захватившего частицу), а `expression` ставит вперёд словарное выражение от места тапа. При `context.particle_pairs` (входит в `contextual`) `expression` принимает и пары `ので`, `のだ`, `だが`, `かも`, а при `context.kana_expressions` (тоже в `contextual`) — выражение каной, токены которого по очереди пишут кандзи-заголовок (`いつ`→`何時` + `も`). Добавлять или удалять хиты на этой стадии нельзя, это проверяют `tests/cases/tap.rs` и повтор замороженных пулов.

Схему частей речи UniDic читает один модуль, `src/context/pos.rs` (`AnalyzedToken::word()`, `is_closed_class()`), а теги словарей `v1`/`v5`/`vs`/`vk`/`adj-i` сопоставляет `InflectionClass::from_dictionary_rule`.

`SudachiAnalyzer` (`crates/tachibana-sudachi/src/lib.rs`) является единственной реализацией `ContextAnalyzer` и живёт в отдельном крейте `tachibana-sudachi`. Он собирает копию Sudachi из `third_party/sudachi-rs/sudachi` с уже наложенными патчами для Android и wasm32. Хост подключает анализатор методом `HostEngine::with_context_analyzer` или `Engine::with_context_analyzer`.

`src/contract/` реализует слой для внешних хостов: owned DTO с фиксированными целыми типами, `request_id` и отмена, координаты `DualSpan` в UTF-8 и UTF-16 (`src/text.rs`), коды `ContractErrorCode`. Версия сериализации задаётся в `CONTRACT_SCHEMA_VERSION` (`src/contract.rs`), формат фиксируют `tests/fixtures/contract-v1.json` и `contract-codes-v1.json`, ими пользуются и адаптеры (после первого публичного релиза в версии 1 допустимы только аддитивные поля со значением по умолчанию). Опции поиска движка и контракта представлены единым типом `JapaneseLookupOptions` с группами `morphology` и `context`, отмену методы `LookupSession` принимают отдельным аргументом `&CancellationToken`. Профили читалки (`extended`, `contextual`, `reader`, `recall`) задаёт `src/japanese_lookup.rs`, базовый профиль оценки `reader_baseline` — `eval::presets`, значения всех профилей заморожены в `tests/fixtures/option-presets.json`. Derive UniFFI для Kotlin/Swift включает feature `uniffi`, объявления TypeScript — feature `typescript`. Поисковые команды CLI (`crates/tachibana-cli/src/commands.rs`) открывают `HostSession` и печатают DTO контракта: `tachibana reader` печатает карточки читалки, `tachibana analyze` — токены Sudachi без установки словаря. Слово анализатора под тапом и его теги даёт `src/contract/analysis.rs` (словарь главнее анализатора, без анализатора ответ полон). Теги карточки собирает `reader::merge_tags` по правилам Yomitan: имя из статьи, остальное из `tag_bank`.

`src/eval.rs` реализует воспроизводимую корпусную оценку качества и задержки для команды `eval` и `tests/evaluation.rs` по протоколу `../docs/EVALUATION.md`. Модуль собирается только с feature `eval` (её включает крейт `tachibana-cli`), поэтому без неё cargo пропускает связанные тесты `it` и `cases` (`required-features`).

## Оценка и эксперименты

- Инварианты и обоснования алгоритмов задокументированы в комментариях рядом с кодом (`src/`, `Cargo.toml`), а исторические проектные записи корня коллекции лежат в `../docs/decisions/`.
- Материалы Горизонта 3 собраны в `docs/horizon-3-roadmap.md`, `docs/horizon-3-remaining.md` и `docs/evaluation/horizon-3/`. Продвинутые политики (`filter_katakana_names`, `nested_units`, `reading_ranking`, `particle_pairs`, `kana_expressions`, `particle_capture`, `WeightedTieBreak`) включены в читательские профили. Эксперименты `boundary_ranking` и `rendaku` удалены целиком.
- Python-скрипты в `scripts/` готовят и считают оценочные наборы, эталонная реализация правил контекста находится в `../09-experimental/context-retrieval`.
