use jp_dictionary::{
    ContextAnalyzer, Engine, FormOfOptions, FormOfOutcome, FormOfPath, FrequencyDictionary,
    ImportOptions, Importer, JapaneseLookupOptions, JapaneseLookupResults, JapaneseRanking,
    LookupAtOptions, LookupHit, LookupSession, NormalizationOptions, Utf8Offset, Utf16Offset, eval,
};
use std::{env, error::Error, fs, process::ExitCode, sync::Arc, time::Instant};

#[cfg(feature = "sudachi")]
fn context_analyzer(path: &str) -> Result<Arc<dyn ContextAnalyzer>, Box<dyn Error>> {
    Ok(Arc::new(jp_dictionary::SudachiAnalyzer::open(path)?))
}

#[cfg(not(feature = "sudachi"))]
fn context_analyzer(_: &str) -> Result<Arc<dyn ContextAnalyzer>, Box<dyn Error>> {
    Err("--context requires building jpdict with --features sudachi".into())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("import") if args.len() == 3 || (args.len() == 5 && args[3] == "--replace") => {
            let options = ImportOptions {
                dictionary_id: args.get(4).map(|value| value.parse()).transpose()?,
                ..Default::default()
            };
            let start = Instant::now();
            let info = Importer::new(&args[2])?.import_yomitan(&args[1],&options)?;
            println!("{}",info.title);
            println!("dictionary_id: {}",info.dictionary_id);
            println!("snapshot_id: {}",info.snapshot_id);
            println!("entries: {}; FormOf: {}; resources: {}",info.entry_count,info.form_of_count,info.resource_count);
            println!("source_sha256: {}",info.source_sha256);
            if !info.uninterpreted_banks.is_empty() {
                println!("preserved without interpretation: {}",info.uninterpreted_banks.join(", "));
            }
            eprintln!("import: {:.2}s",start.elapsed().as_secs_f64());
        }
        Some("lookup") if args.len() >= 3 => {
            let start = Instant::now();
            let mut session = Engine::open(&args[1])?.session()?;
            eprintln!("open + session: {:.3}ms",start.elapsed().as_secs_f64()*1000.0);
            for word in &args[2..] {
                let start = Instant::now();
                let results = session.lookup_exact(word,20)?;
                eprintln!("lookup {word}: {:.3}ms",start.elapsed().as_secs_f64()*1000.0);
                println!("\n{word}");
                if results.hits.is_empty() { println!("  Ничего не найдено"); }
                for hit in results.hits {
                    let entry = session.load_article(&hit.entry)?;
                    println!("{} [{}] #{}",entry.term(),entry.reading(),entry.sequence());
                    for meaning in entry.meanings()? { println!("  • {meaning}"); }
                    for form in entry.form_of() { println!("  → {} ({})",form.term,form.rules.join(" → ")); }
                }
                if results.truncated { println!("  Выдача ограничена 20 совпадениями"); }
            }
        }
        Some("search") if args.len() >= 3 => {
            let (frequency, start) = if args[2] == "--frequency" {
                if args.len() < 5 { return Err("search --frequency requires a ZIP and at least one query".into()); }
                (Some(Arc::new(FrequencyDictionary::open_yomitan(&args[3])?)), 4)
            } else { (None, 2) };
            let mut engine = Engine::open(&args[1])?;
            if let Some(profile) = frequency.clone() { engine = engine.with_frequency_dictionary(profile); }
            let mut session = engine.session()?;
            let mut options = JapaneseLookupOptions::default();
            options.normalization = Some(NormalizationOptions::default());
            options.form_of = Some(FormOfOptions::default());
            if frequency.is_some() { options.ranking = JapaneseRanking::FrequencyGuarded; }
            for word in &args[start..] {
                let start = Instant::now();
                let result = session.lookup_japanese(word, &options)?;
                eprintln!("search {word}: {:.3}ms; candidates: {}", start.elapsed().as_secs_f64()*1000.0, result.candidates_searched);
                print_japanese(&mut session, word, &result)?;
            }
        }
        Some("search-at") if args.len() >= 4 => {
            let mut i = 2;
            let mut utf16 = false;
            let mut diversify_spans = false;
            let mut frequency = None;
            let mut context = None;
            while let Some(flag) = args.get(i) {
                if flag == "--utf16" && !utf16 { utf16 = true; i += 1; }
                else if flag == "--context" && context.is_none() {
                    let path = args.get(i+1).ok_or("--context requires a Sudachi system.dic")?;
                    context = Some(context_analyzer(path)?); i += 2;
                }
                else if flag == "--diverse-spans" && !diversify_spans { diversify_spans = true; i += 1; }
                else if flag == "--frequency" && frequency.is_none() {
                    let path = args.get(i+1).ok_or("--frequency requires a ZIP")?;
                    frequency = Some(Arc::new(FrequencyDictionary::open_yomitan(path)?)); i += 2;
                } else { break; }
            }
            if args.len() != i + 2 { return Err("search-at expects [--utf16] [--diverse-spans] [--frequency ZIP] [--context system.dic] offset text".into()); }
            let (offset_arg, text) = (&args[i], &args[i+1]);
            let mut engine = Engine::open(&args[1])?;
            if let Some(profile) = frequency.clone() { engine = engine.with_frequency_dictionary(profile); }
            if let Some(analyzer) = context.clone() { engine = engine.with_context_analyzer(analyzer); }
            let mut session = engine.session()?;
            let mut options = JapaneseLookupOptions::default();
            options.normalization = Some(NormalizationOptions::default());
            options.form_of = Some(FormOfOptions::default());
            options.diversify_spans = diversify_spans;
            options.context_ranking = context.is_some();
            if frequency.is_some() { options.ranking = JapaneseRanking::FrequencyGuarded; }
            let start = Instant::now();
            let result = if utf16 {
                let position = Utf16Offset::new(text, offset_arg.parse()?)?;
                session.lookup_japanese_at_utf16(text, position, &options)?
            } else {
                let position = Utf8Offset::new(text, offset_arg.parse()?)?;
                session.lookup_japanese_at(text, position, &options)?
            };
            eprintln!("search-at: {:.3}ms; candidates: {}", start.elapsed().as_secs_f64()*1000.0, result.candidates_searched);
            if let Some(ranking) = &result.context { eprintln!("context: reordered={}; fallbacks: {:?}; promotions: {:?}", ranking.reordered, ranking.fallbacks, ranking.promotions); }
            print_japanese(&mut session, text, &result)?;
        }
        Some("resolve") if args.len() >= 3 => {
            let mut session = Engine::open(&args[1])?.session()?;
            for word in &args[2..] {
                println!("\n{word}");
                let results = session.lookup_exact(word, 20)?;
                if results.hits.is_empty() {
                    println!("  Ничего не найдено");
                }
                for hit in results.hits {
                    print_resolution(&mut session, &hit)?;
                }
                if results.truncated {
                    println!("  Исходная выдача ограничена 20 совпадениями");
                }
            }
        }
        Some("at") if args.len() == 4 || (args.len() == 5 && args[2] == "--utf16") => {
            let (utf16, offset_arg, text) = if args.len() == 5 {
                (true, &args[3], &args[4])
            } else {
                (false, &args[2], &args[3])
            };
            let start = Instant::now();
            let mut session = Engine::open(&args[1])?.session()?;
            eprintln!("open + session: {:.3}ms", start.elapsed().as_secs_f64() * 1000.0);
            let start = Instant::now();
            let results = if utf16 {
                let position = Utf16Offset::new(text, offset_arg.parse()?)?;
                session.lookup_at_utf16(text, position, &LookupAtOptions::default())?
            } else {
                let position = Utf8Offset::new(text, offset_arg.parse()?)?;
                session.lookup_at(text, position, &LookupAtOptions::default())?
            };
            eprintln!("lookup_at: {:.3}ms; candidates: {}", start.elapsed().as_secs_f64() * 1000.0, results.candidates_searched);
            if results.hits.is_empty() { println!("Ничего не найдено"); }
            for hit in &results.hits {
                println!("{}..{}: {} → {} [{}]", hit.span.start().get(), hit.span.end().get(), &text[hit.span.range()], hit.hit.term, hit.hit.reading);
                let entry = session.load_article(&hit.hit.entry)?;
                for meaning in entry.meanings()? { println!("  • {meaning}"); }
            }
            if results.truncated() { println!("Поиск ограничен: {:?}", results.limits_reached); }
        }
        Some("list") if args.len() == 2 => {
            let session = Engine::open(&args[1])?.session()?;
            for info in session.dictionaries() {
                println!("{} | {} | {} | {} entries",info.dictionary_id,info.snapshot_id,info.title,info.entry_count);
            }
        }
        Some("eval") if args.len() >= 3 => {
            let dataset = eval::load_dataset_jsonl(&args[2])?;
            let mut output = None;
            let mut frequency = None;
            let mut i = 3;
            while i < args.len() {
                let value = args.get(i+1).ok_or("eval option requires a value")?;
                match args[i].as_str() {
                    "--output" if output.is_none() => output = Some(value),
                    "--frequency" if frequency.is_none() => frequency = Some(value),
                    _ => return Err("unknown or repeated eval option".into()),
                }
                i += 2;
            }
            let profile = frequency.map(|path| FrequencyDictionary::open_yomitan(path).map(Arc::new)).transpose()?;
            let report = eval::evaluate_store_with_frequency(&args[1], &dataset, profile)?;
            print_eval_summary(&report);
            if let Some(output_path) = output {
                let json = serde_json::to_string_pretty(&report)?;
                fs::write(output_path, json)?;
                eprintln!("saved report: {output_path}");
            }
        }
        _ => return Err("usage: jpdict import <dictionary.zip> <store> [--replace <dictionary-id>]\n       jpdict lookup <store> <word> [word ...]\n       jpdict search <store> [--frequency <frequency.zip>] <word> [word ...]\n       jpdict search-at <store> [--utf16] [--diverse-spans] [--frequency <frequency.zip>] <offset> <text>\n       jpdict resolve <store> <word> [word ...]\n       jpdict at <store> [--utf16] <offset> <text>\n       jpdict list <store>\n       jpdict eval <store> <dataset.jsonl> [--output <report.json>] [--frequency <frequency.zip>]".into()),
    }
    Ok(())
}

