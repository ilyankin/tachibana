//! Reproducible quality and latency evaluation harness (see `docs/EVALUATION.md`).

use crate::{
    CancellationToken, DictionaryInfo, Engine, Error, FormOfOptions, FormOfPath,
    FrequencyDictionary, FrequencyInfo, FrequencySource, JapaneseLookupLimit,
    JapaneseLookupOptions, JapaneseRanking, LookupAtLimit, LookupAtOptions, LookupHit,
    LookupSession, MorphologyGroups, Utf8Offset, Utf8Span, form_of,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashSet},
    fs,
    path::Path,
    sync::Arc,
    time::Instant,
};
use unicode_normalization::UnicodeNormalization;

/// Option presets for historical evaluation variants and the pre-promotion reader baseline.
///
/// Public profiles live on [`JapaneseLookupOptions`]. These presets reproduce historical reports for comparison.
pub mod presets {
    use crate::{
        FormOfOptions, JapaneseLookupOptions, JapaneseRanking, MorphologyGroups,
        NormalizationOptions, TransformationRanking,
    };

    /// Preset corresponding to `Variant C` in `docs/EVALUATION.md`
    /// (bounded deinflection + character-level normalization + inline `FormOf`).
    pub fn variant_c() -> JapaneseLookupOptions {
        JapaneseLookupOptions {
            normalization: Some(NormalizationOptions::default()),
            form_of: Some(FormOfOptions::default()),
            ranking: JapaneseRanking::SourceOrder,
            morphology: MorphologyGroups {
                extended: false,
                stem: false,
                connective: false,
                auxiliary: false,
                kansai: false,
            },
            ..JapaneseLookupOptions::default()
        }
    }

    /// Variant C transformations with lexical article ranking enabled.
    pub fn variant_c_lexical() -> JapaneseLookupOptions {
        JapaneseLookupOptions {
            ranking: JapaneseRanking::Lexical,
            ..variant_c()
        }
    }

    /// The profile on which context ranking was first evaluated: Top-20, normalization, FormOf, `FrequencyGuarded`,
    /// span diversification and context ranking, with the default morphology groups. Requires an attached frequency
    /// dictionary and context analyzer.
    pub fn contextual_core() -> JapaneseLookupOptions {
        let mut options = JapaneseLookupOptions {
            normalization: Some(NormalizationOptions::default()),
            form_of: Some(FormOfOptions::default()),
            ranking: JapaneseRanking::FrequencyGuarded,
            diversify_spans: true,
            ..JapaneseLookupOptions::default()
        };
        options.context.rerank = true;
        options
    }

    /// Pre-promotion reader policy: [`JapaneseLookupOptions::reader`] without the name filter, nested units,
    /// reading tier, particle pairs, and `WeightedTieBreak`. Evaluation reports compare current profiles against this baseline.
    pub fn reader_baseline(context: bool, frequency: bool) -> JapaneseLookupOptions {
        let mut options = JapaneseLookupOptions {
            transformation_ranking: TransformationRanking::PathLength,
            ..JapaneseLookupOptions::reader_shape(context, frequency)
        };
        options.context.filter_katakana_names = false;
        options.context.nested_units = false;
        options.context.reading_ranking = false;
        options.context.particle_pairs = false;
        options.context.kana_expressions = false;
        options
    }

    /// The profile of the saved context-retrieval-v3 pools, before the orthographic additions of ADR 0014: no script
    /// boundary, emphatic, NFKC, kanji-variant or variation-selector steps.
    pub fn context_retrieval_v3() -> NormalizationOptions {
        NormalizationOptions {
            kana_script_boundary: false,
            emphatic_sequences: false,
            nfkc: false,
            kanji_variants: false,
            variation_selectors: false,
            ..NormalizationOptions::default()
        }
    }
}

