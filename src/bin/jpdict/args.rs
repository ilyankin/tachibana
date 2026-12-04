use clap::{Args, Parser, Subcommand, ValueEnum};
use jp_dictionary::contract::CoordinateUnit;
use std::ffi::OsString;

/// Импорт Yomitan и японский поиск в SQLite.
#[derive(Parser)]
#[command(
    name = "jpdict", version, propagate_version = true, color = clap::ColorChoice::Never,
    max_term_width = 100,
    after_help = "Подробная справка: jpdict <command> --help или jpdict help <command>.\nЭкспериментальные опции выделены в Experimental options и выключены по умолчанию.\nРазделитель -- позволяет искать буквальные строки: jpdict lookup data/kolobok -- --help.",
)]
pub(crate) struct Cli {
    #[command(flatten)]
    pub output: OutputOptions,
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Clone, Copy, Default, PartialEq, Eq, ValueEnum)]
pub(crate) enum Format {
    #[default]
    Text,
    Json,
}

#[derive(Clone, Copy, ValueEnum)]
pub enum FrequencyDirection {
    Rank,
    Occurrence,
}

impl From<FrequencyDirection> for jp_dictionary::FrequencyMode {
    fn from(direction: FrequencyDirection) -> Self {
        match direction {
            FrequencyDirection::Rank => Self::Rank,
            FrequencyDirection::Occurrence => Self::Occurrence,
        }
    }
}

#[derive(Args, Clone, Copy, Default)]
pub(crate) struct OutputOptions {
    /// Формат stdout: текст или JSON.
    ///
    /// JSON содержит schema_version, command и result. Ошибки идут в stderr
    /// как JSON с полем error. Справка и версия в JSON используют ту же оболочку.
    /// Допускается --format=json. Опция глобальная: до или после команды.
    /// Для служебной команды help глобальные опции ставятся перед help:
    /// jpdict --format json help search-at.
    #[arg(long, global = true, value_enum, default_value = "text")]
    pub format: Format,
    /// Скрыть замеры времени и диагностику в stderr.
    ///
    /// По умолчанию выключено. Ошибки по-прежнему выводятся; stdout не меняется.
    #[arg(short = 'q', long, global = true, overrides_with = "quiet")]
    pub quiet: bool,
}

