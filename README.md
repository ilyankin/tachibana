---
updated: 2026-11-15
---

# Jp-dictionary

Rust-библиотека для импорта Yomitan v3 в SQLite, точного поиска и поиска по позиции
в тексте. ZIP нужен только при импорте. Реализованы модель источника, постоянное
хранилище, поиск по позиции, переходы FormOf, деинфлексия с посимвольной нормализацией,
корпусная оценка и словарное ранжирование. Общий контракт с преобразованием
координат UTF-16 ↔ UTF-8 предназначен для native-адаптеров KMP/Swift, браузерного
WebAssembly и CLI. Rust-клиенты могут использовать API движка напрямую.
Репозиторий — Cargo workspace из четырёх крейтов:

| Крейт | Назначение | Публикуется |
|---|---|---|
| `jp-dictionary` (корень) | библиотека движка | да, на crates.io |
| [`crates/jp-dictionary-sudachi`](crates/jp-dictionary-sudachi/) | `SudachiAnalyzer` для контекстного ранжирования | нет, пропатченный Sudachi есть только в [`third_party/sudachi-rs`](third_party/sudachi-rs/README.md) |
| [`crates/jpdict`](crates/jpdict/) | CLI `jpdict` и корпусная оценка | нет |
| [`examples/browser-worker`](examples/browser-worker/README.md) | движок в браузерном воркере | нет |

Минимальная версия Rust — 1.100, она указана в `Cargo.toml`. Rust 1.100.0 закреплён в
[`rust-toolchain.toml`](rust-toolchain.toml) и [`mise.toml`](mise.toml). Запускай команды через `mise exec --`, если глобальное окружение
переопределяет Rust toolchain.

## Структура кода

[`src/lib.rs`](src/lib.rs) объявляет модули и реэкспортирует публичные типы движка.
У модулей с подмодулями вход находится в `имя.rs`, а дочерние файлы — в каталоге `имя/`.

| Часть | Где находится |
|---|---|
| Движок и закреплённые сессии SQLite | [`engine.rs`](src/engine.rs) |
| Чтение ZIP в память через `YomitanArchive` | [`archive.rs`](src/archive.rs) |
| Разбор Yomitan и публикация установки | [`import/`](src/import/), [`importer.rs`](src/importer.rs) |
| Каталог установок, SQLite и сжатие | [`storage.rs`](src/storage.rs), [`storage/`](src/storage/) |
| Генерация словоформ и нормализация | [`language/`](src/language/); правила спряжения — [`deinflect/rules.rs`](src/language/deinflect/rules.rs) |
| Поиск, ранжирование и переходы FormOf | [`lookup.rs`](src/lookup.rs), [`japanese_lookup.rs`](src/japanese_lookup.rs), [`ranking.rs`](src/ranking.rs), [`form_of.rs`](src/form_of.rs) |
| Контекстное ранжирование | [`context.rs`](src/context.rs), [`context/`](src/context/) |
| Контракт KMP/Swift и браузера | [`contract.rs`](src/contract.rs) — публичные реэкспорты; [`contract/`](src/contract/) — DTO, запросы, координаты, ошибки, сессии, установка и карточки |
| Корпусная оценка | [`eval.rs`](src/eval.rs) |
| CLI, примеры и тесты | [`crates/jpdict/`](crates/jpdict/), [`examples/`](examples/), [`tests/`](tests/) |

Публичные пути `jp_dictionary::YomitanArchive` и `jp_dictionary::contract::HostSession`
сохраняются при разбиении реализации на внутренние подмодули.

## Использование

Подключение из другого Cargo-проекта:

```toml
[dependencies]
jp-dictionary = "1.2"
# Анализатор Sudachi для контекстного ранжирования, только из git-репозитория:
jp-dictionary-sudachi = { git = "<URL репозитория>" }
```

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
use jp_dictionary::{Engine, Importer, ImportOptions};

