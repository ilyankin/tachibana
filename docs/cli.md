# Командная строка

Команды выполняются из корня репозитория. Для примеров нужен Yomitan ZIP с указанными словами.
Для установки используйте новый каталог или каталог установки текущей версии.

```sh
cargo run --release -p tachibana-cli -- import dictionary.zip data/dictionaries
cargo run --release -p tachibana-cli -- list data/dictionaries
cargo run --release -p tachibana-cli -- lookup data/dictionaries 食べる
cargo run --release -p tachibana-cli -- search data/dictionaries 食べました
cargo run --release -p tachibana-cli -- search-at data/dictionaries --utf16 2 '🍡食べました。'
cargo run --release -p tachibana-cli -- verify data/dictionaries
```

`list` показывает ID словаря и снимка. Для обновления передайте `--replace` и ID словаря.
`lookup` ищет целое слово, `at` ищет без морфологии по позиции, `search` включает нормализацию,
деинфлексию и FormOf. `resolve` раскрывает ссылки FormOf существующей статьи.
В примере `search-at` позиция 2 указывает на 食 сразу после эмодзи в UTF-16. Для UTF-8 это позиция 4.
Диапазоны полуоткрытые. Смещение внутри байтов символа или суррогатной пары даёт ошибку.
Для корпусных замеров см. [протокол оценки](evaluation/README.md).

## Карточки читалки и разбор анализатора

`tachibana reader <store> <offset> <text>` печатает карточки так, как их получит приложение:
`lookup_reader_cards` с опциями запроса: профилем (`--profile automatic|extended|contextual|recall`), лимитом
(`--limit`), добором хитов (`--word-hits`, `0` выключает), ruby книги (`--ruby START..END=READING`),
частотным словарём (`--frequency`) и анализатором (`--context <system.dic>`; с ним у профилей,
ранжирующих по контексту, в ответе есть `token`). Токены всего текста с чтениями печатает `tachibana analyze`.
`--frequency-mode rank|occurrence` у `search`, `search-at`, `reader` и `eval` заменяет `frequencyMode` ZIP.
Без обоих ZIP не даёт приора: поиск идёт как без `--frequency`, а stderr сообщает об этом.
Если этот ZIP уже импортирован в `<store>`, `--frequency` не разбирает архив, а читает индекс из установки.
Политики `--filter-katakana-names`, `--nested-context`, `--reading-ranking`, `--particle-pairs`, `--kana-expressions` и `--particle-capture` принимают `true` или `false`;
без них действует профиль. С `--format json` ответ контракта без изменений лежит в `result.response`,
рядом с `result.text`.

`tachibana analyze <system.dic> <text>` показывает токены Sudachi (Mode C): диапазон, поверхность, лемму,
нормализованную форму, чтение, уровни UniDic, `oov` и признак спряжённой формы; `--units` добавляет вложенные
A/B-единицы. Словарь SDK не нужен. Обе команды с анализатором требуют сборку `cargo run -p tachibana-cli --features sudachi`.

## Справка CLI

Парсер и справка генерируются [clap](https://docs.rs/clap/). `-h` показывает краткую справку,
`--help` — подробные описания аргументов и флагов, значения по умолчанию, зависимости и примеры:

```sh
tachibana --help
tachibana search-at --help
tachibana help eval
tachibana --version
```

Зависимости флагов проверяются до открытия словарей и датасетов.
Для буквального запроса, похожего на флаг, используется разделитель `--`:
`tachibana lookup data/dictionaries -- --help`.

## Текст и JSON

Команды приложения принимают глобальные `--format text|json` и `--quiet` (`-q`) до или после
имени команды. Для служебной `help` глобальные опции ставятся перед ней:
`tachibana --format json help search-at`. По умолчанию вывод текстовый.
JSON использует общий контракт движка, включая статьи с исходным glossary,
точным строковым `score` и диапазонами UTF-8/UTF-16:

```sh
cargo run -p tachibana-cli -- --format json --quiet lookup data/dictionaries 猫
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