#[derive(Subcommand)]
pub(crate) enum Command {
    /// Проверить SQLite, фильтры и тела статей всех активных снимков, включая выключенные словари.
    ///
    /// Полное сканирование может занять длительное время. При повреждении возвращает ошибку.
    Verify {
        /// Каталог SQLite-установки.
        store: String,
    },
    /// Импортировать Yomitan ZIP в SQLite-установку.
    ///
    /// Исходный ZIP не меняется. Новая версия становится активной после успешного
    /// импорта; старые snapshot автоматически не удаляются.
    #[command(
        after_long_help = "Примеры:\n  jpdict import dictionary.zip data/kolobok\n  jpdict import updated.zip data/kolobok --replace <dictionary-id>"
    )]
    Import {
        /// Путь к исходному Yomitan ZIP.
        #[arg(value_name = "DICTIONARY.ZIP")]
        archive: String,
        /// Каталог установки; создаётся при необходимости.
        store: String,
        /// Опубликовать новую версию словаря с указанным ID.
        ///
        /// ID существующего словаря можно получить командой list. Это ID словаря,
        /// а не snapshot. Без флага выполняется обычный импорт.
        #[arg(long, value_name = "DICTIONARY-ID")]
        replace: Option<String>,
    },
    /// Точно найти заголовок или чтение без морфологии.
    ///
    /// Каждый запрос ищется целиком, до 20 совпадений в порядке установки
    /// и исходных строк. Для нормализации и деинфлексии используйте search.
    #[command(
        after_long_help = "Примеры:\n  jpdict lookup data/kolobok 猫 食べる\n  jpdict --format json -q lookup data/kolobok 猫\n  jpdict lookup data/kolobok -- --help\n\nРазделитель -- позволяет искать буквальные строки, похожие на флаги."
    )]
    Lookup {
        /// Каталог SQLite-установки.
        store: String,
        /// Один или несколько точных запросов.
        #[arg(required = true, num_args = 1.., value_name = "WORD")]
        words: Vec<String>,
    },
    /// Найти целый запрос с нормализацией, деинфлексией и FormOf.
    ///
    /// До 20 хитов на запрос. Без частотного словаря используется Lexical.
    /// Для поиска по месту тапа и экспериментальных политик используйте search-at.
    #[command(
        after_long_help = "Примеры:\n  jpdict search data/kolobok 食べなかった\n  jpdict search data/kolobok --frequency frequency.zip 食べた 読んだ"
    )]
    Search {
        /// Каталог SQLite-установки.
        store: String,
        /// Один или несколько запросов; каждый ищется целиком.
        #[arg(required = true, num_args = 1.., value_name = "WORD")]
        words: Vec<String>,
        /// Подключить частотный Yomitan ZIP и FrequencyGuarded.
        ///
        /// Без флага частотного приора нет и применяется Lexical: словарь,
        /// написание, score и путь. ZIP подключается к сессии без установки в store.
        #[arg(long, value_name = "FREQUENCY.ZIP")]
        frequency: Option<String>,
        /// Направление частоты: ранг или число употреблений; переопределяет frequencyMode.
        #[arg(long, value_enum, value_name = "MODE", requires = "frequency")]
        frequency_mode: Option<FrequencyDirection>,
    },
    /// Найти слово под тапом с морфологией и настройками ранжирования.
    ///
    /// До 20 хитов. По умолчанию смещение задано в байтах UTF-8.
    /// Несколько экспериментальных флагов включают политики одновременно;
    /// в eval эксперименты сравниваются по отдельности.
    #[command(
        after_long_help = "Примеры:\n  jpdict search-at data/kolobok 0 '食べなかった。'\n  jpdict search-at data/kolobok --utf16 2 '🍡猫'\n  jpdict search-at data/kolobok --weighted-costs --boundary-ranking 3 'はやめて'\n  jpdict search-at data/kolobok --context system.dic --filter-katakana-names 0 'トム'\n  jpdict search-at data/kolobok --context system.dic --nested-context 6 '国家公務員'\n\n[EXPERIMENTAL] включает политику в search-at. Фильтр личных имён, вложенные единицы и взвешенная стоимость уже включены в читательские профили (jpdict reader), а остальные политики проходят оценку качества и могут измениться.\nСборка с анализатором: cargo build --bin jpdict --features sudachi."
    )]
    SearchAt {
        /// Каталог SQLite-установки.
        store: String,
        /// Смещение тапа с нуля: байты UTF-8 либо UTF-16 с --utf16.
        #[arg(value_name = "OFFSET")]
        position: u32,
        /// Исходный текст; строку с пробелами заключайте в кавычки.
        text: String,
        #[command(flatten)]
        options: PositionOptions,
    },
    /// Найти статьи и пройти их ссылки FormOf к целям.
    ///
    /// До 20 исходных совпадений на запрос. Исходный поиск точный, без
    /// деинфлексии; обход ссылок ограничен бюджетами SDK.
    #[command(
        after_long_help = "Примеры:\n  jpdict resolve data/kolobok 喰べる\n  jpdict --format json resolve data/kolobok 喰べる"
    )]
    Resolve {
        /// Каталог SQLite-установки.
        store: String,
        /// Один или несколько точных заголовков или чтений.
        #[arg(required = true, num_args = 1.., value_name = "WORD")]
        words: Vec<String>,
    },
    /// Найти исходные подстроки вокруг тапа без морфологии.
    ///
    /// До 20 хитов. Для деинфлексии, нормализации и контекста используйте search-at.
    #[command(
        after_long_help = "Примеры:\n  jpdict at data/kolobok 0 '猫です'\n  jpdict at data/kolobok --utf16 2 '🍡猫'"
    )]
    At {
        /// Каталог SQLite-установки.
        store: String,
        /// Смещение тапа с нуля: байты UTF-8 либо UTF-16 с --utf16.
        #[arg(value_name = "OFFSET")]
        position: u32,
        /// Исходный текст; строку с пробелами заключайте в кавычки.
        text: String,
        /// Считать OFFSET и печатать текстовые диапазоны в кодовых единицах UTF-16 вместо байтов UTF-8. JSON содержит обе единицы.
        ///
        /// По умолчанию выключено. OFFSET должен указывать на начало символа;
        /// попадание внутрь суррогатной пары или UTF-8-последовательности — ошибка.
        #[arg(long)]
        utf16: bool,
    },
    /// Показать карточки читалки для тапа так, как их получит приложение.
    ///
    /// Профиль, лимит и добор хитов (`word_hits`) выбираются как в `ReaderLookupConfig`; без флагов
    /// действует профиль автоматического выбора. С --context в ответе есть слово анализатора (`token`).
    /// В JSON ответ контракта, как его получает хост, лежит в `result.response`; рядом `result.text`.
    #[command(
        after_long_help = "Примеры:\n  jpdict reader data/kolobok 0 '猫です'\n  jpdict reader data/kolobok --context system.dic --frequency frequency.zip 0 'これは猫です'\n  jpdict reader data/kolobok --profile recall --word-hits 0 3 '食べなかった'\n  jpdict reader data/kolobok --ruby '0..3=みん' 0 '皆なの前'\n  jpdict --format json reader data/kolobok 0 '猫'"
    )]
    Reader {
        /// Каталог SQLite-установки.
        store: String,
        /// Смещение тапа с нуля: байты UTF-8 либо UTF-16 с --utf16.
        #[arg(value_name = "OFFSET")]
        position: u32,
        /// Исходный текст; строку с пробелами заключайте в кавычки.
        text: String,
        #[command(flatten)]
        options: ReaderOptions,
    },
    /// Показать разбор текста анализатором Sudachi.
    ///
    /// Печатает токены первичного разбора (Mode C): диапазон, поверхность, лемму, нормализованную
    /// форму, чтение, части речи UniDic и признаки `oov` и «спряжённая форма». Словарь SDK не
    /// нужен. Требует сборку с --features sudachi.
    #[command(
        after_long_help = "Примеры:\n  jpdict analyze system.dic 'これは猫です'\n  jpdict analyze system.dic --units '国際連合'\n  jpdict --format json analyze system.dic 'なれ'"
    )]
    Analyze {
        /// Системный словарь Sudachi (system_*.dic); edition определяется им.
        #[arg(value_name = "SYSTEM.DIC")]
        dictionary: String,
        /// Исходный текст; строку с пробелами заключайте в кавычки.
        text: String,
        /// Показать вложенные A/B-единицы под токенами, которые они делят.
        ///
        /// По умолчанию выключено. Те же единицы использует --nested-context.
        #[arg(long)]
        units: bool,
    },
    /// Показать установленные словари и активные snapshot.
    ///
    /// Текст: ID словаря, ID snapshot, название и число статей.
    /// JSON содержит полную информацию словарей из контракта SDK.
    List {
        /// Каталог SQLite-установки.
        store: String,
    },
    /// Оценить поиск на размеченном JSONL и сравнить варианты.
    ///
    /// По умолчанию оцениваются исторические A/B/C и их абляции.
    /// С --reader-profiles сравниваются действующие читательские профили.
    // `clap_derive` uses `///` comments verbatim in `--help`, including literal `[EXPERIMENTAL]` tags.
    #[allow(rustdoc::broken_intra_doc_links)]
    #[command(
        after_long_help = "Примеры:\n  jpdict eval data/kolobok dataset.jsonl --output report.json\n  jpdict eval data/kolobok dataset.jsonl --reader-profiles --transformation-costs\n  jpdict eval data/kolobok dataset.jsonl --reader-profiles --context system.dic --frequency frequency.zip --filter-katakana-names --transformation-costs --boundary-ranking --nested-context --output report.json\n\nЭкспериментальные флаги добавляют отдельные варианты с неизменённым контролем,\nа не складывают политики. Они выключены по умолчанию и помечены [EXPERIMENTAL].\nОтчёт различает recall основного списка и отдельного диагностического поиска.\nРезультат на известном v1 — регрессионная проверка, не независимая приёмка качества."
    )]
    Eval {
        /// Каталог SQLite-установки.
        store: String,
        /// Размеченные случаи в формате EvalDataset; offsets заданы в UTF-8.
        #[arg(value_name = "DATASET.JSONL")]
        dataset: String,
        /// Сохранить JSON-отчёт без CLI-оболочки в файл.
        ///
        /// Существующий файл перезаписывается. В stdout остаётся текстовая сводка
        /// или JSON (--format json). Без флага файл не создаётся.
        #[arg(long, value_name = "REPORT.JSON")]
        output: Option<String>,
        /// Подключить частотный Yomitan ZIP к совместимым вариантам.
        ///
        /// Без флага частотного приора нет; ZIP не устанавливается в store.
        #[arg(long, value_name = "FREQUENCY.ZIP")]
        frequency: Option<String>,
        /// Направление частоты: ранг или число употреблений; переопределяет frequencyMode.
        #[arg(long, value_enum, value_name = "MODE", requires = "frequency")]
        frequency_mode: Option<FrequencyDirection>,
        /// Сравнить читательские Extended и, с --context, Contextual.
        ///
        /// Лимит — 16 хитов, затем добор до 16 хитов на слово у словарей, где слова ещё нет (word_hits);
        /// snapshot должен совпадать с датасетом.
        /// Без флага запускаются исторические варианты A/B/C и их абляции.
        #[arg(long)]
        reader_profiles: bool,
        /// [EXPERIMENTAL] Добавить вариант с фильтром личных имён.
        ///
        /// Добавляет reader_contextual_name_filtered: фильтрацию путей
        /// KatakanaToHiragana для личных имён. Требует --reader-profiles и --context.
        /// Исходные профили остаются контролем; по умолчанию вариант не запускается.
        #[arg(long, requires_all = ["reader_profiles", "context"], help_heading = "Experimental options")]
        filter_katakana_names: bool,
        /// [EXPERIMENTAL] Добавить вариант со взвешенной стоимостью пути.
        ///
        /// WeightedTieBreak сравнивает стоимость после score/частоты. Добавляются
        /// варианты для Extended и, с --context, Contextual. Требует --reader-profiles.
        /// По умолчанию эти варианты не запускаются.
        #[arg(
            long,
            requires = "reader_profiles",
            help_heading = "Experimental options"
        )]
        transformation_costs: bool,
        /// Добавить варианты reader_extended_baseline и reader_contextual_baseline.
        ///
        /// Базовые читательские профили без фильтра имён, вложенных единиц и WeightedTieBreak.
        /// Любой экспериментальный флаг добавляет их сам. Требует --reader-profiles.
        #[arg(long, requires = "reader_profiles")]
        baseline: bool,
        /// [EXPERIMENTAL] Добавить вариант с предпочтениями границ.
        ///
        /// Добавляет reader_extended_boundaries с признаками захвата частиц.
        /// Требует --reader-profiles, анализатор не обязателен. По умолчанию выключено.
        #[arg(
            long,
            requires = "reader_profiles",
            help_heading = "Experimental options"
        )]
        boundary_ranking: bool,
        /// [EXPERIMENTAL] Добавить варианты с поиском по написанию без рендаку.
        ///
        /// Добавляет reader_extended_rendaku и, при наличии --context, reader_contextual_rendaku.
        /// Требует --reader-profiles. По умолчанию выключено.
        #[arg(
            long,
            requires = "reader_profiles",
            help_heading = "Experimental options"
        )]
        rendaku: bool,
        /// [EXPERIMENTAL] Добавить варианты без катаканного перевода для коротких хирагана-фрагментов.
        ///
        /// Добавляет reader_extended_hira_min и, при наличии --context, reader_contextual_hira_min:
        /// HiraganaToKatakana не применяется к фрагментам короче 4 знаков.
        /// Требует --reader-profiles. По умолчанию выключено.
        #[arg(
            long,
            requires = "reader_profiles",
            help_heading = "Experimental options"
        )]
        hiragana_min: bool,
        /// [EXPERIMENTAL] Добавить вариант с вложенными A/B/C-единицами.
        ///
        /// Добавляет reader_contextual_nested с отбором компонентов до лимита хитов.
        /// Требует --reader-profiles и --context. Эффект зависит от edition
        /// и доступных разбиений. По умолчанию выключено.
        #[arg(long, requires_all = ["reader_profiles", "context"], help_heading = "Experimental options")]
        nested_context: bool,
        /// [EXPERIMENTAL] Добавить вариант с тиром чтения.
        ///
        /// Добавляет reader_contextual_reading: базовый профиль плюс тир, который ставит первой запись
        /// с чтением токена анализатора среди хитов его леммы. Тир уже входит в
        /// Contextual, а вариант нужен для отдельного замера. Требует --reader-profiles и --context.
        #[arg(long, requires_all = ["reader_profiles", "context"], help_heading = "Experimental options")]
        reading_ranking: bool,
        /// [EXPERIMENTAL] Добавить вариант, где пары ので, のだ, だが, かも ведут свой тап.
        ///
        /// Добавляет reader_contextual_pairs: базовый профиль плюс политика, по которой тап на первый токен
        /// двухсимвольного выражения из списка, которое UniDic читает одним словом, просит выражение целиком.
        /// Политика уже входит в Contextual, вариант нужен для отдельного замера.
        /// Пары には, では остаются частицей. Требует --reader-profiles и --context.
        #[arg(long, requires_all = ["reader_profiles", "context"], help_heading = "Experimental options")]
        particle_pairs: bool,
        /// [EXPERIMENTAL] Добавить вариант, где кановое выражение кандзи-заголовка ведёт свой тап.
        ///
        /// Добавляет reader_contextual_kana: базовый профиль плюс политика, по которой тап на первый токен
        /// выражения каной (いつも, なんでもない, そのまま) просит выражение целиком, если токены по очереди
        /// пишут заголовок (いつ→何時 + も). Существительное с одним падежным показателем (ところ+が) остаётся
        /// словом. Требует --reader-profiles и --context.
        #[arg(long, requires_all = ["reader_profiles", "context"], help_heading = "Experimental options")]
        kana_expressions: bool,
        /// Подключить Sudachi и добавить читательский Contextual.
        ///
        /// Требует --reader-profiles и сборку с --features sudachi.
        /// Edition определяется переданным system.dic. Без флага контекстных вариантов нет.
        #[arg(long, value_name = "SYSTEM.DIC", requires = "reader_profiles")]
        context: Option<String>,
    },
}

