//! Probe of `context.particle_capture`: every tap on a content token of each input line, once with the full
//! `reader(true, true)` profile and once with the policy added. Prints one JSON line per tap whose first hit changes;
//! prints one `tap` line per tap to stderr for the count.
//!
//! Not built by default: copy to `examples/` and run
//! `cargo run --release --features sudachi,cli --example particle_capture_probe -- <store> <sentences.txt> <system.dic>
//! <frequency.zip>`.
use jp_dictionary::{
    ContextAnalyzer, Engine, FrequencyDictionary, FrequencySource, JapaneseLookupOptions, SudachiAnalyzer,
    contract::{CoordinateUnit, HostEngine, JapanesePositionLookupRequest},
};
use std::{io::BufRead, sync::Arc};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let analyzer = Arc::new(SudachiAnalyzer::open(&a[2])?);
    let engine = Engine::open(&a[0])?
        .with_context_analyzer(analyzer.clone())
        .with_frequency(FrequencySource::Archive(Arc::new(
            FrequencyDictionary::open_yomitan(&a[3], None)?.ok_or("no direction")?,
        )));
    let session = HostEngine::from_engine(engine).session()?;
    let base = JapaneseLookupOptions::reader(true, true);
    let mut with = base.clone();
    with.context.particle_capture = true;
    for line in std::io::BufReader::new(std::fs::File::open(&a[1])?).lines() {
        let text = line?;
        let tokens = analyzer.analyze(&text)?;
        for token in tokens.iter().filter(|t| t.span.start().get() < t.span.end().get()) {
            if matches!(token.pos[0].as_str(), "助詞" | "助動詞" | "補助記号" | "空白") {
                continue;
            }
            let start = token.span.start().get();
            let run = |options: &JapaneseLookupOptions| -> Result<Vec<serde_json::Value>, Box<dyn std::error::Error>> {
                let response = session.lookup_japanese_at(&JapanesePositionLookupRequest {
                    request_id: 1,
                    text: text.clone(),
                    position: start as u32,
                    unit: CoordinateUnit::Utf8Bytes,
                    options: options.clone(),
                })?;
                Ok(response
                    .hits
                    .iter()
                    .take(3)
                    .map(|h| serde_json::json!([h.hit.term, h.span.utf8.start, h.span.utf8.end]))
                    .collect())
            };
            let (b, w) = (run(&base)?, run(&with)?);
            if b.first() != w.first() {
                println!(
                    "{}",
                    serde_json::json!({"text": text, "pos": start, "surface": token.surface,
                        "normalized": token.normalized, "base": b, "with": w})
                );
            }
            eprintln!("tap");
        }
    }
    Ok(())
}
