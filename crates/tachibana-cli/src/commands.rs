use super::{
    CliError,
    args::{Command, PositionOptions},
};
use serde::Serialize;
use std::{
    collections::{HashMap, HashSet},
    fs,
    io::Write,
    sync::Arc,
    time::Instant,
};
use tachibana::{
    AnalyzedToken, CancellationToken, Catalog, ContextAnalysis, ContextAnalyzer, ContextMode,
    Engine, FrequencyDictionary, FrequencySource, ImportOptions, Utf8Span,
    contract::*,
    diagnostics, eval,
    search::{
        FormOfOptions, JapaneseLookupOptions, JapaneseLookupStats, JapaneseRanking,
        NormalizationOptions, TransformationRanking,
    },
};

#[derive(Serialize)]
#[serde(tag = "command", content = "result", rename_all = "kebab-case")]
pub(crate) enum CommandOutput {
    Verify { snapshots: u64 },
    Import(DictionaryInfo),
    Lookup(Vec<ExactResult>),
    Search(Vec<JapaneseResult<JapaneseLookupResponse>>),
    SearchAt(JapaneseResult<JapaneseLookupAtResponse>),
    Resolve(Vec<ResolveResult>),
    Analyze(AnalysisResult),
    Reader(ReaderResult),
    At(PositionResult),
    List(Vec<DictionaryInfo>),
    Eval(Box<eval::EvalReport>),
    EvalCards(Box<eval::cards::Report>),
}

#[derive(Serialize)]
pub(crate) struct ExactResult {
    pub query: String,
    pub response: ExactLookupResponse,
    pub articles: Vec<Article>,
}

#[derive(Serialize)]
pub(crate) struct JapaneseResult<R> {
    pub text: String,
    pub response: R,
    pub articles: Vec<Article>,
}

#[derive(Serialize)]
pub(crate) struct PositionResult {
    pub text: String,
    pub response: LookupAtResponse,
    pub articles: Vec<Article>,
}

#[derive(Serialize)]
pub(crate) struct ReaderResult {
    pub text: String,
    pub response: LookupWordsResponse,
    pub budgets: ReaderBudgets,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub diagnostics: Option<ReaderDiagnostics>,
}

/// Separates the display word cap from retrieval and recovery hit budgets.
#[derive(Serialize)]
pub(crate) struct ReaderBudgets {
    pub word_cap: Option<u32>,
    pub word_cap_reached: bool,
    pub retrieval_limits_reached: Vec<String>,
}

/// Native observer output requested with `--explain`.
#[derive(Serialize)]
pub(crate) struct ReaderDiagnostics {
    pub direct_hits: usize,
    pub pre_filter_groups: Vec<ObservedGroupView>,
    pub events: Vec<TraceEventView>,
}

#[derive(Serialize)]
pub(crate) struct ObservedGroupView {
    pub term: String,
    pub reading: String,
    pub span: DualSpan,
    pub hits: usize,
}

#[derive(Serialize)]
pub(crate) struct TraceEventView {
    pub stage: String,
    pub reason: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub candidate: Option<usize>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub parents: Vec<usize>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub entries: Vec<EntryRef>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub old_rank: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub new_rank: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub old_span: Option<DualSpan>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub new_span: Option<DualSpan>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub term: Option<String>,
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
    pub articles: Vec<Article>,
}