/// Reader profile of the `reader` command.
#[derive(Clone, Copy, Default, ValueEnum)]
pub enum ReaderProfile {
    /// Контекстный профиль с анализатором, расширенный без него.
    #[default]
    Automatic,
    /// Без контекста, даже если подключён анализатор.
    Extended,
    /// Требует --context.
    Contextual,
    /// Все морфологические кандидаты в порядке источника.
    Recall,
}

impl From<ReaderProfile> for jp_dictionary::contract::ReaderLookupProfile {
    fn from(profile: ReaderProfile) -> Self {
        match profile {
            ReaderProfile::Automatic => Self::Automatic,
            ReaderProfile::Extended => Self::Extended,
            ReaderProfile::Contextual => Self::Contextual,
            ReaderProfile::Recall => Self::Recall,
        }
    }
}

#[derive(Args, Default)]
pub(crate) struct ReaderOptions {
    /// Считать OFFSET и печатать текстовые диапазоны в кодовых единицах UTF-16 вместо байтов UTF-8. JSON содержит обе единицы.
    ///
    /// По умолчанию выключено. OFFSET и диапазоны --ruby задаются в тех же единицах.
    #[arg(long)]
    pub utf16: bool,
    /// Профиль читалки.
    #[arg(long, value_enum, default_value = "automatic")]
    pub profile: ReaderProfile,
    /// Хитов до объединения в карточки; по умолчанию 16.
    #[arg(long, value_name = "N")]
    pub limit: Option<u32>,
    /// Хитов одного слова при добавлении хитов других словарей; по умолчанию следует профилю.
    ///
    /// 0 выключает добор: в ответе остаются только хиты лимита.
    #[arg(long, value_name = "N")]
    pub word_hits: Option<u32>,
    /// Подключить частотный Yomitan ZIP и FrequencyGuarded.
    #[arg(long, value_name = "FREQUENCY.ZIP")]
    pub frequency: Option<String>,
    /// Направление частоты: ранг или число употреблений; переопределяет frequencyMode.
    #[arg(long, value_enum, value_name = "MODE", requires = "frequency")]
    pub frequency_mode: Option<FrequencyDirection>,
    /// Подключить Sudachi: контекстное ранжирование, теги слова и поле token.
    ///
    /// Требует сборку с --features sudachi; edition определяется переданным system.dic.
    #[arg(long, value_name = "SYSTEM.DIC")]
    pub context: Option<String>,
    /// Ruby книги внутри текста: `START..END=READING` в единицах OFFSET; флаг можно повторять.
    ///
    /// Ruby подтверждает карточки с таким чтением и ставит их перед противоречащими.
    #[arg(long = "ruby", value_name = "START..END=READING")]
    pub ruby: Vec<String>,
    /// Фильтр личных имён катаканой. Без флага следует профилю.
    #[arg(long, value_name = "BOOL", requires = "context")]
    pub filter_katakana_names: Option<bool>,
    /// Вложенные A/B-единицы. Без флага следует профилю.
    #[arg(long, value_name = "BOOL", requires = "context")]
    pub nested_context: Option<bool>,
    /// Тир чтения для неизменённых токенов. Без флага следует профилю.
    #[arg(long, value_name = "BOOL", requires = "context")]
    pub reading_ranking: Option<bool>,
    /// Пары ので, のだ, だが, かも ведут свой тап. Без флага следует профилю.
    #[arg(long, value_name = "BOOL", requires = "context")]
    pub particle_pairs: Option<bool>,
    /// Выражение каной с кандзи-заголовком (いつも, なんでもない) ведёт свой тап. Без флага следует профилю.
    #[arg(long, value_name = "BOOL", requires = "context")]
    pub kana_expressions: Option<bool>,
}

