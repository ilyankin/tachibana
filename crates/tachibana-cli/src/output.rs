use super::{
    CliError,
    args::Format,
    commands::{self, AnalysisResult, CommandOutput, ReaderResult},
};
use serde::Serialize;
use serde_json::{Value, json};
use std::io::{self, Write};
use tachibana::{TermEntry, contract::*, eval, search::JapaneseLookupLimit};

#[derive(Serialize)]
struct JsonOutput<'a> {
    schema_version: u32,
    #[serde(flatten)]
    output: &'a CommandOutput,
}

pub(crate) fn write(
    output: &mut impl Write,
    format: Format,
    result: &CommandOutput,
    unit: CoordinateUnit,
) -> Result<(), CliError> {
    if format == Format::Json {
        serde_json::to_writer_pretty(
            &mut *output,
            &JsonOutput {
                schema_version: CONTRACT_SCHEMA_VERSION,
                output: result,
            },
        )?;
        writeln!(output)?;
        return Ok(());
    }
    let mut escaped = super::terminal::Writer::new(output);
    let output = &mut escaped;
    if unit == CoordinateUnit::Utf16CodeUnits {
        writeln!(output, "Range units: UTF-16")?;
    }
    match result {
        CommandOutput::Verify { snapshots } => writeln!(output, "Snapshots verified: {snapshots}")?,
        CommandOutput::Import(info) => {
            writeln!(output, "{}", info.title)?;
            writeln!(output, "dictionary_id: {}", info.dictionary_id)?;
            writeln!(output, "snapshot_id: {}", info.snapshot_id)?;
            writeln!(
                output,
                "entries: {}; FormOf: {}; resources: {}",
                info.entry_count, info.form_of_count, info.resource_count
            )?;
            writeln!(output, "source_sha256: {}", info.source_sha256)?;
            if !info.uninterpreted_banks.is_empty() {
                writeln!(
                    output,
                    "preserved without interpretation: {}",
                    info.uninterpreted_banks.join(", ")
                )?;
            }
        }
        CommandOutput::List(dictionaries) => {
            for info in dictionaries {
                writeln!(
                    output,
                    "{} | {} | {} | {} entries",
                    info.dictionary_id, info.snapshot_id, info.title, info.entry_count
                )?;
            }
        }
        CommandOutput::Lookup(results) => {
            for result in results {
                writeln!(output, "\n{}", result.query)?;
                if result.response.hits.is_empty() {
                    writeln!(output, "  No matches found")?;
                }
                for article in &result.articles {
                    writeln!(
                        output,
                        "{} [{}] #{}",
                        article.term, article.reading, article.sequence
                    )?;
                    article_text(output, article, "  ")?;
                    for gloss in &article.glossary {
                        if let GlossaryItem::FormOf { term, rules } = gloss {
                            writeln!(output, "  → {term} ({})", rules.join(" → "))?;
                        }
                    }
                }
                if result.response.truncated {
                    writeln!(output, "  Results limited to 20 matches")?;
                }
            }
        }
        CommandOutput::Search(results) => {
            for result in results {
                japanese(
                    output,
                    JapaneseView {
                        text: &result.text,
                        hits: &result.response.hits,
                        limits_reached: &result.response.limits_reached,
                        articles: &result.articles,
                    },
                    unit,
                )?;
            }
        }
        CommandOutput::SearchAt(result) => japanese(
            output,
            JapaneseView {
                text: &result.text,
                hits: &result.response.hits,
                limits_reached: &result.response.limits_reached,
                articles: &result.articles,
            },
            unit,
        )?,
        CommandOutput::At(result) => {
            if result.response.hits.is_empty() {
                writeln!(output, "No matches found")?;
            }
            for found in &result.response.hits {
                hit(output, &result.text, found.span, &found.hit, unit)?;
                article_text(output, article(&result.articles, &found.hit.entry)?, "  ")?;
            }
            if !result.response.limits_reached.is_empty() {
                writeln!(
                    output,
                    "Search limits reached: {}",
                    codes(
                        result
                            .response
                            .limits_reached
                            .iter()
                            .map(|code| code.as_str())
                    )
                )?;
            }
        }
        CommandOutput::Resolve(results) => {
            for result in results {
                writeln!(output, "\n{}", result.query)?;
                if result.response.hits.is_empty() {
                    writeln!(output, "  No matches found")?;
                }
                for (hit, resolution) in result.response.hits.iter().zip(&result.resolutions) {
                    writeln!(output, "{} [{}]", hit.term, hit.reading)?;
                    article_text(output, article(&result.articles, &hit.entry)?, "  ")?;
                    paths(output, &hit.term, &resolution.paths, &result.articles)?;
                    if !resolution.limits_reached.is_empty() {
                        writeln!(
                            output,
                            "  FormOf resolution limits reached: {}",
                            codes(resolution.limits_reached.iter().map(|code| code.as_str()))
                        )?;
                    }
                }
                if result.response.truncated {
                    writeln!(output, "  Initial results limited to 20 matches")?;
                }
            }
        }
        CommandOutput::Analyze(result) => analysis(output, result)?,
        CommandOutput::Reader(result) => reader(output, result, unit)?,
        CommandOutput::EvalCards(report) => write_cards_summary(output, report)?,
        CommandOutput::Eval(report) => write_eval_summary(output, report)?,
    }
    Ok(())
}