pub const DEFAULT_BOOTSTRAP_ITERATIONS: usize = 2000;
pub const DEFAULT_BOOTSTRAP_SEED: u64 = 0x5EED_2026_1021;
const RECALL_PROBE_LIMIT: u32 = 1000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OffsetUnit {
    Utf8Bytes,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DatasetSplit {
    Tuning,
    HeldOut,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnnotationStatus {
    Verified,
    Disputed,
    Pending,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DictionarySnapshotRef {
    pub title: String,
    pub revision: String,
    pub source_sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AcceptedEntry {
    pub bank: u64,
    pub row: usize,
    pub term: String,
    pub reading: String,
}

impl AcceptedEntry {
    pub fn from_lookup_hit(hit: &LookupHit) -> Self {
        Self {
            bank: hit.source.bank,
            row: hit.source.row,
            term: hit.term.clone(),
            reading: hit.reading.clone(),
        }
    }

    pub fn effective_reading(&self) -> &str {
        if self.reading.is_empty() {
            &self.term
        } else {
            &self.reading
        }
    }

    fn matches(&self, other: &Self) -> bool {
        self.bank == other.bank
            && self.row == other.row
            && self.term == other.term
            && self.reading == other.reading
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EvalCase {
    pub id: String,
    pub document_id: String,
    pub domain: String,
    pub split: DatasetSplit,
    pub source_text: String,
    pub position: usize,
    pub offset_unit: OffsetUnit,
    pub accepted_spans: Vec<[usize; 2]>,
    pub accepted_lemmas: Vec<String>,
    pub accepted_readings: Vec<String>,
    pub accepted_entries: Vec<AcceptedEntry>,
    #[serde(default)]
    pub forbidden_spans: Vec<[usize; 2]>,
    #[serde(default)]
    pub forbidden_lemmas: Vec<String>,
    pub dictionary_snapshot: DictionarySnapshotRef,
    pub phenomena: Vec<String>,
    pub annotation_status: AnnotationStatus,
    pub reviewer: String,
    pub source_ref: String,
    pub usage_terms: String,
}

impl EvalCase {
    pub fn is_negative(&self) -> bool {
        self.domain == "negative"
    }

    pub fn in_dictionary(&self) -> bool {
        !self.is_negative() && !self.accepted_entries.is_empty()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum EvalVariant {
    /// Direct source-text lookup around position (`lookup_at` + `FormOf`).
    #[serde(rename = "A")]
    VariantA,
    /// A + POS-constrained morphological deinflection (`normalization = None`).
    #[serde(rename = "B")]
    VariantB,
    /// B + bounded character-level normalization (`normalization = Some(default)`).
    #[serde(rename = "C")]
    VariantC,
    /// C + lexical article ranking within each source span (without a context model).
    #[serde(rename = "C_lexical")]
    VariantCLexical,
    #[serde(rename = "C_morphology")]
    VariantCMorphology,
    #[serde(rename = "C_frequency")]
    VariantCFrequency,
    #[serde(rename = "C_morphology_frequency")]
    VariantCMorphologyFrequency,
    #[serde(rename = "C_frequency_guarded")]
    VariantCFrequencyGuarded,
    #[serde(rename = "C_morphology_frequency_guarded")]
    VariantCMorphologyFrequencyGuarded,
    /// Current reader policy without a context analyzer, with the reader's hit limit.
    #[serde(rename = "reader_extended")]
    ReaderExtended,
    /// Pre-promotion extended reader profile without promoted policies.
    #[serde(rename = "reader_extended_baseline")]
    ReaderExtendedBaseline,
    /// Current reader policy with an attached context analyzer.
    #[serde(rename = "reader_contextual")]
    ReaderContextual,
    /// Pre-promotion contextual reader profile without promoted policies.
    #[serde(rename = "reader_contextual_baseline")]
    ReaderContextualBaseline,
    #[serde(rename = "reader_contextual_name_filtered")]
    ReaderContextualNameFiltered,
    #[serde(rename = "reader_extended_weighted_tie")]
    ReaderExtendedWeightedTie,
    #[serde(rename = "reader_contextual_weighted_tie")]
    ReaderContextualWeightedTie,
    #[serde(rename = "reader_extended_boundaries")]
    ReaderExtendedBoundaries,
    #[serde(rename = "reader_contextual_nested")]
    ReaderContextualNested,
    /// Baseline profile plus the uninflected reading tier alone.
    #[serde(rename = "reader_contextual_reading")]
    ReaderContextualReading,
    /// Baseline contextual profile plus `particle_pairs` alone.
    #[serde(rename = "reader_contextual_pairs")]
    ReaderContextualPairs,
    /// Baseline contextual profile plus `kana_expressions` alone.
    #[serde(rename = "reader_contextual_kana")]
    ReaderContextualKana,
    #[serde(rename = "reader_extended_rendaku")]
    ReaderExtendedRendaku,
    #[serde(rename = "reader_contextual_rendaku")]
    ReaderContextualRendaku,
    /// Baseline extended profile plus `hiragana_to_katakana_min_chars`.
    #[serde(rename = "reader_extended_hira_min")]
    ReaderExtendedHiraMin,
    #[serde(rename = "reader_contextual_hira_min")]
    ReaderContextualHiraMin,
}

impl EvalVariant {
    pub const ALL: [Self; 9] = [
        Self::VariantA,
        Self::VariantB,
        Self::VariantC,
        Self::VariantCLexical,
        Self::VariantCMorphology,
        Self::VariantCFrequency,
        Self::VariantCMorphologyFrequency,
        Self::VariantCFrequencyGuarded,
        Self::VariantCMorphologyFrequencyGuarded,
    ];

    pub fn code(self) -> &'static str {
        match self {
            Self::VariantA => "A",
            Self::VariantB => "B",
            Self::VariantC => "C",
            Self::VariantCLexical => "C_lexical",
            Self::VariantCMorphology => "C_morphology",
            Self::VariantCFrequency => "C_frequency",
            Self::VariantCMorphologyFrequency => "C_morphology_frequency",
            Self::VariantCFrequencyGuarded => "C_frequency_guarded",
            Self::VariantCMorphologyFrequencyGuarded => "C_morphology_frequency_guarded",
            Self::ReaderExtended => "reader_extended",
            Self::ReaderExtendedBaseline => "reader_extended_baseline",
            Self::ReaderContextual => "reader_contextual",
            Self::ReaderContextualBaseline => "reader_contextual_baseline",
            Self::ReaderContextualNameFiltered => "reader_contextual_name_filtered",
            Self::ReaderExtendedWeightedTie => "reader_extended_weighted_tie",
            Self::ReaderContextualWeightedTie => "reader_contextual_weighted_tie",
            Self::ReaderExtendedBoundaries => "reader_extended_boundaries",
            Self::ReaderContextualNested => "reader_contextual_nested",
            Self::ReaderContextualReading => "reader_contextual_reading",
            Self::ReaderContextualPairs => "reader_contextual_pairs",
            Self::ReaderContextualKana => "reader_contextual_kana",
            Self::ReaderExtendedRendaku => "reader_extended_rendaku",
            Self::ReaderContextualRendaku => "reader_contextual_rendaku",
            Self::ReaderExtendedHiraMin => "reader_extended_hira_min",
            Self::ReaderContextualHiraMin => "reader_contextual_hira_min",
        }
    }

    fn uses_frequency(self) -> bool {
        matches!(
            self,
            Self::VariantCFrequency
                | Self::VariantCMorphologyFrequency
                | Self::VariantCFrequencyGuarded
                | Self::VariantCMorphologyFrequencyGuarded
        )
    }
    fn uses_extended_morphology(self) -> bool {
        matches!(
            self,
            Self::VariantCMorphology
                | Self::VariantCMorphologyFrequency
                | Self::VariantCMorphologyFrequencyGuarded
        )
    }
}

/// Mutually exclusive error buckets for positive examples where `top_1` is false.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FailureBucket {
    /// Target article does not exist in the connected dictionary snapshot.
    MissingEntry,
    /// Target article exists, but rank-1 has a wrong span or target was only matched on a wrong span.
    WrongSpan,
    /// Target article exists and span was searched, but target entry was not generated among candidates.
    MissingCandidate,
    /// Target article on an accepted span is present in candidates, but rank-1 is another entry on an accepted span.
    RankingError,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FailureBucketCounts {
    pub missing_entry: usize,
    pub wrong_span: usize,
    pub missing_candidate: usize,
    pub ranking_error: usize,
}

impl FailureBucketCounts {
    fn record(&mut self, bucket: FailureBucket) {
        match bucket {
            FailureBucket::MissingEntry => self.missing_entry += 1,
            FailureBucket::WrongSpan => self.wrong_span += 1,
            FailureBucket::MissingCandidate => self.missing_candidate += 1,
            FailureBucket::RankingError => self.ranking_error += 1,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct CountAndRate {
    pub count: usize,
    pub total: usize,
    pub rate: f64,
}

impl CountAndRate {
    pub fn new(count: usize, total: usize) -> Self {
        let rate = if total == 0 {
            0.0
        } else {
            count as f64 / total as f64
        };
        Self { count, total, rate }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct LatencySummary {
    pub cold_first_query_ms: f64,
    pub warm_p50_ms: f64,
    pub warm_p95_ms: f64,
    pub warm_mean_ms: f64,
    pub warm_max_ms: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MetricsSlice {
    pub total_cases: usize,
    pub positive_cases: usize,
    pub in_dictionary_positive_cases: usize,
    pub negative_cases: usize,
    pub top_1_all: CountAndRate,
    pub top_1_in_dict: CountAndRate,
    pub top_3_all: CountAndRate,
    pub top_3_in_dict: CountAndRate,
    pub hit_at_5_all: CountAndRate,
    pub hit_at_5_in_dict: CountAndRate,
    pub candidate_recall_all: CountAndRate,
    pub candidate_recall_in_dict: CountAndRate,
    #[serde(default)]
    pub returned_candidate_recall_all: CountAndRate,
    #[serde(default)]
    pub returned_candidate_recall_in_dict: CountAndRate,
    pub span_exact_match_all: CountAndRate,
    pub span_exact_match_in_dict: CountAndRate,
    pub lemma_reading_top_1_all: CountAndRate,
    pub lemma_reading_hit_at_5_all: CountAndRate,
    pub false_positive_rate: CountAndRate,
    pub failure_buckets: FailureBucketCounts,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VariantReport {
    pub variant: EvalVariant,
    /// Exact reader options; historical A/B/C configurations retain their original definitions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reader_options: Option<JapaneseLookupOptions>,
    /// The same primary query options used by execute_query, including historical A/B/C variants.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query_options: Option<EvalQueryOptions>,
    #[serde(default)]
    pub session_open_ms: f64,
    pub latency: LatencySummary,
    pub overall: MetricsSlice,
    pub by_split: BTreeMap<String, MetricsSlice>,
    pub by_domain: BTreeMap<String, MetricsSlice>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "pipeline", rename_all = "snake_case")]
pub enum EvalQueryOptions {
    SourceText {
        lookup: LookupAtOptions,
        form_of: FormOfOptions,
    },
    Japanese {
        lookup: JapaneseLookupOptions,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PairedMetricDelta {
    pub baseline_rate: f64,
    pub candidate_rate: f64,
    pub delta_rate: f64,
    pub improved_cases: usize,
    pub regressed_cases: usize,
    pub total_cases: usize,
    pub bootstrap_ci_95: [f64; 2],
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PairedComparison {
    pub baseline: EvalVariant,
    pub candidate: EvalVariant,
    pub scope: String,
    pub document_clusters: usize,
    pub top_1_in_dict: PairedMetricDelta,
    pub hit_at_5_in_dict: PairedMetricDelta,
    pub candidate_recall_in_dict: PairedMetricDelta,
    pub false_positive_rate: PairedMetricDelta,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CaseVariantOutcome {
    pub latency_ms: f64,
    pub candidates_searched: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub candidates_generated: Option<usize>,
    #[serde(default)]
    pub katakana_name_candidates_filtered: usize,
    #[serde(default)]
    pub limits_reached: Vec<String>,
    /// Recall in the primary bounded response, before the separate diagnostic probe.
    #[serde(default)]
    pub returned_candidate_recall: bool,
    #[serde(default)]
    pub recall_probe_used: bool,
    pub top_hit_span: Option<[usize; 2]>,
    pub top_hit_term: Option<String>,
    pub top_hit_reading: Option<String>,
    pub top_1: bool,
    pub top_3: bool,
    pub hit_at_5: bool,
    pub candidate_recall: bool,
    pub span_exact_match: bool,
    pub lemma_reading_top_1: bool,
    pub lemma_reading_hit_at_5: bool,
    pub false_positive: bool,
    pub failure_bucket: Option<FailureBucket>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CaseEvaluation {
    pub id: String,
    pub document_id: String,
    pub domain: String,
    pub split: DatasetSplit,
    pub in_dictionary: bool,
    pub outcomes: BTreeMap<String, CaseVariantOutcome>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EvalDictionaryMetadata {
    pub title: String,
    pub revision: String,
    pub source_sha256: String,
    pub entry_count: u64,
    pub form_of_count: u64,
}

impl From<&DictionaryInfo> for EvalDictionaryMetadata {
    fn from(info: &DictionaryInfo) -> Self {
        Self {
            title: info.title.clone(),
            revision: info.revision.clone(),
            source_sha256: info.source_sha256.clone(),
            entry_count: info.entry_count,
            form_of_count: info.form_of_count,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EvalMetadata {
    pub sdk_version: String,
    #[serde(default)]
    pub sdk_commit: Option<String>,
    #[serde(default)]
    pub sdk_dirty: Option<bool>,
    #[serde(default)]
    pub rustc: String,
    #[serde(default)]
    pub target: String,
    #[serde(default)]
    pub opt_level: String,
    #[serde(default)]
    pub debug_info: String,
    pub build_profile: String,
    pub os: String,
    pub arch: String,
    pub dataset_sha256: String,
    pub total_cases: usize,
    pub total_documents: usize,
    pub bootstrap_iterations: usize,
    pub bootstrap_seed: u64,
    pub result_limit: usize,
    pub max_word_chars: usize,
    pub max_source_candidates: usize,
    pub max_candidates: usize,
    pub max_depth: usize,
    #[serde(default)]
    pub recall_probe_limit: usize,
    pub dictionaries: Vec<EvalDictionaryMetadata>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frequency: Option<FrequencyInfo>,
    #[serde(default)]
    pub has_context_analyzer: bool,
    #[serde(default)]
    pub build_features: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EvalReport {
    pub metadata: EvalMetadata,
    pub variants: BTreeMap<String, VariantReport>,
    pub paired_comparisons: Vec<PairedComparison>,
    pub cases: Vec<CaseEvaluation>,
}

#[derive(Debug, Clone)]
pub struct EvalDataset {
    pub cases: Vec<EvalCase>,
    pub sha256: String,
}

pub fn load_dataset_jsonl(path: impl AsRef<Path>) -> Result<EvalDataset, Error> {
    let path = path.as_ref();
    let bytes = fs::read(path)?;
    let content = std::str::from_utf8(&bytes).map_err(|_| {
        Error::InvalidArchive(format!(
            "evaluation dataset {} is not valid UTF-8",
            path.display()
        ))
    })?;
    parse_dataset_jsonl(content, &path.display().to_string())
}

pub fn parse_dataset_jsonl(content: &str, label: &str) -> Result<EvalDataset, Error> {
    let mut hasher = Sha256::new();
    hasher.update(content.as_bytes());
    let sha256 = hex_digest(&hasher.finalize());

    let mut cases = Vec::new();
    for (line_idx, raw_line) in content.lines().enumerate() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let case: EvalCase = serde_json::from_str(trimmed).map_err(|source| Error::Json {
            file: format!("{label}:{}", line_idx + 1),
            source,
        })?;
        cases.push(case);
    }
    validate_cases(&cases)?;
    Ok(EvalDataset { cases, sha256 })
}

fn validate_cases(cases: &[EvalCase]) -> Result<(), Error> {
    if cases.is_empty() {
        return Err(Error::InvalidArchive(
            "evaluation dataset contains no cases".into(),
        ));
    }
    let mut seen_ids = HashSet::new();
    let mut doc_splits = BTreeMap::new();
    let mut text_splits = BTreeMap::new();
    let mut unimorph_lemma_splits = BTreeMap::new();
    for case in cases {
        for (name, value) in [("id", &case.id), ("document_id", &case.document_id)] {
            if value.is_empty() || value.trim() != value {
                return Err(Error::InvalidArchive(format!(
                    "evaluation case {}: {name} must be nonempty without surrounding whitespace",
                    case.id
                )));
            }
        }
        if !matches!(
            case.domain.as_str(),
            "prose" | "unimorph" | "subtitles" | "colloquial" | "negative" | "wsd_pilot"
        ) {
            return Err(Error::InvalidArchive(format!(
                "evaluation case {} has unknown domain: {}",
                case.id, case.domain
            )));
        }
        if !case.is_negative() && case.accepted_spans.is_empty() {
            return Err(Error::InvalidArchive(format!(
                "positive evaluation case {} needs accepted_spans",
                case.id
            )));
        }
        if !seen_ids.insert(&case.id) {
            return Err(Error::InvalidArchive(format!(
                "duplicate evaluation case id: {}",
                case.id
            )));
        }
        if let Some(&prev_split) = doc_splits.get(&case.document_id) {
            if prev_split != case.split {
                return Err(Error::InvalidArchive(format!(
                    "document_id {} appears in both {:?} and {:?} splits",
                    case.document_id, prev_split, case.split
                )));
            }
        } else {
            doc_splits.insert(&case.document_id, case.split);
        }
        // Reused sentences must stay in one split even when their document IDs differ. NFC and whitespace
        // canonicalization close accidental variants without changing the source text or its annotated offsets.
        let text_key: String = case
            .source_text
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .nfc()
            .collect();
        if let Some(previous) = text_splits.insert(text_key, case.split)
            && previous != case.split
        {
            return Err(Error::InvalidArchive(format!(
                "source text of evaluation case {} appears in both splits",
                case.id
            )));
        }
        // J-UniMorph cases are generated forms of one lemma, so a lemma on both sides would let the rules be tuned on
        // the very words the held-out split measures (docs/EVALUATION.md, "Разделение выборок").
        if case.domain == "unimorph" {
            for lemma in &case.accepted_lemmas {
                let key: String = lemma.nfc().collect();
                if let Some(previous) = unimorph_lemma_splits.insert(key, case.split)
                    && previous != case.split
                {
                    return Err(Error::InvalidArchive(format!(
                        "unimorph lemma {lemma} of evaluation case {} appears in both splits",
                        case.id
                    )));
                }
            }
        }
        let pos = Utf8Offset::new(&case.source_text, case.position)?;
        if pos.get() >= case.source_text.len() {
            return Err(Error::InvalidPosition {
                offset: case.position,
            });
        }
        for &[start, end] in &case.accepted_spans {
            Utf8Span::new(&case.source_text, start..end)?;
            if start >= end {
                return Err(Error::InvalidSpan { start, end });
            }
        }
        for &[start, end] in &case.forbidden_spans {
            Utf8Span::new(&case.source_text, start..end)?;
            if start >= end {
                return Err(Error::InvalidSpan { start, end });
            }
        }
    }
    Ok(())
}

pub fn evaluate_store(
    store_path: impl AsRef<Path>,
    dataset: &EvalDataset,
) -> Result<EvalReport, Error> {
    evaluate_store_with_frequency(store_path, dataset, None)
}

pub fn evaluate_store_with_frequency(
    store_path: impl AsRef<Path>,
    dataset: &EvalDataset,
    frequency: Option<Arc<FrequencyDictionary>>,
) -> Result<EvalReport, Error> {
    let mut engine = Engine::open(store_path)?;
    let frequency_info = frequency.as_ref().map(|f| f.info().clone());
    if let Some(frequency) = frequency {
        engine = engine.with_frequency(FrequencySource::Archive(frequency));
    }
    let variants: Vec<_> = EvalVariant::ALL
        .into_iter()
        .filter(|variant| !variant.uses_frequency() || frequency_info.is_some())
        .collect();
    evaluate_engine(&engine, dataset, &variants)
}

/// Compare the current reader profiles on the same pinned dictionaries and frequency prior.
/// An attached analyzer adds `reader_contextual`; historical A/B/C variants are unchanged.
pub fn evaluate_reader_profiles(
    engine: &Engine,
    dataset: &EvalDataset,
) -> Result<EvalReport, Error> {
    evaluate_reader_experiments(engine, dataset, &ReaderExperiments::default())
}

/// Adds an explicitly requested name-filter ablation to the unmodified reader profiles.
pub fn evaluate_reader_profiles_with_name_filter(
    engine: &Engine,
    dataset: &EvalDataset,
) -> Result<EvalReport, Error> {
    evaluate_reader_experiments(
        engine,
        dataset,
        &ReaderExperiments {
            name_filter: true,
            ..Default::default()
        },
    )
}

/// Independent ablations; requested policies are never silently stacked.
#[derive(Debug, Clone, Copy, Default)]
pub struct ReaderExperiments {
    /// Include the pre-promotion baseline profiles explicitly. Any experimental flag adds them automatically.
    pub baseline: bool,
    pub name_filter: bool,
    pub transformation_costs: bool,
    pub boundary_ranking: bool,
    pub nested_context: bool,
    pub reading_ranking: bool,
    /// Add `reader_contextual_pairs`: the baseline contextual profile plus `particle_pairs`.
    pub particle_pairs: bool,
    /// Add `reader_contextual_kana`: the baseline contextual profile plus `kana_expressions`.
    pub kana_expressions: bool,
    pub rendaku: bool,
    /// Add `reader_extended_hira_min` and, with an analyzer, `reader_contextual_hira_min`: the baseline plus
    /// `hiragana_to_katakana_min_chars` = [`HIRAGANA_TO_KATAKANA_MIN_CHARS`].
    pub hiragana_min: bool,
}

/// Minimum hiragana fragment length tested by the `hira_min` evaluation variants.
pub const HIRAGANA_TO_KATAKANA_MIN_CHARS: u32 = 4;

pub fn evaluate_reader_experiments(
    engine: &Engine,
    dataset: &EvalDataset,
    experiments: &ReaderExperiments,
) -> Result<EvalReport, Error> {
    let session = engine.session()?;
    if (experiments.name_filter
        || experiments.nested_context
        || experiments.reading_ranking
        || experiments.particle_pairs
        || experiments.kana_expressions)
        && session.context_analyzer().is_none()
    {
        return Err(Error::InvalidLookupOptions(
            "name-filter evaluation requires an attached analyzer",
        ));
    }
    let contextual = session.context_analyzer().is_some();
    let mut variants = vec![EvalVariant::ReaderExtended];
    if contextual {
        variants.push(EvalVariant::ReaderContextual);
    }
    let experimental = experiments.name_filter
        || experiments.transformation_costs
        || experiments.boundary_ranking
        || experiments.nested_context
        || experiments.reading_ranking
        || experiments.particle_pairs
        || experiments.kana_expressions
        || experiments.rendaku
        || experiments.hiragana_min;
    if experiments.baseline || experimental {
        // Ablations compare against the pre-promotion baseline rather than the profile that already enables them.
        variants.push(EvalVariant::ReaderExtendedBaseline);
        if contextual {
            variants.push(EvalVariant::ReaderContextualBaseline);
        }
    }
    if experiments.name_filter {
        variants.push(EvalVariant::ReaderContextualNameFiltered);
    }
    if experiments.transformation_costs {
        variants.push(EvalVariant::ReaderExtendedWeightedTie);
        if session.context_analyzer().is_some() {
            variants.push(EvalVariant::ReaderContextualWeightedTie);
        }
    }
    if experiments.boundary_ranking {
        variants.push(EvalVariant::ReaderExtendedBoundaries);
    }
    if experiments.nested_context {
        variants.push(EvalVariant::ReaderContextualNested);
    }
    if experiments.reading_ranking {
        variants.push(EvalVariant::ReaderContextualReading);
    }
    if experiments.particle_pairs {
        variants.push(EvalVariant::ReaderContextualPairs);
    }
    if experiments.kana_expressions {
        variants.push(EvalVariant::ReaderContextualKana);
    }
    if experiments.rendaku {
        variants.push(EvalVariant::ReaderExtendedRendaku);
        if session.context_analyzer().is_some() {
            variants.push(EvalVariant::ReaderContextualRendaku);
        }
    }
    if experiments.hiragana_min {
        variants.push(EvalVariant::ReaderExtendedHiraMin);
        if contextual {
            variants.push(EvalVariant::ReaderContextualHiraMin);
        }
    }
    drop(session);
    evaluate_engine(engine, dataset, &variants)
}

fn evaluate_engine(
    engine: &Engine,
    dataset: &EvalDataset,
    variants: &[EvalVariant],
) -> Result<EvalReport, Error> {
    validate_cases(&dataset.cases)?;
    let session = engine.session()?;
    let frequency_info = session.frequency_dictionary().map(|f| f.info().clone());
    let has_context_analyzer = session.context_analyzer().is_some();
    let dictionaries = session
        .dictionaries()
        .map(EvalDictionaryMetadata::from)
        .collect::<Vec<_>>();
    for case in &dataset.cases {
        if !dictionaries.iter().any(|dictionary| {
            dictionary.title == case.dictionary_snapshot.title
                && dictionary.revision == case.dictionary_snapshot.revision
                && dictionary.source_sha256 == case.dictionary_snapshot.source_sha256
        }) {
            return Err(Error::InvalidArchive(format!(
                "evaluation case {} does not match an installed dictionary snapshot",
                case.id
            )));
        }
    }
    drop(session);

    let defaults = JapaneseLookupOptions::default();
    let total_documents = dataset
        .cases
        .iter()
        .map(|case| case.document_id.as_str())
        .collect::<HashSet<_>>()
        .len();

    let mut variant_outcomes: BTreeMap<EvalVariant, Vec<CaseVariantOutcome>> = BTreeMap::new();
    let mut variant_reports: BTreeMap<String, VariantReport> = BTreeMap::new();

    for variant in variants.iter().copied() {
        let start = Instant::now();
        let session = engine.session()?;
        let session_open_ms = start.elapsed().as_secs_f64() * 1000.0;
        if session
            .dictionaries()
            .map(EvalDictionaryMetadata::from)
            .collect::<Vec<_>>()
            != dictionaries
        {
            return Err(Error::InvalidStore(
                "dictionary snapshots changed during evaluation".into(),
            ));
        }
        let (outcomes, latency) = run_variant(&session, &dataset.cases, variant)?;
        let mut report = build_variant_report(variant, latency, &dataset.cases, &outcomes);
        report.reader_options = reader_options(variant, frequency_info.is_some());
        let limit = report
            .reader_options
            .as_ref()
            .map_or(defaults.limit, |options| options.limit);
        report.query_options = Some(query_options(variant, frequency_info.is_some(), limit));
        report.session_open_ms = session_open_ms;
        variant_reports.insert(variant.code().to_owned(), report);
        variant_outcomes.insert(variant, outcomes);
    }

    let mut paired_comparisons = Vec::new();
    for (baseline, candidate) in [
        (EvalVariant::VariantA, EvalVariant::VariantB),
        (EvalVariant::VariantB, EvalVariant::VariantC),
        (EvalVariant::VariantA, EvalVariant::VariantC),
        (EvalVariant::VariantC, EvalVariant::VariantCLexical),
        (
            EvalVariant::VariantCLexical,
            EvalVariant::VariantCMorphology,
        ),
        (EvalVariant::VariantCLexical, EvalVariant::VariantCFrequency),
        (
            EvalVariant::VariantCMorphology,
            EvalVariant::VariantCMorphologyFrequency,
        ),
        (
            EvalVariant::VariantCFrequency,
            EvalVariant::VariantCMorphologyFrequency,
        ),
        (
            EvalVariant::VariantCLexical,
            EvalVariant::VariantCFrequencyGuarded,
        ),
        (
            EvalVariant::VariantCFrequency,
            EvalVariant::VariantCFrequencyGuarded,
        ),
        (
            EvalVariant::VariantCMorphology,
            EvalVariant::VariantCMorphologyFrequencyGuarded,
        ),
        (
            EvalVariant::VariantCMorphologyFrequency,
            EvalVariant::VariantCMorphologyFrequencyGuarded,
        ),
        (EvalVariant::ReaderExtended, EvalVariant::ReaderContextual),
        (
            EvalVariant::ReaderExtendedBaseline,
            EvalVariant::ReaderExtended,
        ),
        (
            EvalVariant::ReaderContextualBaseline,
            EvalVariant::ReaderContextual,
        ),
        (
            EvalVariant::ReaderExtendedBaseline,
            EvalVariant::ReaderExtendedBoundaries,
        ),
        (
            EvalVariant::ReaderContextualBaseline,
            EvalVariant::ReaderContextualNested,
        ),
        (
            EvalVariant::ReaderContextualBaseline,
            EvalVariant::ReaderContextualReading,
        ),
        (
            EvalVariant::ReaderContextualBaseline,
            EvalVariant::ReaderContextualPairs,
        ),
        (
            EvalVariant::ReaderContextualBaseline,
            EvalVariant::ReaderContextualKana,
        ),
        (
            EvalVariant::ReaderExtendedBaseline,
            EvalVariant::ReaderExtendedWeightedTie,
        ),
        (
            EvalVariant::ReaderContextualBaseline,
            EvalVariant::ReaderContextualWeightedTie,
        ),
        (
            EvalVariant::ReaderContextualBaseline,
            EvalVariant::ReaderContextualNameFiltered,
        ),
        (
            EvalVariant::ReaderExtendedBaseline,
            EvalVariant::ReaderExtendedRendaku,
        ),
        (
            EvalVariant::ReaderContextualBaseline,
            EvalVariant::ReaderContextualRendaku,
        ),
    ] {
        if !variant_outcomes.contains_key(&baseline) || !variant_outcomes.contains_key(&candidate) {
            continue;
        }
        paired_comparisons.push(build_paired_comparison(
            baseline,
            candidate,
            "all",
            &dataset.cases,
            &variant_outcomes[&baseline],
            &variant_outcomes[&candidate],
            |_| true,
        ));
        paired_comparisons.push(build_paired_comparison(
            baseline,
            candidate,
            "held_out",
            &dataset.cases,
            &variant_outcomes[&baseline],
            &variant_outcomes[&candidate],
            |case| case.split == DatasetSplit::HeldOut,
        ));
    }

    let cases = dataset
        .cases
        .iter()
        .enumerate()
        .map(|(idx, case)| {
            let mut outcomes = BTreeMap::new();
            for variant in variants.iter().copied() {
                outcomes.insert(
                    variant.code().to_owned(),
                    variant_outcomes[&variant][idx].clone(),
                );
            }
            CaseEvaluation {
                id: case.id.clone(),
                document_id: case.document_id.clone(),
                domain: case.domain.clone(),
                split: case.split,
                in_dictionary: case.in_dictionary(),
                outcomes,
            }
        })
        .collect();

    Ok(EvalReport {
        metadata: EvalMetadata {
            sdk_version: env!("CARGO_PKG_VERSION").to_owned(),
            sdk_commit: option_env!("JPDICT_BUILD_COMMIT").map(str::to_owned),
            sdk_dirty: option_env!("JPDICT_BUILD_DIRTY").and_then(|value| value.parse().ok()),
            rustc: option_env!("JPDICT_BUILD_RUSTC")
                .unwrap_or("unknown")
                .to_owned(),
            target: env!("JPDICT_BUILD_TARGET").to_owned(),
            opt_level: env!("JPDICT_BUILD_OPT_LEVEL").to_owned(),
            debug_info: env!("JPDICT_BUILD_DEBUG").to_owned(),
            build_profile: env!("JPDICT_BUILD_PROFILE").to_owned(),
            os: std::env::consts::OS.to_owned(),
            arch: std::env::consts::ARCH.to_owned(),
            dataset_sha256: dataset.sha256.clone(),
            total_cases: dataset.cases.len(),
            total_documents,
            bootstrap_iterations: DEFAULT_BOOTSTRAP_ITERATIONS,
            bootstrap_seed: DEFAULT_BOOTSTRAP_SEED,
            result_limit: reader_options(variants[0], frequency_info.is_some())
                .map_or(defaults.limit as usize, |options| options.limit as usize),
            max_word_chars: defaults.max_word_chars as usize,
            max_source_candidates: defaults.max_source_candidates as usize,
            max_candidates: defaults.max_candidates as usize,
            max_depth: defaults.max_depth as usize,
            recall_probe_limit: RECALL_PROBE_LIMIT as usize,
            dictionaries,
            frequency: frequency_info,
            has_context_analyzer,
            build_features: [
                (cfg!(feature = "cli"), "cli"),
                (cfg!(feature = "import"), "import"),
                (cfg!(feature = "zstd-c"), "zstd-c"),
                (cfg!(feature = "sudachi"), "sudachi"),
                (cfg!(feature = "typescript"), "typescript"),
            ]
            .into_iter()
            .filter(|(enabled, _)| *enabled)
            .map(|(_, name)| name.to_owned())
            .collect(),
        },
        variants: variant_reports,
        paired_comparisons,
        cases,
    })
}

#[derive(Debug, Clone)]
struct EvaluatedHit {
    span: [usize; 2],
    direct: AcceptedEntry,
    targets: Vec<AcceptedEntry>,
}

impl EvaluatedHit {
    fn from_parts(span: Utf8Span, hit: &LookupHit, paths: &[FormOfPath]) -> Self {
        let mut targets = Vec::new();
        for path in paths {
            for step in &path.steps {
                targets.push(AcceptedEntry::from_lookup_hit(&step.target));
            }
        }
        Self {
            span: [span.start().get(), span.end().get()],
            direct: AcceptedEntry::from_lookup_hit(hit),
            targets,
        }
    }

    fn all_entries(&self) -> impl Iterator<Item = &AcceptedEntry> {
        std::iter::once(&self.direct).chain(self.targets.iter())
    }

    fn matches_accepted_entry(&self, case: &EvalCase) -> bool {
        self.all_entries().any(|candidate| {
            case.accepted_entries
                .iter()
                .any(|accepted| accepted.matches(candidate))
        })
    }

    fn matches_lemma_and_reading(&self, case: &EvalCase) -> bool {
        if case.accepted_lemmas.is_empty() {
            return false;
        }
        self.all_entries().any(|candidate| {
            let lemma_ok = case.accepted_lemmas.iter().any(|l| l == &candidate.term);
            let reading_ok = case.accepted_readings.is_empty()
                || case
                    .accepted_readings
                    .iter()
                    .any(|r| r == candidate.effective_reading() || r == &candidate.reading);
            lemma_ok && reading_ok
        })
    }

    fn matches_case(&self, case: &EvalCase) -> bool {
        case.accepted_spans.contains(&self.span) && self.matches_accepted_entry(case)
    }

    fn matches_case_lemma_reading(&self, case: &EvalCase) -> bool {
        case.accepted_spans.contains(&self.span) && self.matches_lemma_and_reading(case)
    }
}

struct RawQueryResult {
    hits: Vec<EvaluatedHit>,
    candidates_searched: usize,
    candidates_generated: Option<usize>,
    katakana_name_candidates_filtered: usize,
    limits_reached: Vec<String>,
    results_truncated: bool,
}

fn reader_options(variant: EvalVariant, frequency: bool) -> Option<JapaneseLookupOptions> {
    use EvalVariant::*;
    let contextual = matches!(
        variant,
        ReaderContextual
            | ReaderContextualPairs
            | ReaderContextualKana
            | ReaderContextualBaseline
            | ReaderContextualNameFiltered
            | ReaderContextualWeightedTie
            | ReaderContextualNested
            | ReaderContextualReading
            | ReaderContextualRendaku
            | ReaderContextualHiraMin
    );
    // The two reader variants use the current reader profile. Every ablation starts from the pre-promotion baseline
    // and enables only the single policy it measures.
    let mut options = match variant {
        ReaderExtended | ReaderContextual => {
            return Some(JapaneseLookupOptions::reader(contextual, frequency));
        }
        ReaderExtendedBaseline
        | ReaderContextualBaseline
        | ReaderContextualNameFiltered
        | ReaderExtendedWeightedTie
        | ReaderContextualWeightedTie
        | ReaderExtendedBoundaries
        | ReaderContextualNested
        | ReaderContextualReading
        | ReaderContextualPairs
        | ReaderContextualKana
        | ReaderExtendedRendaku
        | ReaderContextualRendaku
        | ReaderExtendedHiraMin
        | ReaderContextualHiraMin => presets::reader_baseline(contextual, frequency),
        _ => return None,
    };
    options.context.filter_katakana_names = variant == ReaderContextualNameFiltered;
    options.experimental.boundary_ranking = variant == ReaderExtendedBoundaries;
    options.context.nested_units = variant == ReaderContextualNested;
    options.context.reading_ranking = variant == ReaderContextualReading;
    options.context.particle_pairs = variant == ReaderContextualPairs;
    options.context.kana_expressions = variant == ReaderContextualKana;
    options.experimental.rendaku =
        matches!(variant, ReaderExtendedRendaku | ReaderContextualRendaku);
    if matches!(variant, ReaderExtendedHiraMin | ReaderContextualHiraMin)
        && let Some(normalization) = options.normalization.as_mut()
    {
        normalization.hiragana_to_katakana_min_chars = HIRAGANA_TO_KATAKANA_MIN_CHARS;
    }
    if matches!(
        variant,
        ReaderExtendedWeightedTie | ReaderContextualWeightedTie
    ) {
        options.transformation_ranking = crate::TransformationRanking::WeightedTieBreak;
    }
    Some(options)
}

fn query_options(variant: EvalVariant, frequency: bool, limit: u32) -> EvalQueryOptions {
    if variant == EvalVariant::VariantA {
        return EvalQueryOptions::SourceText {
            lookup: LookupAtOptions {
                limit,
                ..Default::default()
            },
            form_of: FormOfOptions::default(),
        };
    }
    let mut lookup = reader_options(variant, frequency).unwrap_or_else(|| JapaneseLookupOptions {
        normalization: (variant != EvalVariant::VariantB).then(presets::context_retrieval_v3),
        ranking: if matches!(
            variant,
            EvalVariant::VariantCFrequencyGuarded | EvalVariant::VariantCMorphologyFrequencyGuarded
        ) {
            JapaneseRanking::FrequencyGuarded
        } else if variant.uses_frequency() {
            JapaneseRanking::Frequency
        } else if matches!(
            variant,
            EvalVariant::VariantCLexical | EvalVariant::VariantCMorphology
        ) {
            JapaneseRanking::Lexical
        } else {
            JapaneseRanking::SourceOrder
        },
        form_of: Some(FormOfOptions::default()),
        morphology: MorphologyGroups {
            extended: variant.uses_extended_morphology(),
            stem: false,
            connective: false,
            auxiliary: false,
            kansai: false,
        },
        ..Default::default()
    });
    lookup.limit = limit;
    EvalQueryOptions::Japanese { lookup }
}

fn execute_query(
    session: &LookupSession,
    text: &str,
    position: Utf8Offset,
    variant: EvalVariant,
    limit: u32,
) -> Result<RawQueryResult, Error> {
    match query_options(variant, session.frequency_dictionary().is_some(), limit) {
        EvalQueryOptions::SourceText { lookup, form_of } => {
            let cancellation = CancellationToken::default();
            let result = session.lookup_at(text, position, &lookup, &cancellation)?;
            let mut budget = form_of::FormOfBudget::default();
            let mut hits = Vec::with_capacity(result.hits.len());
            for item in &result.hits {
                let paths = form_of::resolve_with_budget(
                    session,
                    &item.hit.entry,
                    &form_of,
                    &cancellation,
                    &mut budget,
                )?;
                hits.push(EvaluatedHit::from_parts(item.span, &item.hit, &paths));
            }
            Ok(RawQueryResult {
                hits,
                candidates_searched: result.candidates_searched as usize,
                candidates_generated: None,
                katakana_name_candidates_filtered: 0,
                limits_reached: result
                    .limits_reached
                    .iter()
                    .map(|limit| limit.as_str().to_owned())
                    .collect(),
                results_truncated: result.limits_reached.contains(&LookupAtLimit::Results),
            })
        }
        EvalQueryOptions::Japanese { lookup } => {
            let result = session.lookup_japanese_at(
                text,
                position,
                &lookup,
                &CancellationToken::default(),
            )?;
            let hits = result
                .hits
                .iter()
                .map(|item| EvaluatedHit::from_parts(item.span, &item.hit, &item.form_of))
                .collect();
            Ok(RawQueryResult {
                hits,
                candidates_searched: result.stats.candidates_searched as usize,
                candidates_generated: Some(result.stats.candidates_generated as usize),
                katakana_name_candidates_filtered: result.stats.katakana_name_candidates_filtered
                    as usize,
                limits_reached: result
                    .limits_reached
                    .iter()
                    .map(|limit| limit.as_str().to_owned())
                    .collect(),
                results_truncated: result
                    .limits_reached
                    .contains(&JapaneseLookupLimit::Results),
            })
        }
    }
}

fn run_variant(
    session: &LookupSession,
    cases: &[EvalCase],
    variant: EvalVariant,
) -> Result<(Vec<CaseVariantOutcome>, LatencySummary), Error> {
    let default_limit = reader_options(variant, session.frequency_dictionary().is_some())
        .map_or(JapaneseLookupOptions::default().limit, |options| {
            options.limit
        });

    // Measure cold start on the first case.
    let first = &cases[0];
    let first_pos = Utf8Offset::new(&first.source_text, first.position)?;
    let cold_start = Instant::now();
    let _ = execute_query(
        session,
        &first.source_text,
        first_pos,
        variant,
        default_limit,
    )?;
    let cold_first_query_ms = cold_start.elapsed().as_secs_f64() * 1000.0;

    let mut outcomes = Vec::with_capacity(cases.len());
    let mut warm_latencies_ms = Vec::with_capacity(cases.len());

    for case in cases {
        let position = Utf8Offset::new(&case.source_text, case.position)?;
        let start = Instant::now();
        let primary = execute_query(session, &case.source_text, position, variant, default_limit)?;
        let latency_ms = start.elapsed().as_secs_f64() * 1000.0;
        warm_latencies_ms.push(latency_ms);

        let top_hit = primary.hits.first();
        let top_hit_span = top_hit.map(|h| h.span);
        let top_hit_term = top_hit.map(|h| h.direct.term.clone());
        let top_hit_reading = top_hit.map(|h| h.direct.reading.clone());

        if case.is_negative() {
            let false_positive = evaluate_negative(case, &primary.hits);
            outcomes.push(CaseVariantOutcome {
                latency_ms,
                candidates_searched: primary.candidates_searched,
                candidates_generated: primary.candidates_generated,
                katakana_name_candidates_filtered: primary.katakana_name_candidates_filtered,
                limits_reached: primary.limits_reached,
                returned_candidate_recall: false,
                recall_probe_used: false,
                top_hit_span,
                top_hit_term,
                top_hit_reading,
                top_1: false,
                top_3: false,
                hit_at_5: false,
                candidate_recall: false,
                span_exact_match: false,
                lemma_reading_top_1: false,
                lemma_reading_hit_at_5: false,
                false_positive,
                failure_bucket: None,
            });
            continue;
        }

        let top_1 = primary.hits.first().is_some_and(|h| h.matches_case(case));
        let top_3 = primary.hits.iter().take(3).any(|h| h.matches_case(case));
        let hit_at_5 = primary.hits.iter().take(5).any(|h| h.matches_case(case));
        let span_exact_match = primary
            .hits
            .first()
            .is_some_and(|h| case.accepted_spans.contains(&h.span));
        let lemma_reading_top_1 = primary
            .hits
            .first()
            .is_some_and(|h| h.matches_case_lemma_reading(case));
        let lemma_reading_hit_at_5 = primary
            .hits
            .iter()
            .take(5)
            .any(|h| h.matches_case_lemma_reading(case));

        let mut candidate_recall = primary.hits.iter().any(|h| h.matches_case(case));
        let returned_candidate_recall = candidate_recall;
        let recall_probe_used =
            !candidate_recall && primary.results_truncated && !case.accepted_entries.is_empty();
        let mut any_wrong_span_entry_match = primary
            .hits
            .iter()
            .any(|h| !case.accepted_spans.contains(&h.span) && h.matches_accepted_entry(case));

        if recall_probe_used {
            let probe = execute_query(
                session,
                &case.source_text,
                position,
                variant,
                RECALL_PROBE_LIMIT,
            )?;
            candidate_recall = probe.hits.iter().any(|h| h.matches_case(case));
            any_wrong_span_entry_match = probe
                .hits
                .iter()
                .any(|h| !case.accepted_spans.contains(&h.span) && h.matches_accepted_entry(case));
        }

        let failure_bucket = if top_1 {
            None
        } else if case.accepted_entries.is_empty() {
            Some(FailureBucket::MissingEntry)
        } else if candidate_recall {
            if span_exact_match {
                Some(FailureBucket::RankingError)
            } else {
                Some(FailureBucket::WrongSpan)
            }
        } else if any_wrong_span_entry_match {
            Some(FailureBucket::WrongSpan)
        } else {
            Some(FailureBucket::MissingCandidate)
        };

        outcomes.push(CaseVariantOutcome {
            latency_ms,
            candidates_searched: primary.candidates_searched,
            candidates_generated: primary.candidates_generated,
            katakana_name_candidates_filtered: primary.katakana_name_candidates_filtered,
            limits_reached: primary.limits_reached,
            returned_candidate_recall,
            recall_probe_used,
            top_hit_span,
            top_hit_term,
            top_hit_reading,
            top_1,
            top_3,
            hit_at_5,
            candidate_recall,
            span_exact_match,
            lemma_reading_top_1,
            lemma_reading_hit_at_5,
            false_positive: false,
            failure_bucket,
        });
    }

    let latency = summarize_latencies(cold_first_query_ms, &warm_latencies_ms);
    Ok((outcomes, latency))
}

fn evaluate_negative(case: &EvalCase, hits: &[EvaluatedHit]) -> bool {
    if case.forbidden_spans.is_empty()
        && case.forbidden_lemmas.is_empty()
        && case.accepted_entries.is_empty()
        && case.accepted_spans.is_empty()
    {
        return !hits.is_empty();
    }
    for hit in hits {
        let span_matches =
            case.forbidden_spans.is_empty() || case.forbidden_spans.contains(&hit.span);
        let lemma_matches = case.forbidden_lemmas.is_empty()
            || hit
                .all_entries()
                .any(|entry| case.forbidden_lemmas.iter().any(|f| f == &entry.term));
        if span_matches
            && lemma_matches
            && (!case.forbidden_spans.is_empty() || !case.forbidden_lemmas.is_empty())
        {
            return true;
        }
    }
    if (!case.accepted_entries.is_empty() || !case.accepted_spans.is_empty())
        && let Some(first) = hits.first()
    {
        let span_ok = case.accepted_spans.is_empty() || case.accepted_spans.contains(&first.span);
        let entry_ok = case.accepted_entries.is_empty() || first.matches_accepted_entry(case);
        if !span_ok || !entry_ok {
            return true;
        }
    }
    false
}

fn summarize_latencies(cold_first_query_ms: f64, warm_ms: &[f64]) -> LatencySummary {
    if warm_ms.is_empty() {
        return LatencySummary {
            cold_first_query_ms,
            warm_p50_ms: 0.0,
            warm_p95_ms: 0.0,
            warm_mean_ms: 0.0,
            warm_max_ms: 0.0,
        };
    }
    let mut sorted = warm_ms.to_vec();
    sorted.sort_by(|a, b| a.total_cmp(b));
    let warm_mean_ms = sorted.iter().sum::<f64>() / sorted.len() as f64;
    let warm_max_ms = *sorted.last().unwrap_or(&0.0);
    LatencySummary {
        cold_first_query_ms,
        warm_p50_ms: quantile(&sorted, 0.50),
        warm_p95_ms: quantile(&sorted, 0.95),
        warm_mean_ms,
        warm_max_ms,
    }
}

fn quantile(sorted: &[f64], q: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let pos = q * (sorted.len() - 1) as f64;
    let lower = pos.floor() as usize;
    let upper = pos.ceil() as usize;
    if lower == upper {
        sorted[lower]
    } else {
        let weight = pos - lower as f64;
        sorted[lower] * (1.0 - weight) + sorted[upper] * weight
    }
}

fn build_variant_report(
    variant: EvalVariant,
    latency: LatencySummary,
    cases: &[EvalCase],
    outcomes: &[CaseVariantOutcome],
) -> VariantReport {
    let overall = compute_slice(cases, outcomes, |_| true);

    let mut by_split = BTreeMap::new();
    by_split.insert(
        "tuning".to_owned(),
        compute_slice(cases, outcomes, |c| c.split == DatasetSplit::Tuning),
    );
    by_split.insert(
        "held_out".to_owned(),
        compute_slice(cases, outcomes, |c| c.split == DatasetSplit::HeldOut),
    );

    let domains: BTreeMap<String, ()> = cases.iter().map(|c| (c.domain.clone(), ())).collect();
    let mut by_domain = BTreeMap::new();
    for domain in domains.keys() {
        by_domain.insert(
            domain.clone(),
            compute_slice(cases, outcomes, |c| &c.domain == domain),
        );
    }

    VariantReport {
        variant,
        reader_options: None,
        query_options: None,
        session_open_ms: 0.0,
        latency,
        overall,
        by_split,
        by_domain,
    }
}

fn compute_slice(
    cases: &[EvalCase],
    outcomes: &[CaseVariantOutcome],
    predicate: impl Fn(&EvalCase) -> bool,
) -> MetricsSlice {
    let mut total_cases = 0;
    let mut positive_cases = 0;
    let mut in_dict_cases = 0;
    let mut negative_cases = 0;

    let mut top_1_count = 0;
    let mut top_3_count = 0;
    let mut hit_5_count = 0;
    let mut recall_count = 0;
    let mut returned_recall_count = 0;
    let mut span_all_count = 0;
    let mut span_in_dict_count = 0;
    let mut lr_top_1_count = 0;
    let mut lr_hit_5_count = 0;
    let mut fp_count = 0;
    let mut failure_buckets = FailureBucketCounts::default();

    for (case, outcome) in cases.iter().zip(outcomes.iter()) {
        if !predicate(case) {
            continue;
        }
        total_cases += 1;
        if case.is_negative() {
            negative_cases += 1;
            if outcome.false_positive {
                fp_count += 1;
            }
            continue;
        }
        positive_cases += 1;
        let in_dict = case.in_dictionary();
        if in_dict {
            in_dict_cases += 1;
        }
        if outcome.top_1 {
            top_1_count += 1;
        }
        if outcome.top_3 {
            top_3_count += 1;
        }
        if outcome.hit_at_5 {
            hit_5_count += 1;
        }
        if outcome.candidate_recall {
            recall_count += 1;
        }
        if outcome.returned_candidate_recall {
            returned_recall_count += 1;
        }
        if outcome.span_exact_match {
            span_all_count += 1;
            if in_dict {
                span_in_dict_count += 1;
            }
        }
        if outcome.lemma_reading_top_1 {
            lr_top_1_count += 1;
        }
        if outcome.lemma_reading_hit_at_5 {
            lr_hit_5_count += 1;
        }
        if let Some(bucket) = outcome.failure_bucket {
            failure_buckets.record(bucket);
        }
    }

    MetricsSlice {
        total_cases,
        positive_cases,
        in_dictionary_positive_cases: in_dict_cases,
        negative_cases,
        top_1_all: CountAndRate::new(top_1_count, positive_cases),
        top_1_in_dict: CountAndRate::new(top_1_count, in_dict_cases),
        top_3_all: CountAndRate::new(top_3_count, positive_cases),
        top_3_in_dict: CountAndRate::new(top_3_count, in_dict_cases),
        hit_at_5_all: CountAndRate::new(hit_5_count, positive_cases),
        hit_at_5_in_dict: CountAndRate::new(hit_5_count, in_dict_cases),
        candidate_recall_all: CountAndRate::new(recall_count, positive_cases),
        candidate_recall_in_dict: CountAndRate::new(recall_count, in_dict_cases),
        returned_candidate_recall_all: CountAndRate::new(returned_recall_count, positive_cases),
        returned_candidate_recall_in_dict: CountAndRate::new(returned_recall_count, in_dict_cases),
        span_exact_match_all: CountAndRate::new(span_all_count, positive_cases),
        span_exact_match_in_dict: CountAndRate::new(span_in_dict_count, in_dict_cases),
        lemma_reading_top_1_all: CountAndRate::new(lr_top_1_count, positive_cases),
        lemma_reading_hit_at_5_all: CountAndRate::new(lr_hit_5_count, positive_cases),
        false_positive_rate: CountAndRate::new(fp_count, negative_cases),
        failure_buckets,
    }
}

fn build_paired_comparison(
    baseline: EvalVariant,
    candidate: EvalVariant,
    scope: &str,
    cases: &[EvalCase],
    base_outcomes: &[CaseVariantOutcome],
    cand_outcomes: &[CaseVariantOutcome],
    filter: impl Fn(&EvalCase) -> bool,
) -> PairedComparison {
    let selected: Vec<usize> = cases
        .iter()
        .enumerate()
        .filter(|(_, case)| filter(case))
        .map(|(idx, _)| idx)
        .collect();

    let mut doc_clusters_map: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for &idx in &selected {
        doc_clusters_map
            .entry(cases[idx].document_id.as_str())
            .or_default()
            .push(idx);
    }
    let clusters: Vec<Vec<usize>> = doc_clusters_map.into_values().collect();

    PairedComparison {
        baseline,
        candidate,
        scope: scope.to_owned(),
        document_clusters: clusters.len(),
        top_1_in_dict: compute_paired_delta(
            cases,
            base_outcomes,
            cand_outcomes,
            &selected,
            &clusters,
            |c| c.in_dictionary(),
            |o| o.top_1,
            DEFAULT_BOOTSTRAP_SEED ^ 0x01,
        ),
        hit_at_5_in_dict: compute_paired_delta(
            cases,
            base_outcomes,
            cand_outcomes,
            &selected,
            &clusters,
            |c| c.in_dictionary(),
            |o| o.hit_at_5,
            DEFAULT_BOOTSTRAP_SEED ^ 0x02,
        ),
        candidate_recall_in_dict: compute_paired_delta(
            cases,
            base_outcomes,
            cand_outcomes,
            &selected,
            &clusters,
            |c| c.in_dictionary(),
            |o| o.candidate_recall,
            DEFAULT_BOOTSTRAP_SEED ^ 0x03,
        ),
        false_positive_rate: compute_paired_delta(
            cases,
            base_outcomes,
            cand_outcomes,
            &selected,
            &clusters,
            |c| c.is_negative(),
            |o| o.false_positive,
            DEFAULT_BOOTSTRAP_SEED ^ 0x04,
        ),
    }
}

#[allow(clippy::too_many_arguments)]
fn compute_paired_delta(
    cases: &[EvalCase],
    base_outcomes: &[CaseVariantOutcome],
    cand_outcomes: &[CaseVariantOutcome],
    selected: &[usize],
    clusters: &[Vec<usize>],
    case_pred: impl Fn(&EvalCase) -> bool,
    metric_fn: impl Fn(&CaseVariantOutcome) -> bool,
    seed: u64,
) -> PairedMetricDelta {
    let mut base_hits = 0usize;
    let mut cand_hits = 0usize;
    let mut improved = 0usize;
    let mut regressed = 0usize;
    let mut total = 0usize;

    for &idx in selected {
        if !case_pred(&cases[idx]) {
            continue;
        }
        total += 1;
        let b = metric_fn(&base_outcomes[idx]);
        let c = metric_fn(&cand_outcomes[idx]);
        if b {
            base_hits += 1;
        }
        if c {
            cand_hits += 1;
        }
        if !b && c {
            improved += 1;
        } else if b && !c {
            regressed += 1;
        }
    }

    if total == 0 || clusters.is_empty() {
        return PairedMetricDelta {
            baseline_rate: 0.0,
            candidate_rate: 0.0,
            delta_rate: 0.0,
            improved_cases: 0,
            regressed_cases: 0,
            total_cases: 0,
            bootstrap_ci_95: [0.0, 0.0],
        };
    }

    let baseline_rate = base_hits as f64 / total as f64;
    let candidate_rate = cand_hits as f64 / total as f64;
    let delta_rate = candidate_rate - baseline_rate;

    // Precompute (base_count, cand_count, total_count) per document cluster for fast bootstrap.
    let cluster_totals: Vec<(usize, usize, usize)> = clusters
        .iter()
        .map(|indices| {
            let mut b_sum = 0;
            let mut c_sum = 0;
            let mut n_sum = 0;
            for &idx in indices {
                if case_pred(&cases[idx]) {
                    n_sum += 1;
                    if metric_fn(&base_outcomes[idx]) {
                        b_sum += 1;
                    }
                    if metric_fn(&cand_outcomes[idx]) {
                        c_sum += 1;
                    }
                }
            }
            (b_sum, c_sum, n_sum)
        })
        .filter(|&(_, _, n)| n > 0)
        .collect();

    if cluster_totals.is_empty() {
        return PairedMetricDelta {
            baseline_rate,
            candidate_rate,
            delta_rate,
            improved_cases: improved,
            regressed_cases: regressed,
            total_cases: total,
            bootstrap_ci_95: [delta_rate, delta_rate],
        };
    }

    let mut rng = SplitMix64::new(seed);
    let mut deltas = Vec::with_capacity(DEFAULT_BOOTSTRAP_ITERATIONS);
    let k = cluster_totals.len();
    for _ in 0..DEFAULT_BOOTSTRAP_ITERATIONS {
        let mut b_rep = 0usize;
        let mut c_rep = 0usize;
        let mut n_rep = 0usize;
        for _ in 0..k {
            let pick = (rng.next_u64() as usize) % k;
            let (b, c, n) = cluster_totals[pick];
            b_rep += b;
            c_rep += c;
            n_rep += n;
        }
        if n_rep > 0 {
            deltas.push((c_rep as f64 - b_rep as f64) / n_rep as f64);
        }
    }
    deltas.sort_by(|a, b| a.total_cmp(b));
    let ci_low = quantile(&deltas, 0.025);
    let ci_high = quantile(&deltas, 0.975);

    PairedMetricDelta {
        baseline_rate,
        candidate_rate,
        delta_rate,
        improved_cases: improved,
        regressed_cases: regressed,
        total_cases: total,
        bootstrap_ci_95: [ci_low, ci_high],
    }
}

struct SplitMix64 {
    state: u64,
}

impl SplitMix64 {
    fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
}

fn hex_digest(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}
