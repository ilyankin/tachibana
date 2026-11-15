# review-v1: словарь-проверенная разметка к 1.0.0

Все 60 фрагментов из [review-v1](../review-v1/README.md) проверены по Jisho.org, Колобку и НЯРС (`annotation_status: "verified"`, `label_source: "dictionary_verified"`). Исходные пустые файлы `review-v1` оставлены без изменений, чтобы сохранить воспроизводимость очереди.

По итогам проверки сужен ответ строки `asdc:039:19` («旅館には「離れ」のあるところもございますので»): в контексте «отдельная постройка» принимается только существительное `離れ` (`はなれ`), а глагол `離れる` исключён. Остальные 59 разборов подтверждены словарями.

## Карта фактов

| Факт | Значение | Файл |
|---|---|---|
| Проверено строк | 60 из 60 (`32493f86…283e`) | `labels.jsonl` |
| Покрытие Колобка | 59 из 60 (нет `道後温泉` / `道後`, `2978decb…0157`) | `eval/review-kolobok.jsonl` |
| Покрытие НЯРС | 24 из 60 (`cbbc8d05…1344`) | `eval/review-nyars.jsonl` |
| Отрицательные случаи | 0 из 60 | `labels.jsonl` |
| Проверка человеком-носителем | не проводилась, заменена сверкой по Jisho.org и локальным словарям | `labels.jsonl` |

## Прогон 1.0.0

Замер `jpdict eval --reader-profiles --rendaku` на релизной сборке `1.0.0` (SudachiDict `small` и `core` версии `20261015`, частоты Jiten `jiten-global-2026-10-21`):

| Edition | Словарь | Со статьёй | `extended` Top-1 / Top-3 / Rec | `contextual` Top-1 / Top-3 / Rec | `contextual + rendaku` Top-1 / Top-3 / Rec |
|---|---|---:|---|---|---|
| `small` | Колобок | 59 | `56 / 58 / 58` | `57 / 57 / 58` | `58 / 58 / 59` |
| `core` | Колобок | 59 | `56 / 58 / 58` | `57 / 57 / 58` | `58 / 58 / 59` |
| `small` | НЯРС | 24 | `23 / 23 / 23` | `23 / 23 / 23` | `24 / 24 / 24` |
| `core` | НЯРС | 24 | `23 / 23 / 23` | `23 / 23 / 23` | `24 / 24 / 24` |

В профилях по умолчанию `contextual` опережает `extended` на Колобке (`57` против `56`): выигрывает `できれば` (`asdc:014:10`) и существительное `離れ` (`asdc:039:19`, где `extended` ставит первой глагольную основу `離れる`), а промах остаётся на префиксе `お` в `おねがいします` (`asdc:085:16`, который Sudachi делит на `お | ねがい | し | ます`). Экспериментальный флаг `--rendaku` дополнительно закрывает `越前ガニ` (`asdc:042:15`).

## Воспроизведение

```sh
target/release/jpdict eval data/kolobok docs/evaluation/horizon-3/review-v1-verified/eval/review-kolobok.jsonl \
  --reader-profiles --context <system.dic> --frequency ../jiten_freq_global.zip --rendaku
target/release/jpdict eval data/nyars docs/evaluation/horizon-3/review-v1-verified/eval/review-nyars.jsonl \
  --reader-profiles --context <system.dic> --frequency ../jiten_freq_global.zip --rendaku
```