fn reader(
    output: &mut impl Write,
    result: &ReaderResult,
    unit: CoordinateUnit,
) -> Result<(), CliError> {
    let text = &result.text;
    let response = &result.response;
    let decision = &response.decision;
    writeln!(output, "\n{text}")?;
    let shown = |span: DualSpan| {
        format!(
            "{}..{} «{}»",
            display_span(span, unit).start,
            display_span(span, unit).end,
            &text[span.utf8.start as usize..span.utf8.end as usize]
        )
    };
    match decision.highlight {
        Some(span) => writeln!(output, "highlight: {}", shown(span))?,
        None => writeln!(output, "  No matches found")?,
    }
    for (index, card) in response.cards.iter().enumerate() {
        let tags: Vec<String> = card
            .term_tags
            .iter()
            .map(|tag| {
                if tag.category.is_empty() {
                    tag.name.clone()
                } else {
                    format!("{}[{}]", tag.name, tag.category)
                }
            })
            .collect();
        writeln!(
            output,
            "\n#{} {} [{}] {}{}",
            index + 1,
            card.word.term,
            card.word.reading,
            shown(card.word.span),
            if tags.is_empty() {
                String::new()
            } else {
                format!("  tags: {}", tags.join(" "))
            }
        )?;
        if let Some(first) = card.word.hits.first() {
            for step in &first.normalizations {
                writeln!(
                    output,
                    "    {} → {} ({})",
                    step.from,
                    step.to,
                    step.rule.as_str()
                )?;
            }
            for step in &first.transformations {
                writeln!(
                    output,
                    "    {} → {} ({}, {})",
                    step.from,
                    step.to,
                    step.inflection.as_str(),
                    step.required_class.dictionary_rule()
                )?;
            }
        }
        if !card.meta.frequencies.is_empty() {
            let frequencies: Vec<String> = card
                .meta
                .frequencies
                .iter()
                .map(|frequency| format!("{}: {}", frequency.source.title, frequency.display))
                .collect();
            writeln!(output, "    frequency: {}", frequencies.join("; "))?;
        }
        for section in &card.sections {
            writeln!(
                output,
                "  {} (articles: {})",
                section.title,
                section.articles.len()
            )?;
            for article in &section.articles {
                article_text(output, article, "    ")?;
            }
        }
    }
    if let Some(token) = &decision.token {
        let tags: Vec<String> = token
            .tags
            .iter()
            .map(|tag| format!("{}[{}]", tag.name, tag.category))
            .collect();
        writeln!(
            output,
            "\nanalyzer token: {} | lemma {} | tags: {}{}",
            shown(token.span),
            token.lemma,
            tags.join(" "),
            if token.oov { " | oov" } else { "" }
        )?;
    }
    writeln!(
        output,
        "outcome: {}; context: {}",
        decision.outcome, decision.context_status
    )?;
    if result.budgets.word_cap_reached {
        writeln!(
            output,
            "Word cap reached: {}",
            result
                .budgets
                .word_cap
                .map_or_else(|| "MaxWords".to_owned(), |cap| format!("{cap} (MaxWords)"))
        )?;
    }
    if !result.budgets.retrieval_limits_reached.is_empty() {
        writeln!(
            output,
            "Retrieval hit budgets reached: [{}]",
            result.budgets.retrieval_limits_reached.join(", ")
        )?;
    }
    if let Some(diagnostics) = &result.diagnostics {
        writeln!(
            output,
            "\ndiagnostics: direct_hits={}; pre_filter_groups={}; events={}",
            diagnostics.direct_hits,
            diagnostics.pre_filter_groups.len(),
            diagnostics.events.len()
        )?;
        for event in &diagnostics.events {
            write!(output, "  [{}] {}", event.stage, event.reason)?;
            if let Some(term) = &event.term {
                write!(output, " {term}")?;
            }
            if let Some(span) = event.new_span.or(event.old_span) {
                write!(output, " {}", shown(span))?;
            }
            if let (Some(old), Some(new)) = (event.old_rank, event.new_rank) {
                write!(output, " rank {old}->{new}")?;
            } else if let Some(new) = event.new_rank {
                write!(output, " rank {new}")?;
            }
            writeln!(output)?;
        }
    }
    Ok(())
}

