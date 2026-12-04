use super::{
    CliError,
    args::{Command, PositionOptions},
};
use jp_dictionary::{
    AnalyzedToken, ContextAnalysis, ContextAnalyzer, ContextPolicies, Engine, ExperimentalPolicies,
    FrequencyDictionary, FrequencySource, ImportOptions, Importer, JapaneseLookupStats,
    JapaneseRanking, NormalizationOptions, Utf8Span, contract::*, eval,
};
use jp_dictionary::{FormOfOptions, JapaneseLookupOptions, LookupAtOptions, READER_LOOKUP_LIMIT};
use serde::Serialize;
use std::{collections::HashSet, fs, io::Write, sync::Arc, time::Instant};

#[derive(Serialize)]
#[serde(tag = "command", content = "result", rename_all = "kebab-case")]
pub(crate) enum CommandOutput {
    Verify { snapshots: u64 },
    Import(ContractDictionaryInfo),
    Lookup(Vec<ExactResult>),
    Search(Vec<JapaneseResult<JapaneseQueryLookupResponse>>),
    SearchAt(JapaneseResult<JapanesePositionLookupResponse>),
    Resolve(Vec<ResolveResult>),
    Analyze(AnalysisResult),
    Reader(ReaderResult),
    At(PositionResult),
    List(Vec<ContractDictionaryInfo>),
    Eval(Box<eval::EvalReport>),
}

#[derive(Serialize)]
pub(crate) struct ExactResult {
    pub query: String,
    pub response: ExactLookupResponse,
    pub articles: Vec<ContractArticle>,
}

#[derive(Serialize)]
pub(crate) struct JapaneseResult<R> {
    pub text: String,
    pub response: R,
    pub articles: Vec<ContractArticle>,
}

#[derive(Serialize)]
pub(crate) struct PositionResult {
    pub text: String,
    pub response: TextPositionLookupResponse,
    pub articles: Vec<ContractArticle>,
}

#[derive(Serialize)]
pub(crate) struct ReaderResult {
    pub text: String,
    pub response: ReaderCardsResponse,
}

/// The analyzer's tokens of a text, in both coordinate units.
#[derive(Serialize)]
pub(crate) struct AnalysisResult {
    pub text: String,
    pub tokens: Vec<TokenView>,
    /// Nested units, only with `--units`.
    pub units: Vec<UnitView>,
}

#[derive(Serialize)]
pub(crate) struct TokenView {
    pub span: DualSpan,
    pub surface: String,
    pub lemma: String,
    pub normalized: String,
    pub reading: String,
    /// The six UniDic levels.
    pub pos: Vec<String>,
    pub oov: bool,
    /// In a conjugated form other than 終止形 and 連体形 (`AnalyzedToken::is_inflected`).
    pub inflected: bool,
}

#[derive(Serialize)]
pub(crate) struct UnitView {
    pub parent: DualSpan,
    pub mode: String,
    pub tokens: Vec<TokenView>,
}

#[derive(Serialize)]
pub(crate) struct ResolveResult {
    pub query: String,
    pub response: ExactLookupResponse,
    /// One resolution per hit, in the same order.
    pub resolutions: Vec<FormOfResponse>,
    pub articles: Vec<ContractArticle>,
}