pub(crate) fn execute(
    command: Command,
    diagnostics: &mut dyn Write,
) -> Result<CommandOutput, CliError> {
    Ok(match command {
        Command::Verify { store } => CommandOutput::Verify {
            snapshots: HostEngine::open(store, &HostEngineOptions::default())?
                .verify_integrity()?,
        },
        Command::Import {
            archive,
            store,
            replace,
        } => {
            let options = {
                let mut options = ImportOptions::default();
                options.replace = replace.map(|id| id.parse()).transpose()?;
                options
            };
            let start = Instant::now();
            let info = Catalog::open(store)?
                .import_file(archive, &options)
                .map_err(ContractError::from)?;
            writeln!(diagnostics, "import: {:.2}s", start.elapsed().as_secs_f64())?;
            CommandOutput::Import(DictionaryInfo::from(&info))
        }
        Command::List { store } => CommandOutput::List(
            HostEngine::open(&store, &HostEngineOptions::default())?
                .session()?
                .dictionaries(),
        ),
        Command::Lookup { store, words } => {
            let session = open_session(&store, diagnostics)?;
            let mut results = Vec::new();
            for (request_id, query) in (1..).zip(words) {
                let start = Instant::now();
                let response = session.lookup_exact(&ExactLookupRequest::new(
                    request_id,
                    query.clone(),
                    20,
                ))?;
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
                let response = session.lookup_japanese(
                    &JapaneseLookupRequest::new(request_id, text.clone())
                        .with_options(options.clone()),
                )?;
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
            let response = session.lookup_japanese_at(
                &JapaneseLookupAtRequest::new(1, text.clone(), position, unit)
                    .with_options(options),
            )?;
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
            let response = session.lookup_at(&LookupAtRequest::new(
                1,
                text.clone(),
                position,
                if utf16 {
                    CoordinateUnit::Utf16CodeUnits
                } else {
                    CoordinateUnit::Utf8Bytes
                },
            ))?;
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
                let response = session.lookup_exact(&ExactLookupRequest::new(
                    request_id,
                    query.clone(),
                    20,
                ))?;
                let mut resolutions = Vec::new();
                for hit in &response.hits {
                    let start = Instant::now();
                    let resolution = session
                        .resolve_form_of(&FormOfRequest::new(request_id, hit.entry.clone()))?;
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
            let native_engine = options.explain.then(|| engine.clone());
            let session = HostEngine::from(engine).session()?;
            require_dictionaries(&session)?;
            writeln!(
                diagnostics,
                "open + session: {:.3}ms",
                start.elapsed().as_secs_f64() * 1000.0
            )?;
            let ruby = options
                .ruby
                .iter()
                .map(|spec| parse_ruby(spec))
                .collect::<Result<Vec<_>, _>>()?;
            let mode: ContextMode = options.context_mode.into();
            let mut request = ResolveRequest::new(1, text.clone(), position, options.unit());
            request.context = Some(mode);
            request.max_words = options.max_words;
            request.ruby = ruby.clone();
            let start = Instant::now();
            let response = session.lookup_words(&request, &CancellationToken::default())?;
            writeln!(
                diagnostics,
                "reader words: {:.3}ms; words: {}; outcome: {}; context: {}",
                start.elapsed().as_secs_f64() * 1000.0,
                response.words.len(),
                response.decision.outcome,
                response.decision.context_status
            )?;
            let budgets = ReaderBudgets {
                word_cap: options.max_words,
                word_cap_reached: response
                    .decision
                    .limits_reached
                    .iter()
                    .any(|limit| limit == "MaxWords"),
                retrieval_limits_reached: response
                    .decision
                    .limits_reached
                    .iter()
                    .filter(|limit| limit.as_str() != "MaxWords")
                    .cloned()
                    .collect(),
            };
            let trace = if let Some(native_engine) = native_engine {
                let native_session = native_engine.session()?;
                let mut native_ruby = Vec::with_capacity(ruby.len());
                for item in &ruby {
                    let dual = convert_span(&text, item.base, options.unit())?;
                    let span =
                        Utf8Span::new(&text, dual.utf8.start as usize..dual.utf8.end as usize)?;
                    native_ruby.push(tachibana::Ruby::new(span, &item.reading));
                }
                let mut query = match options.unit() {
                    CoordinateUnit::Utf8Bytes => native_session.at_utf8(&text, position as usize),
                    CoordinateUnit::Utf16CodeUnits => {
                        native_session.at_utf16(&text, position as usize)
                    }
                }
                .context(mode)
                .ruby(&native_ruby);
                if let Some(max_words) = options.max_words {
                    query = query.max_words(max_words);
                }
                let explanation = query.explain()?;
                Some(reader_diagnostics(&text, &explanation)?)
            } else {
                None
            };
            CommandOutput::Reader(ReaderResult {
                text,
                response,
                budgets,
                diagnostics: trace,
            })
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
                ContextAnalysis::new(analyzer.analyze(&text)?)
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
        Command::EvalCards {
            compare_with,
            parity_output,
            store,
            dataset,
            output,
            frequency,
            frequency_mode,
            context,
            check_utf16,
            without_particle_filter,
            normalized_spelling,
            limit,
            word_hits,
        } => {
            let dataset = eval::load_dataset_jsonl(dataset)?;
            let (engine, attached) = open_engine(
                &store,
                frequency.as_deref(),
                frequency_mode.map(Into::into),
                context.as_deref(),
                diagnostics,
            )?;
            if frequency.is_some() && !attached {
                return Err(
                    "card evaluation requires an effective frequency mode for --frequency".into(),
                );
            }
            let mut options = eval::cards::Options::default();
            options.check_utf16 = check_utf16;
            options.limit = limit.unwrap_or(options.limit);
            options.word_hits = word_hits;
            options.without_particle_filter = without_particle_filter;
            options.normalized_spelling = normalized_spelling;
            options.analyzer_sha256 = context.as_deref().map(eval::file_sha256).transpose()?;
            let mut report = if let Some(path) = parity_output {
                if output.as_deref() == Some(&path) || compare_with.as_deref() == Some(&path) {
                    return Err("use a separate file for --parity-output".into());
                }
                eval::cards::evaluate_with_parity(&engine, &dataset, &options, path.as_ref())?
            } else {
                eval::cards::evaluate(&engine, &dataset, &options)?
            };
            if let Some(path) = compare_with {
                let previous = serde_json::from_slice(&fs::read(path)?)?;
                report.compare_with(&previous)?;
            }
            if let Some(path) = output {
                fs::write(&path, serde_json::to_vec_pretty(&report)?)?;
                writeln!(diagnostics, "saved report: {path}")?;
            }
            CommandOutput::EvalCards(Box::new(report))
        }
        Command::Eval {
            store,
            dataset,
            output,
            frequency,
            frequency_mode,
            baseline,
            filter_katakana_names,
            transformation_costs,
            hiragana_min,
            nested_context,
            reading_ranking,
            normalized_spelling,
            particle_pairs,
            final_particle_pairs,
            kana_expressions,
            particle_capture,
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
            let report = {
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
                        nested_context,
                        reading_ranking,
                        normalized_spelling,
                        particle_pairs,
                        final_particle_pairs,
                        kana_expressions,
                        particle_capture,
                        hiragana_min,
                    },
                )?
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
    let session = HostEngine::open(store, &HostEngineOptions::default())?.session()?;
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
            message: "The installation has no enabled dictionaries. Import a dictionary or enable an installed one.".into(),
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
    let session = HostEngine::from(engine).session()?;
    require_dictionaries(&session)?;
    let options = {
        let mut options = JapaneseLookupOptions::default();
        options.normalization = Some(NormalizationOptions::default());
        options.form_of = Some(FormOfOptions::default());
        options.ranking = if frequency_attached {
            JapaneseRanking::FrequencyGuarded
        } else {
            JapaneseRanking::Lexical
        };
        options.diversify_spans = config.diversify_spans;
        options.context.rerank = config.context.is_some();
        options.context.filter_katakana_names = config.filter_katakana_names;
        options.context.nested_units = config.nested_context;
        options.transformation_ranking = if config.weighted_costs {
            TransformationRanking::WeightedTieBreak
        } else {
            TransformationRanking::PathLength
        };
        options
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
    mode: Option<tachibana::FrequencyMode>,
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
    mode: Option<tachibana::FrequencyMode>,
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
fn parse_ruby(spec: &str) -> Result<Ruby, CliError> {
    let invalid = || {
        CliError::from(format!(
            "invalid --ruby {spec:?}: expected START..END=READING"
        ))
    };
    let (range, reading) = spec.split_once('=').ok_or_else(invalid)?;
    let (start, end) = range.split_once("..").ok_or_else(invalid)?;
    Ok(Ruby {
        base: Span::new(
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
        Span::new(
            u32::try_from(range.start).map_err(|_| "text is too long")?,
            u32::try_from(range.end).map_err(|_| "text is too long")?,
        ),
        CoordinateUnit::Utf8Bytes,
    )?)
}

fn reader_diagnostics(
    text: &str,
    explanation: &diagnostics::Explanation,
) -> Result<ReaderDiagnostics, CliError> {
    let mut ids: HashMap<diagnostics::CandidateId, usize> = HashMap::new();
    let mut resolve_id = |id: diagnostics::CandidateId| {
        let next = ids.len();
        *ids.entry(id).or_insert(next)
    };
    let mut pre_filter_groups = Vec::with_capacity(explanation.pre_filter_groups().len());
    for group in explanation.pre_filter_groups() {
        pre_filter_groups.push(ObservedGroupView {
            term: group.term().to_owned(),
            reading: group.reading().to_owned(),
            span: span_view(text, group.span())?,
            hits: group.hits().len(),
        });
    }
    let mut events = Vec::with_capacity(explanation.events().len());
    for event in explanation.events() {
        events.push(TraceEventView {
            stage: format!("{:?}", event.stage),
            reason: event.reason.as_str(),
            candidate: event.candidate.map(&mut resolve_id),
            parents: event.parents.iter().copied().map(&mut resolve_id).collect(),
            entries: event
                .entries
                .iter()
                .map(|entry| EntryRef {
                    snapshot_id: entry.snapshot().to_string(),
                    entry_id: entry.id().get(),
                })
                .collect(),
            old_rank: event.old_rank,
            new_rank: event.new_rank,
            old_span: event.old_span.map(|s| span_view(text, s)).transpose()?,
            new_span: event.new_span.map(|s| span_view(text, s)).transpose()?,
            term: event.term.clone(),
        });
    }
    Ok(ReaderDiagnostics {
        direct_hits: explanation.direct_hits().len(),
        pre_filter_groups,
        events,
    })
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
        feature = "sudachi" => Ok(Arc::new(tachibana_sudachi::SudachiAnalyzer::open(path)?)),
        _ => {
            let _ = path;
            Err(CliError {
                code: "InvalidLookupOptions",
                message: "the Sudachi analyzer requires building tachibana-cli with --features sudachi"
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
    hits: &[JapaneseLookupHit],
) -> Result<Vec<Article>, CliError> {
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
    references: impl IntoIterator<Item = &'a EntryRef>,
) -> Result<Vec<Article>, CliError> {
    let mut seen = HashSet::new();
    let references: Vec<_> = references
        .into_iter()
        .filter(|reference| seen.insert((*reference).clone()))
        .cloned()
        .collect();
    Ok(session
        .load_articles(&ArticlesRequest::new(request_id, references))?
        .articles)
}