fn analysis(output: &mut impl Write, result: &AnalysisResult) -> Result<(), CliError> {
    writeln!(output, "{}", result.text)?;
    if result.tokens.is_empty() {
        writeln!(output, "  No tokens found")?;
    }
    for token in &result.tokens {
        token_line(output, "  ", token)?;
        for unit in result.units.iter().filter(|unit| unit.parent == token.span) {
            for part in &unit.tokens {
                token_line(output, &format!("      {} ", unit.mode), part)?;
            }
        }
    }
    Ok(())
}

fn token_line(
    output: &mut impl Write,
    indent: &str,
    token: &commands::TokenView,
) -> Result<(), CliError> {
    let mut notes = Vec::new();
    if token.oov {
        notes.push("oov");
    }
    if token.inflected {
        notes.push("inflected form");
    }
    writeln!(
        output,
        "{indent}{}..{} {} | lemma {} | normalized {} | reading {} | {}{}",
        token.span.utf8.start,
        token.span.utf8.end,
        token.surface,
        token.lemma,
        token.normalized,
        if token.reading.is_empty() {
            "—"
        } else {
            &token.reading
        },
        token.pos.join(","),
        if notes.is_empty() {
            String::new()
        } else {
            format!(" | {}", notes.join(", "))
        }
    )?;
    Ok(())
}

fn japanese(
    output: &mut impl Write,
    result: JapaneseView<'_>,
    unit: CoordinateUnit,
) -> Result<(), CliError> {
    writeln!(output, "\n{}", result.text)?;
    if result.hits.is_empty() {
        writeln!(output, "  No matches found")?;
    }
    for found in result.hits {
        hit(output, result.text, found.span, &found.hit, unit)?;
        for step in &found.normalizations {
            writeln!(
                output,
                "    {} → {} ({})",
                step.from,
                step.to,
                step.rule.as_str()
            )?;
        }
        for step in &found.transformations {
            writeln!(
                output,
                "    {} → {} ({}, {})",
                step.from,
                step.to,
                step.inflection.as_str(),
                step.required_class.dictionary_rule()
            )?;
        }
        article_text(output, article(result.articles, &found.hit.entry)?, "  ")?;
        paths(output, &found.hit.term, &found.form_of, result.articles)?;
    }
    if !result.limits_reached.is_empty() {
        writeln!(
            output,
            "  Search limits reached: {}",
            codes(result.limits_reached.iter().map(|code| code.as_str()))
        )?;
    }
    Ok(())
}

/// What `japanese` prints of a query or a position result.
struct JapaneseView<'a> {
    text: &'a str,
    hits: &'a [JapaneseLookupHit],
    limits_reached: &'a [JapaneseLookupLimit],
    articles: &'a [Article],
}

fn hit(
    output: &mut impl Write,
    text: &str,
    span: DualSpan,
    hit: &LookupHit,
    unit: CoordinateUnit,
) -> Result<(), CliError> {
    let utf8 = span.utf8;
    let span = display_span(span, unit);
    writeln!(
        output,
        "{}..{}: {} → {} [{}]",
        span.start,
        span.end,
        &text[utf8.start as usize..utf8.end as usize],
        hit.term,
        hit.reading
    )?;
    Ok(())
}

fn article<'a>(articles: &'a [Article], reference: &EntryRef) -> Result<&'a Article, CliError> {
    articles
        .iter()
        .find(|article| &article.entry == reference)
        .ok_or_else(|| CliError {
            code: "CorruptData",
            message: "lookup response is missing an article".to_owned(),
            request_id: None,
        })
}