pub(crate) fn execute(
    command: Command,
    diagnostics: &mut dyn Write,
) -> Result<CommandOutput, CliError> {
    Ok(match command {
        Command::Verify { store } => CommandOutput::Verify {
            snapshots: HostEngine::open(store, &HostEngineConfig::default())?.verify_integrity()?,
        },
        Command::Import {
            archive,
            store,
            replace,
        } => {
            let options = ImportOptions {
                dictionary_id: replace.map(|id| id.parse()).transpose()?,
                ..Default::default()
            };
            let start = Instant::now();
            let info = Importer::new(store)?
                .import_yomitan(archive, &options)
                .map_err(ContractError::from_import)?;
            writeln!(diagnostics, "import: {:.2}s", start.elapsed().as_secs_f64())?;
            CommandOutput::Import(ContractDictionaryInfo::from(&info))
        }
        Command::List { store } => CommandOutput::List(
            HostEngine::open(&store, &HostEngineConfig::default())?
                .session()?
                .dictionaries(),
        ),
        Command::Lookup { store, words } => {
            let session = open_session(&store, diagnostics)?;
            let mut results = Vec::new();
            for (request_id, query) in (1..).zip(words) {
                let start = Instant::now();
                let response = session.lookup_exact(&ExactLookupRequest {
                    request_id,
                    query: query.clone(),
                    limit: 20,
                })?;
                writeln!(
                    diagnostics,
                    "lookup {query}: {:.3}ms",
                    start.elapsed().as_secs_f64() * 1000.0
                )?;
                let articles = load_articles(
                    &session,
                    request_id,
                    response.hits.iter().map(|hit| &hit.entry),
                )?;
                results.push(ExactResult {
                    query,
                    response,
                    articles,
                });
            }
            CommandOutput::Lookup(results)
        }
        Command::Search {
            store,
            words,
            frequency,
            frequency_mode,
        } => {
            let (session, options) = search_session(
                &store,
                &PositionOptions {
                    frequency,
                    frequency_mode,
                    ..Default::default()
                },
                diagnostics,
            )?;
            let mut results = Vec::new();
            for (request_id, text) in (1..).zip(words) {
                let start = Instant::now();
                let response = session.lookup_japanese(&JapaneseQueryLookupRequest {
                    request_id,
                    query: text.clone(),
                    options: options.clone(),
                })?;
                search_timing(diagnostics, &text, &response.stats, start)?;
                let articles = japanese_articles(&session, response.request_id, &response.hits)?;
                results.push(JapaneseResult {
                    text,
                    response,
                    articles,
                });
            }
            CommandOutput::Search(results)
        }
        Command::SearchAt {
            store,
            text,
            position,
            options,
        } => {
            let unit = options.unit();
            let (session, options) = search_session(&store, &options, diagnostics)?;
            let start = Instant::now();
            let response = session.lookup_japanese_at(&JapanesePositionLookupRequest {
                request_id: 1,
                text: text.clone(),
                position,
                unit,
                options,
            })?;
            search_timing(diagnostics, "search-at", &response.stats, start)?;
            if let Some(context) = &response.context {
                writeln!(
                    diagnostics,
                    "context: reordered={}; fallbacks: {}; promotions: {}",
                    context.reordered,
                    context
                        .fallbacks
                        .iter()
                        .map(|code| code.as_str())
                        .collect::<Vec<_>>()
                        .join(", "),
                    context
                        .promotions
                        .iter()
                        .map(|code| code.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                )?;
            }
            let articles = japanese_articles(&session, response.request_id, &response.hits)?;
            CommandOutput::SearchAt(JapaneseResult {
                text,
                response,
                articles,
            })
        }
        Command::At {
            store,
            text,
            position,
            utf16,
        } => {
            let session = open_session(&store, diagnostics)?;
            let start = Instant::now();
            let response = session.lookup_at(&TextPositionLookupRequest {
                request_id: 1,
                text: text.clone(),
                position,
                unit: if utf16 {
                    CoordinateUnit::Utf16CodeUnits
                } else {
                    CoordinateUnit::Utf8Bytes
                },
                options: LookupAtOptions::default(),
            })?;
            writeln!(
                diagnostics,
                "lookup_at: {:.3}ms; candidates: {}",
                start.elapsed().as_secs_f64() * 1000.0,
                response.candidates_searched
            )?;
            let articles = load_articles(
                &session,
                1,
                response.hits.iter().map(|found| &found.hit.entry),
            )?;
            CommandOutput::At(PositionResult {
                text,
                response,
                articles,
            })
        }
        Command::Resolve { store, words } => {
            let session = open_session(&store, diagnostics)?;
            let mut results = Vec::new();
            for (request_id, query) in (1..).zip(words) {
                let response = session.lookup_exact(&ExactLookupRequest {
                    request_id,
                    query: query.clone(),
                    limit: 20,
                })?;
                let mut resolutions = Vec::new();
                for hit in &response.hits {
                    let start = Instant::now();
                    let resolution = session.resolve_form_of(&FormOfRequest {
                        request_id,
                        entry: hit.entry.clone(),
                        options: FormOfOptions::default(),
                    })?;
                    writeln!(
                        diagnostics,
                        "FormOf {}: {:.3}ms; links: {}; targets: {}",
                        hit.term,
                        start.elapsed().as_secs_f64() * 1000.0,
                        resolution.links_read,
                        resolution.targets_followed
                    )?;
                    resolutions.push(resolution);
                }
                let references = response.hits.iter().map(|hit| &hit.entry).chain(
                    resolutions
                        .iter()
                        .flat_map(|resolution| resolution.paths.iter())
                        .flat_map(|path| path.steps.iter())
                        .map(|step| &step.target.entry),
                );
                let articles = load_articles(&session, request_id, references)?;
                results.push(ResolveResult {
                    query,
                    response,
                    resolutions,
                    articles,
                });
            }
            CommandOutput::Resolve(results)
        }
        Command::Reader {
            store,
            position,
            text,
            options,
        } => {
            let start = Instant::now();
            let (engine, _) = open_engine(
                &store,
                options.frequency.as_deref(),
                options.frequency_mode.map(Into::into),
                options.context.as_deref(),
                diagnostics,
            )?;
            let session = HostEngine::from_engine(engine).session()?;
            require_dictionaries(&session)?;
            writeln!(
                diagnostics,
                "open + session: {:.3}ms",
                start.elapsed().as_secs_f64() * 1000.0
            )?;
            let request = ReaderLookupRequest {
                request_id: 1,
                text: text.clone(),
                position,
                unit: options.unit(),
                ruby: options
                    .ruby
                    .iter()
                    .map(|spec| parse_ruby(spec))
                    .collect::<Result<_, _>>()?,
            };
            let config = ReaderLookupConfig {
                profile: options.profile.into(),
                limit: options.limit.unwrap_or(READER_LOOKUP_LIMIT),
                word_hits: options.word_hits,
                filter_katakana_names: options.filter_katakana_names,
                nested_units: options.nested_context,
                reading_ranking: options.reading_ranking,
                particle_pairs: options.particle_pairs,
                kana_expressions: options.kana_expressions,
                ..ReaderLookupConfig::default()
            };
            let start = Instant::now();
            let response = session.lookup_reader_cards_with(&request, &config)?;
            writeln!(
                diagnostics,
                "reader cards: {:.3}ms; cards: {}",
                start.elapsed().as_secs_f64() * 1000.0,
                response.cards.len()
            )?;
            CommandOutput::Reader(ReaderResult { text, response })
        }
        Command::Analyze {
            dictionary,
            text,
            units,
        } => {
            let analyzer = context_analyzer(&dictionary)?;
            let start = Instant::now();
            let analysis = if units {
                analyzer.analyze_with_units(&text)?
            } else {
                ContextAnalysis {
                    tokens: analyzer.analyze(&text)?,
                    units: Vec::new(),
                }
            };
            writeln!(
                diagnostics,
                "analyze: {:.3}ms; tokens: {}",
                start.elapsed().as_secs_f64() * 1000.0,
                analysis.tokens.len()
            )?;
            let view = |token: &AnalyzedToken| token_view(&text, token);
            let tokens = analysis.tokens.iter().map(view).collect::<Result<_, _>>()?;
            let mut unit_views = Vec::new();
            if units {
                for unit in &analysis.units {
                    unit_views.push(UnitView {
                        parent: span_view(&text, unit.parent)?,
                        mode: format!("{:?}", unit.mode),
                        tokens: unit.tokens.iter().map(view).collect::<Result<_, _>>()?,
                    });
                }
            }
            CommandOutput::Analyze(AnalysisResult {
                text,
                tokens,
                units: unit_views,
            })
        }
        Command::Eval {
            store,
            dataset,
            output,
            frequency,
            frequency_mode,
            reader_profiles,
            baseline,
            filter_katakana_names,
            transformation_costs,
            boundary_ranking,
            rendaku,
            hiragana_min,
            nested_context,
            reading_ranking,
            particle_pairs,
            kana_expressions,
            context,
        } => {
            let dataset = eval::load_dataset_jsonl(dataset)?;
            let frequency = match &frequency {
                Some(path) => open_frequency(
                    &Engine::open(&store)?,
                    path,
                    frequency_mode.map(Into::into),
                    diagnostics,
                )?,
                None => None,
            };
            let report = if reader_profiles {
                let mut engine = Engine::open(store)?;
                if let Some(frequency) = frequency {
                    engine = engine.with_frequency(FrequencySource::Archive(frequency));
                }
                if let Some(path) = context {
                    engine = engine.with_context_analyzer(context_analyzer(&path)?);
                }
                eval::evaluate_reader_experiments(
                    &engine,
                    &dataset,
                    &eval::ReaderExperiments {
                        baseline,
                        name_filter: filter_katakana_names,
                        transformation_costs,
                        boundary_ranking,
                        nested_context,
                        reading_ranking,
                        particle_pairs,
                        kana_expressions,
                        rendaku,
                        hiragana_min,
                    },
                )?
            } else {
                eval::evaluate_store_with_frequency(store, &dataset, frequency)?
            };
            if let Some(path) = output {
                fs::write(&path, serde_json::to_vec_pretty(&report)?)?;
                writeln!(diagnostics, "saved report: {path}")?;
            }
            CommandOutput::Eval(Box::new(report))
        }
    })
}

fn open_session(store: &str, diagnostics: &mut dyn Write) -> Result<HostSession, CliError> {
    let start = Instant::now();
    let session = HostEngine::open(store, &HostEngineConfig::default())?.session()?;
    require_dictionaries(&session)?;
    writeln!(
        diagnostics,
        "open + session: {:.3}ms",
        start.elapsed().as_secs_f64() * 1000.0
    )?;
    Ok(session)
}

fn require_dictionaries(session: &HostSession) -> Result<(), CliError> {
    if session.dictionaries().is_empty() {
        return Err(CliError {
            code: "EmptyInstallation",
            message: "В установке нет включённых словарей. Импортируйте словарь или включите установленный.".into(),
            request_id: None,
        });
    }
    Ok(())
}

fn search_session(
    store: &str,
    config: &PositionOptions,
    diagnostics: &mut dyn Write,
) -> Result<(HostSession, JapaneseLookupOptions), CliError> {
    let start = Instant::now();
    let (engine, frequency_attached) = open_engine(
        store,
        config.frequency.as_deref(),
        config.frequency_mode.map(Into::into),
        config.context.as_deref(),
        diagnostics,
    )?;
    let session = HostEngine::from_engine(engine).session()?;
    require_dictionaries(&session)?;
    let options = JapaneseLookupOptions {
        normalization: Some(NormalizationOptions::default()),
        form_of: Some(FormOfOptions::default()),
        ranking: if frequency_attached {
            JapaneseRanking::FrequencyGuarded
        } else {
            JapaneseRanking::Lexical
        },
        diversify_spans: config.diversify_spans,
        context: ContextPolicies {
            rerank: config.context.is_some(),
            filter_katakana_names: config.filter_katakana_names,
            nested_units: config.nested_context,
            ..ContextPolicies::default()
        },
        transformation_ranking: if config.weighted_costs {
            jp_dictionary::TransformationRanking::WeightedTieBreak
        } else {
            jp_dictionary::TransformationRanking::PathLength
        },
        experimental: ExperimentalPolicies {
            boundary_ranking: config.boundary_ranking,
            rendaku: config.rendaku,
        },
        ..Default::default()
    };
    writeln!(
        diagnostics,
        "open + session: {:.3}ms",
        start.elapsed().as_secs_f64() * 1000.0
    )?;
    Ok((session, options))
}

/// Opens the installation and attaches the frequency source and optional Sudachi analyzer from CLI flags.
///
/// A frequency ZIP path is parsed per CLI invocation or reused when already installed (`Engine::open_frequency_archive`).
/// Host libraries restrict to installed frequency snapshots to avoid ~470 ms / 100 MiB startup parsing overhead. The
/// boolean reports whether a frequency prior is attached.
fn open_engine(
    store: &str,
    frequency: Option<&str>,
    mode: Option<jp_dictionary::FrequencyMode>,
    context: Option<&str>,
    diagnostics: &mut dyn Write,
) -> Result<(Engine, bool), CliError> {
    let mut engine = Engine::open(store)?;
    let mut frequency_attached = false;
    if let Some(path) = frequency
        && let Some(frequency) = open_frequency(&engine, path, mode, diagnostics)?
    {
        engine = engine.with_frequency(FrequencySource::Archive(frequency));
        frequency_attached = true;
    }
    if let Some(path) = context {
        engine = engine.with_context_analyzer(context_analyzer(path)?);
    }
    Ok((engine, frequency_attached))
}

/// A ZIP without a direction stays usable for lookup, so its absence is a diagnostic rather than an error.
fn open_frequency(
    engine: &Engine,
    path: &str,
    mode: Option<jp_dictionary::FrequencyMode>,
    diagnostics: &mut dyn Write,
) -> Result<Option<Arc<FrequencyDictionary>>, CliError> {
    let frequency = engine.open_frequency_archive(path, mode)?;
    if frequency.is_none() {
        missing_frequency_mode(path, diagnostics)?;
    }
    Ok(frequency)
}

fn missing_frequency_mode(path: &str, diagnostics: &mut dyn Write) -> Result<(), CliError> {
    writeln!(
        diagnostics,
        "frequency: {path} has no frequencyMode; frequency ranking is off, pass --frequency-mode rank|occurrence"
    )?;
    Ok(())
}

/// `START..END=READING`, the range in the units of the tap.
fn parse_ruby(spec: &str) -> Result<ContractRuby, CliError> {
    let invalid = || {
        CliError::from(format!(
            "invalid --ruby {spec:?}: expected START..END=READING"
        ))
    };
    let (range, reading) = spec.split_once('=').ok_or_else(invalid)?;
    let (start, end) = range.split_once("..").ok_or_else(invalid)?;
    Ok(ContractRuby {
        base: ContractSpan::new(
            start.trim().parse().map_err(|_| invalid())?,
            end.trim().parse().map_err(|_| invalid())?,
        ),
        reading: reading.to_owned(),
    })
}

fn span_view(text: &str, span: Utf8Span) -> Result<DualSpan, CliError> {
    let range = span.range();
    Ok(convert_span(
        text,
        ContractSpan::new(
            u32::try_from(range.start).map_err(|_| "text is too long")?,
            u32::try_from(range.end).map_err(|_| "text is too long")?,
        ),
        CoordinateUnit::Utf8Bytes,
    )?)
}

fn token_view(text: &str, token: &AnalyzedToken) -> Result<TokenView, CliError> {
    Ok(TokenView {
        span: span_view(text, token.span)?,
        surface: token.surface.clone(),
        lemma: token.lemma.clone(),
        normalized: token.normalized.clone(),
        reading: token.reading.clone(),
        pos: token.pos.clone(),
        oov: token.oov,
        inflected: token.is_inflected(),
    })
}

fn context_analyzer(path: &str) -> Result<Arc<dyn ContextAnalyzer>, CliError> {
    cfg_select! {
        feature = "sudachi" => Ok(Arc::new(jp_dictionary::SudachiAnalyzer::open(path)?)),
        _ => {
            let _ = path;
            Err(CliError {
                code: "InvalidLookupOptions",
                message: "the Sudachi analyzer requires building jpdict with --features sudachi"
                    .to_owned(),
                request_id: None,
            })
        }
    }
}

fn search_timing(
    diagnostics: &mut dyn Write,
    query: &str,
    stats: &JapaneseLookupStats,
    start: Instant,
) -> Result<(), CliError> {
    writeln!(
        diagnostics,
        "search {query}: {:.3}ms; candidates: {}",
        start.elapsed().as_secs_f64() * 1000.0,
        stats.candidates_searched
    )?;
    Ok(())
}

fn japanese_articles(
    session: &HostSession,
    request_id: u64,
    hits: &[ContractJapaneseLookupHit],
) -> Result<Vec<ContractArticle>, CliError> {
    let references = hits.iter().map(|found| &found.hit.entry).chain(
        hits.iter()
            .flat_map(|found| found.form_of.iter())
            .flat_map(|path| path.steps.iter())
            .map(|step| &step.target.entry),
    );
    load_articles(session, request_id, references)
}

fn load_articles<'a>(
    session: &HostSession,
    request_id: u64,
    references: impl IntoIterator<Item = &'a ContractEntryRef>,
) -> Result<Vec<ContractArticle>, CliError> {
    let mut seen = HashSet::new();
    let references: Vec<_> = references
        .into_iter()
        .filter(|reference| seen.insert((*reference).clone()))
        .cloned()
        .collect();
    Ok(session
        .articles(&ArticlesRequest {
            request_id,
            entries: references,
        })?
        .articles)
}
