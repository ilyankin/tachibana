# Патчи к sudachi.rs

`jp-dictionary` подключает `sudachi` по пути `../02-language/sudachi-rs/sudachi` (feature `sudachi`). Это checkout апстрима `WorksApplications/sudachi.rs` на commit `1c21940`. Без этих патчей он не собирается под Android и `wasm32-unknown-unknown`. Почему патчи живут здесь, а не в checkout, объясняет [решение 0034](../../../docs/decisions/0034-sudachi-patches-in-the-repository-and-no-meanings-in-the-tap.md).

| Файл | Что чинит | Источник |
|---|---|---|
| `0001-android-and-32-bit-targets.patch` | `make_system_specific_name` для Android (как на iOS, без плагинов из `.so`) и `SEED` для 32-битных указателей | PR WorksApplications/sudachi.rs#358, автор iy1z, head `57099b6c`. На 2026-10-31 PR открыт, ревью нет |
| `0002-wasm32.patch` | подпись словаря без функций времени `libc` и отказ от загрузки плагинов из разделяемых библиотек под wasm | наш, накладывается после 0001. В апстриме поддержку wasm просят в issue #312 |

## Наложить

Из корня `RustLanguageSDK/`:

```sh
jp-dictionary/scripts/sudachi-patches.sh
```

Успех: обе строки кончаются на `applied now` или `applied`. Повторный запуск ничего не меняет. `--check` только проверяет и выходит с кодом 1, если патча нет. Скрипт откажется работать, если checkout стоит не на `1c21940` или держит другие правки. Так он ловит прежнюю однострочную правку `Hotaru:` в `loader.rs`: с ней 0001 накладывается, а сборка под Android падает на двойном определении функции. Её убирает `git -C 02-language/sudachi-rs checkout -- sudachi/src/plugin/loader.rs`.

Индекс и рабочие файлы сверяются отдельно с исходным commit и применёнными патчами.
Проверка отклоняет посторонние staged/unstaged правки и untracked-файлы, кроме `.DS_Store`;
ожидаемые патчи могут находиться в индексе или только в рабочих файлах. При отказе
checkout не меняется. Регрессии проверяет `scripts/tests/test_sudachi_patches.py`.

## Когда апстрим примет PR

После merge #358 обновить checkout до commit'а с ним, удалить `0001-…`, пересобрать `0002-…` на новом commit'е и поменять `base` в `scripts/sudachi-patches.sh`.