impl ReaderOptions {
    pub(crate) fn unit(&self) -> CoordinateUnit {
        if self.utf16 {
            CoordinateUnit::Utf16CodeUnits
        } else {
            CoordinateUnit::Utf8Bytes
        }
    }
}

// `clap_derive` uses `///` comments verbatim in `--help`, including literal `[EXPERIMENTAL]` tags.
#[allow(rustdoc::broken_intra_doc_links)]
#[derive(Args, Default)]
pub(crate) struct PositionOptions {
    /// Считать OFFSET и печатать текстовые диапазоны в кодовых единицах UTF-16 вместо байтов UTF-8. JSON содержит обе единицы.
    ///
    /// По умолчанию выключено. OFFSET начинается с нуля и должен указывать на начало
    /// символа; попадание внутрь суррогатной пары или UTF-8-последовательности — ошибка.
    #[arg(long)]
    pub utf16: bool,
    /// Резервировать места для разных исходных диапазонов по кругу.
    ///
    /// Сохраняет первый ранжированный хит. Распределяет лимит между диапазонами,
    /// не увеличивая число результатов. По умолчанию выключено.
    #[arg(long = "diverse-spans")]
    pub diversify_spans: bool,
    /// Подключить частотный Yomitan ZIP и FrequencyGuarded.
    ///
    /// Без флага используется Lexical: словарь, написание, score и путь.
    /// ZIP подключается к сессии без установки в store.
    #[arg(long, value_name = "FREQUENCY.ZIP")]
    pub frequency: Option<String>,
    /// Направление частоты: ранг или число употреблений; переопределяет frequencyMode.
    #[arg(long, value_enum, value_name = "MODE", requires = "frequency")]
    pub frequency_mode: Option<FrequencyDirection>,
    /// Подключить Sudachi и контекстное ранжирование по разбору текста.
    ///
    /// Требует сборку с --features sudachi; по умолчанию анализатора нет.
    /// Первичный разбор — Mode C; edition определяется переданным system.dic.
    #[arg(long, value_name = "SYSTEM.DIC")]
    pub context: Option<String>,
    /// [EXPERIMENTAL] Фильтровать ложные чтения личных имён катаканой.
    ///
    /// Удаляет KatakanaToHiragana-пути целого токена, который Sudachi считает
    /// личным именем без канонического написания кандзи. Прямые совпадения сохраняются.
    /// Требует --context; по умолчанию выключено.
    #[arg(long, requires = "context", help_heading = "Experimental options")]
    pub filter_katakana_names: bool,
    /// [EXPERIMENTAL] Ранжировать по взвешенной стоимости преобразований.
    ///
    /// Выбирает WeightedTieBreak: стоимость внутри диапазона сравнивается после
    /// score/частоты; бюджеты не увеличиваются. По умолчанию используется PathLength.
    /// Технические нормализации и обычные флексии стоят 1; знаки повтора/варианты
    /// кандзи — 5; эмфаза, растяжения и SoundChange/NContraction — 15; смена каны — 25.
    #[arg(long, help_heading = "Experimental options")]
    pub weighted_costs: bool,
    /// [EXPERIMENTAL] Понижать найденные диапазоны с признаками захвата частиц.
    ///
    /// Сравнивает реально найденные альтернативы до лимита хитов. Защищает прямые
    /// выражения и глагольные цепочки. Анализатор не требуется. По умолчанию выключено.
    #[arg(long, help_heading = "Experimental options")]
    pub boundary_ranking: bool,
    /// [EXPERIMENTAL] Искать звонкое начало второго элемента составного слова без озвончения (連濁).
    ///
    /// Для слога после кандзи или катаканы: ガニ даёт カニ, затем かに и 蟹. Одиночный знак
    /// и слог после хираганы не меняются. Такие хиты идут после хитов прямого написания
    /// того же диапазона. По умолчанию выключено.
    #[arg(long, help_heading = "Experimental options")]
    pub rendaku: bool,
    /// [EXPERIMENTAL] Учитывать вложенные A/B-единицы внутри именной C.
    ///
    /// Резервирует хиты компонентов до лимита: в начале — целое, внутри — компонент.
    /// Требует --context и доступного разбиения в словаре. OOV и отсутствие разбиения
    /// сохраняют прежнюю политику. По умолчанию выключено.
    #[arg(long, requires = "context", help_heading = "Experimental options")]
    pub nested_context: bool,
}