fn article_text(output: &mut impl Write, article: &Article, indent: &str) -> Result<(), CliError> {
    let text = article_record(article)?.glossary_summary()?;
    for meaning in text {
        writeln!(output, "{indent}• {meaning}")?;
    }
    Ok(())
}

/// The term row of an article, rebuilt from its fields: the summary reads the glossary only.
fn article_record(article: &Article) -> Result<TermEntry, CliError> {
    let glossary = article
        .glossary
        .iter()
        .map(|item| match item {
            GlossaryItem::Text { text } => Ok(Value::String(text.clone())),
            GlossaryItem::StructuredContent { raw_json }
            | GlossaryItem::Image { raw_json, .. }
            | GlossaryItem::Unknown { raw_json } => serde_json::from_str(raw_json),
            GlossaryItem::FormOf { term, rules } => Ok(json!([term, rules])),
            _ => Ok(Value::Null),
        })
        .collect::<Result<Vec<Value>, _>>()?;
    Ok(serde_json::from_value(json!([
        article.term,
        article.reading,
        (!article.definition_tags.is_empty()).then(|| article.definition_tags.join(" ")),
        article.rules.join(" "),
        // The summary does not read the score, and a Value cannot hold a score outside f64.
        0,
        glossary,
        article.sequence,
        article.term_tags.join(" "),
    ]))?)
}

fn paths(
    output: &mut impl Write,
    source_term: &str,
    paths: &[FormOfPath],
    articles: &[Article],
) -> Result<(), CliError> {
    for path in paths {
        if !path.steps.is_empty() {
            let mut terms = vec![source_term];
            terms.extend(path.steps.iter().map(|step| step.target.term.as_str()));
            writeln!(output, "  {}", terms.join(" → "))?;
            for step in &path.steps {
                writeln!(
                    output,
                    "    {} [{}] ({})",
                    step.target.term,
                    step.target.reading,
                    step.link.rules.join(" → ")
                )?;
                article_text(output, article(articles, &step.target.entry)?, "      ")?;
            }
        }
        match &path.outcome {
            FormOfOutcome::Terminal => {}
            FormOfOutcome::MissingTarget { link } => writeln!(
                output,
                "    Target not found: {:?} ({})",
                link.term,
                link.rules.join(" → ")
            )?,
            FormOfOutcome::Cycle => writeln!(output, "    Link traversal stopped at a cycle")?,
            FormOfOutcome::DepthLimit { link } => writeln!(
                output,
                "    Depth limit reached before following the link to {}",
                link.term
            )?,
            FormOfOutcome::LinkLimit { source } => writeln!(
                output,
                "    Link limit reached while checking links from article {}",
                source.entry_id
            )?,
            FormOfOutcome::TargetLimit { link } => writeln!(
                output,
                "    Target limit reached while checking matches for {}",
                link.term
            )?,
            _ => writeln!(output, "    Link traversal stopped")?,
        }
    }
    Ok(())
}

fn codes(names: impl Iterator<Item = &'static str>) -> String {
    format!("[{}]", names.collect::<Vec<_>>().join(", "))
}

fn write_eval_summary(output: &mut impl Write, report: &eval::EvalReport) -> io::Result<()> {
    writeln!(
        output,
        "SDK {} ({}, {}/{}) | cases: {} (docs: {}) | dataset_sha256: {}",
        report.metadata.sdk_version,
        report.metadata.build_profile,
        report.metadata.os,
        report.metadata.arch,
        report.metadata.total_cases,
        report.metadata.total_documents,
        report.metadata.dataset_sha256
    )?;
    writeln!(
        output,
        "commit: {} | dirty: {} | target: {} | features: {}",
        report.metadata.sdk_commit.as_deref().unwrap_or("unknown"),
        report
            .metadata
            .sdk_dirty
            .map_or("unknown", |dirty| if dirty { "true" } else { "false" }),
        report.metadata.target,
        report.metadata.build_features.join(", ")
    )?;
    writeln!(
        output,
        "{} | opt-level: {} | debug: {}",
        report.metadata.rustc, report.metadata.opt_level, report.metadata.debug_info
    )?;
    for (code, variant) in &report.variants {
        let o = &variant.overall;
        let held = &variant.by_split["held_out"];
        writeln!(
            output,
            "\nVariant {code}: cold={:.3}ms warm_p50={:.3}ms warm_p95={:.3}ms mean={:.3}ms",
            variant.latency.cold_first_query_ms,
            variant.latency.warm_p50_ms,
            variant.latency.warm_p95_ms,
            variant.latency.warm_mean_ms
        )?;
        writeln!(
            output,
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
        )?;
        writeln!(
            output,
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
        )?;
        writeln!(
            output,
            "  Failure buckets (All): missing_entry={} wrong_span={} missing_candidate={} ranking_error={}",
            o.failure_buckets.missing_entry,
            o.failure_buckets.wrong_span,
            o.failure_buckets.missing_candidate,
            o.failure_buckets.ranking_error
        )?;
    }
    writeln!(output, "\nPaired comparisons:")?;
    for cmp in &report.paired_comparisons {
        writeln!(
            output,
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
        )?;
    }
    Ok(())
}

