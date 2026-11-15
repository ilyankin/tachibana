# 0053 Контракт v1 переопределён до релиза

Дата: 2026-11-15

## Что решали

Перед первым релизом пересмотрели публичный API крейта и контракт для хостов. Закон 11
(`docs/engine-principles.md`) разрешал менять контракт только добавлением, а ломающее изменение требовало поднять
`CONTRACT_SCHEMA_VERSION`. Крейт не опубликован, контракт читает один потребитель, адаптеры `hotaru/engine` и
`hotaru/engine-web`. Нужно было решить, поднимать ли версию до 2 ради правок, которые ломают формат, или
переопределить версию 1.

## Что выбрали

- Переопределили контракт версии 1 без подъёма версии. `CONTRACT_SCHEMA_VERSION` остался 1, фикстура
  `tests/fixtures/contract-v1.json` описывает новый формат.
- Закон 11 переписали: до первого релиза формат версии 1 меняется ломающими правками вместе с фикстурой и адаптерами,
  после релиза действует правило «только добавление».
- Опции поиска движка и контракта стали одним типом. `JapaneseLookupOptions`, `LookupAtOptions` и `FormOfOptions`
  несут derive serde, tsify и UniFFI, лимиты `u32`, недостающее поле получает умолчание. Типы
  `ContractJapaneseLookupOptions`, `ContractLookupAtOptions`, `ContractFormOfOptions` и преобразование `to_engine`
  удалили. Отмена ушла из опций в отдельный аргумент `&CancellationToken` методов `LookupSession`.
- Двенадцать из тринадцати флагов опций свели в группы `morphology` (`MorphologyGroups`), `context`
  (`ContextPolicies`) и `experimental` (`ExperimentalPolicies`); на верхнем уровне остался `diversify_spans`.
  Значения 15 наборов опций (умолчание и все профили) заморожены в `tests/fixtures/option-presets.json`, их сверяет `tests/option_presets.rs`.
- Методы `LookupSession` принимают `&self`, кэш разбора лежит в `RefCell`: сессия и раньше не была `Sync` из-за
  соединений SQLite. Пары `lookup_at`/`lookup_at_utf16` и `lookup_japanese_at`/`lookup_japanese_at_utf16` заменил
  один метод с позицией `impl Into<TextPosition>`; лимиты `lookup_exact` и `lookup_headword` стали `u32`.
- `HostSession` регистрирует `request_id` один раз на публичный вызов. Раньше у каждого шага карточек читалки была
  своя регистрация, а у разбора вложенных единиц её не было, и `cancel` на этом шаге возвращал `false`; это проверяет
  `tests/reader_cancellation.rs`.
- Публичная поверхность крейта сужена:
  - модуль `meta` закрыт, его разборщики стали `pub(crate)`, а типы ответа `term_meta` и `tags` (`TermMeta`,
    `FrequencyValue`, `PitchRow`, `TagRow` и другие) экспортирует корень крейта;
  - `pub use installation::*` заменён явным списком из 16 имён;
  - `Error::Zip` несёт закрытый `ZipError` вместо `zip::result::ZipError`. У `zip` уже версия 9, и его мажорные версии
    меняются часто. Без feature `import` `ZipError` — тип `!`, поэтому вариант есть в любой сборке без `cfg`, а
    создать его нельзя. Типы serde_json остались в API, потому что его мажорная версия 1 стабильна;
  - lint `unreachable_pub` включён в `[lints.rust]`.
- Профили оценки (`variant_c`, `variant_c_lexical`, `contextual_core`, `reader_baseline`) и нормализация
  `context_retrieval_v3` переехали в `eval::presets`, модуль `eval` собирается только с feature `eval`.
- Контракт получил derive UniFFI под feature `uniffi` (92 типа) и формат, удобный для Kotlin и TypeScript:
  - варианты `ContractGlossaryItem` и `ContractFormOfOutcome` сериализуются с полем `type`;
  - `rules`, `term_tags` и `definition_tags` статьи стали списками строк;
  - `frequency_mode` стал enum `FrequencyMode`;
  - источник метаданных частоты, тона и IPA отдаёт `ContractMetaSource`;
  - ответ японского поиска разделён на `JapaneseQueryLookupResponse` и `JapanesePositionLookupResponse`, счётчики
    вынесены в `JapaneseLookupStats`;
  - поле `truncated` удалено из ответов, где есть `limits_reached`;
  - у `term_meta`, `tags` и `articles` появились пары Request/Response.
