//! How often a Horizon 3 policy changes the returned list of a reader profile.
//!
//! Runs every tap of a dataset twice, with the profile as it is and with one policy added, and compares the whole
//! returned list: which articles are returned and in what order, not only the first hit. Prints one JSON line.
//!
//! The control is the reader profile before decision 0039. The policy `profile` adds all promoted policies, that is,
//! it compares the old profile with the current one.
//!
//! Arguments: profile (`extended` | `contextual`), policy (`profile` | `weighted_tie` | `name_filter` | `nested`
//! | `boundaries` | `rendaku`), store, dataset, frequency (`-` for none), context (`-` for none).

use jp_dictionary::JapaneseLookupOptions;
use jp_dictionary::{
    Engine, FrequencyDictionary, FrequencySource,
    contract::{CoordinateUnit, HostEngine, JapanesePositionLookupRequest},
    eval::load_dataset_jsonl,
};
use serde_json::json;
use std::{path::PathBuf, sync::Arc};

fn with_policy(
    mut options: JapaneseLookupOptions,
    policy: &str,
    contextual: bool,
    frequency: bool,
) -> Result<JapaneseLookupOptions, String> {
    match policy {
        "profile" => return Ok(JapaneseLookupOptions::reader(contextual, frequency)),
        "weighted_tie" => {
            options.transformation_ranking = jp_dictionary::TransformationRanking::WeightedTieBreak;
        }
        "name_filter" => options.context.filter_katakana_names = true,
        "nested" => options.context.nested_units = true,
        "boundaries" => options.experimental.boundary_ranking = true,
        "rendaku" => options.experimental.rendaku = true,
        other => return Err(format!("unknown policy {other}")),
    }
    Ok(options)
}

#[cfg(feature = "sudachi")]
fn analyzer(
    path: &str,
) -> Result<Arc<dyn jp_dictionary::ContextAnalyzer>, Box<dyn std::error::Error>> {
    Ok(Arc::new(jp_dictionary::SudachiAnalyzer::open(path)?))
}

#[cfg(not(feature = "sudachi"))]
fn analyzer(
    _: &str,
) -> Result<Arc<dyn jp_dictionary::ContextAnalyzer>, Box<dyn std::error::Error>> {
    Err("requires --features sudachi".into())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let mut value = |name: &str| args.next().ok_or(format!("missing {name}"));
    let profile = value("profile")?;
    let policy = value("policy")?;
    let store = PathBuf::from(value("store")?);
    let dataset = load_dataset_jsonl(PathBuf::from(value("dataset")?))?;
    let frequency = value("frequency")?;
    let context = value("context")?;
    let use_frequency = frequency != "-";
    let contextual = match profile.as_str() {
        "extended" => false,
        "contextual" => true,
        other => return Err(format!("unknown profile {other}").into()),
    };

    let mut engine = Engine::open(&store)?;
    if use_frequency {
        engine = engine.with_frequency(FrequencySource::Archive(Arc::new(
            FrequencyDictionary::open_yomitan(&frequency, None)?
                .ok_or("the frequency ZIP declares no direction")?,
        )));
    }
    if contextual {
        if context == "-" {
            return Err("the contextual profile needs a Sudachi system dictionary".into());
        }
        engine = engine.with_context_analyzer(analyzer(&context)?);
    }
    let session = HostEngine::from_engine(engine).session()?;
    let control = jp_dictionary::eval::presets::reader_baseline(contextual, use_frequency);
    let treated = with_policy(control.clone(), &policy, contextual, use_frequency)?;

    let identities = |options: &JapaneseLookupOptions,
                      case: &jp_dictionary::eval::EvalCase|
     -> Result<Vec<String>, Box<dyn std::error::Error>> {
        let response = session.lookup_japanese_at(&JapanesePositionLookupRequest {
            request_id: 1,
            text: case.source_text.clone(),
            position: case.position as u32,
            unit: CoordinateUnit::Utf8Bytes,
            options: options.clone(),
        })?;
        response
            .hits
            .iter()
            .map(|hit| Ok(serde_json::to_string(&(&hit.hit, &hit.span))?))
            .collect()
    };

    let (mut order, mut first, mut set, mut longer) = (0usize, 0usize, 0usize, 0usize);
    let mut changed = Vec::new();
    for case in &dataset.cases {
        let before = identities(&control, case)?;
        let after = identities(&treated, case)?;
        if before == after {
            continue;
        }
        order += 1;
        first += usize::from(before.first() != after.first());
        let (mut a, mut b) = (before.clone(), after.clone());
        a.sort();
        b.sort();
        set += usize::from(a != b);
        longer += usize::from(after.len() > before.len());
        changed.push(case.id.clone());
    }
    println!(
        "{}",
        serde_json::to_string(&json!({
            "profile": profile, "policy": policy, "cases": dataset.cases.len(),
            "list_changed": order, "first_hit_changed": first, "returned_set_changed": set,
            "list_longer": longer, "changed_ids": changed,
        }))?
    );
    Ok(())
}
