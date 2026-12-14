//! Evaluate what a reader displays. Use the same cases as lookup evaluation, but rank visible
//! cards and check the articles the host actually loads. Keep lookup-only diagnostics separate.

mod metrics;
mod score;

use super::parity::{canonicalize, write_row};
use serde_json::json;
use std::io::Write;

use super::{
    AnnotationStatus, DatasetSplit, EvalCase, EvalDataset, EvalDictionaryMetadata, EvalMetadata,
    LatencySummary, metadata, summarize_latencies, validate_cases,
};
use crate::{
    Engine, Error, JapaneseLookupOptions, Utf8Span,
    contract::{
        ContractError, ContractErrorCode, CoordinateUnit, HostEngine, HostSession,
        ReaderLookupOptions, ReaderLookupProfile, ReaderLookupRequest, convert_offset,
    },
};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, time::Instant};

pub use metrics::{Changes, Comparison, Metrics};
pub use score::{ArticleKey, Card, Tap};

/// Optional, explicit judgments. Legacy accepted entries often come from automatic lemma alignment.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Labels {
    /// Every scalar start in this UTF-8 range shares the primary tap's answers.
    pub tap_span: Option<[usize; 2]>,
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
            limit: ReaderLookupOptions::default().limit,
            word_hits: None,
            check_utf16: false,
            without_particle_filter: false,
            normalized_spelling: false,
            analyzer_sha256: None,
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Report {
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
    pub taps: Vec<Tap>,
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
        let labels = &case.card_labels;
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
            return Err(invalid(case, "invalid article or card labels"));
        }
        let mut positions = vec![case.position];
        if let Some([start, end]) = labels.tap_span {
            let range = Utf8Span::new(&case.source_text, start..end)?.range();
            if !range.contains(&case.position)
                || case
                    .accepted_spans
                    .iter()
                    .any(|&[a, b]| a > start || b < end)
            {
                return Err(invalid(
                    case,
                    "tap_span must contain the primary tap and lie in every accepted span",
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
    ) -> Result<Vec<(&'static str, ReaderLookupOptions)>, ContractError> {
        let mut config = ReaderLookupOptions {
            profile: ReaderLookupProfile::Extended,
            limit: self.limit,
            word_hits: self.word_hits,
            ..Default::default()
        };
        let mut profiles = vec![("reader_extended", config.clone())];
        if context {
            config.profile = ReaderLookupProfile::Contextual;
            profiles.push(("reader_contextual", config.clone()));
            if self.without_particle_filter {
                profiles.push((
                    "reader_contextual_without_particle_filter",
                    ReaderLookupOptions {
                        drop_particle_homophones: Some(false),
                        ..config.clone()
                    },
                ));
            }
            if self.normalized_spelling {
                profiles.push((
                    "reader_contextual_normalized_spelling",
                    ReaderLookupOptions {
                        normalized_spelling: Some(true),
                        ..config
                    },
                ));
            }
        } else if self.without_particle_filter || self.normalized_spelling {
            return Err(Error::InvalidLookupOptions("card experiments require an analyzer").into());
        }
        Ok(profiles)
    }
}

/// Run the host's normal card API. Invalid labels and host failures abort the run. Only verified
/// labels enter denominators. The diagnostic words and alternate coordinate requests are untimed.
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
        return Err(Error::InvalidArchive("no verified card cases".into()).into());
    }
    let host = HostEngine::from(engine.clone());
    let mut variants = BTreeMap::new();
    let profiles = options.profiles(context)?;
    if let Some(out) = parity.as_deref_mut() {
        let taps = targets.iter().map(|t| t.positions.len()).sum::<usize>() * profiles.len();
        let profile_session = host.session()?;
        let resolved: BTreeMap<_, _> = profiles
            .iter()
            .map(|(name, p)| (*name, profile_session.reader_options(p)))
            .collect();
        write_row(
            out,
            json!({
                "schema": "reader-parity-v1", "taps": taps, "dataset": dataset.sha256,
                "dictionaries": meta.dictionaries, "frequency": meta.frequency, "options": options,
                "profiles": resolved, "excluded_ids": excluded_ids
            }),
        )?;
    }
    for (name, profile) in profiles {
        let session = host.session()?;
        if session.dictionaries() != dictionaries {
            return Err(Error::InvalidStore(
                "dictionary snapshots changed during card evaluation".into(),
            )
            .into());
        }
        let variant = run(
            &session,
            &targets,
            &profile,
            options.check_utf16,
            name,
            &dictionaries,
            &mut parity,
        )?;
        variants.insert(name.to_owned(), variant);
    }
    let comparisons = metrics::compare(&variants)?;
    Ok(Report {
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

fn run(
    session: &HostSession,
    targets: &[Target],
    profile: &ReaderLookupOptions,
    check_utf16: bool,
    name: &str,
    dictionaries: &[crate::contract::DictionaryInfo],
    parity: &mut Option<&mut dyn Write>,
) -> Result<Variant, ContractError> {
    let mut times = Vec::new();
    let mut cases = Vec::new();
    let mut id = 0;
    for target in targets {
        let case = target.case;
        let mut taps = Vec::new();
        for &byte in &target.positions {
            id += 1;
            let offset =
                u32::try_from(byte).map_err(|_| invalid(case, "tap exceeds host range"))?;
            let position = convert_offset(&case.source_text, offset, CoordinateUnit::Utf8Bytes)?;
            let mut request =
                ReaderLookupRequest::new(id, &case.source_text, offset, CoordinateUnit::Utf8Bytes)
                    .with_options(profile.clone());
            let start = Instant::now();
            let response = session.lookup_reader_cards(&request)?;
            times.push(start.elapsed().as_secs_f64() * 1000.0);
            if response.resolved_position != position {
                return Err(invalid(case, "incorrect resolved position"));
            }
            if check_utf16 {
                request.unit = CoordinateUnit::Utf16CodeUnits;
                request.position = position.utf16;
                if session.lookup_reader_cards(&request)? != response {
                    return Err(invalid(
                        case,
                        &format!("UTF-16 and UTF-8 disagree at byte {byte}"),
                    ));
                }
            }
            if let Some(out) = parity.as_deref_mut() {
                // Capture the actual timed card response. The direct and grouped reads are
                // separate v1 observations, never a trace of the original execution.
                request.unit = CoordinateUnit::Utf8Bytes;
                request.position = offset;
                let raw = crate::contract::JapaneseLookupAtRequest::new(
                    id,
                    &case.source_text,
                    offset,
                    CoordinateUnit::Utf8Bytes,
                )
                .with_options(session.reader_options(profile));
                let direct = session.lookup_japanese_at(&raw)?;
                let grouped = session.lookup_reader(&request)?;
                write_row(
                    out,
                    json!({
                        "profile":name, "case":case.id, "byte":offset,
                        "direct":canonicalize(json!(direct), dictionaries)?,
                        "grouped":canonicalize(json!(grouped), dictionaries)?,
                        "reader":canonicalize(json!(response), dictionaries)?,
                    }),
                )?;
                let mut tap = score::measure(target, response)?;
                score::compare_words(target, &grouped.words, &mut tap);
                taps.push(tap);
            } else {
                taps.push(score::measure(target, response)?);
            }
        }
        cases.push(Case {
            id: case.id.clone(),
            split: case.split,
            negative: case.is_negative(),
            in_dictionary: case.in_dictionary(),
            taps,
        });
    }
    // A separate pass keeps word lookup from priming the timed path for this tap.
    if parity.is_none() {
        for (target, case) in targets.iter().zip(&mut cases) {
            for tap in &mut case.taps {
                id += 1;
                let request = ReaderLookupRequest::new(
                    id,
                    &target.case.source_text,
                    tap.position.utf8,
                    CoordinateUnit::Utf8Bytes,
                )
                .with_options(profile.clone());
                let words = session.lookup_reader(&request)?.words;
                score::compare_words(target, &words, tap);
            }
        }
    }
    let latency = summarize_latencies(times[0], &times[1..]);
    Ok(metrics::summarize(
        session.reader_options(profile),
        latency,
        targets,
        cases,
    ))
}

impl Report {
    /// Compare like-for-like profiles only. Reimporting the same archive can change snapshot IDs.
    pub fn compare_with(&mut self, old: &Self) -> Result<(), Error> {
        if self.metadata.dataset_sha256 != old.metadata.dataset_sha256
            || self.excluded_ids != old.excluded_ids
        {
            return Err(Error::InvalidLookupOptions(
                "card dataset or verified cases differ",
            ));
        }
        if self.metadata.dictionaries != old.metadata.dictionaries
            || self.metadata.frequency != old.metadata.frequency
            || self.metadata.has_context_analyzer != old.metadata.has_context_analyzer
            || self.options.analyzer_sha256 != old.options.analyzer_sha256
            || (self.metadata.has_context_analyzer && self.options.analyzer_sha256.is_none())
        {
            return Err(Error::InvalidLookupOptions(
                "card comparisons require identical dictionaries, frequency and analyzer hashes",
            ));
        }
        if self.variants.keys().ne(old.variants.keys()) {
            return Err(Error::InvalidLookupOptions("card variants differ"));
        }
        let mut previous = Vec::new();
        for (name, new) in &self.variants {
            let baseline = &old.variants[name];
            if new.reader_options != baseline.reader_options {
                return Err(Error::InvalidLookupOptions("card profile settings differ"));
            }
            previous.extend(metrics::paired(name, name, baseline, new)?);
        }
        self.previous = previous;
        self.previous_commit = old.metadata.sdk_commit.clone();
        Ok(())
    }
}
