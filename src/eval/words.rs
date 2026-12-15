//! Evaluate what a reader displays. Use the same cases as lookup evaluation, but rank the visible
//! words and check the articles the host actually loads. Keep lookup-only diagnostics separate.

mod metrics;
mod native;
mod score;

use super::parity::write_row;
use serde_json::json;
use std::io::Write;

use super::{
    AnnotationStatus, DatasetSplit, EvalCase, EvalDataset, EvalDictionaryMetadata, EvalMetadata,
    LatencySummary, metadata, summarize_latencies, validate_cases,
};
use crate::{
    Engine, Error, JapaneseLookupOptions, Utf8Span,
    contract::{ContractError, ContractErrorCode},
    japanese_lookup::READER_LOOKUP_LIMIT,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub use metrics::{Changes, Comparison, Metrics};
pub use score::{ArticleKey, PositionOutcome, ShownWord};

/// Optional, explicit judgments. Legacy accepted entries often come from automatic lemma alignment.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Labels {
    /// Every scalar start in this UTF-8 range shares the primary tap's answers.
    #[serde(alias = "tap_span")]
    pub position_span: Option<[usize; 2]>,
    /// Accepted entries identify the intended sense at dictionary-row granularity.
    pub sense_annotated: bool,
    /// Orthographic preferences, independent of the accepted article IDs.
    pub preferred_spellings: Vec<String>,
}

impl Labels {
    pub(super) fn is_empty(&self) -> bool {
        self == &Self::default()
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Options {
    pub limit: u32,
    pub word_hits: Option<u32>,
    pub check_utf16: bool,
    pub without_particle_filter: bool,
    pub normalized_spelling: bool,
    pub analyzer_sha256: Option<String>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            limit: READER_LOOKUP_LIMIT,
            word_hits: None,
            check_utf16: false,
            without_particle_filter: false,
            normalized_spelling: false,
            analyzer_sha256: None,
        }
    }
}

#[derive(Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReportSchema {
    #[default]
    #[serde(rename = "reader-cards-v1")]
    V1,
    #[serde(rename = "reader-cards-v2")]
    V2,
    #[serde(rename = "reader-cards-v3")]
    V3,
    #[serde(rename = "reader-words-v1")]
    V4,
}