- Частоты выбираются одним методом `Engine::with_frequency(FrequencySource)`. Хост задаёт их полем
  `HostEngineConfig.frequency` и открывает движок через `HostEngine::open(root, &config)` или `open_store`.
  `FrequencyDictionary::open_yomitan(path, mode)` заменил `open_yomitan`, `open_yomitan_with_mode` и
  `open_yomitan_with_options`.
- Управление установкой (`list`, `set_order`, `set_enabled`, `delete`, `collect_garbage`) перенесли в `Importer`. У
  `HostInstaller` остался один метод импорта `import(source, &ImportRequest, &ImportJob, observe)`, флаг `replace`
  заменяет установленный словарь.

## Почему

Адаптер `hotaru/engine` держит `engine/src/commonMain/rust/dto.rs` на 1029 строк. Файл повторяет DTO контракта ради
UniFFI и переводит каждое поле руками. С derive в крейте этот файл удаляется.

Опции существовали дважды. `src/contract/requests.rs` на 454 строки повторял поля `JapaneseLookupOptions` с другими
целыми типами, а `checked_u32_counter` переводил `usize` в `u32` на каждом ответе. После объединения файл занимает
248 строк, преобразований нет.

Внешне помеченные enum (`{"Text": {"text": "cat"}}`) и строки тегов через пробел требовали от каждого хоста своего
разбора. Из сериализации удалили 114 атрибутов `serde(rename)`, новых не добавили.

Подъём версии до 2 не даёт пользы: старых клиентов нет, а версия 2 в первом релизе выглядела бы как след истории,
которой у потребителей не было. Закон 13 уже держит то же правило для схемы хранения.

Поведение поиска не изменилось. Проверено 2026-11-15 на rustc 1.100.0:
- `cargo test`: `it` 312 passed (5 ignored), `cases` 545, `lib` 27, `doc` 4 и один `compile_fail`, который проверяет, что `LookupSession` не `Sync`;
- `cargo clippy -D warnings` с default-features и с `--all-features`;
- сборка без default-features, с `import`, с `import,uniffi`, wasm `--lib` и `--test wasm` (без запуска под node);
- `cargo test --release --features sudachi --test it -- --ignored` на Колобке и НЯРС: 12 passed. Повтор замороженных
  пулов `context-boundaries-v2` совпал с прежним.

## Чем платим

- Адаптеры `hotaru/engine` и `hotaru/engine-web` подключают крейт по path (`../../jp-dictionary`), поэтому их перевели
  тем же изменением поверх незакоммиченной работы владельца в hotaru. `dto.rs` удалён. Плагин Ubique генерирует типы
  контракта в пакет `uniffi.jp_dictionary` (`generateBindingsForExternalCrates`), Kotlin-код перешёл на них. Проверено
  2026-11-15: тесты `engine` (cargo), `gw :engine:jvmTest :reader:jvmTest :annotation-desktop:jvmTest
  :article-html:jvmTest` (991 тест), `scripts/cargo-web.sh test` (11), 46 тапов `fixture_lookups` на настоящих словарях.
  Clippy в `engine-web` по-прежнему находит `arc_with_non_send_sync` в строке, которая была до перевода.
- Wasm-тесты собраны, но под node не запускались.
- Тесты `it` и `cases` и примеры `horizon3_*` требуют feature `eval` (`required-features` в `Cargo.toml`): с одной
  `import` cargo их пропускает.
- В UniFFI нельзя задать умолчание для `HostEngineConfig.frequency`, Kotlin-хост передаёт его явно.
- Настройки Kotlin-генерации типов контракта лежат в `uniffi.toml` этого крейта: library mode читает файл каждого крейта,
  и `uniffi.toml` адаптера до них не доходит. Без файла записи получали поля `var`. Ключи стоят на верхнем уровне:
  генератор Ubique 1.3.2 читает файл целиком и пропускает таблицу `[bindings.kotlin]` апстрима. Проверено 2026-11-15:
  после добавления `generate_immutable_records` в `jp_dictionary.common.kt` не осталось ни одного `var`.
- После первого релиза этот путь закрыт: ломающее изменение формата поднимает `CONTRACT_SCHEMA_VERSION`.