fn display_span(span: DualSpan, unit: CoordinateUnit) -> Span {
    match unit {
        CoordinateUnit::Utf8Bytes => span.utf8,
        CoordinateUnit::Utf16CodeUnits => span.utf16,
    }
}

fn write_cards_summary(output: &mut impl Write, report: &eval::cards::Report) -> io::Result<()> {
    let fraction = |r: eval::CountAndRate| {
        if r.total == 0 {
            "n/a".to_owned()
        } else {
            format!("{}/{}", r.count, r.total)
        }
    };
    writeln!(
        output,
        "Reader cards | dataset {} | excluded {}",
        report.metadata.dataset_sha256,
        report.excluded_ids.len()
    )?;
    if let Some(measured) = report.measured_call.as_deref().or_else(|| {
        report
            .native_v2
            .as_ref()
            .and_then(|n| n.measured_call.as_deref())
    }) {
        writeln!(output, "Measured {measured}")?;
    }
    let (variants, previous) = if let Some(native) = &report.native_v2 {
        (&native.variants, &native.previous)
    } else {
        (&report.variants, &report.previous)
    };
    for (name, variant) in variants {
        writeln!(
            output,
            "{name} | first {:.3} ms | warm p50 {:.3} ms | p95 {:.3} ms",
            variant.latency.cold_first_query_ms,
            variant.latency.warm_p50_ms,
            variant.latency.warm_p95_ms
        )?;
        for (split, m) in &variant.by_split {
            writeln!(
                output,
                "  {split:?} | words@1 {} | cards@1 {} | cards@3 {} | recall {} | span {} | highlight {} | FP {}",
                fraction(m.word_top_1),
                fraction(m.card_top_1),
                fraction(m.card_top_3),
                fraction(m.card_recall),
                fraction(m.card_span),
                fraction(m.highlight_span),
                fraction(m.false_positive)
            )?;
            writeln!(
                output,
                "    hit recall {} | span hidden by grouping {} | article@1 {} | forbidden {} | repeated row@1 {}",
                fraction(m.hit_recall),
                fraction(m.grouped_span_miss),
                fraction(m.article_top_1),
                fraction(m.forbidden_hit),
                fraction(m.repeated_article_top_1)
            )?;
            writeln!(
                output,
                "    incorrect empty {} | correct empty {} | recovered {} | lost {} | gaps {} | sense {} | spelling {} | character span {}",
                fraction(m.incorrect_empty),
                fraction(m.correct_empty),
                fraction(m.recovered),
                fraction(m.lost),
                m.coverage_gaps,
                fraction(m.sense_top_1),
                fraction(m.spelling_top_1),
                fraction(m.all_character_span)
            )?;
        }
    }
    if let Some(native) = &report.native_v2 {
        for (name, variant) in &native.variants {
            writeln!(
                output,
                "{name} reference v1 | words@1 {} | cards@1 {} | replay divergences (v1/v2) {}/{}",
                fraction(report.variants[name].overall.word_top_1),
                fraction(report.variants[name].overall.card_top_1),
                report.variants[name].overall.replay_divergences,
                variant.overall.replay_divergences
            )?;
        }
    }
    for comparison in previous {
        writeln!(
            output,
            "{} {:?} vs previous | cards@1 +{} -{} | negatives +{} -{}",
            comparison.variant,
            comparison.split,
            comparison.card_top_1.improved.len(),
            comparison.card_top_1.regressed.len(),
            comparison.negative_correct.improved.len(),
            comparison.negative_correct.regressed.len()
        )?;
    }
    Ok(())
}