fn print_eval_summary(report: &eval::EvalReport) {
    println!(
        "SDK {} ({}, {}/{}) | cases: {} (docs: {}) | dataset_sha256: {}",
        report.metadata.sdk_version,
        report.metadata.build_profile,
        report.metadata.os,
        report.metadata.arch,
        report.metadata.total_cases,
        report.metadata.total_documents,
        report.metadata.dataset_sha256
    );
    for (code, variant) in &report.variants {
        let o = &variant.overall;
        let held = &variant.by_split["held_out"];
        println!(
            "\nVariant {code}: cold={:.3}ms warm_p50={:.3}ms warm_p95={:.3}ms mean={:.3}ms",
            variant.latency.cold_first_query_ms,
            variant.latency.warm_p50_ms,
            variant.latency.warm_p95_ms,
            variant.latency.warm_mean_ms
        );
        println!(
            "  All      (pos={}, in_dict={}, neg={}): Top-1={}/{} ({:.1}% in-dict, {:.1}% e2e) | Top-3={}/{} ({:.1}%) | Hit@5={}/{} ({:.1}%) | Recall={}/{} ({:.1}%) | Span={}/{} ({:.1}%) | FP={}/{} ({:.1}%)",
            o.positive_cases,
            o.in_dictionary_positive_cases,
            o.negative_cases,
            o.top_1_in_dict.count,
            o.top_1_in_dict.total,
            o.top_1_in_dict.rate * 100.0,
            o.top_1_all.rate * 100.0,
            o.top_3_in_dict.count,
            o.top_3_in_dict.total,
            o.top_3_in_dict.rate * 100.0,
            o.hit_at_5_in_dict.count,
            o.hit_at_5_in_dict.total,
            o.hit_at_5_in_dict.rate * 100.0,
            o.candidate_recall_in_dict.count,
            o.candidate_recall_in_dict.total,
            o.candidate_recall_in_dict.rate * 100.0,
            o.span_exact_match_in_dict.count,
            o.span_exact_match_in_dict.total,
            o.span_exact_match_in_dict.rate * 100.0,
            o.false_positive_rate.count,
            o.false_positive_rate.total,
            o.false_positive_rate.rate * 100.0,
        );
        println!(
            "  Held-out (pos={}, in_dict={}, neg={}): Top-1={}/{} ({:.1}% in-dict, {:.1}% e2e) | Hit@5={}/{} ({:.1}%) | Recall={}/{} ({:.1}%) | Span={}/{} ({:.1}%) | FP={}/{} ({:.1}%)",
            held.positive_cases,
            held.in_dictionary_positive_cases,
            held.negative_cases,
            held.top_1_in_dict.count,
            held.top_1_in_dict.total,
            held.top_1_in_dict.rate * 100.0,
            held.top_1_all.rate * 100.0,
            held.hit_at_5_in_dict.count,
            held.hit_at_5_in_dict.total,
            held.hit_at_5_in_dict.rate * 100.0,
            held.candidate_recall_in_dict.count,
            held.candidate_recall_in_dict.total,
            held.candidate_recall_in_dict.rate * 100.0,
            held.span_exact_match_in_dict.count,
            held.span_exact_match_in_dict.total,
            held.span_exact_match_in_dict.rate * 100.0,
            held.false_positive_rate.count,
            held.false_positive_rate.total,
            held.false_positive_rate.rate * 100.0,
        );
        println!(
            "  Failure buckets (All): missing_entry={} wrong_span={} missing_candidate={} ranking_error={}",
            o.failure_buckets.missing_entry,
            o.failure_buckets.wrong_span,
            o.failure_buckets.missing_candidate,
            o.failure_buckets.ranking_error
        );
    }
    println!("\nPaired comparisons:");
    for cmp in &report.paired_comparisons {
        println!(
            "  {} -> {} ({}, docs={}): ΔTop-1={:+.1}% [{:+.1}%, {:+.1}%] (+{}/-{}) | ΔRecall={:+.1}% [{:+.1}%, {:+.1}%] | ΔFP={:+.1}% (+{}/-{})",
            cmp.baseline.code(),
            cmp.candidate.code(),
            cmp.scope,
            cmp.document_clusters,
            cmp.top_1_in_dict.delta_rate * 100.0,
            cmp.top_1_in_dict.bootstrap_ci_95[0] * 100.0,
            cmp.top_1_in_dict.bootstrap_ci_95[1] * 100.0,
            cmp.top_1_in_dict.improved_cases,
            cmp.top_1_in_dict.regressed_cases,
            cmp.candidate_recall_in_dict.delta_rate * 100.0,
            cmp.candidate_recall_in_dict.bootstrap_ci_95[0] * 100.0,
            cmp.candidate_recall_in_dict.bootstrap_ci_95[1] * 100.0,
            cmp.false_positive_rate.delta_rate * 100.0,
            cmp.false_positive_rate.improved_cases,
            cmp.false_positive_rate.regressed_cases,
        );
    }
}