/// Legacy migration section retained for comparing against `reader-cards-v2` baselines.
#[derive(Debug, Serialize, Deserialize)]
pub struct NativeRun {
    #[serde(default)]
    pub measured_call: Option<String>,
    pub variants: BTreeMap<String, Variant>,
    pub comparisons: Vec<Comparison>,
    pub versus_host: Vec<Comparison>,
    pub previous: Vec<Comparison>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Report {
    /// Reports written before native evaluation have no schema field (`reader-cards-v1`).
    #[serde(default)]
    pub schema: ReportSchema,
    /// Host operation timed by this report.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub measured_call: Option<String>,
    /// Present only when reading legacy `reader-cards-v2` migration reports.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub native_v2: Option<NativeRun>,
    pub metadata: EvalMetadata,
    pub options: Options,
    pub excluded_ids: Vec<String>,
    pub variants: BTreeMap<String, Variant>,
    pub comparisons: Vec<Comparison>,
    pub previous: Vec<Comparison>,
    pub previous_commit: Option<String>,
    pub snapshots: Vec<crate::contract::DictionaryInfo>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Variant {
    pub reader_options: JapaneseLookupOptions,
    pub latency: LatencySummary,
    pub overall: Metrics,
    pub by_split: BTreeMap<DatasetSplit, Metrics>,
    pub by_phenomenon: BTreeMap<String, Metrics>,
    pub cases: Vec<Case>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Case {
    pub id: String,
    pub split: DatasetSplit,
    pub negative: bool,
    pub in_dictionary: bool,
    /// Primary tap first, followed by the other labeled positions in source order.
    #[serde(alias = "taps")]
    pub positions: Vec<PositionOutcome>,
}

fn invalid(case: &EvalCase, reason: &str) -> ContractError {
    ContractError::new(
        ContractErrorCode::InvalidArgument,
        format!("evaluation case {}: {reason}", case.id),
        None,
    )
}

struct Target<'a> {
    case: &'a EvalCase,
    snapshot: &'a str,
    positions: Vec<usize>,
}

impl<'a> Target<'a> {
    fn new(
        case: &'a EvalCase,
        dictionaries: &'a [crate::contract::DictionaryInfo],
    ) -> Result<Self, ContractError> {
        let pin = &case.dictionary_snapshot;
        let dictionary = dictionaries
            .iter()
            .find(|d| {
                d.title == pin.title
                    && d.revision == pin.revision
                    && d.source_sha256 == pin.source_sha256
            })
            .ok_or_else(|| invalid(case, "does not match an installed dictionary snapshot"))?;
        let labels = &case.reader_labels;
        if (labels.sense_annotated && !case.in_dictionary())
            || (case.is_negative() && !labels.is_empty())
            || labels
                .preferred_spellings
                .iter()
                .any(|s| s.trim().is_empty())
            || case
                .accepted_entries
                .iter()
                .any(|e| e.bank == 0 || e.row == 0 || e.term.is_empty())
        {
            return Err(invalid(case, "invalid article or word labels"));
        }
        let mut positions = vec![case.position];
        if let Some([start, end]) = labels.position_span {
            let range = Utf8Span::new(&case.source_text, start..end)?.range();
            if !range.contains(&case.position)
                || case
                    .accepted_spans
                    .iter()
                    .any(|&[a, b]| a > start || b < end)
            {
                return Err(invalid(
                    case,
                    "position_span must contain the primary tap and lie in every accepted span",
                ));
            }
            positions.extend(
                case.source_text[range]
                    .char_indices()
                    .map(|(i, _)| start + i)
                    .filter(|&p| p != case.position),
            );
        }
        if case
            .accepted_spans
            .iter()
            .chain(&case.forbidden_spans)
            .any(|&[a, b]| !(a..b).contains(&case.position))
        {
            return Err(invalid(case, "span misses the labeled tap"));
        }
        Ok(Self {
            case,
            snapshot: &dictionary.snapshot_id,
            positions,
        })
    }
}

impl Options {
    fn profiles(
        &self,
        context: bool,
        frequency: bool,
    ) -> Result<Vec<(&'static str, JapaneseLookupOptions)>, ContractError> {
        let apply_budgets = |mut options: JapaneseLookupOptions| {
            options.limit = self.limit;
            if let Some(word_hits) = self.word_hits {
                options.word_hits = word_hits;
            }
            options
        };
        let extended = apply_budgets(JapaneseLookupOptions::reader(false, frequency));
        let mut profiles = vec![("reader_extended", extended)];
        if context {
            let contextual = apply_budgets(JapaneseLookupOptions::reader(true, frequency));
            profiles.push(("reader_contextual", contextual.clone()));
            if self.without_particle_filter {
                let mut variant = contextual.clone();
                variant.context.drop_particle_homophones = false;
                profiles.push(("reader_contextual_without_particle_filter", variant));
            }
            if self.normalized_spelling {
                let mut variant = contextual;
                variant.context.normalized_spelling = true;
                profiles.push(("reader_contextual_normalized_spelling", variant));
            }
        } else if self.without_particle_filter || self.normalized_spelling {
            return Err(Error::InvalidLookupOptions("word experiments require an analyzer").into());
        }
        Ok(profiles)
    }
}

/// Run the v2 host lookup API (`HostSession::lookup_words`). Invalid labels and host failures abort
/// the run. Only verified labels enter denominators. Replay tracing and UTF-16 checks are untimed.
pub fn evaluate(
    engine: &Engine,
    dataset: &EvalDataset,
    options: &Options,
) -> Result<Report, ContractError> {
    evaluate_inner(engine, dataset, options, None)
}

/// Publish an opt-in, full-content snapshot only after every lookup succeeds. Never overwrite a baseline.
pub fn evaluate_with_parity(
    engine: &Engine,
    dataset: &EvalDataset,
    options: &Options,
    path: &std::path::Path,
) -> Result<Report, ContractError> {
    let mut file =
        tempfile::NamedTempFile::new_in(path.parent().unwrap_or_else(|| std::path::Path::new(".")))
            .map_err(Error::from)?;
    let report = evaluate_inner(engine, dataset, options, Some(file.as_file_mut()))?;
    file.persist_noclobber(path)
        .map_err(|e| Error::from(e.error))?;
    Ok(report)
}

fn evaluate_inner(
    engine: &Engine,
    dataset: &EvalDataset,
    options: &Options,
    mut parity: Option<&mut dyn Write>,
) -> Result<Report, ContractError> {
    validate_cases(&dataset.cases)?;
    let session = engine.session()?;
    let frequency = session.frequency_dictionary().map(|f| f.info().clone());
    let has_frequency = frequency.is_some();
    let context = session.context_analyzer().is_some();
    let dictionaries = session
        .dictionaries()
        .map(crate::contract::DictionaryInfo::from)
        .collect::<Vec<_>>();
    let mut meta = metadata(
        dataset,
        session
            .dictionaries()
            .map(EvalDictionaryMetadata::from)
            .collect(),
        frequency,
        context,
        options.limit,
    );
    meta.bootstrap_iterations = 0;
    meta.bootstrap_seed = 0;
    meta.recall_probe_limit = 0;
    drop(session);
    let mut targets = Vec::new();
    let mut excluded_ids = Vec::new();
    for case in &dataset.cases {
        if case.annotation_status == AnnotationStatus::Verified {
            targets.push(Target::new(case, &dictionaries)?);
        } else {
            excluded_ids.push(case.id.clone());
        }
    }
    if targets.is_empty() {
        return Err(Error::InvalidArchive("no verified word cases".into()).into());
    }
    let profiles = options.profiles(context, has_frequency)?;
    if let Some(out) = parity.as_deref_mut() {
        let taps = targets.iter().map(|t| t.positions.len()).sum::<usize>() * profiles.len();
        let resolved: BTreeMap<_, _> = profiles
            .iter()
            .map(|(name, opts)| (*name, opts.clone()))
            .collect();
        write_row(
            out,
            json!({
                "schema": "reader-parity-v2", "taps": taps, "dataset": dataset.sha256,
                "dictionaries": meta.dictionaries, "frequency": meta.frequency, "options": options,
                "profiles": resolved, "excluded_ids": excluded_ids
            }),
        )?;
    }
    let mut variants = BTreeMap::new();
    for (name, profile_options) in profiles {
        let variant = native::run(
            engine,
            &dictionaries,
            &targets,
            name,
            &profile_options,
            options.check_utf16,
            &mut parity,
        )?;
        variants.insert(name.to_owned(), variant);
    }
    let comparisons = metrics::compare(&variants)?;
    Ok(Report {
        schema: ReportSchema::V4,
        measured_call: Some("HostSession::lookup_words".into()),
        native_v2: None,
        comparisons,
        previous: vec![],
        previous_commit: None,
        snapshots: dictionaries,
        metadata: meta,
        options: options.clone(),
        excluded_ids,
        variants,
    })
}

impl Report {
    /// Compare like-for-like profiles only. Reimporting the same archive can change snapshot IDs.
    /// Accepts `reader-words-v1` and the earlier `reader-cards-v1`, `-v2` and `-v3` baselines.
    pub fn compare_with(&mut self, old: &Self) -> Result<(), Error> {
        if self.metadata.dataset_sha256 != old.metadata.dataset_sha256
            || self.excluded_ids != old.excluded_ids
        {
            return Err(Error::InvalidLookupOptions(
                "word dataset or verified cases differ",
            ));
        }
        if self.metadata.dictionaries != old.metadata.dictionaries
            || self.metadata.frequency != old.metadata.frequency
            || self.metadata.has_context_analyzer != old.metadata.has_context_analyzer
            || self.options.analyzer_sha256 != old.options.analyzer_sha256
            || (self.metadata.has_context_analyzer && self.options.analyzer_sha256.is_none())
        {
            return Err(Error::InvalidLookupOptions(
                "word comparisons require identical dictionaries, frequency and analyzer hashes",
            ));
        }
        // Coordinate replay affects verification only, not the reader policy.
        if self.options.limit != old.options.limit
            || self.options.word_hits != old.options.word_hits
            || self.options.without_particle_filter != old.options.without_particle_filter
            || self.options.normalized_spelling != old.options.normalized_spelling
        {
            return Err(Error::InvalidLookupOptions(
                "word evaluation options differ",
            ));
        }
        for report in [&*self, old] {
            validate_report_schema(report)?;
        }
        let old_variants = match old.schema {
            ReportSchema::V2 => &old.native_v2.as_ref().expect("validated V2").variants,
            ReportSchema::V1 | ReportSchema::V3 | ReportSchema::V4 => &old.variants,
        };
        let current_variants = match self.schema {
            ReportSchema::V2 => &self.native_v2.as_ref().expect("validated V2").variants,
            ReportSchema::V1 | ReportSchema::V3 | ReportSchema::V4 => &self.variants,
        };
        let previous = pair_profiles(old_variants, current_variants)?;
        self.previous = previous;
        self.previous_commit = old.metadata.sdk_commit.clone();
        Ok(())
    }
}

fn validate_report_schema(report: &Report) -> Result<(), Error> {
    match report.schema {
        ReportSchema::V1 => {
            if report.native_v2.is_some() {
                return Err(Error::InvalidLookupOptions(
                    "word report schema and native results disagree",
                ));
            }
        }
        ReportSchema::V2 => {
            let Some(native) = &report.native_v2 else {
                return Err(Error::InvalidLookupOptions(
                    "word report schema and native results disagree",
                ));
            };
            check_native(&report.variants, &native.variants)?;
        }
        ReportSchema::V3 | ReportSchema::V4 => {
            if report.native_v2.is_some() {
                return Err(Error::InvalidLookupOptions(
                    "word report schema and native results disagree",
                ));
            }
            check_resolved_ranks(&report.variants)?;
        }
    }
    Ok(())
}

fn check_resolved_ranks(variants: &BTreeMap<String, Variant>) -> Result<(), Error> {
    for run in variants.values() {
        if run
            .cases
            .iter()
            .flat_map(|case| &case.positions)
            .any(|t| t.resolved_rank != t.shown_rank)
        {
            return Err(Error::InvalidLookupOptions(
                "native resolution and word ranks differ",
            ));
        }
    }
    Ok(())
}

fn check_native(
    host: &BTreeMap<String, Variant>,
    native: &BTreeMap<String, Variant>,
) -> Result<(), Error> {
    if host.keys().ne(native.keys()) {
        return Err(Error::InvalidLookupOptions("native word variants differ"));
    }
    for (name, run) in native {
        if run.reader_options != host[name].reader_options {
            return Err(Error::InvalidLookupOptions(
                "native word profile settings differ",
            ));
        }
        metrics::check_cases(&host[name], run)?;
    }
    check_resolved_ranks(native)
}

fn pair_profiles(
    old: &BTreeMap<String, Variant>,
    current: &BTreeMap<String, Variant>,
) -> Result<Vec<Comparison>, Error> {
    if current.keys().ne(old.keys()) {
        return Err(Error::InvalidLookupOptions("word variants differ"));
    }
    let mut previous = Vec::new();
    for (name, new) in current {
        let baseline = &old[name];
        if new.reader_options != baseline.reader_options {
            return Err(Error::InvalidLookupOptions("word profile settings differ"));
        }
        previous.extend(metrics::paired(name, name, baseline, new)?);
    }
    Ok(previous)
}
