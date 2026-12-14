//! One Horizon 3 policy variant in one process, for `scripts/horizon3-perf.py`.
//!
//! The process measures engine open, session open, the cold first query and per-text warm latency
//! (untimed warm-up passes of the same text, then timed repetitions). The driver owns the process
//! boundary so that peak RSS is attributable to one variant, and alternates the order of variants.

use std::{path::PathBuf, sync::Arc, time::Instant};

use serde_json::json;
use tachibana::{
    Engine, FrequencyDictionary, FrequencySource,
    contract::{CoordinateUnit, HostEngine, JapaneseLookupAtRequest},
    eval::load_dataset_jsonl,
    search::JapaneseLookupOptions,
};

/// `reader_extended` and `reader_contextual` are the current reader profiles. The `_baseline` variants hold the
/// pre-promotion profiles. The final-particle experiment uses the contextual profile with just that rule disabled.
const VARIANTS: [&str; 10] = [
    "reader_extended",
    "reader_contextual",
    "reader_extended_baseline",
    "reader_contextual_baseline",
    "reader_contextual_name_filtered",
    "reader_extended_weighted_tie",
    "reader_contextual_weighted_tie",
    "reader_contextual_nested",
    "reader_contextual_final_pairs",
    "reader_contextual_without_final_pairs",
];

fn options(variant: &str, frequency: bool) -> Result<JapaneseLookupOptions, String> {
    use tachibana::search::TransformationRanking::WeightedTieBreak;
    let context = variant.starts_with("reader_contextual");
    if matches!(variant, "reader_extended" | "reader_contextual") {
        return Ok(tachibana::eval::presets::reader(context, frequency));
    }
    if matches!(
        variant,
        "reader_contextual_final_pairs" | "reader_contextual_without_final_pairs"
    ) {
        let mut options = tachibana::eval::presets::reader(context, frequency);
        options.context.final_particle_pairs = variant == "reader_contextual_final_pairs";
        return Ok(options);
    }
    let mut options = tachibana::eval::presets::reader_baseline(context, frequency);
    match variant {
        "reader_extended_baseline" | "reader_contextual_baseline" => {}
        "reader_contextual_name_filtered" => options.context.filter_katakana_names = true,
        "reader_extended_weighted_tie" | "reader_contextual_weighted_tie" => {
            options.transformation_ranking = WeightedTieBreak;
        }
        "reader_contextual_nested" => options.context.nested_units = true,
        other => {
            return Err(format!(
                "unknown variant {other}; expected one of {VARIANTS:?}"
            ));
        }
    }
    Ok(options)
}

#[cfg(feature = "sudachi")]
fn analyzer(path: &str) -> Result<Arc<dyn tachibana::ContextAnalyzer>, Box<dyn std::error::Error>> {
    Ok(Arc::new(tachibana_sudachi::SudachiAnalyzer::open(path)?))
}

#[cfg(not(feature = "sudachi"))]
fn analyzer(_: &str) -> Result<Arc<dyn tachibana::ContextAnalyzer>, Box<dyn std::error::Error>> {
    Err("requires --features sudachi".into())
}

fn quantile(sorted: &[f64], q: f64) -> f64 {
    let index = ((sorted.len() - 1) as f64 * q).round() as usize;
    sorted[index]
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let mut value = |name: &str| args.next().ok_or(format!("missing {name}"));
    let variant = value("variant")?;
    let store = PathBuf::from(value("store")?);
    let dataset = PathBuf::from(value("dataset")?);
    let frequency = value("frequency")?;
    let context = value("context")?;
    let warmups: usize = value("warmups")?.parse()?;
    let repeats: usize = value("repeats")?.parse()?;
    if repeats == 0 {
        return Err("repeats must be positive".into());
    }

    let dataset = load_dataset_jsonl(&dataset)?;
    let started = Instant::now();
    let mut engine = Engine::open(&store)?;
    let use_frequency = frequency != "-";
    if use_frequency {
        engine = engine.with_frequency(FrequencySource::Archive(Arc::new(
            FrequencyDictionary::open(&frequency, None)?
                .ok_or("the frequency ZIP declares no direction")?,
        )));
    }
    let needs_analyzer = variant.starts_with("reader_contextual");
    if needs_analyzer {
        if context == "-" {
            return Err("contextual variants need a Sudachi system dictionary".into());
        }
        engine = engine.with_context_analyzer(analyzer(&context)?);
    }
    let engine_open_ms = started.elapsed().as_secs_f64() * 1000.0;
    let host = HostEngine::from(engine);
    let started = Instant::now();
    let session = host.session()?;
    let session_open_ms = started.elapsed().as_secs_f64() * 1000.0;
    let options = options(&variant, use_frequency)?;

    let request = |id: u64, case: &tachibana::eval::EvalCase| {
        JapaneseLookupAtRequest::new(
            id,
            case.source_text.clone(),
            case.position as u32,
            CoordinateUnit::Utf8Bytes,
        )
        .with_options(options.clone())
    };

    // Cold query: the first request of the process, nothing run before it.
    let first = request(0, &dataset.cases[0]);
    let started = Instant::now();
    session.lookup_japanese_at(&first)?;
    let cold_first_query_ms = started.elapsed().as_secs_f64() * 1000.0;

    let mut per_text_ms = Vec::with_capacity(dataset.cases.len());
    let (mut candidates, mut searched, mut hits, mut limited) = (0u64, 0u64, 0u64, 0u64);
    for (index, case) in dataset.cases.iter().enumerate() {
        let request = request(index as u64 + 1, case);
        for _ in 0..warmups {
            session.lookup_japanese_at(&request)?;
        }
        let mut samples = Vec::with_capacity(repeats);
        let mut last = None;
        for _ in 0..repeats {
            let started = Instant::now();
            let response = session.lookup_japanese_at(&request)?;
            samples.push(started.elapsed().as_secs_f64() * 1000.0);
            last = Some(response);
        }
        samples.sort_by(f64::total_cmp);
        per_text_ms.push(samples[samples.len() / 2]);
        let response = last.expect("repeats is positive");
        candidates += u64::from(response.stats.candidates_generated);
        searched += u64::from(response.stats.candidates_searched);
        hits += response.hits.len() as u64;
        limited += u64::from(!response.limits_reached.is_empty());
    }
    let mut sorted = per_text_ms.clone();
    sorted.sort_by(f64::total_cmp);
    let mean = sorted.iter().sum::<f64>() / sorted.len() as f64;

    println!(
        "{}",
        serde_json::to_string(&json!({
            "variant": variant,
            "texts": dataset.cases.len(),
            "warmups": warmups,
            "repeats": repeats,
            "engine_open_ms": engine_open_ms,
            "session_open_ms": session_open_ms,
            "cold_first_query_ms": cold_first_query_ms,
            "warm_p50_ms": quantile(&sorted, 0.50),
            "warm_p95_ms": quantile(&sorted, 0.95),
            "warm_mean_ms": mean,
            "warm_max_ms": sorted[sorted.len() - 1],
            "candidates_generated": candidates,
            "candidates_searched": searched,
            "hits_returned": hits,
            "texts_with_limits_reached": limited,
        }))?
    );
    Ok(())
}
