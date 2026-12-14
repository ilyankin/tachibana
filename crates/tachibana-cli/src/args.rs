use clap::{Args, Parser, Subcommand, ValueEnum};
use std::ffi::OsString;
use tachibana::contract::CoordinateUnit;

/// Import Yomitan dictionaries and look up Japanese words in SQLite.
#[derive(Parser)]
#[command(
    name = "tachibana", version, propagate_version = true, color = clap::ColorChoice::Never,
    max_term_width = 100,
    after_help = "For command help, run tachibana <command> --help or tachibana help <command>.\nSee Policy options for search-at ranking flags and Ablation variants for eval variants.\nUse -- before a literal query that looks like an option, as in tachibana lookup data/kolobok -- --help.",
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

impl From<FrequencyDirection> for tachibana::FrequencyMode {
    fn from(direction: FrequencyDirection) -> Self {
        match direction {
            FrequencyDirection::Rank => Self::Rank,
            FrequencyDirection::Occurrence => Self::Occurrence,
        }
    }
}

#[derive(Args, Clone, Copy, Default)]
pub(crate) struct OutputOptions {
    /// Write text or JSON to stdout.
    ///
    /// JSON output contains schema_version, command, and result. Errors go to stderr as JSON with an error
    /// field. JSON help and version output use the same envelope. Use --format json or --format=json before or
    /// after a command. For the help subcommand, place global options first, as in tachibana --format json help
    /// search-at.
    #[arg(long, global = true, value_enum, default_value = "text")]
    pub format: Format,
    /// Hide timings and diagnostics on stderr.
    ///
    /// Off by default. Errors still go to stderr and stdout keeps its normal output.
    #[arg(short = 'q', long, global = true, overrides_with = "quiet")]
    pub quiet: bool,
}

