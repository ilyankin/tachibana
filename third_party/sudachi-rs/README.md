# sudachi.rs внутри репозитория

Крейт `jp-dictionary-sudachi` собирает анализатор из копии крейта `sudachi`, которая лежит в этой папке. Это апстрим `WorksApplications/sudachi.rs` на commit `1c21940` (версия `0.7.1-a1`) с двумя патчами из `patches/`. Апстрим не публикуется на crates.io и без патчей не собирается под Android и `wasm32-unknown-unknown`. Копия в репозитории позволяет подключить анализатор git-зависимостью без соседних checkout'ов.

| Путь | Что лежит |
|---|---|
| `sudachi/src/` | исходники апстрима с наложенными патчами, изменённые места помечены комментарием `jp-dictionary:` |
| `sudachi/Cargo.toml` | манифест апстрима: ключи workspace выписаны явно, dev-зависимостей, тестов и бенчмарков нет |
| `resources/` | `sudachi.json`, `char.def`, `unk.def`, `rewrite.def`, их встраивает `include_bytes!` в `sudachi/src/config.rs` |
| `LICENSE` | Apache-2.0 апстрима, файла NOTICE у апстрима нет |
| `patches/` | отличия копии от апстрима, по файлу на патч |

| Патч | Что чинит | Источник |
|---|---|---|
| `0001-android-and-32-bit-targets.patch` | `make_system_specific_name` для Android (как на iOS, без плагинов из `.so`) и `SEED` для 32-битных указателей | PR WorksApplications/sudachi.rs#358, автор iy1z, head `57099b6c`. На 2026-10-31 PR открыт, ревью нет |
| `0002-wasm32.patch` | подпись словаря без функций времени `libc` и отказ от загрузки плагинов из разделяемых библиотек под wasm | наш, накладывается после 0001. В апстриме поддержку wasm просят в issue #312 |

## Обновить копию

1. Из корня репозитория скопировать `sudachi/src` и `resources` нового commit'а апстрима поверх `third_party/sudachi-rs/`.
2. Наложить патчи: `git apply --directory=third_party/sudachi-rs third_party/sudachi-rs/patches/*.patch`. Патч, который не встал, переписать под новый commit и сохранить в `patches/`. После merge #358 патч 0001 удалить.
3. Сверить зависимости `sudachi/Cargo.toml` с манифестом апстрима и поменять commit в этом файле, в `sudachi/Cargo.toml` и в `THIRD_PARTY_NOTICES.md`.
4. Проверить: `cargo test -p jp-dictionary-sudachi` и `scripts/cargo-wasm.sh clippy -p jp-dictionary-sudachi -- -D warnings`.