impl PositionOptions {
    pub(crate) fn unit(&self) -> CoordinateUnit {
        if self.utf16 {
            CoordinateUnit::Utf16CodeUnits
        } else {
            CoordinateUnit::Utf8Bytes
        }
    }
}

impl Command {
    pub(crate) fn coordinate_unit(&self) -> CoordinateUnit {
        match self {
            Self::At { utf16: true, .. } => CoordinateUnit::Utf16CodeUnits,
            Self::SearchAt { options, .. } => options.unit(),
            Self::Reader { options, .. } => options.unit(),
            _ => CoordinateUnit::Utf8Bytes,
        }
    }

    pub(crate) fn name(&self) -> &'static str {
        match self {
            Self::Verify { .. } => "verify",
            Self::Import { .. } => "import",
            Self::Lookup { .. } => "lookup",
            Self::Search { .. } => "search",
            Self::SearchAt { .. } => "search-at",
            Self::Resolve { .. } => "resolve",
            Self::Analyze { .. } => "analyze",
            Self::Reader { .. } => "reader",
            Self::At { .. } => "at",
            Self::List { .. } => "list",
            Self::Eval { .. } => "eval",
        }
    }
}

/// Recover output preferences when clap returns help, version or a parse error instead of a Cli.
/// Command parsing and validation always belong to clap; `--` still protects literal queries.
pub(crate) fn error_output(args: &[OsString]) -> (OutputOptions, Option<String>) {
    let mut output = OutputOptions::default();
    let mut command = None;
    let mut format_seen = false;
    let mut args = args.iter().skip(1);
    while let Some(arg) = args.next() {
        let Some(arg) = arg.to_str() else {
            continue;
        };
        if arg == "--" {
            break;
        }
        let format = if arg == "--format" {
            args.next().and_then(|arg| arg.to_str())
        } else {
            arg.strip_prefix("--format=")
        };
        if let Some(format) = format {
            if format_seen {
                break;
            }
            let Ok(format) = Format::from_str(format, false) else {
                break;
            };
            output.format = format;
            format_seen = true;
        } else if matches!(arg, "--quiet" | "-q") {
            output.quiet = true;
        } else if command.is_none() && !arg.starts_with('-') {
            command = Some(arg.to_owned());
        }
    }
    (output, command)
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn cli_schema_is_consistent() {
        Cli::command().debug_assert();
    }
}