fn main() -> Result<(), jp_dictionary::Error> {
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

### Браузер и расширения

Движок собирается для `wasm32-unknown-unknown` без feature `zstd-c`:

```toml
[target.'cfg(target_family = "wasm")'.dependencies]
jp-dictionary = { version = "1.2", default-features = false, features = ["import"] }
sqlite-wasm-rs = { version = "0.6", features = ["wasm-bindgen"] }
sqlite-wasm-vfs = { version = "0.3", features = ["sahpool"] }
```

- SQLite для браузера даёт `sqlite-wasm-rs`, его подключает rusqlite. Feature `wasm-bindgen` передаёт SQLite часы,
  паузу и случайные числа браузера; без неё приложение должно реализовать их само.
- `sqlite-wasm-rs` компилирует SQLite из C: нужны `clang` с целью wasm32 и `llvm-ar`
  (`rustup component add llvm-tools`). `ar` из macOS собирает пустой архив, и линковка падает на `sqlite3_*`.
  [`scripts/cargo-wasm.sh`](scripts/cargo-wasm.sh) подставляет оба инструмента.
- Установка хранится в OPFS через VFS `opfs-sahpool` из `sqlite-wasm-vfs`. Этот VFS работает только в dedicated
  worker и только в защищённом контексте (HTTPS или `localhost`), поэтому весь движок живёт в одном воркере, а страница
  общается с ним через `postMessage`. Рабочий пример: [`examples/browser-worker`](examples/browser-worker/README.md).
- Расширение Chrome (Manifest V3) запускает воркер из offscreen-документа: service worker расширения не может создать
  dedicated worker. В `content_security_policy` расширения нужен `'wasm-unsafe-eval'`. В Firefox воркер создаёт
  фоновая страница расширения.
- Sudachi в браузере открывается из байтов: `SudachiAnalyzer::from_bytes` принимает `system.dic`, прочитанный из OPFS.
- Цель `wasm32-wasip1` не проверялась. Для неё крейт берёт обычный bundled SQLite из C, и сборке нужен wasi-sdk.

## Запуск CLI

Команды пользователь выполняет из корня коллекции. Проверено 2026-10-20 на локальном
Колобке. Нужны архив в корне, Rust (`mise exec rust@1.100.0 -- rustc --version`)
и доступный для записи каталог приложения на локальной файловой системе.

1. Импортируйте архив один раз:

	 ```sh
   mise exec rust@1.100.0 -- cargo run --release --manifest-path jp-dictionary/Cargo.toml \
     -p jpdict -- import jp-ru-kolobok-400k-v1.0.1-yomitan.zip jp-dictionary/data/kolobok
   ```

Ожидаются 433 885 записей, 136 668 элементов FormOf, 238 ресурсов и ID установки.
	 `tag_bank_1.json` отмечается как сохранённый без интерпретации. Контрольные значения
	 проверяет [тест полного импорта](tests/kolobok_storage.rs).
	 Повторный импорт без `--replace` добавит ещё один самостоятельный словарь.

1. Откройте подготовленные данные в новом процессе:

	 ```sh
   mise exec rust@1.100.0 -- cargo run --release --manifest-path jp-dictionary/Cargo.toml \
     -p jpdict -- lookup jp-dictionary/data/kolobok 食べる 日本 にほん __нет_такого_слова__
   ```

Для 食べる ожидается "есть", для 日本 – "Япония", для последнего запроса –
	 "Ничего не найдено". Время открытия и поиска выводится отдельно; извлечение тела
	 статьи не входит в таймер поиска. Само сообщение об открытии не проверяет переводы.

1. Проверьте состав установки:

	 ```sh
   mise exec rust@1.100.0 -- cargo run --release --manifest-path jp-dictionary/Cargo.toml \
     -p jpdict -- list jp-dictionary/data/kolobok
   ```

Вывод содержит `dictionary_id | snapshot_id | название | число записей`.
	 Для обновления добавьте к команде импорта `--replace` и существующий dictionary_id
	 из этого вывода. Меняется активный snapshot этого ID; другие словари не затрагиваются.
	 Старые файлы сохраняются, но публичной команды переключения назад пока нет.

1. Найдите слово по позиции внутри текста:

	 ```sh
   mise exec rust@1.100.0 -- cargo run --release --manifest-path jp-dictionary/Cargo.toml \
     -p jpdict -- at jp-dictionary/data/kolobok 7 '🍡日本へ行く。'
   ```

`7` – UTF-8 byte offset символа 本: эмодзи занимает 4 байта, 日 – ещё 3.
	 Ожидается `4..10: 日本 → 日本 [にほん]` с переводом "Япония"; далее возможны
	 другие чтения и более короткие совпадения. Диапазон полуоткрытый `[start, end)`.
	 Позиция `0` на эмодзи даёт "Ничего не найдено", `1` внутри его байтов – ошибку.

1. Разрешите словарную ссылку в основную статью:

	 ```sh
   mise exec rust@1.100.0 -- cargo run --release --manifest-path jp-dictionary/Cargo.toml \
     -p jpdict -- resolve jp-dictionary/data/kolobok 喰べる あかーん 食べました
   ```

Для 喰べる ожидается `喰べる → 食べる` и перевод "есть". Для あかーん доступны
	 отдельные пути к あかん и 明かん по написанию/чтению. Для 食べました ожидается
	 "Ничего не найдено": такой исходной записи в данном Колобке нет; `resolve` обходит
	 только существующие ссылки. Команды `lookup` и `at` не следуют ссылкам автоматически.

1. Найдите словоформу через ограниченную деинфлексию:

	 ```sh
   mise exec rust@1.100.0 -- cargo run --release --manifest-path jp-dictionary/Cargo.toml \
     -p jpdict -- search jp-dictionary/data/kolobok 食べました 書かなかった 高くなかった
   mise exec rust@1.100.0 -- cargo run --release --manifest-path jp-dictionary/Cargo.toml \
     -p jpdict -- search-at jp-dictionary/data/kolobok 7 '🍡食べました。'
   mise exec rust@1.100.0 -- cargo run --release --manifest-path jp-dictionary/Cargo.toml \
     -p jpdict -- search-at jp-dictionary/data/kolobok --utf16 2 '🍡食べました。'
   ```

Ожидаются 食べる ("есть"), 書く ("писать"), 高い ("высокий"). В строке с эмодзи
	 первое совпадение – `4..19: 食べました → 食べる [たべる]`; ниже возможны короткие
	 словарные фрагменты. Для `search ... 行いた` ожидается пустая выдача.
	 `lookup` остаётся точным, поэтому `lookup ... 食べました` по-прежнему ничего не находит.

1. Запустите корпусную оценку читательских профилей по [EVALUATION.md](../docs/EVALUATION.md):

	 ```sh
   mise exec rust@1.100.0 -- cargo run --release --manifest-path jp-dictionary/Cargo.toml \
     -p jpdict -- eval jp-dictionary/data/kolobok docs/datasets/sdk-eval-v1.jsonl \
     --output docs/eval-results-reader-v1.json
   ```

Команда сверяет title, revision и SHA-256 словаря с каждым примером во всех режимах.
Она отклоняет неизвестные поля, пустые или обрамлённые пробелами ID, неизвестный `domain`
и положительные примеры без `accepted_spans`. Допустимые домены: `prose`, `unimorph`,
`subtitles`, `colloquial`, `negative`, `wsd_pilot`. `document_id` обозначает исходный документ,
чьи предложения должны оставаться в одном split. Совпадения `document_id` и повторный текст
(с учётом NFC и различий в пробельных символах) между `tuning` и `held_out` запрещены.
Для `unimorph` так же запрещена общая лемма из `accepted_lemmas`. В `sdk-eval-v1` единица
`document_id` разная: у `prose` это предложение UD GSD (в `ja_gsd-ud-*.conllu` у каждого
предложения свой `# newdoc id`, равный `sent_id`, то есть границ документов в источнике нет),
у `unimorph` лемма, у рукописных `subtitles`, `colloquial` и `negative` предложение. Предложения
одной веб-страницы GSD в dev и test парсер поэтому отличить не может.
Команда измеряет
	 `Top-1`, `Top-3`, `Hit@5`, `Candidate recall`, `Span exact match`, `False-positive rate`,
	 четыре корзины ошибок (`missing_entry`, `wrong_span`, `missing_candidate`, `ranking_error`),
	 парные разницы с 95% bootstrap-интервалами по документам и задержки `cold`/`warm p50`/`p95`.

JSON-отчёт фиксирует commit SDK, наличие локальных изменений, версию rustc, target,
профиль и опции сборки, включённые features и `reader_options` каждого варианта.
Параметры отчёта и выполняемых запросов берутся из одной конфигурации. Старые опубликованные
числа остаются историческими, а известное расхождение `eval-0082` (перехват коротких хирагана-фрагментов катаканным преобразованием) записано в
[EVALUATION.md](../docs/EVALUATION.md) и контролируется опцией `NormalizationOptions::hiragana_to_katakana_min_chars`.

Если `cargo` уже в PATH, префикс `mise exec rust@1.100.0 --` не нужен.
Импорт не изменяет ZIP. Ошибка или отмена до публикации оставляет активную версию
прежней. `HostInstaller::collect_garbage` удаляет заменённые снимки и остатки прерванных импортов;
очистка также вызывается при открытии `HostInstaller`.

`eval` оценивает действующий профиль `Extended`; с `--context <system.dic>`
в сборке `jpdict` с feature `sudachi` добавляет `Contextual`. JSON сохраняет точные опции профилей, достигнутые лимиты
и recall основного списка отдельно от диагностического поиска. Воспроизводимый запуск с хешами
данных и замером native RSS описан в [baseline Горизонта 3](docs/evaluation/horizon-3/README.md).

### Карточки читалки и разбор анализатора

`jpdict reader <store> <offset> <text>` печатает карточки так, как их получит приложение:
`lookup_reader_cards` с опциями запроса: профилем (`--profile automatic|extended|contextual|recall`), лимитом
(`--limit`), добором хитов (`--word-hits`, `0` выключает), ruby книги (`--ruby START..END=READING`),
частотным словарём (`--frequency`) и анализатором (`--context <system.dic>`; с ним у профилей,
ранжирующих по контексту, в ответе есть `token`). Токены всего текста с чтениями печатает `jpdict analyze`.
`--frequency-mode rank|occurrence` у `search`, `search-at`, `reader` и `eval` заменяет `frequencyMode` ZIP.
Без обоих ZIP не даёт приора: поиск идёт как без `--frequency`, а stderr сообщает об этом.
Если этот ZIP уже импортирован в `<store>`, `--frequency` не разбирает архив, а читает индекс из установки.
Политики `--filter-katakana-names`, `--nested-context`, `--reading-ranking`, `--particle-pairs`, `--kana-expressions` и `--particle-capture` принимают `true` или `false`;
без них действует профиль. С `--format json` ответ контракта без изменений лежит в `result.response`,
рядом с `result.text`.

`jpdict analyze <system.dic> <text>` показывает токены Sudachi (Mode C): диапазон, поверхность, лемму,
нормализованную форму, чтение, уровни UniDic, `oov` и признак спряжённой формы; `--units` добавляет вложенные
A/B-единицы. Словарь SDK не нужен. Обе команды с анализатором требуют сборку `cargo run -p jpdict --features sudachi`.

### Справка CLI

Парсер и справка генерируются [clap](https://docs.rs/clap/). `-h` показывает краткую справку,
`--help` — подробные описания аргументов и флагов, значения по умолчанию, зависимости и примеры:

```sh
jpdict --help
jpdict search-at --help
jpdict help eval
jpdict --version
```

Экспериментальные опции находятся в разделе `Experimental options` и помечены `[EXPERIMENTAL]`.
Они выключены по умолчанию. Зависимости флагов проверяются до открытия словарей и датасетов.
Для буквального запроса, похожего на флаг, используется разделитель `--`:
`jpdict lookup data/kolobok -- --help`.

### Текст и JSON

Команды приложения принимают глобальные `--format text|json` и `--quiet` (`-q`) до или после
имени команды. Для служебной `help` глобальные опции ставятся перед ней:
`jpdict --format json help search-at`. По умолчанию вывод текстовый.
JSON использует общий контракт движка, включая статьи с исходным glossary,
точным строковым `score` и диапазонами UTF-8/UTF-16:

```sh
cargo run --manifest-path jp-dictionary/Cargo.toml -p jpdict -- \
  --format json --quiet lookup jp-dictionary/data/kolobok 猫
```

Успешный ответ — один JSON-документ в `stdout` с полями `schema_version`, `command`
и `result`. Для нескольких запросов `result` содержит массив в порядке запросов.
Справка и версия также используют эту оболочку: `command` равен `help` или `version`,
`result` содержит строку, сгенерированную clap.
Ошибка завершает процесс кодом 1, оставляет `stdout` пустым и записывает в `stderr`
JSON с полями `schema_version`, `command` и `error: { code, message, request_id }`.
Например, некорректное смещение даёт `InvalidArguments`, а смещение внутри суррогатной
пары — `InvalidPosition`. `--quiet` скрывает замеры времени, но сохраняет ошибки.
Закрытый принимающей стороной pipe завершает вывод успешно.

Текстовый режим обрабатывает каждый элемент glossary отдельно: использует переводы
из распознанной семантической разметки либо общую текстовую проекцию. `eval --output`
по-прежнему сохраняет сам отчёт без CLI-оболочки.

## Контракты API

`Engine` – клонируемый дескриптор пути с опциональным профилем частот из ZIP или выбором установленного словаря. `open` проверяет существующий каталог SQLite,
не создаёт пустую базу. `session` открывает read-only базы активных snapshot и проверяет
их идентификаторы и обязательные данные. Каждая `LookupSession` владеет соединениями SQLite: методы принимают `&self`, но сессия не `Sync`
и работает в одном потоке за раз (`HostSession` закрывает её мьютексом); для независимых запросов создавайте разные сессии. Обновление не меняет данные уже
открытой сессии. Порядок словарей – порядок установки.

`lookup_exact(query, limit)` возвращает лёгкие заголовки без JSON-тел, положительный
лимит обязателен. Поиск точный по написанию или эффективному чтению: пустое исходное
reading означает написание. Строки идут в числовом порядке банков и строк; совпадение
по обоим ключам не дублирует строку. `truncated` сообщает об усечении общей выдачи.
`load_article(&EntryRef)` отдельно читает тело и вычисляет переводы. `EntryRef` содержит
типизированные snapshot и ID строки, а не Yomitan sequence; ссылка из другой версии,
не открытой этой сессией, отклоняется.

`lookup_at(text, position, &options, &cancellation)` ищет точные фрагменты, содержащие нажатый
Unicode-символ, включая возможное начало слова слева. Генератор
[language::japanese](src/language/japanese.rs) не знает о SQLite; модуль
[lookup](src/lookup.rs) передаёт исходные ключи в точный поиск и возвращает
`LookupAtHit { hit, span }`. Тела статей по-прежнему загружаются отдельно.

```rust,no_run
use jp_dictionary::{CancellationToken, Engine, LookupAtOptions, Utf8Offset};

fn main() -> Result<(), jp_dictionary::Error> {
    let session = Engine::open("data/dictionaries")?.session()?;
    let text = "🍡日本へ行く。";
    let position = Utf8Offset::new(text, 7)?;
    let cancel = CancellationToken::default();
    let result = session.lookup_at(text, position, &LookupAtOptions::default(), &cancel)?;
    for found in &result.hits {
        println!("{} → {}", &text[found.span.range()], found.hit.term);
    }
    println!("Ограничения: {:?}", result.limits_reached);
    Ok(())
}
```

Позиция должна быть границей скаляра строго внутри переданного текста; конец строки
не считается нажатым символом. `Utf8Offset` и `Utf16Offset` проверяются повторно в каждом запросе,
поскольку не содержат ID документа. `Utf8Span` и `Utf16Span` хранят проверенные исходные границы,
а `TextCoordinateMap` строит двусторонний индекс скалярных границ `(utf8_byte, utf16_unit)`
для преобразований за $O(\log N)$. Смещение внутри суррогатной пары UTF-16 (`0xD800..=0xDFFF`,
например единица `1` внутри `🍡` или `𠮷`) отклоняется с `Error::InvalidUtf16Position`.
`lookup_at` и `lookup_japanese_at` принимают позицию как `TextPosition`: `Utf8Offset` или `Utf16Offset`
(через `From`). Позиция UTF-16 внутри суррогатной пары или в конце текста даёт `Error::InvalidUtf16Position`.
Для KMP/Swift есть модуль [`contract`](src/contract.rs)
([решение 0006](../docs/decisions/0006-host-contract-and-utf16.md)).

Кандидаты состоят из букв, чисел, японских знаков озвончения, combining accents
U+0300–U+036F и variation selectors. Пробелы, пунктуация и обычные emoji разделяют
фрагменты; фразы через такие границы этот режим не ищет. Длина считается в Unicode
scalar values, не в графемах. Политика границ не является морфологической сегментацией.
Сначала идут более длинные фрагменты, затем более ранние начала, порядок словарей
и строк. Одинаковая статья на разных диапазонах сохраняется отдельными совпадениями.
Контекст, score, частоты и части речи пока не влияют на порядок.

По умолчанию `LookupAtOptions` задаёт `limit = 20`, `max_word_chars = 32`,
`max_candidates = 1024`; определения находятся в [lookup.rs](src/lookup.rs).
Длина настраивается в пределах 1–256, остальные бюджеты должны быть положительными;
лимит результатов с проверочным элементом должен помещаться в i64.
`limits_reached` различает `WordLength`, `Candidates`, `Results`;
`truncated()` сообщает о любом из них. Достижение лимита без пропуска совпадения
не помечает выдачу `Results`. При ограниченном поиске пустая выдача не доказывает
отсутствие более длинного слова или результата среди непросмотренных кандидатов.
`candidates_searched` считает проверенные фрагменты. Токен отмены передаётся последним аргументом каждого
поискового метода `LookupSession` и проверяется между этапами и запросами; отдельный SQL-вызов он не прерывает.

`resolve_form_of(&EntryRef, &FormOfOptions, &CancellationToken)` отдельно обходит сохранённые словарные
ссылки, используя только таблицу FormOf и лёгкие заголовки. Цель ищется точно по
написанию или эффективному чтению исключительно в том же snapshot, что и исходная
статья. Другой словарь не подставляет свою статью при отсутствии цели.

```rust,no_run
use jp_dictionary::{CancellationToken, Engine, FormOfOptions, FormOfOutcome};

fn main() -> Result<(), jp_dictionary::Error> {
    let session = Engine::open("data/dictionaries")?.session()?;
    let cancel = CancellationToken::default();
    for source in session.lookup_exact("喰べる", 20)?.hits {
        let result = session.resolve_form_of(&source.entry, &FormOfOptions::default(), &cancel)?;
        for path in &result.paths {
            if matches!(path.outcome, FormOfOutcome::Terminal) {
                if let Some(last) = path.steps.last() {
                    let article = session.load_article(&last.target.entry)?;
                    println!("{}: {:?}", article.term(), article.meanings());
                }
            }
        }
        println!("Ограничения: {:?}", result.limits_reached);
    }
    Ok(())
}
```

`FormOfResolution` всегда сохраняет `source`. Каждый `FormOfPath` содержит шаги
`link → target`: источник ссылки, её ordinal среди FormOf с нуля, исходные правила
и заголовок цели. Разные цели и разные пути к одной статье не объединяются.
Цикл определяется по EntryRef-предкам конкретного пути. Порядок – детерминированный
обход в глубину, ссылки в исходном порядке, цели в порядке строк.

`FormOfOutcome` различает `Terminal`, `MissingTarget`, `Cycle`, `DepthLimit`,
`LinkLimit`, `TargetLimit`. Terminal означает только отсутствие следующих FormOf,
не наличие перевода. Если у исходной статьи нет ссылок, возвращается Terminal
с пустой цепочкой. Собственное содержимое исходной и промежуточных статей не теряется:
оно доступно по их EntryRef. Исходный диапазон `lookup_at` остаётся у исходного hit,
а не заменяется координатами словарной формы.

По умолчанию `FormOfOptions` задаёт глубину 8, бюджет ссылок 64 и целей 128
([form_of.rs](src/form_of.rs)). Глубина поддерживается в пределах 0–64; 0 запрещает
переходы. Бюджеты ссылок и целей положительны, действуют на весь вызов и вместе
с проверочным элементом должны помещаться в i64. Партия ссылок/целей резервирует
бюджет перед спуском, включая ожидающие обработки соседние ветви. При исчерпании
сохраняются частичные пути с явной причиной остановки; `truncated()` отражает
`limits_reached`. Цикл и отсутствующая цель сами по себе не являются усечением.
`links_read` и `targets_followed` не включают пробные строки за пределами бюджета.
Настройки поиска в тексте и разрешения ссылок пока независимы: у каждого вызова
свой бюджет, а токен отмены можно передать общий. Отдельный SQL-вызов не прерывается.
Правила FormOf сохраняются как данные; их языковой смысл пока не интерпретируется.
Обоснование и цена выбранного контракта: [решение 0004](../docs/decisions/0004-form-of-resolution.md).

`lookup_japanese(query, &JapaneseLookupOptions, &cancellation)` проверяет всю строку, а
`lookup_japanese_at(text, position, &options, &cancellation)` – фрагменты вокруг нажатия через тот же
конвейер. [language::deinflect](src/language/deinflect.rs) и
[language::normalize](src/language/normalize.rs) генерируют кандидатов
без SQLite; [japanese_lookup](src/japanese_lookup.rs) опрашивает SQLite пакетами
уникальных пар `(word, class)`, проверяет правила и задаёт порядок.
`JapaneseLookupHit` содержит `hit`, исходный `span`, `normalizations` (`from`, `to`,
`NormalizationRule`), `transformations` в порядке обратного анализа (`from`, `to`,
`Inflection`, `required_class`) и `form_of` (пути `FormOfPath`, если включено
`options.form_of = Some(FormOfOptions)`). Прямое совпадение имеет пустую цепочку;
MatchKind относится к конечному ключу поиска, не ко всей словоформе. Тела не читаются;
по умолчанию `options.normalization` и `options.form_of` равны `None` (в CLI `search`/`search-at`
включены `Some(NormalizationOptions::default())` и `Some(FormOfOptions::default())`).

```rust,no_run
use jp_dictionary::{CancellationToken, Engine, JapaneseLookupOptions, Utf8Offset};

fn main() -> Result<(), jp_dictionary::Error> {
    let session = Engine::open("data/dictionaries")?.session()?;
    let text = "🍡食べました。";
    let result = session.lookup_japanese_at(
        text,
        Utf8Offset::new(text, 7)?,
        &JapaneseLookupOptions::default(),
        &CancellationToken::default(),
    )?;
    for found in &result.hits {
        println!("{} → {}: {:?}", &text[found.span.range()], found.hit.term, found.transformations);
    }
    println!("Ограничения: {:?}", result.limits_reached);
    Ok(())
}
```

Преобразованный кандидат допускается только при наличии точного токена `v1`, `v5`,
`vs`, `vz`, `vk` или `adj-i` в исходном rules. Проверка выполняется до SQL LIMIT, включая
совпадения по чтению. Подстроки вроде `v10` не подходят; пустой/неизвестный rules
не угадывается. Прямой поиск сохраняет такие записи, в том числе 有らない/在らない
с чтением あらない. Это проверка класса спряжения, не контекстное определение POS.

Класс `Zuru` соответствует тегу `vz`: `論じました → 論ずる`, `論ぜず → 論ずる`,
`論じられる`/`論ぜられる → 論ずる`. Цепочки со вспомогательными глаголами сохраняют
`required_class = Zuru` на последнем шаге. Уже импортированные словари распознают `vz` без переимпорта.

Набор покрывает вежливые (`-ます`, `-ました`, `-ません`, `-ませんでした`, `-ましょう`/`-ましょ`, `-まして`, у i-прилагательных `-くありません(でした)`),
почтительные глаголы с основой на `い` (`いらっしゃいます`, `なさいませ`, `くださいました`, `ございます`), отрицательные,
отрицательная просьба `-ないでください`/`-ないで下さい`, отрицательная те-форма `-ないで` и te-конструкции над ней
(`-ないでいる`, `-ないでおく`: `食べないでおく → 食べない → 食べる`),
past/te-формы, потенциал, пассив, каузатив, каузатив-пассив, дезидератив (`-たい`), волитив (`-よう`/`-おう`), императив и разговорные
вспомогательные конструкции (`-ている`/`-てる`/`-ておる`, `-ちゃう`/`-てしまう`, `-とく`/`-ておく`) для основных
классов глаголов и изменения i-прилагательных. Цепочку из нескольких шагов ограничивают два условия.
Правило снимает окончание с формы своего класса: `-ている` спрягается как Ichidan, `-てしまう` как Godan, `-たい` и `-ない`
как i-прилагательные. После каждого шага таблица `Inflection::inner` в `src/language/deinflect.rs` называет формы,
которые могут стоять внутри снятой: под прошедшим `-た` стоит составное на て, под составным на て (`-ている`, `-てしまう`,
`-ておく`, `-てみる`, `-ていく`, `-てくる`, `-てあげる`, `-てくれる`, `-てもらう`, `-てある`) стоят залог, каузатив, `-たがる` и другое составное на て, под
пассивом стоит каузатив. Поэтому `食べさせられている → 食べさせられる → 食べさせる → 食べる` и
`食べてしまっている → 食べてしまう → 食べる` разбираются, а `食べられさせる` нет. Другие цепочки:
`食べさせられなかった → 食べさせられない → 食べさせられる → 食べる`,
`食べたくなかった → 食べたくない → 食べたい → 食べる`. Решения — в записях [0020](../docs/decisions/0020-deinflection-depth-polite-forms-and-te-compound-layers.md) и [0026](../docs/decisions/0026-deinflection-order-by-inner-forms.md). Опциональная посимвольная нормализация
(`NormalizationOptions`) раскрывает полуширинную катакану, разложенные знаки озвончения,
катакану в хирагану, чисто хираганное написание в катакану, знаки повтора (`々`, `ゝ`, `ゞ`, `ヽ`, `ヾ`)
и разговорный знак долготы (`ー`, включая `きれー → きれい` и `おーきい → おおきい`),
сохраняя исходный `Utf8Span` и не разрезая кластеры озвончения. Untagged-вариант с FormOf не получает класс автоматически от цели.
Варианты раскрытия каждого `ー` комбинируются в пределах общего `max_candidates`;
при усечении поиск сообщает `JapaneseLookupLimit::Candidates`. Флаг `prolonged_sound = false` выключает эти преобразования.

По умолчанию `JapaneseRanking::Lexical` ранжирует статьи внутри одного исходного
диапазона: порядок установки словарей, пути без обратного преобразования каны перед
`HiraganaToKatakana`, совпадение написания (`Term`/`Both` перед
`Reading`), score по убыванию, число морфологических шагов, число нормализаций.
Числа score сравниваются точно, включая дроби, большие целые и экспоненты; их
исходное хранение не меняется. SQL применяет это предпочтение до отсечения строк.
Тела статей для ранжирования не читаются.

Позиции диапазонов сохраняют прежний порядок: длина фрагмента по убыванию,
отсутствие `HiraganaToKatakana`, отсутствие деинфлексии, число морфологических шагов, отсутствие нормализации,
число нормализаций, начало, стабильный порядок правил. Это позволяет поднять
出来る над отдельной статьёй 出来た на том же диапазоне, сохранив выбор диапазона.
`JapaneseRanking::SourceOrder` возвращает прежний порядок путей/словарей/строк.
Ранжированные режимы оставляют лучший путь к каждой статье на исходном диапазоне до применения `limit`:
например, `食べられる → 食べる` через Passive и Potential занимает одно место.
Сохраняется путь, который выше по выбранному ранжированию; при равенстве — первый в порядке правил.
Разные статьи и диапазоны сохраняются. `SourceOrder` сохраняет все пути для сравнения.

`NormalizationOptions::hiragana_to_katakana` включён в `NormalizationOptions::default()`:
`こーひー → コーヒー` находит катаканное написание или чтение без изменения
исходного диапазона. Направление применяется к чистой хирагане и `ー`, включая
результат объединения озвончения и раскрытия хираганных знаков повтора. Оно
не превращает смешанное `でカンタ` в `デカンタ` и не обращает предыдущий
`KatakanaToHiragana`. Существующий прямой/деинфлектированный разбор того же
диапазона предпочтительнее нового варианта: `しゃべる` сохраняет `喋る`
выше `シャベル`. При `false` восстанавливается прежний набор преобразований.
В старом JSON без этого поля serde использует `false`; нормализация
целиком остаётся опциональной (`JapaneseLookupOptions::normalization = None`).

`NormalizationOptions::default()` также включает четыре флага решения 0014.
`kana_script_boundary` не переводит катакану в хирагану через переход
хираганы в катакану внутри диапазона (`急いで|ﾀｸｼｰ`). `emphatic_sequences`
схлопывает серии `っ`/`ー` и читает `〜` после каны как `ー` (`やっっった`, `すご〜い`).
`nfkc` приводит полноширинную латиницу, CJK-совместимые знаки и `㍿` к NFKC.
При этих двух флагах поиск по нажатию включает в диапазон `〜`, `～`, `~` и знаки
U+3300–33FF, иначе они обрывали бы слово.
`kanji_variants` заменяет 異体字 на 親字 (`國 → 国`) по таблице из 2129 пар,
собранной из `kanji-processor` (MIT) и Unicode Unihan `kJapaneseNewVariant`
(Unicode License v3). Тексты лицензий лежат в
[third_party/kanji-variants](third_party/kanji-variants), их нужно включить в
уведомления приложения. Замороженные пулы записаны на профиле без флагов решения 0014 и `variation_selectors`
(`context_retrieval_v3()` в `tests/common/mod.rs`). Замеры — в
[решении 0014](../docs/decisions/0014-orthographic-normalization.md).

`variation_selectors` включён в `NormalizationOptions::default()`: шаг `VariationSelector`
убирает U+FE00–FE0F и U+E0100–E01EF при сравнении со словарём. Например, `食<U+E0100>べる`
находит `食べる`. Исходный диапазон и подсветка включают селектор; кандидаты не отделяют его
от предшествующего знака. При равных остальных условиях точное словарное написание с селектором идёт раньше.
Флаг можно выключить отдельно; без нормализации селектор сохраняется в поисковом тексте.

Для контекстного ранжирования доступен `diversify_spans = true`
в `JapaneseLookupOptions`; по умолчанию он выключен. До отсечения `limit` отбирается по одному лучшему хиту каждого
исходного диапазона, затем вторые и так далее. Выбранные хиты возвращаются
в прежнем относительном порядке. Первый ответ сохраняется, короткий диапазон
может попасть в пул раньше множества статей длинного фрагмента. Бюджеты
не увеличиваются; `SourceOrder` с этой опцией отклоняется. В CLI:
`jpdict search-at <store> --diverse-spans [--frequency <zip>] <offset> <text>`.
Результаты, нижние позиции и ограничения — в [проверке извлечения](../docs/datasets/context-retrieval-v3/README.md).

### Контекстное ранжирование

`context.rerank = true` переставляет найденные хиты по морфологическому разбору
всего текста: хит, который начинается у токена под нажатием и кончается на его
границе или на границе цепочки вспомогательных форм, поднимается выше. Если
цепочка деинфлексии хита объясняет хвост из форм решений 0011–0013, граница
слова продлевается через этот хвост: `書け|ば`, `浴び|さす`, `食べ|ながら`. `て` с
вспомогательным глаголом входит в слово так же: `支えておいた` (`ておく`, затем `支える`),
`読んでいる`, `してしまった`, `試してみた` — одно слово с несколькими шагами деинфлексии
([решение 0019](../docs/decisions/0019-te-chains-are-one-word.md)). Формы, которых нет в
деинфлекторе (`-てくれる`, `-てある`), остаются на `て`. Защитные
правила возвращают прежний порядок, если разбор противоречит словарной статье
(список в [guards.rs](src/context/guards.rs)). Хиты не добавляются и не удаляются.
Код лежит в `src/context/`: `boundaries.rs` предлагает границы слова под нажатием,
`guards.rs` держит защитные правила, `expression.rs` подтверждает словарные выражения,
`pos.rs` называет части речи UniDic, о которых спрашивают правила.

Отдельная опция `context.filter_katakana_names = true` удаляет пути `KatakanaToHiragana`
для целого катаканного токена, который анализатор пометил `名詞, 固有名詞, 人名` без OOV и без канонической
формы на кандзи. Фильтр выполняется до поиска и лимита хитов, требует подключённого анализатора
и выключен по умолчанию. Прямые совпадения и другие пути сохраняются; обычная катакана не фильтруется.
Географические имена и токены без подтипа `人名` сохраняются: Sudachi может прочитать стилистическое
`ﾀﾍﾞﾙ` как название места. Генерационные бюджеты сохраняются, включая сообщения об их исчерпании.
Число удалённых кандидатов возвращается в `katakana_name_candidates_filtered`.
CLI: `search-at --context <system.dic> --filter-katakana-names`; для сравнения профилей:
`eval --context <system.dic> --filter-katakana-names`.
Опция выключена по умолчанию, требует позицию в тексте и анализатор, подключённый
к `Engine`. Без них поиск вернёт `InvalidLookupOptions`.

Анализатор Sudachi живёт в крейте [`jp-dictionary-sudachi`](crates/jp-dictionary-sudachi/) и открывает системный словарь
SudachiDict; правила проверены с SudachiDict small 20261015 в режиме C. Словарь
в библиотеку не входит: хост передаёт путь в `SudachiAnalyzer::open` или `Vec<u8>`
в `SudachiAnalyzer::from_bytes`. Во втором случае используются встроенные ресурсы,
байты словаря остаются в памяти анализатора; браузерный адаптер может
читать их из OPFS. Тест
[`sudachi_bytes.rs`](crates/jp-dictionary-sudachi/tests/sudachi_bytes.rs) сравнивает оба способа на 1330 текстах
замороженных наборов. Свой анализатор можно
подключить через trait `ContextAnalyzer`, но числа проверки к нему не переносятся.
Крейт собирает копию Sudachi из [`third_party/sudachi-rs`](third_party/sudachi-rs/README.md) с уже наложенными
патчами для Android и wasm32 ([решение 0034](../docs/decisions/0034-sudachi-patches-in-the-repository-and-no-meanings-in-the-tap.md)).
Официального Sudachi на crates.io нет, поэтому `jp-dictionary-sudachi` подключается из git-репозитория.

```rust,ignore
use jp_dictionary::{
    CancellationToken, Engine, FrequencyDictionary, FrequencySource, JapaneseLookupOptions, Utf8Offset,
};
use jp_dictionary_sudachi::SudachiAnalyzer;
use std::sync::Arc;

fn main() -> Result<(), jp_dictionary::Error> {
    let frequency = FrequencyDictionary::open("frequency.zip", None)?
        .expect("the archive declares frequencyMode");
    let engine = Engine::open("data/dictionaries")?
        .with_frequency(FrequencySource::Archive(Arc::new(frequency)))
        .with_context_analyzer(Arc::new(SudachiAnalyzer::open("system.dic")?));
    let session = engine.session()?;
    let text = "押したくなかった";
    let found = session.lookup_japanese_at(
        text,
        Utf8Offset::new(text, 0)?,
        &JapaneseLookupOptions::contextual(),
        &CancellationToken::default(),
    )?;
    println!("{:?}", found.context); // Some(ContextRanking { reordered, fallbacks, promotions })
    Ok(())
}
```

`JapaneseLookupOptions::contextual()` собирает проверенный профиль: Top-20,
нормализация, FormOf, `FrequencyGuarded`, `diversify_spans` и контекст.
Поле `context` результата сообщает, изменился ли порядок, какие защитные правила вернули прежний
порядок (`fallbacks`, варианты `ContextFallback`) и какие правила после них подняли хит вперёд (`promotions`,
варианты `ContextPromotion`). Продвижение `DictionaryExpressionAtStart` значит, что нажатие пришлось на первый токен
словарного выражения из целых токенов анализатора (с глаголом в конце, как `見に行く`, или буквального
выражения, как `一言二言` и `机上の空論`; наречия в кане, как `あまりにも`, подтверждаются по чтению; выражения от трёх знаков
на частице или вспомогательном слове, как `にして` и `ざるを得ない`, и их написание в кане, как `とのこと` для `との事`; вежливые и прошедшие формы таких выражений, как `ことができます` и
`ずにはいられなかった`), и
выражение поставлено первым; порядок остальных результатов не менялся. Выражение того же диапазона, что и
первая карточка, встаёт перед ней, если ему нужно меньше шагов деинфлексии: `出て来る` перед `出る` с цепочкой
`DirectionalToward` для `出て来ていた`. Правила и цена — в
[решении 0018](../docs/decisions/0018-dictionary-expressions-first-in-context-ranking.md) и
[решении 0021](../docs/decisions/0021-expressions-that-start-on-a-particle-first-in-context-ranking.md) и
[решении 0022](../docs/decisions/0022-inflected-expressions-that-start-on-a-particle-first-in-context-ranking.md).
Если анализатор возвращает `Error::ContextAnalysis`, поиск сохраняет словарный и частотный порядок,
а поле `context` остаётся `None`. Ошибки разбора не кэшируются: следующий запрос повторяет анализ.
Прямой вызов `SudachiAnalyzer::analyze` сообщает ошибку при превышении 49 149 исходных
байт UTF-8 или 65 535 байт после нормализации. Например, `㍿` расширяется в `株式会社`,
поэтому 5462 таких символа превышают второй лимит уже при 16 386 исходных байтах.
Для контекста передавайте предложение или абзац. Tokenizer кэшируется в самом анализаторе,
поэтому удаление анализатора освобождает словарь даже при живых worker-потоках
(`SudachiAnalyzer` в `crates/jp-dictionary-sudachi/src/lib.rs`). В CLI, при сборке `jpdict` с `--features sudachi`:
`jpdict search-at <store> --diverse-spans --frequency <zip> --context <system.dic> <offset> <text>`.
Выбор вариантов, проверка на 1330 запросах и цена — в
[решении 0010](../docs/decisions/0010-context-ranking-in-sdk.md).

`morphology.extended = true` по умолчанию добавляет `-たがる` через `-たい` и
`-だろう`/`-でしょう` после простого сказуемого. Они используют те же классы и
бюджеты; цепочка `食べたがらなかっただろう` состоит из пяти шагов и помещается в глубину 6 по умолчанию.

`morphology.stem = true` по умолчанию снимает формы, которые кончаются на основе:
голую основу 連用形 (`持ち歩き → 持ち歩く`, `話し → 話す`, `包まれ → 包む`),
наречную `-く` и классическую `-き` прилагательного (`強く → 強い`, `白き → 白い`),
`-ず` (`書かず → 書く`), `-そう` (`食べそう → 食べる`, `よさそう → よい`) и короткий
каузатив `-す`/`-さす` (`使わす → 使う`, шаг `ShortCausative`). Основа Ichidan принимается, только если
кончается на кану ряда い/え или на иероглиф. `-てい` не разбирается как основа
`-ている`. Опция удваивает число кандидатов на длинных строках, поэтому бюджет
`max_candidates` исчерпывается раньше. Исторические варианты eval и замороженный
тест контекста её выключают. Замеры на 1330 запросах — в
[решении 0011](../docs/decisions/0011-stem-morphology.md).

`morphology.connective = true` по умолчанию снимает связочные формы: `-ば`
(`書けば`, `食べなければ`, `高ければ`), `-たら`, `-たり`, сокращённые `-ちゃ`/`-じゃ`,
`-ながら` после 連用形, вспомогательное `-すぎる`/`-過ぎる` (`食べすぎた`, `高すぎる`) и сокращённое
`-ば` на `-ゃ`: `見りゃ`, `書きゃ`, `高けりゃ`, `行かなきゃ`.
Исторические варианты eval и замороженный тест контекста её выключают.
Замеры и известная ошибка с `ー` на конце диапазона — в
[решении 0012](../docs/decisions/0012-connective-morphology.md).

`morphology.auxiliary = true` по умолчанию снимает вспомогательные глаголы и суффиксы:
`-ちまう`, `-なさい`, `-ぬ`/`-ざる`/`-ねば`, разговорное `-ん`, `-まい`, `-さ` (`高さ → 高い`),
`-げ`, `-やがる`, `-やしない`/`-やしません`, `-てください`, `-てみる`, `-ていく`/`-てく`, `-てくる`, `-てあげる`/`-てやる`,
`-てくれる`/`-てくださる`, `-てもらう`/`-ていただく` и `-てある`. Сюда же входят разговорные слияния из правил Yomitan:
`知らねえ → 知らない`, `分かんない → 分からない` и запрет `忘れんな → 忘れる` (решение
[0033](../docs/decisions/0033-colloquial-forms-and-te-constructions-of-giving-and-receiving.md)).
Прошедшее `-ていた` не читается как `-てく`: годан-правило глаголов на く не даёт основу на `てく`.
`morphology.kansai` по умолчанию выключена. Она снимает `-へん`/`-ひん`
(`書かへん → 書く`) и формы `買うて`, `買うた`, `買うたら`, `買うたり`. Исторические
варианты eval и замороженный тест контекста выключают обе опции. Замеры и
разбор покрытия НЯРС — в [решении 0013](../docs/decisions/0013-auxiliary-morphology-and-context-tails.md).

Частотный профиль подключается явно, с сохранением ревизии, SHA-256 и исходного
index. Поддерживаются числовые частоты Yomitan v3: меньший `rank-based` или
больший `occurrence-based`, отдельно для написания и чтения. `frequencyMode` необязателен:
`FrequencyDictionary::open(path, mode)` принимает явное направление, которое заменяет объявленное, и
возвращает `Ok(None)`, если направления нет ни там, ни там. Такой ZIP проходит проверку, но приора не даёт. При явном `Rank`
нулевые значения словаря `occurrence-based` отбрасываются, а не отклоняют архив.
Отсутствующее значение не считается нулевой частотой. В режиме `FrequencyGuarded`
после словарного score сравнивается число вспомогательных преобразований
(потенциальность, пассив, каузатив, желание, прогрессив и похожие конструкции),
затем частота и общая сложность пути. Обычные окончания времени и вежливости
не увеличивают эту стоимость. Так `入れました → 入れる` опережает дополнительное
`→ 入る`, а отдельная статья `挙げた` не получает безусловного преимущества
перед `挙げる`. Дополнительные анализы сохраняются. `Frequency` оставлен с прежним
порядком: score, частота, сложность пути. В обоих режимах частоты сортируются до
SQL LIMIT внутри одного ключа; пути сравниваются в ограниченном пуле.

```rust,no_run
use jp_dictionary::{
    CancellationToken, Engine, FrequencyDictionary, FrequencySource, JapaneseLookupOptions, JapaneseRanking,
};
use std::sync::Arc;

fn main() -> Result<(), jp_dictionary::Error> {
    let frequency = FrequencyDictionary::open("frequency.zip", None)?
        .expect("the archive declares frequencyMode");
    let engine = Engine::open("data/dictionaries")?
        .with_frequency(FrequencySource::Archive(Arc::new(frequency)));
    let session = engine.session()?;
    let mut options = JapaneseLookupOptions::default();
    options.ranking = JapaneseRanking::FrequencyGuarded;
    let found = session.lookup_japanese("みました", &options, &CancellationToken::default())?;
    println!("{:?}", found.hits);
    Ok(())
}
```

Для уже импортированных словарей доступен `Engine::with_frequency(FrequencySource::Installed { preferred, mode })`:
`preferred: None` выбирает первый подходящий включённый словарь в порядке установки,
`Some(DictionaryId)` задаёт предпочтение. Удалённый, отключённый или неподходящий
словарь уступает место следующему. Выбор делается в одной транзакции каталога с
остальными снимками сессии. Частоты читаются потоком из `term_meta` установленной
SQLite-базы; исходный ZIP не нужен. Словарь без известного `frequencyMode` пропускается.
`mode: Some(FrequencyMode)` читает значения предпочтённого словаря
в заданном направлении без повторного импорта. Запасной словарь сохраняет своё направление.
Профиль, собранный из строк, переиспользуется сессиями того же снимка. Отсутствующие, нечисловые и непригодные числовые значения не
создают ключа ранжирования; если пригодных ключей нет, словарь пропускается.
Сессия сохраняет неизменяемый профиль, поэтому последующие изменения установки
не меняют уже открытый поиск. Проверки: [installed_frequency.rs](tests/installed_frequency.rs).
SDK оставляет выбор `JapaneseRanking` хосту; если подходящего словаря не оказалось,
хост может проверить `session.frequency_dictionary()` и оставить `Lexical`.

Профиль из ZIP загружайте один раз и разделяйте Arc между Engine/сессиями. Без профиля
выбор Frequency или FrequencyGuarded возвращает ошибку. Большой исходный ZIP требует памяти при
загрузке; Jiten не включён в библиотеку автоматически. Измерения и ограничения —
в [0008](../docs/decisions/0008-frequency-and-morphology.md).
В CLI доступен `search <store> --frequency <ZIP> <query>` и
`search-at <store> [--utf16] --frequency <ZIP> <offset> <text>`; оба выбирают FrequencyGuarded.
Для сравнения отдельных изменений:

```sh
mise exec rust@1.100.0 -- cargo run --offline --release --manifest-path jp-dictionary/Cargo.toml \
  -p jpdict -- eval jp-dictionary/data/kolobok docs/datasets/sdk-eval-v1.jsonl \
  --frequency docs/datasets/jiten-frequency/jiten-global-2026-10-21.zip \
  --output /private/tmp/eval-results-frequency-guarded-v1.json
```

С частотным ZIP оба читательских профиля ранжируют через `FrequencyGuarded`. [Решение 0009](../docs/decisions/0009-guarded-frequency-ranking.md)
содержит сравнение с Yomitan/Jiten, результаты на НЯРС и новой автоматической
выборке; [протокол](../docs/datasets/frequency-guarded/README.md) объясняет её ограничения.

По умолчанию – 20 результатов, длина 32, 1024 исходных фрагмента, общий бюджет
4096 кандидатов, глубина 6 ([настройки](src/japanese_lookup.rs)); шесть шагов нужны для `食べさせられたくなかったです`. Длина поддерживается
в пределах 1–256, бюджеты кандидатов – 1–65536, глубина – 0–8. Глубина 0 оставляет
только прямые ключи и сообщает Depth, если преобразование было пропущено.
Исходные ключи входят в общий бюджет. В режимах Lexical/Frequency/FrequencyGuarded тот же `max_candidates`
отдельно ограничивает число закешированных заголовков и число путей в пуле
ранжирования. Итоговый `limit` применяется после ранжирования. Generation идёт в ширину до обращения к SQL;
`source_candidates`, `candidates_generated`, `candidates_searched` разделены.
`limits_reached` различает WordLength, SourceCandidates, Candidates, Depth, Results, RankingCandidates,
FormOfDepth, FormOfLinks, FormOfTargets;
`truncated()` отражает неполный поиск, включая пустую выдачу. У целой строки сверх
лимита длины выдача пустая с WordLength. Точные длинные ключи ищите через lookup_exact.
Отмена проверяется между кандидатами, батчами и после поиска; отдельный SQL-вызов не прерывается.
Бюджет общего вызова не сбрасывается для каждого фрагмента/пути, а при заданном
`options.form_of` бюджет ссылок и целей `FormOfOptions` также разделяется между всеми
найденными хитами запроса (`form_of_links_read`, `form_of_targets_followed`).
Подробности: [решение 0005](../docs/decisions/0005-bounded-deinflection.md) и
[решение 0007 о ранжировании](../docs/decisions/0007-lexical-ranking.md).

`DictionaryInfo` содержит ID, счётчики, SHA-256 и `uninterpreted_banks`.
`metadata(snapshot)` возвращает полные исходные метаданные.
`load_resource(snapshot, path)` читает исходные байты CSS, изображений и прочих файлов;
отсутствие ресурса – `None`. Ресурсы не извлекаются в пути из ZIP и не исполняются.
Санитизация HTML/CSS перед показом остаётся обязанностью будущего рендерера.

Для замены задайте `ImportOptions.replace = Some(id)`. Название не определяет
идентичность. `Importer::import_reader` вызывает callback прогресса в потоке импортёра;
`CancellationToken` можно клонировать и отменить из другого потока. Отмена проверяется
между чтениями, строками и перед коммитом, но не прерывает отдельный SQL-вызов.
`ImportLimits` ограничивает файлы, фактические распакованные байты, размер строки,
число записей и число строк метаданных (`max_meta_rows`, 5 млн); настройки по умолчанию см. в [installation.rs](src/installation.rs).

### Общий контракт интеграции (`jp_dictionary::contract`)

Модуль [`contract`](src/contract.rs) предоставляет owned DTO и фасады `HostEngine`
и `HostSession` для native-биндингов, браузерного WebAssembly и CLI. На native-целях
фасады реализуют `Send + Sync`, как требуют UniFFI, Kotlin Coroutines и Swift Concurrency.
Способ генерации биндингов и интерфейс приложения остаются в адаптере:

- Все запросы и ответы содержат `request_id: u64` и используют типы фиксированной разрядности (`u32`, `u64`, `i64`) без заимствований, `usize`, `RawValue` или типов `rusqlite`.
- Позиционные запросы (`LookupAtRequest`, `JapaneseLookupAtRequest`) принимают `CoordinateUnit::Utf8Bytes` или `CoordinateUnit::Utf16CodeUnits`, возвращают разрешённую позицию `DualOffset { utf8, utf16 }` и для каждого совпадения — `DualSpan { utf8: Span, utf16: Span }`.
- `HostSession::cancel(request_id)` и `HostEngine::cancel(request_id)` взводят токен отмены без ожидания мьютекса SQLite.
- Ошибки возвращаются в виде `ContractError { code: ContractErrorCode, message, request_id }`.
- `CONTRACT_SCHEMA_VERSION` задаёт версию сериализованного контракта. Идентификаторы правил,
  лимитов и ошибок закреплены методами `as_str()` и именами Serde; `Debug` предназначен для отладки.
- Текст или запрос одного lookup ограничен `MAX_LOOKUP_TEXT_BYTES` (1 МиБ в UTF-8),
  число ruby — `MAX_LOOKUP_RUBY_COUNT` (65 536), сумма их чтений —
  `MAX_LOOKUP_RUBY_READING_BYTES` (1 МиБ в UTF-8). Превышение даёт `LimitExceeded`
  с `request_id` до построения карты координат и копирования текста. Ruby используют
  одну карту `TextCoordinateMap` на запрос; каждое преобразование занимает $O(\log N)$.
- `Article::score` сохраняет точное число строкой, `score_f64` служит приближённым представлением.
- `Article` не несёт строку записи целиком: содержимое статьи лежит в `glossary` один раз.
  Адаптеры должны сохранять точное значение `score`, если клиент использует исходные оценки.
- Варианты `GlossaryItem` и `FormOfOutcome` сериализуются с полем `type` (`{"type": "Text", "text": "cat"}`),
  `rules`, `term_tags` и `definition_tags` статьи — списками строк, источник частоты, тона и IPA — `MetaSource`.
  У `term_meta`, `tags` и `articles` свои пары Request/Response, как у остальных вызовов.
- Опции и конфиги (`JapaneseLookupOptions`, `ContextPolicies`, `MorphologyGroups`, `FormOfOptions`,
  `LookupAtOptions`, `ReaderLookupOptions`, `HostEngineOptions`) помечены `#[non_exhaustive]`: Rust-хост берёт
  `Default::default()` или профиль и меняет поля. В Kotlin и Swift у полей те же значения по умолчанию, что в JSON;
  обязательны только поля-перечисления `ranking`, `transformation_ranking`, `ReaderLookupOptions.profile` и
  `HostEngineOptions.frequency`.
- Перечисления ответа (правила, лимиты, коды ошибок) пополняются в версии 1, поэтому хост читает незнакомое значение
  без ошибки.
- Подробное описание и сравнение с референсами — в [0006](../docs/decisions/0006-host-contract-and-utf16.md).

Запросы контракта принимают те же `JapaneseLookupOptions`, `LookupAtOptions` и `FormOfOptions`, что и `LookupSession` (версия контракта `CONTRACT_SCHEMA_VERSION = 1`). Флаги сгруппированы:
`morphology` (`extended`, `stem`, `connective`, `auxiliary`, `kansai`), `context` (`rerank`, `filter_katakana_names`,
`nested_units`, `reading_ranking`, `particle_pairs`, `kana_expressions`, `particle_capture`). Поле, которого нет
в JSON, получает значение по умолчанию. `JapaneseLookupOptions::extended()` включает все группы морфологии, кроме
кансайской, как и значения по умолчанию. Базовый профиль оценки `eval::presets::reader_baseline` (feature `eval`)
повторяет читательский профиль без перенесённых политик. Значения всех профилей заморожены в
[`tests/fixtures/option-presets.json`](tests/fixtures/option-presets.json).

`JapaneseLookupOptions::contextual()` повторяет проверенный профиль. Ему нужны
частотный словарь и анализатор Sudachi. Частоты хост ставит импортом, как любой словарь, и выбирает
полем `HostEngineOptions.frequency` (ниже), а частотный ZIP конфигурация хоста не принимает
для исключения накладных расходов разбора на старте. Анализатор хост подключает методом `HostEngine::with_context_analyzer` после
`HostEngine::open(root, &config)` или `HostEngine::open_store(store, &config)`.
С `HostEngineOptions::default()` установка открывается без анализатора и частот, и тогда `context.rerank`
возвращает `InvalidLookupOptions`. Без установленного частотного словаря `FrequencyGuarded` возвращает
`InvalidLookupOptions` по той же причине. Rust-код и CLI подключают ZIP явно:
`Engine::open_frequency_archive(path, mode)` разбирает его, только если этого архива нет в установке.
Если он импортирован (совпадает SHA-256 файла, словарь может быть
выключен), движок читает готовый индекс из снимка и ZIP лишь хеширует: на Jiten (7,8 МиБ, Apple Silicon,
release, 9 запусков, медиана) открытие занимает около 46 мс вместо 470 мс, пик RSS около 48 МиБ вместо 100.
Тот же путь у `--frequency` в CLI. Ошибка открытия Sudachi даёт `ContextAnalysis`. Сбой уже подключённого анализатора оставляет словарный ответ доступным,
включая карточки профилей `Automatic` и `Contextual`; `token` при этом пусто.
Флаг перестановки и правила отката приходят в поле `context` ответов
`JapaneseLookupResponse` и `JapaneseLookupAtResponse`, счётчики кандидатов — в поле `stats`
(`JapaneseLookupStats`). Rust-хост может собрать `Engine` сам и передать
его в `HostEngine::from(engine)`.

`HostSession::reader_options(&ReaderLookupOptions)` собирает опции тапа в читалке по тому,
что подключено к сессии. Профиль по умолчанию `Automatic` даёт `contextual()` при анализаторе Sudachi,
`extended()` без него, `FrequencyGuarded` с перемешиванием диапазонов при частотном словаре, `Lexical` без
него и 16 хитов. `HostSession::lookup_reader(&ReaderLookupRequest)` ищет с опциями `request.options`
(`None` берёт `ReaderLookupOptions::default()`) и собирает хиты одного заголовка и чтения в `ReaderWord`
в порядке движка; `ReaderLookupResponse::highlight` — диапазон первого слова.
Поле `ruby` запроса несёт ruby книги, которое текст поиска не содержит. Слова, чьё
чтение ruby подтверждает, встают перед словами, которым оно противоречит, и
захватывают окуригану после базы: 皆 с ruby みん перед な даёт 皆【みんな】 над 皆な
([0025](../docs/decisions/0025-ruby-readings-order-reader-cards.md)).
`HostSession::lookup_reader_cards` делает тот же тап и сразу собирает карточки
`ReaderCard`: слово, его частоты, pitch и IPA, теги терминов и статьи хитов по
секциям словарей в порядке сессии, с тегами из `tag_bank` каждого словаря. Читалка
показывает ответ как есть, а двухфазные `lookup_reader` и `articles` остались для хостов,
которые грузят статьи по требованию.

Теги карточки строятся как в Yomitan: имя берётся из статьи без изменений, а категорию,
порядок, примечание и score даёт только `tag_bank` словаря (тега нет в банке — поля пусты).
Одинаковые имя и категория из разных словарей сливаются в один тег с меньшим `order` и большим
`score`, список идёт по `order`, затем по имени. Стиль по категории (`popular`, `frequent`,
`partOfSpeech`) задаёт хост.

Теги определений статьи (`definition_tags`) карточка не разворачивает на каждую статью: статья несёт только имена,
а секция словаря (`ReaderSection::tags`) один раз определяет каждое имя по `tag_bank` своего словаря, в порядке
первого употребления. Имя, которого нет в банке, остаётся с пустыми полями. Хост ищет определение по имени среди тегов
секции.

С анализатором и профилем, который ранжирует по контексту (`Automatic` с анализатором и `Contextual`; `Extended` и `Recall` карточки словарей не трогают и `token` не дают), `lookup_reader_cards` смотрит на слово под пальцем. На местоимении, частице,
союзе, междометии и определении карточки, существующие только как изменённая форма,
отбрасываются. Если ни одна карточка не покрывает слово анализатора целиком, первыми идут
карточки по его нормализованной форме или лемме (по одной на чтение), а после них только те
карточки-фрагменты, чей диапазон совпадает с вложенной единицей A или B этого слова (`国際` в
`国際連合`); остальные отбрасываются (`こ` в `これ`), потому что совпадают с началом слова
случайно. Подсветка — диапазон первой карточки, а без карточек — диапазон слова анализатора.

Теги слова от Sudachi (часть речи, класс спряжения глагола, подтип имени собственного) получают
только карточки, чей диапазон покрывает слово целиком: фрагмент слова — другое слово. Категорию,
которую словарь уже заполнил на карточке (его часть речи `v5`), анализатор не трогает, а форму
спряжения (`未然形`) на карточку не кладёт: её описывает цепочка `transformations` хитов.

Слово анализатора под пальцем приходит и отдельно, в поле `token` ответа (`TokenInfo`),
найдено оно в словарях или нет: диапазон, лемма анализатора, те же теги целиком (с формой
спряжения) и признак `oov`. Без анализатора `token` пусто, а карточки несут только теги
словарей; ничего в ответе не требует `token`. Названия тегов остаются именами UniDic, подписи
на своём языке подбирает хост.

Токены всего текста (для фуриганы предложения и экспорта) тап не несёт: `HostSession::analyze_text`
принимает `AnalyzeTextRequest::new(request_id, text)` и возвращает `AnalyzeTextResponse` со списком
`TokenInfo` в порядке текста, каждый с диапазоном UTF-8 и UTF-16 и чтением. Вызов использует тот же
разбор, что тап по этому тексту, поэтому тап и следом `analyze_text` анализируют текст один раз. Без анализатора
список пуст, а сбой анализатора (в том числе текст длиннее предела Sudachi в 49 149 байт) даёт `ContextAnalysis`.
Профили `Extended` и `Recall` анализатор при тапе не вызывают.

Другой клиентский сценарий задаёт `ReaderLookupOptions` в поле `options` запроса
(`ReaderLookupRequest::with_options`); те же опции принимает `HostSession::reader_options`.
Профиль `Automatic` выбирает контекст по наличию анализатора, `Extended` отключает
контекст, `Contextual` требует анализатор, `Recall` собирает морфологические кандидаты
в порядке источника. `limit` ограничивает хиты до объединения в карточки. После выбора хитов
профили читалки (кроме `Recall`) дополняют слова, уже попавшие в ответ, оставшимися хитами
тех словарей, у которых нет хита этого слова, до 16 хитов на слово
(`word_hits`) по рангу внутри словаря: сначала лучший хит каждого такого словаря, потом вторые и далее.
Если у слова таких хитов больше, чем бюджет, лишние отбрасываются, а в `limits_reached` отмечается
`WordHits`.
`ReaderLookupOptions::word_hits` меняет этот предел (`None` следует профилю, `Some(0)` выключает добор). Порядок первых `limit`
хитов от этого не меняется. Запрос без `options` берёт профиль `Automatic` и 16 хитов.
`recall()` находит всё, до чего доходит морфология, в порядке источника и без
контекста: по нему инструмент разметки собирает пулы кандидатов.

В `ReaderLookupOptions` опция `filter_katakana_names` управляет тем же фильтром имён; `None` следует профилю.
Профиль `Recall` игнорирует этот флаг и сохраняет прежних кандидатов.

Установленные частоты хост выбирает полем `HostEngineOptions.frequency`:
`HostFrequency::Installed { preferred, mode }`, где `preferred` — строковый ID словаря или `None` для автоматического
выбора, а `mode` читает предпочтённый словарь в заданном направлении. `HostFrequency::Off` (по умолчанию) оставляет
движок без частот. Проверка
`HostSession::has_frequency_dictionary()` сообщает, доступен ли частотный профиль
в открытой сессии. Политика поиска для читалок включает `FrequencyGuarded` при
наличии профиля и сохраняет `Lexical`, если профиль недоступен.

Политики Горизонта 3 прошли приёмку на автоматических и модельных метках и входят в читательские профили
([отчёт](docs/evaluation/horizon-3/promotion.md)): `contextual` включает фильтр личных имён (`context.filter_katakana_names`),
вложенные A/B/C-единицы (`context.nested_units`), тир чтения (`context.reading_ranking`)
пары частиц (`context.particle_pairs`: тап на первый токен `ので`, `のだ`, `だが`, `かも` просит выражение целиком)
выражения каной (`context.kana_expressions`, [замер](docs/evaluation/horizon-3/kana-expression-v1/README.md))
и захват частицы (`context.particle_capture`, [замер](docs/evaluation/horizon-3/particle-capture/README.md)),
а оба профиля `reader()` включают `transformation_ranking: WeightedTieBreak`. В `JapaneseLookupOptions::default()`
все эти политики выключены.
С `context.kana_expressions` тап на первый токен выражения, записанного каной (`いつも`, `なんでもない`), просит выражение
с кандзи-заголовком (`何時も`, `何でもない`), если токены анализатора по очереди пишут этот заголовок.
С `context.particle_capture` нормализованный первый хит, который захватывает целый токен частицы у края (`は` + `いつ`
как `ハイツ`, `ある` + `と` как `アルト`), не возвращает лексический порядок, и тап получает слово анализатора.
В `ReaderLookupOptions` эти семь полей имеют тип `Option`: `None` следует профилю, `Some(false)` или `Some(PathLength)`
выключает политику. Базовый профиль до переноса этих политик возвращает `eval::presets::reader_baseline`.
`Recall` сохраняет прежние настройки. `search-at --weighted-costs` выбирает `WeightedTieBreak`,
`--nested-context --context <system.dic>` — вложенные A/B/C-единицы. Для независимых ablation-вариантов evaluator принимает
`--baseline --transformation-costs --nested-context --reading-ranking --particle-pairs --kana-expressions --particle-capture --hiragana-min --context <system.dic>`.
В отчётах `reader_extended` и `reader_contextual` означают действующие профили, `reader_*_baseline` — базовые профили до продвижения политик,
а остальные варианты добавляют ровно одну политику (`reader_contextual_reading` — только тир чтения, `reader_contextual_pairs` — только пары частиц, `reader_contextual_kana` — только выражения каной, `reader_contextual_particle_capture` — только захват частицы).
`--hiragana-min` добавляет варианты `reader_extended_hira_min` и `reader_contextual_hira_min`: базовый профиль плюс
`hiragana_to_katakana_min_chars = 4` (хирагана-фрагмент короче четырёх знаков не даёт катаканного варианта, опция в
`NormalizationOptions` по умолчанию равна 0 и в профили не входит).
Ранний порядок `WeightedEarly` ухудшил v1 и удалён целиком. Политики `boundary_ranking` (предпочтения границ) и `rendaku`
(сведение `ガニ` к `カニ`) удалены целиком после замеров на отложенных данных ([отчёт](docs/evaluation/horizon-3/experimental-removal.md)).
Результаты и границы применения:
[ранжирование](docs/evaluation/horizon-3/ranking-experiments.md),
[сравнение FST](docs/evaluation/horizon-3/frequency-fst.md).

## Сохранение источника

`model::TermEntry` сохраняет все восемь полей исходного массива: term, reading,
nullable definition_tags, rules, точный JSON Number score, glossary, signed sequence,
term_tags. Повторяющийся sequence не объединяет строки. Пробелы вне JSON glossary
и написание escapes в заголовках не обязаны совпадать побайтно.

`Glossary` хранит исходный `Box<RawValue>`, различает текст, structured content,
изображение, `FormOf` и неизвестный объект. `raw_json()` отдаёт сохранённый фрагмент,
`json()` разбирает его по запросу. `FormOf` сохраняет цель и все правила;
`resolve_form_of` разрешает ссылки без изменения исходной записи.
Это не полный валидатор JSON Schema.

`Metadata::raw_json()` сохраняет весь index.json, включая неизвестные и отсутствующие
необязательные поля. `Entry::record()` отдаёт исходную запись, `source()` – банк
и строку с единицы. `meanings()` при каждом вызове достаёт из записи переводы по разметке
Jitendex и словарей на его основе, как Колобок (`content::marked_meanings`; у словаря без этой разметки список пуст, текст отдают `glossary_summary` и `glossary_text`) и не заменяет glossary. Загрузка статьи и
контракт хоста их не считают: читалки рисуют сам glossary, а на Колобке проекция занимала
8,6 % тапа. Пустая проекция не означает отсутствия исходного содержимого.
`Entry::glossary_text()` и `content::glossary_text` извлекают текст и без семантических
маркеров: сохраняют базы ruby, границы блоков и альтернативный текст изображений.
Эта общая проекция включает примеры и другой текст статьи; исходный glossary остаётся доступен.
Остальные файлы архива сохраняются как ресурсы; банки тегов, kanji и metadata
семантически пока не поддержаны и перечисляются в отчёте.

## Хранение и ограничения

`catalog.sqlite3` хранит активные версии; каждая версия лежит в отдельном
`snapshots/<uuid>/dictionary.sqlite3`. Заголовки, JSON-тела, FormOf и ресурсы разделены.
Каталог использует WAL, подготовленные snapshot – DELETE journal без обязательных
WAL-файлов. Нельзя вручную удалять `-wal`/`-shm` у каталога.

Читатель открывает `.snapshots.lock` только на чтение и берёт shared lock. Файл создаётся
при `Importer::open` до публикации каталога; при копировании установки сохраняй его. Если
у прежней установки файла нет, один раз открой её через `Importer::open` с правом записи
до ограничения прав записи. Без файла читатель возвращает I/O-ошибку. Для полностью
read-only копии заранее закрой хосты и переведи `catalog.sqlite3` в `journal_mode=DELETE`:
[SQLite рекомендует это перед переносом на носитель без записи](https://sqlite.org/wal.html#read_only_databases).

Каталог и снимки используют одну текущую схему без миграций.
SQLite `application_id` отличает базы установки от посторонних файлов, а `user_version`
хранит номер схемы (`SCHEMA_VERSION` в [`src/storage.rs`](src/storage.rs)). Базу с другим
номером SDK отвергает ошибкой `SchemaVersion`, и установку создают заново импортом. Подробности хранения: [0002](../docs/decisions/0002-sqlite-installation.md).

При отсутствии каталога и наличии файлов в `snapshots` импортёр и установщик возвращают
`CorruptData`, сохраняя снимки. Восстанови каталог из согласованной резервной копии;
повторное открытие не создаёт пустую замену и не запускает GC.

При открытии directory-установки проверяются заголовок SQLite и длина файла:
неполная страница и несовпадение числа страниц снимка с размером файла дают `CorruptData`.
Для сканирования всех страниц вызови `Engine::verify_integrity`, `HostEngine::verify_integrity`
или `jpdict verify <store>`. Проверка охватывает каталог и активные снимки, включая
выключенные словари: SQLite `integrity_check`, внешние ключи, тела статей, фильтры и
число записей в манифесте. Возвращается число проверенных снимков; команда завершается
с кодом 0 при успехе и ненулевым при повреждении. Сканирование не является побайтовой
контрольной суммой: изменение корректных значений и неиспользуемых байтов может его пройти.
Проверка держит shared-блокировку снимков на всё время сканирования, поэтому удаление
словаря, сборка мусора и `HostInstaller::open` ждут её окончания.
Для `FileStore` доступна та же явная проверка. Физический размер файла SDK через этот
trait не получает; обнаружение неполной последней страницы при открытии остаётся адаптеру VFS.

Импорты строят снимки параллельно; транзакцию публикации в каталоге держит только
короткий финал, и конкурирующий писатель может получить ошибку по таймауту. После
сбоя процесса до коммита остаётся старая активная версия и, возможно, неиспользуемые
staging/snapshot-каталоги. `HostInstaller::collect_garbage` удаляет их и заменённые снимки,
которые больше не входят в `active`; очистку вызывает и `HostInstaller::open`. Импорт держит
shared-замок на `.import.lock` в корне установки от создания staging-каталога до коммита,
а очистка берёт замок exclusive и пропускает проход, пока идёт импорт, в этом или другом
процессе. Отдельный `.snapshots.lock` защищает открытие сессии и списка словарей от удаления
и GC: читающая сторона держит shared-замок, пока открывает файлы, удаляющая — exclusive.
Старые сессии продолжают читать удалённые файлы через unlink-семантику unix. Устойчивость к
отключению питания и работа на сетевых файловых системах (там замки файлов могут не
работать) не проверены.

Браузер папок не имеет, поэтому установку там держит `FileStore` хоста: VFS из
`sqlite-wasm-rs` (OPFS, IndexedDB, память) и четыре операции над её файлами — `path`, `exists`,
`remove`, `list`. Хост оборачивает его в `HostStore::new` и открывает из клонов
одного `HostStore` все входы: `Importer::open_store`, `Engine::open_store`,
`HostInstaller::open_store`, `HostEngine::open_store`; ZIP приходит байтами через
`Importer::import_reader` или `HostInstaller::import(source, &ImportRequest, &ImportJob, observe)`. Источник —
любой `Read + Seek`, `ImportRequest::replace` с ID установленного словаря публикует его новую версию, а `observe`
получает прогресс на потоке импорта. Снимок пишется сразу под своим
UUID и становится видимым с коммитом каталога, каталог работает без WAL. `HostStore` считает
открытые снимки: файлы удалённого словаря и снимки, заменённые при обновлении, уходят,
когда закроется последняя читающая их сессия. GC убирает заменённые снимки из каталога
и отмечает их файлы для удаления; незавершённые импорты сохраняются, пока держат pin
([0029](../docs/decisions/0029-installation-in-a-host-file-store.md)). Браузерный адаптер
работает в Dedicated Worker ([0031](../docs/decisions/0031-browser-adapter-in-a-worker.md)).
В однопоточном `wasm32-unknown-unknown` `FileStore` может владеть JavaScript-объектами
без `unsafe impl Send/Sync`. На native-целях и при WebAssembly `atomics` граница хранилища
требует `Send + Sync`.

Контекстное ранжирование подключается опцией `context.rerank`, а анализатор Sudachi лежит в отдельном крейте `jp-dictionary-sudachi` ([решение 0010](../docs/decisions/0010-context-ranking-in-sdk.md)); деинфлексия от анализатора не зависит. Типы контракта несут derive UniFFI под feature `uniffi`, сами биндинги Kotlin/Swift генерирует адаптер хоста; безопасный контракт хоста и преобразование UTF-16 ↔ UTF-8 реализованы в [`contract`](src/contract.rs) и [`text`](src/text.rs).
`YomitanArchive::open` оставлен как эталонный eager ZIP-reader, который каждый раз
загружает данные в RAM; пример `--example lookup` использует именно старый путь.
Условия данных остаются у источников; index.json Колобка указывает CC BY-SA 4.0
и атрибуцию Jitendex/JMdict/Tatoeba.

## Проверка

Из корня коллекции:

```sh
mise exec rust@1.100.0 -- cargo test --manifest-path jp-dictionary/Cargo.toml --workspace --all-features
mise exec rust@1.100.0 -- cargo test --release --manifest-path jp-dictionary/Cargo.toml --workspace --all-features \
  -- --ignored --nocapture
mise exec rust@1.100.0 -- cargo fmt --manifest-path jp-dictionary/Cargo.toml --all -- --check
mise exec rust@1.100.0 -- cargo clippy --manifest-path jp-dictionary/Cargo.toml --workspace --all-targets --all-features -- -D warnings
mise exec rust@1.100.0 -- cargo test --manifest-path jp-dictionary/Cargo.toml -p jp-dictionary --no-default-features --features eval
mise exec rust@1.100.0 -- cargo check --manifest-path jp-dictionary/Cargo.toml -p jp-dictionary --no-default-features --features import,uniffi
mise exec rust@1.100.0 -- cargo package --manifest-path jp-dictionary/Cargo.toml -p jp-dictionary
jp-dictionary/scripts/cargo-wasm.sh test --test wasm
```

Feature `eval` нужна тестам `it` и `cases` ядра. Тесты CLI и примеры `horizon3_*` лежат в `crates/jpdict`, тесты
анализатора и пример `reader_taps` — в `crates/jp-dictionary-sudachi`. `cargo package` собирает архив для crates.io
и компилирует библиотеку из него, как это сделает crates.io.
`scripts/cargo-wasm.sh build --lib --locked` проверяет сборку только для чтения,
а команда `test` этого скрипта включает `import` для WASM-тестов.

Статьи читает zstd на чистом Rust (`structured-zstd`). Импорт по умолчанию обучает словарь
и сжимает статьи C libzstd на уровне 3 (feature `zstd-c`). С `--no-default-features --features import`
всё идёт на Rust на уровне 1:
браузерный импорт так короче на пятую часть. Feature `typescript` выводит объявления TypeScript
типов контракта для wasm-bindgen-адаптера. Предпоследняя команда проверяет импорт без C. Последняя собирает библиотеку для браузера, где SQLite идёт из
`sqlite-wasm-rs`, и запускает `tests/wasm.rs` под node: установка ZIP из байтов в memory VFS,
тап и удаление. Скрипт передаёт сборке SQLite `llvm-ar`: `ar` macOS кладёт wasm-объекты в
пустой архив, и линковка падает на всех `sqlite3_*`. Один раз поставь
`rustup target add wasm32-unknown-unknown`, `rustup component add llvm-tools` и
`wasm-bindgen-cli` той же версии, что `wasm-bindgen` в `Cargo.lock`; скрипт называет недостающее.
Успех: `test result: ok. 4 passed`. Тест обучения требует непустой zstd-словарь
на Rust и точное чтение сжатых статей. Замеры и причины — в
[решении 0024](../docs/decisions/0024-pure-rust-zstd-reader.md) и
[решении 0029](../docs/decisions/0029-installation-in-a-host-file-store.md), уровень сжатия и типы — в
[решении 0032](../docs/decisions/0032-browser-tabs-zstd-level-and-typescript.md), повторить замер на установке:
`cargo run --release --example zstd_compare -- <snapshot>/dictionary.sqlite3`.

Тесты собраны в два бинарника: `it` с Rust-тестами всех файлов `tests/*.rs` и `cases`
со строками таблиц [`tests/cases/`](tests/cases/), по тесту на строку. Таблицы
записывают словоформы, написание, тапы в предложении и частотный порядок; как их читать,
дополнять и запускать по одной строке, написано в [README тестов](tests/README.md).

Вторая команда запускает тесты на реальных данных, среди них повтор 1330 сохранённых
запросов эксперимента context-boundaries-v2: он проверяет, что разбор только переставляет
пул Top-20. Строка `replayed 1330 requests; …` печатает, на скольких запросах пул и порядок
разошлись с сохранёнными при переносе правил: 2026-10-29 это 24 пула и 94 порядка после
решений 0018–0028. Ей нужны `data/kolobok`, `data/nyars`, ZIP частот Jiten и словарь SudachiDict
small 20261015. Путь к словарю берётся из `JP_SDK_SUDACHI_DICTIONARY`; в этой коллекции его задаёт
[`.cargo/config.toml`](.cargo/config.toml). SHA-256 словаря тест сверяет с протоколом
эксперимента. Остальные [тесты контекста](tests/context_ranking.rs) работают без Sudachi:
на синтетическом словаре и фиксированном разборе они проверяют откаты, ошибки и контракт.

[Тесты модели](tests/dictionary.rs) проверяют обратную сериализацию и проекцию.
[Тесты установки](tests/installation.rs) проверяют отдельный процесс без ZIP,
обновления со старой сессией, лимиты, отмену, ошибки формата и принудительный выход
процесса до коммита каталога. Тест с повреждённым телом проверяет, что lookup его
не читает, а load_article сообщает ошибку.
[Тесты поиска в тексте](tests/lookup_at.rs) проверяют нажатия внутри слов, чтения,
исходные диапазоны после emoji, supplementary kanji и combining marks, отрицательные
случаи, лимиты, отмену, порядок, старые сессии и CLI. Генератор дополнительно
сверяется с полным перебором фрагментов на фиксированных Unicode-строках.
Это синтетические регрессии, не оценка качества на корпусе из [EVALUATION.md](../docs/EVALUATION.md).
[Тесты FormOf](tests/form_of.rs) проверяют цепочки, отсутствующие цели, неоднозначность,
циклы, независимые пути к одной статье, общие бюджеты, отмену, сохранение snapshot,
отсутствие чтения тел и CLI. Полный SQLite-тест также проверяет реальные ссылки
Колобка и сохранение исходных правил.
[Тесты деинфлексии](tests/deinflection.rs) проверяют фиксированные словоформы,
отрицательные примеры, классы до LIMIT, правила цепочек, диапазоны, порядок, бюджеты,
отмену, ленивость, ошибки повреждённых баз и CLI. Полный SQLite-тест проверяет выбранные
реальные словоформы; корпусная оценка вариантов A/B/C проверяется в [tests/evaluation.rs](tests/evaluation.rs).
[Тесты контракта хоста и UTF-16](tests/contract.rs) проверяют `Send + Sync`, двустороннее
преобразование UTF-16 ↔ UTF-8 и `DualSpan` на BMP, эмодзи (`🍡`, `🧑‍💻`), иероглифах
дополнительного плана (`𠮷`) и комбинируемых знаках озвончения (`か\u{3099}`, `ｶﾞｸｾｲ`),
отклонение смещений внутри суррогатных пар и непарных суррогатов в `&[u16]`, двухфазную
загрузку статей, коды `ContractErrorCode`, отмену по `request_id`, параллельные вызовы
из нескольких потоков и сохранение snapshot после обновления словаря.
Два ignored-теста проверяют весь Колобок через ZIP-reader и через SQLite; без
`--ignored` они не выполняются. SHA-256 проверяемого архива:
`f0e8a6d8823398401994d0c7738aee4dca83b225bf276f9b08282cafbbac68b7`.

Если ZIP не найден, проверьте путь от текущего каталога. Если не найдена установка,
сначала выполните импорт в выбранный каталог. При `InvalidEntry` сообщение указывает
банк и строку: такой источник не считается успешно установленным.
После изменения схемы хранения создайте новую установку повторным импортом.
CLI экранирует управляющие символы в текстовом stdout и stderr, сохраняя переносы строк
и табуляцию; экранируются также символы направления письма U+202A–U+202E и U+2066–U+2069
и разделители строк U+2028 и U+2029. JSON сохраняет исходные строки с JSON-экранированием. `--utf16` выбирает
кодовые единицы UTF-16 для входного OFFSET и текстовых диапазонов ответа; JSON всегда
содержит обе единицы. При `InvalidPosition` передай смещение начала символа в выбранных
единицах; позиция внутри UTF-8 символа или суррогатной пары UTF-16 недопустима.
Пустая установка корректна для SDK. После неудачного первого импорта она может содержать
каталог без словарей: `list` возвращает пустой список, поиск в CLI выдаёт `EmptyInstallation`
и ненулевой код завершения. То же происходит, когда все словари выключены. При `WordLength`/`Candidates`
увеличьте соответствующий бюджет в Rust API; `lookup_exact` остаётся способом
проверить полное написание без оконного поиска.
`MissingTarget` означает, что точной цели нет в исходном snapshot; наличие слова
в другом словаре не меняет этого результата. `DepthLimit`/`LinkLimit`/`TargetLimit`
означают неполное разрешение: увеличьте соответствующий бюджет в Rust API.
`Cycle` показывает замкнувшийся путь; исходная статья и шаги остаются доступны.

## Лицензия

Код `jp-dictionary` распространяется по двойной лицензии `MIT OR Apache-2.0`
([`LICENSE-MIT`](LICENSE-MIT), [`LICENSE-APACHE`](LICENSE-APACHE)).

Сведения об использованных сторонних данных, патчах к `sudachi.rs` и зависимостях
собраны в [`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md) и каталоге
[`third_party/`](third_party).