#[derive(Subcommand)]
pub(crate) enum Command {
    /// Verify SQLite, filters, and article bodies for all active snapshots, including disabled dictionaries.
    ///
    /// A full scan may take some time. Returns an error if it finds corruption.
    Verify {
        /// SQLite installation directory.
        store: String,
    },
    /// Import a Yomitan ZIP archive into a SQLite installation.
    ///
    /// The import reads the source ZIP and activates the new snapshot on success. The installation retains
    /// older snapshots.
    #[command(
        after_long_help = "Examples:\n  tachibana import dictionary.zip data/kolobok\n  tachibana import updated.zip data/kolobok --replace <dictionary-id>"
    )]
    Import {
        /// Path to the source Yomitan ZIP archive.
        #[arg(value_name = "DICTIONARY.ZIP")]
        archive: String,
        /// Installation directory. The command creates it as needed.
        store: String,
        /// Publish a new snapshot of the dictionary with this ID.
        ///
        /// Use the dictionary ID from list. By default, import installs a new dictionary.
        #[arg(long, value_name = "DICTIONARY-ID")]
        replace: Option<String>,
    },
    /// Look up an exact headword or reading.
    ///
    /// Searches each query in full and returns up to 20 matches in dictionary installation and source row
    /// order. Use search for normalization and deinflection.
    #[command(
        after_long_help = "Examples:\n  tachibana lookup data/kolobok 猫 食べる\n  tachibana --format json -q lookup data/kolobok 猫\n  tachibana lookup data/kolobok -- --help\n\nUse -- before a literal query that looks like an option."
    )]
    Lookup {
        /// SQLite installation directory.
        store: String,
        /// One or more exact queries.
        #[arg(required = true, num_args = 1.., value_name = "WORD")]
        words: Vec<String>,
    },
    /// Look up a whole query with normalization, deinflection, and FormOf resolution.
    ///
    /// Returns up to 20 hits per query. Lexical ranking is the default when no frequency dictionary is loaded.
    /// Use search-at for lookup at a tap with configurable policies.
    #[command(
        after_long_help = "Examples:\n  tachibana search data/kolobok 食べなかった\n  tachibana search data/kolobok --frequency frequency.zip 食べた 読んだ"
    )]
    Search {
        /// SQLite installation directory.
        store: String,
        /// One or more queries. Each query is searched in full.
        #[arg(required = true, num_args = 1.., value_name = "WORD")]
        words: Vec<String>,
        /// Load a Yomitan frequency ZIP archive and use FrequencyGuarded ranking.
        ///
        /// By default, Lexical ranking uses dictionary, spelling, score, and path with no frequency prior. The
        /// archive is loaded for this session only.
        #[arg(long, value_name = "FREQUENCY.ZIP")]
        frequency: Option<String>,
        /// Interpret frequency as rank or occurrence count. Overrides frequencyMode.
        #[arg(long, value_enum, value_name = "MODE", requires = "frequency")]
        frequency_mode: Option<FrequencyDirection>,
    },
    /// Look up the word at a tap with morphological analysis and configurable ranking.
    ///
    /// Returns up to 20 hits. The default offset unit is UTF-8 bytes. Selected policies apply together in
    /// search-at. The eval command measures each separately.
    #[command(
        after_long_help = "Examples:\n  tachibana search-at data/kolobok 0 '食べなかった。'\n  tachibana search-at data/kolobok --utf16 2 '🍡猫'\n  tachibana search-at data/kolobok --weighted-costs 3 'はやめて'\n  tachibana search-at data/kolobok --context system.dic --filter-katakana-names 0 'トム'\n  tachibana search-at data/kolobok --context system.dic --nested-context 6 '国家公務員'\n\nUse the policy flags to enable individual policies in search-at. Use tachibana reader for reader profiles that include these policies.\nBuild with the analyzer using cargo build -p tachibana-cli --features sudachi."
    )]
    SearchAt {
        /// SQLite installation directory.
        store: String,
        /// Zero-based tap offset in UTF-8 bytes. Use --utf16 for UTF-16 code units.
        #[arg(value_name = "OFFSET")]
        position: u32,
        /// Source text. Quote text that contains spaces.
        text: String,
        #[command(flatten)]
        options: PositionOptions,
    },
    /// Look up articles and follow their FormOf links.
    ///
    /// Starts with up to 20 exact matches per query and follows links within SDK budgets.
    #[command(
        after_long_help = "Examples:\n  tachibana resolve data/kolobok 喰べる\n  tachibana --format json resolve data/kolobok 喰べる"
    )]
    Resolve {
        /// SQLite installation directory.
        store: String,
        /// One or more exact headwords or readings.
        #[arg(required = true, num_args = 1.., value_name = "WORD")]
        words: Vec<String>,
    },
    /// Look up exact substrings around a tap.
    ///
    /// Returns up to 20 hits. Use search-at for deinflection, normalization, and contextual ranking.
    #[command(
        after_long_help = "Examples:\n  tachibana at data/kolobok 0 '猫です'\n  tachibana at data/kolobok --utf16 2 '🍡猫'"
    )]
    At {
        /// SQLite installation directory.
        store: String,
        /// Zero-based tap offset in UTF-8 bytes. Use --utf16 for UTF-16 code units.
        #[arg(value_name = "OFFSET")]
        position: u32,
        /// Source text. Quote text that contains spaces.
        text: String,
        /// Read OFFSET and display text ranges in UTF-16 code units. JSON includes both UTF-8 and UTF-16
        /// ranges.
        ///
        /// The default unit is UTF-8 bytes. OFFSET must point to the start of a character. Offsets inside a
        /// surrogate pair or a UTF-8 sequence are rejected.
        #[arg(long)]
        utf16: bool,
    },
    /// Show reader cards for a tap as the host application receives them.
    ///
    /// Profile, limit, and extra hits (`word_hits`) follow `ReaderLookupOptions`. The default profile is
    /// Automatic. With --context, the response includes the analyzer token (`token`). JSON contains the host
    /// response in `result.response` and the source text in `result.text`.
    #[command(
        after_long_help = "Examples:\n  tachibana reader data/kolobok 0 '猫です'\n  tachibana reader data/kolobok --context system.dic --frequency frequency.zip 0 'これは猫です'\n  tachibana reader data/kolobok --profile recall --word-hits 0 3 '食べなかった'\n  tachibana reader data/kolobok --ruby '0..3=みん' 0 '皆なの前'\n  tachibana --format json reader data/kolobok 0 '猫'"
    )]
    Reader {
        /// SQLite installation directory.
        store: String,
        /// Zero-based tap offset in UTF-8 bytes. Use --utf16 for UTF-16 code units.
        #[arg(value_name = "OFFSET")]
        position: u32,
        /// Source text. Quote text that contains spaces.
        text: String,
        #[command(flatten)]
        options: ReaderOptions,
    },
    /// Show how Sudachi analyzes the text.
    ///
    /// Each primary token (Mode C) includes its span, surface form, lemma, normalized form, reading, UniDic
    /// part-of-speech tags, and whether it is out of vocabulary or inflected. Requires a build with --features
    /// sudachi and runs without a Tachibana dictionary.
    #[command(
        after_long_help = "Examples:\n  tachibana analyze system.dic 'これは猫です'\n  tachibana analyze system.dic --units '国際連合'\n  tachibana --format json analyze system.dic 'なれ'"
    )]
    Analyze {
        /// Sudachi system dictionary (system_*.dic). The file determines the edition.
        #[arg(value_name = "SYSTEM.DIC")]
        dictionary: String,
        /// Source text. Quote text that contains spaces.
        text: String,
        /// Show nested mode A/B units beneath their parent tokens.
        ///
        /// Off by default. The --nested-context flag uses the same units.
        #[arg(long)]
        units: bool,
    },
    /// List installed dictionaries and active snapshots.
    ///
    /// Text output shows the dictionary ID, snapshot ID, title, and article count. JSON includes the full
    /// dictionary metadata from the SDK contract.
    List {
        /// SQLite installation directory.
        store: String,
    },
    /// Score final reader cards and compare them with grouped words before filtering.
    EvalCards {
        /// SQLite installation matching the labeled snapshots.
        store: String,
        /// EvalDataset JSONL with optional card_labels.
        dataset: String,
        /// Save the full report without the CLI envelope.
        #[arg(long)]
        output: Option<String>,
        /// Save a new local per-tap baseline including full dictionary content. Do not use for benchmarks.
        #[arg(long, value_name = "NEW.TSV")]
        parity_output: Option<String>,
        /// Compare with an earlier --output report for the same data and profiles.
        #[arg(long, value_name = "REPORT.JSON")]
        compare_with: Option<String>,
        /// Add the contextual reader using this Sudachi dictionary.
        #[arg(long, value_name = "SYSTEM.DIC")]
        context: Option<String>,
        /// Attach a Yomitan frequency archive.
        #[arg(long)]
        frequency: Option<String>,
        #[arg(long, value_enum, requires = "frequency")]
        frequency_mode: Option<FrequencyDirection>,
        /// Compare complete responses at equivalent UTF-8 and UTF-16 positions.
        #[arg(long)]
        check_utf16: bool,
        /// Also run Contextual with particle homophone filtering disabled.
        #[arg(long, requires = "context")]
        without_particle_filter: bool,
        /// Also run Contextual with the normalized spelling tie-breaker.
        #[arg(long, requires = "context")]
        normalized_spelling: bool,
        /// Hit limit before grouping. Defaults to the reader setting.
        #[arg(long)]
        limit: Option<u32>,
        /// Maximum supplemental hits per word. Zero disables supplementation.
        #[arg(long)]
        word_hits: Option<u32>,
    },
    /// Evaluate lookup on labeled JSONL data and compare variants.
    ///
    /// Runs the Extended reader profile and, with --context, Contextual. Each profile uses a 16-hit limit, then
    /// adds up to 16 hits per word from dictionaries that lack it in the results (word_hits). The snapshot must
    /// match the dataset.
    #[command(
        after_long_help = "Examples:\n  tachibana eval data/kolobok dataset.jsonl --output report.json\n  tachibana eval data/kolobok dataset.jsonl --transformation-costs\n  tachibana eval data/kolobok dataset.jsonl --context system.dic --frequency frequency.zip --filter-katakana-names --transformation-costs --nested-context --output report.json\n\nEach variant flag adds a separate run with one policy applied to the baseline profile.\nBy default, evaluation runs the reader profiles without additional variants.\nThe report gives separate recall metrics for the main results and the diagnostic lookup.\nUse results on the known v1 dataset to check for regressions."
    )]
    Eval {
        /// SQLite installation directory.
        store: String,
        /// Labeled cases in EvalDataset format with offsets in UTF-8 bytes.
        #[arg(value_name = "DATASET.JSONL")]
        dataset: String,
        /// Write the JSON report to a file without the CLI envelope.
        ///
        /// Overwrites the specified file. Stdout still contains a text summary or JSON (--format json).
        #[arg(long, value_name = "REPORT.JSON")]
        output: Option<String>,
        /// Load a Yomitan frequency ZIP archive for compatible variants.
        ///
        /// By default, runs without a frequency prior. The archive is loaded for this session only.
        #[arg(long, value_name = "FREQUENCY.ZIP")]
        frequency: Option<String>,
        /// Interpret frequency as rank or occurrence count. Overrides frequencyMode.
        #[arg(long, value_enum, value_name = "MODE", requires = "frequency")]
        frequency_mode: Option<FrequencyDirection>,
        /// Add a variant with a personal name filter.
        ///
        /// Adds reader_contextual_name_filtered, which filters KatakanaToHiragana paths for personal names in
        /// the baseline profile. Requires --context.
        #[arg(long, requires = "context", help_heading = "Ablation variants")]
        filter_katakana_names: bool,
        /// Add variants with weighted path costs.
        ///
        /// WeightedTieBreak compares costs after score or frequency. Adds variants for the Extended baseline
        /// and, with --context, the Contextual baseline.
        #[arg(long, help_heading = "Ablation variants")]
        transformation_costs: bool,
        /// Add reader_extended_baseline and reader_contextual_baseline.
        ///
        /// The baselines disable the ablated contextual policies and WeightedTieBreak. Every variant flag also
        /// adds the baselines.
        #[arg(long)]
        baseline: bool,
        /// Add variants that skip hiragana-to-katakana conversion on short spans.
        ///
        /// Adds reader_extended_hira_min and, with --context, reader_contextual_hira_min. HiraganaToKatakana
        /// applies only to spans of at least four characters.
        #[arg(long, help_heading = "Ablation variants")]
        hiragana_min: bool,
        /// Add a variant with nested A/B/C units.
        ///
        /// Adds reader_contextual_nested, which selects component hits within the baseline profile's hit limit.
        /// Requires --context. Results depend on the dictionary edition and available splits.
        #[arg(long, requires = "context", help_heading = "Ablation variants")]
        nested_context: bool,
        /// Add a variant with reading-based ranking.
        ///
        /// Adds reader_contextual_reading, which puts the hit matching the analyzer token's reading first among
        /// hits for its lemma. Contextual already uses this policy. The variant measures it separately against
        /// the baseline. Requires --context.
        #[arg(long, requires = "context", help_heading = "Ablation variants")]
        reading_ranking: bool,
        /// Compare the current contextual profile with normalized spelling enabled.
        #[arg(long, requires = "context", help_heading = "Ablation variants")]
        normalized_spelling: bool,
        /// Add a variant that prioritizes ので, のだ, だが, and かも on a tap.
        ///
        /// Adds reader_contextual_pairs. A tap on the first token of a listed two-character expression looks up
        /// the full expression when UniDic treats it as one word. Contextual already uses this policy. The
        /// variant measures it separately against the baseline. In a phrase with case particle で followed by は,
        /// で may rank first. Requires --context.
        #[arg(long, requires = "context", help_heading = "Ablation variants")]
        particle_pairs: bool,
        /// Measure the effect of promoting かな, よね, かよ, and かね in Contextual. Requires --context.
        #[arg(long, requires = "context", help_heading = "Ablation variants")]
        final_particle_pairs: bool,
        /// Add a variant that prioritizes kana expressions with kanji headwords.
        ///
        /// Adds reader_contextual_kana. A tap on the first token of a kana expression (いつも, なんでもない, そのまま) looks
        /// up the full expression if the tokens together form a headword (いつ→何時 + も). For a noun followed by a
        /// single case particle (ところ+が), lookup still prioritizes the noun. Requires --context.
        #[arg(long, requires = "context", help_heading = "Ablation variants")]
        kana_expressions: bool,
        /// Add a variant that keeps the analyzer's suggestion when a normalized hit includes a particle.
        ///
        /// Adds reader_contextual_particle_capture. When the top normalized hit spans a whole particle at
        /// either edge (は + いつ as ハイツ), the analyzer's suggestion retains priority. Contextual already uses
        /// this policy. The variant measures it separately against the baseline. Requires --context.
        #[arg(long, requires = "context", help_heading = "Ablation variants")]
        particle_capture: bool,
        /// Load Sudachi and add the Contextual reader profile.
        ///
        /// Requires a build with --features sudachi. The supplied system.dic determines the edition. By
        /// default, evaluation skips contextual variants.
        #[arg(long, value_name = "SYSTEM.DIC")]
        context: Option<String>,
    },
}

