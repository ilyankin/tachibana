//! The tachibana side of `experiments/hachidori-benchmark`. Its C++ twin is `native/runner.cpp` there: both read the same
//! taps in the same order and print the same JSON, so the driver computes one set of statistics for both.

use std::{fs, hint::black_box, path::Path, time::Instant};

use serde_json::json;
use tachibana::{Catalog, Engine, FrequencySource, ImportOptions, LookupSession};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn ms(started: Instant) -> f64 {
    started.elapsed().as_secs_f64() * 1000.0
}

/// One timed call. The result is dropped after the clock stops, as the C++ runner destroys its vector.
fn timed(session: &LookupSession, (position, text): (usize, &str), load: bool) -> Result<f64> {
    let started = Instant::now();
    if load {
        let result = black_box(session.at_utf8(black_box(text), position).load()?);
        let elapsed = ms(started);
        drop(result);
        Ok(elapsed * 1000.0)
    } else {
        let result = black_box(session.at_utf8(black_box(text), position).resolve()?);
        let elapsed = ms(started);
        drop(result);
        Ok(elapsed * 1000.0)
    }
}

fn run(store: &str, frequency: &str, queries: &str, schedule: &str, load: bool) -> Result<()> {
    let queries = fs::read_to_string(queries)?;
    // A line holds the UTF-8 position of the tap, a tab, and the text.
    let queries = queries
        .lines()
        .map(|line| {
            let (position, text) = line.split_once('\t').ok_or("a query without a position")?;
            Ok((position.parse()?, text))
        })
        .collect::<Result<Vec<(usize, &str)>>>()?;
    let schedule = fs::read_to_string(schedule)?
        .lines()
        .map(|line| line.split(' ').map(str::parse).collect())
        .collect::<std::result::Result<Vec<Vec<usize>>, _>>()?;

    let started = Instant::now();
    let mut engine = Engine::open(store)?;
    if frequency == "installed" {
        // The path a host takes: the frequency dictionary is one of the installation.
        engine = engine.with_frequency(FrequencySource::Installed {
            preferred: None,
            mode: None,
        });
    }
    let session = engine.session()?;
    timed(&session, queries[0], load)?;
    let ready_ms = ms(started);

    // The first line of the schedule is the warm-up pass.
    let mut samples = Vec::new();
    let mut pass_wall_ms = Vec::new();
    for (pass, order) in schedule.iter().enumerate() {
        let mut row = vec![0.0; queries.len()];
        let started = Instant::now();
        for &index in order {
            row[index] = timed(&session, queries[index], load)?;
        }
        if pass > 0 {
            pass_wall_ms.push(ms(started));
            samples.push(row);
        }
    }

    // What each query found, outside the timed passes.
    let mut answers = Vec::with_capacity(queries.len());
    for &(position, text) in &queries {
        let loaded = session.at_utf8(text, position).load()?;
        let top = loaded.first().map(|entry| entry.word());
        answers.push(json!({
            "term": top.map(|word| word.term()),
            "reading": top.map(|word| word.reading()),
            "matched": loaded.highlight().map_or(0, |span| text[span.range()].chars().count()),
            "words": loaded.words().len(),
            "articles": loaded
                .words()
                .iter()
                .flat_map(|word| word.sections())
                .map(|section| section.articles().len())
                .sum::<usize>(),
        }));
    }
    println!(
        "{}",
        json!({"ready_ms": ready_ms, "pass_wall_ms": pass_wall_ms, "samples_us": samples, "answers": answers})
    );
    Ok(())
}

/// The first 20 rows each tap shows, for `experiments/hachidori-benchmark/quality.py`. Positions are UTF-8 bytes.
fn hits(
    store: &str,
    frequency: &str,
    inputs: &str,
    output: &str,
    analyzer: Option<&str>,
) -> Result<()> {
    let mut engine = Engine::open(store)?;
    if frequency == "installed" {
        engine = engine.with_frequency(FrequencySource::Installed {
            preferred: None,
            mode: None,
        });
    }
    if let Some(dictionary) = analyzer {
        #[cfg(feature = "sudachi")]
        {
            engine = engine.with_context_analyzer(std::sync::Arc::new(
                tachibana_sudachi::SudachiAnalyzer::open(dictionary)?,
            ));
        }
        #[cfg(not(feature = "sudachi"))]
        return Err(format!("{dictionary} needs a build with --features sudachi").into());
    }
    let session = engine.session()?;
    let mut rows = String::new();
    for line in fs::read_to_string(inputs)?.lines() {
        let request: serde_json::Value = serde_json::from_str(line)?;
        let text = request["source_text"].as_str().ok_or("source_text")?;
        let position = request["position"].as_u64().ok_or("position")?;
        let loaded = session.at_utf8(text, usize::try_from(position)?).load()?;
        let mut hits = Vec::new();
        for word in loaded.words() {
            for section in word.sections() {
                for article in section.articles() {
                    let evidence = &word
                        .word()
                        .entries()
                        .iter()
                        .find(|matched| matched.entry() == article.entry())
                        .ok_or("article without evidence")?
                        .evidence()[0];
                    let span = evidence.span().range();
                    // The label criteria also accept the form the engine reached, not only the headword.
                    let normalizations: Vec<_> = evidence
                        .hit()
                        .normalizations
                        .iter()
                        .map(|s| json!({"to": s.to}))
                        .collect();
                    let steps: Vec<_> = evidence
                        .hit()
                        .transformations
                        .iter()
                        .map(|s| json!({"to": s.to}))
                        .collect();
                    let body = article.body();
                    hits.push(json!({
                        "entry": {
                            "bank": body.source().bank,
                            "row": body.source().row,
                            "term": body.term(),
                            "reading": body.reading(),
                        },
                        "surface": &text[span.clone()],
                        "span": [span.start, span.end],
                        "normalizations": normalizations,
                        "steps": steps,
                        "targets": [],
                    }));
                }
            }
        }
        hits.truncate(20);
        rows.push_str(&json!({"id": request["id"], "hits": hits}).to_string());
        rows.push('\n');
    }
    fs::write(output, rows)?;
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["import", store, archive] => {
            let started = Instant::now();
            Catalog::open(Path::new(store))?.import_file(archive, &ImportOptions::default())?;
            println!("{}", json!({"import_ms": ms(started)}));
            Ok(())
        }
        ["run", store, frequency, queries, schedule, operation @ ("load" | "resolve")] => {
            run(store, frequency, queries, schedule, *operation == "load")
        }
        ["hits", store, frequency, inputs, output] => hits(store, frequency, inputs, output, None),
        ["hits", store, frequency, inputs, output, analyzer] => {
            hits(store, frequency, inputs, output, Some(analyzer))
        }
        _ => Err("usage: import <store> <zip> | run <store> <installed|-> <queries> <schedule> <load|resolve> | \
                  hits <store> <installed|-> <inputs.jsonl> <out.jsonl> [system.dic]"
            .into()),
    }
}