fn print_japanese(
    session: &mut LookupSession,
    text: &str,
    result: &JapaneseLookupResults,
) -> Result<(), Box<dyn Error>> {
    println!("\n{text}");
    if result.hits.is_empty() {
        println!("  Ничего не найдено");
    }
    for found in &result.hits {
        println!(
            "{}..{}: {} → {} [{}]",
            found.span.start().get(),
            found.span.end().get(),
            &text[found.span.range()],
            found.hit.term,
            found.hit.reading
        );
        for step in &found.normalizations {
            println!("    {} → {} ({:?})", step.from, step.to, step.rule);
        }
        for step in &found.transformations {
            println!(
                "    {} → {} ({:?}, {})",
                step.from,
                step.to,
                step.inflection,
                step.required_class.dictionary_rule()
            );
        }
        for meaning in session.load_article(&found.hit.entry)?.meanings()? {
            println!("  • {meaning}");
        }
        print_paths(session, &found.hit.term, &found.form_of)?;
    }
    if result.truncated() {
        println!("  Поиск ограничен: {:?}", result.limits_reached);
    }
    Ok(())
}

fn print_resolution(session: &mut LookupSession, hit: &LookupHit) -> Result<(), Box<dyn Error>> {
    println!("{} [{}]", hit.term, hit.reading);
    for meaning in session.load_article(&hit.entry)?.meanings()? {
        println!("  • {meaning}");
    }
    let start = Instant::now();
    let resolution = session.resolve_form_of(&hit.entry, &FormOfOptions::default())?;
    eprintln!(
        "FormOf {}: {:.3}ms; links: {}; targets: {}",
        hit.term,
        start.elapsed().as_secs_f64() * 1000.0,
        resolution.links_read,
        resolution.targets_followed,
    );
    print_paths(session, &hit.term, &resolution.paths)?;
    if resolution.truncated() {
        println!(
            "  Разрешение FormOf ограничено: {:?}",
            resolution.limits_reached
        );
    }
    Ok(())
}