/// Reader profile of the `reader` command.
#[derive(Clone, Copy, Default, ValueEnum)]
pub enum ReaderProfile {
    /// Use Contextual when an analyzer is loaded and Extended otherwise.
    #[default]
    Automatic,
    /// Use the Extended profile regardless of whether an analyzer is loaded.
    Extended,
    /// Requires --context.
    Contextual,
    /// Return all morphological candidates in source order.
    Recall,
}

impl From<ReaderProfile> for tachibana::contract::ReaderLookupProfile {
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
    /// Read OFFSET and display text ranges in UTF-16 code units. JSON includes both UTF-8 and UTF-16 ranges.
    ///
    /// The default unit is UTF-8 bytes. OFFSET and --ruby ranges use the same unit.
    #[arg(long)]
    pub utf16: bool,
    /// Reader profile.
    #[arg(long, value_enum, default_value = "automatic")]
    pub profile: ReaderProfile,
    /// Hit limit before hits are grouped into cards. Defaults to 16.
    #[arg(long, value_name = "N")]
    pub limit: Option<u32>,
    /// Per-word hit limit when adding hits from other dictionaries. Defaults to the profile setting.
    ///
    /// Use 0 to return only the hits from the initial lookup.
    #[arg(long, value_name = "N")]
    pub word_hits: Option<u32>,
    /// Load a Yomitan frequency ZIP archive and use FrequencyGuarded ranking.
    #[arg(long, value_name = "FREQUENCY.ZIP")]
    pub frequency: Option<String>,
    /// Interpret frequency as rank or occurrence count. Overrides frequencyMode.
    #[arg(long, value_enum, value_name = "MODE", requires = "frequency")]
    pub frequency_mode: Option<FrequencyDirection>,
    /// Load Sudachi for contextual ranking, word tags, and the token field.
    ///
    /// Requires a build with --features sudachi. The supplied system.dic determines the edition.
    #[arg(long, value_name = "SYSTEM.DIC")]
    pub context: Option<String>,
    /// Supply ruby from the source text as `START..END=READING` in OFFSET units. May be repeated.
    ///
    /// Cards with a reading that matches the ruby rank ahead of conflicting cards.
    #[arg(long = "ruby", value_name = "START..END=READING")]
    pub ruby: Vec<String>,
    /// Filter katakana personal names. Defaults to the profile setting.
    #[arg(long, value_name = "BOOL", requires = "context")]
    pub filter_katakana_names: Option<bool>,
    /// Use nested mode A/B units. Defaults to the profile setting.
    #[arg(long, value_name = "BOOL", requires = "context")]
    pub nested_context: Option<bool>,
    /// Rank unchanged tokens by reading. Defaults to the profile setting.
    #[arg(long, value_name = "BOOL", requires = "context")]
    pub reading_ranking: Option<bool>,
    /// Experimentally break homophone ties with the analyzer's normalized spelling.
    #[arg(long, value_name = "BOOL", requires = "context")]
    pub normalized_spelling: Option<bool>,
    /// Apply ranking rules for pairs such as ので and case particle で followed by は. Defaults to the profile
    /// setting.
    #[arg(long, value_name = "BOOL", requires = "context")]
    pub particle_pairs: Option<bool>,
    /// Promote かな, よね, かよ, or かね on a tap at the first final particle. Defaults to the profile setting.
    #[arg(long, value_name = "BOOL", requires = "context")]
    pub final_particle_pairs: Option<bool>,
    /// Prioritize kana expressions with kanji headwords (いつも, なんでもない). Defaults to the profile setting.
    #[arg(long, value_name = "BOOL", requires = "context")]
    pub kana_expressions: Option<bool>,
    /// Keep the analyzer token when a normalized hit spans a particle (は + いつ as ハイツ). Defaults to the profile
    /// setting.
    #[arg(long, value_name = "BOOL", requires = "context")]
    pub particle_capture: Option<bool>,
    /// Drop the homophones of a tapped particle or auxiliary that no dictionary lists (蛾 for が). Defaults to the
    /// profile setting.
    #[arg(long, value_name = "BOOL", requires = "context")]
    pub drop_particle_homophones: Option<bool>,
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

#[derive(Args, Default)]
pub(crate) struct PositionOptions {
    /// Read OFFSET and display text ranges in UTF-16 code units. JSON includes both UTF-8 and UTF-16 ranges.
    ///
    /// The default unit is UTF-8 bytes. OFFSET is zero-based and must point to the start of a character.
    /// Offsets inside a surrogate pair or a UTF-8 sequence are rejected.
    #[arg(long)]
    pub utf16: bool,
    /// Assign slots in turn to hits from different source spans.
    ///
    /// Keeps the first ranked hit and distributes the remaining slots across spans within the hit limit. Off by
    /// default.
    #[arg(long = "diverse-spans")]
    pub diversify_spans: bool,
    /// Load a Yomitan frequency ZIP archive and use FrequencyGuarded ranking.
    ///
    /// By default, Lexical ranking uses dictionary, spelling, score, and path. The archive is loaded for this
    /// session only.
    #[arg(long, value_name = "FREQUENCY.ZIP")]
    pub frequency: Option<String>,
    /// Interpret frequency as rank or occurrence count. Overrides frequencyMode.
    #[arg(long, value_enum, value_name = "MODE", requires = "frequency")]
    pub frequency_mode: Option<FrequencyDirection>,
    /// Load Sudachi and rank hits using its analysis of the text.
    ///
    /// Requires a build with --features sudachi. The analyzer is off by default. The primary analysis uses Mode
    /// C. The supplied system.dic determines the edition.
    #[arg(long, value_name = "SYSTEM.DIC")]
    pub context: Option<String>,
    /// Filter spurious readings of katakana personal names.
    ///
    /// Removes whole-token KatakanaToHiragana paths when Sudachi identifies a personal name without a canonical
    /// kanji spelling. Exact matches remain. Requires --context. The Contextual profile includes this policy.
    #[arg(long, requires = "context", help_heading = "Policy options")]
    pub filter_katakana_names: bool,
    /// Rank using weighted transformation costs.
    ///
    /// WeightedTieBreak compares costs within a span after score or frequency, using the same budgets.
    /// search-at defaults to PathLength. The Extended and Contextual reader profiles use WeightedTieBreak.
    /// Technical normalization and ordinary inflection cost 1. Iteration marks and kanji variants cost 5.
    /// Emphasis, elongation, SoundChange, and NContraction cost 15. Kana conversion costs 25.
    #[arg(long, help_heading = "Policy options")]
    pub weighted_costs: bool,
    /// Use nested mode A/B units within a mode C noun token.
    ///
    /// Reserves component hits within the hit limit. A tap at the start favors the whole token. A tap inside
    /// favors the component. Requires --context and a dictionary split for the token. Out-of-vocabulary tokens
    /// and tokens without a split use ordinary ranking. The Contextual profile includes this policy.
    #[arg(long, requires = "context", help_heading = "Policy options")]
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
            Self::EvalCards { .. } => "eval-cards",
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