fn print_paths(
    session: &mut LookupSession,
    source_term: &str,
    paths: &[FormOfPath],
) -> Result<(), Box<dyn Error>> {
    for path in paths {
        if !path.steps.is_empty() {
            let mut terms = vec![source_term];
            terms.extend(path.steps.iter().map(|step| step.target.term.as_str()));
            println!("  {}", terms.join(" → "));
            for step in &path.steps {
                println!(
                    "    {} [{}] ({})",
                    step.target.term,
                    step.target.reading,
                    step.link.form.rules.join(" → ")
                );
                for meaning in session.load_article(&step.target.entry)?.meanings()? {
                    println!("      • {meaning}");
                }
            }
        }
        match &path.outcome {
            FormOfOutcome::Terminal => {}
            FormOfOutcome::MissingTarget(link) => println!(
                "    Не найдена цель: {:?} ({})",
                link.form.term,
                link.form.rules.join(" → ")
            ),
            FormOfOutcome::Cycle => println!("    Цикл: переход остановлен"),
            FormOfOutcome::DepthLimit(link) => println!(
                "    Лимит глубины: не выполнен переход к {}",
                link.form.term
            ),
            FormOfOutcome::LinkLimit(entry) => println!(
                "    Лимит ссылок: не все связи статьи {} проверены",
                entry.id().get()
            ),
            FormOfOutcome::TargetLimit(link) => println!(
                "    Лимит целей: не все совпадения для {} проверены",
                link.form.term
            ),
            _ => println!("    Неизвестный статус разрешения ссылки"),
        }
    }
    Ok(())
}
