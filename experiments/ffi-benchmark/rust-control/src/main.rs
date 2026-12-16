//! Rust native (`LookupSession`) and contract v2 (`HostSession`) control harness and parity oracle.
#![forbid(unsafe_code)]

use std::{
    collections::BTreeMap,
    env,
    error::Error,
    fs,
    hint::black_box,
    io::{Cursor, Write},
    path::{Path, PathBuf},
    sync::Arc,
    time::Instant,
};

use ffi_bench_fixture::{
    BenchHandle, add_i64, build_bytes, build_records, build_string, checksum_bytes,
    checksum_records, checksum_string, echo_bytes, echo_records, echo_string, live_handle_count,
    noop, prebuilt_bytes, prebuilt_records, prebuilt_string,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tachibana::{
    CancellationToken, ContextAnalyzer, Engine, TermKey, Utf8Offset,
    contract::{
        AnalyzeTextRequest, ContractErrorCode, CoordinateUnit, HostCatalog, HostEngine,
        HostEngineOptions, HostSession, ImportJob, ImportRequest, JapaneseLookupAtRequest,
        LoadSelectedRequest, MetadataRequest, ResolveRequest, ResourceRequest, TagsRequest,
        TermMetaRequest,
    },
    search::JapaneseLookupOptions,
};
#[cfg(feature = "sudachi")]
use tachibana_sudachi::SudachiAnalyzer;
use tempfile::TempDir;
use zip::{ZipWriter, write::SimpleFileOptions};

#[derive(Debug, Deserialize)]
struct CasesFile {
    schema_version: u32,
    synthetic: SyntheticCases,
    reader: ReaderCases,
}

#[derive(Debug, Deserialize)]
struct SyntheticCases {
    add_i64: AddI64Case,
    string_code_points: Vec<u32>,
    byte_lengths: Vec<u32>,
    record_counts: Vec<u32>,
    handle_seed: u64,
}

#[derive(Debug, Deserialize)]
struct AddI64Case {
    a: i64,
    b: i64,
    expected: i64,
}

#[derive(Debug, Deserialize)]
struct ReaderCases {
    dictionary: DictionarySpec,
    taps: Vec<TapCase>,
    term_meta_keys: Vec<TermMetaKeySpec>,
    analyze_text: String,
    lookup_japanese_at: LookupJapaneseAtCase,
}

#[derive(Debug, Deserialize)]
struct DictionarySpec {
    title: String,
    revision: String,
    resource_path: String,
    resource_text: String,
    large_article_count: usize,
    large_article_repeat: usize,
}

#[derive(Debug, Deserialize)]
struct TapCase {
    id: String,
    text: String,
    position_utf16: u32,
    expected_resolved_utf8: u32,
    expected_resolved_utf16: u32,
    expected_highlight_utf8: Option<[u32; 2]>,
    expected_highlight_utf16: Option<[u32; 2]>,
    expected_top_term: Option<String>,
    expected_top_reading: Option<String>,
    expected_min_words: usize,
    expected_article_count: Option<usize>,
    expect_empty: bool,
}

#[derive(Debug, Deserialize)]
struct TermMetaKeySpec {
    term: String,
    reading: String,
}

#[derive(Debug, Deserialize)]
struct LookupJapaneseAtCase {
    text: String,
    position_utf16: u32,
    expected_top_term: String,
}

#[derive(Debug, Serialize)]
struct MetricSummary {
    samples: usize,
    min_ns: u64,
    p50_ns: u64,
    p95_ns: u64,
    p99_ns: u64,
    max_ns: u64,
    mean_ns: f64,
}

#[derive(Debug, Serialize)]
struct ReferenceSpan {
    utf8: [u32; 2],
    utf16: [u32; 2],
}

#[derive(Debug, Serialize)]
struct ReferenceArticle {
    content_sha256: String,
    tags: Vec<String>,
}

#[derive(Debug, Serialize)]
struct ReferenceWord {
    term: String,
    reading: String,
    matched_span: ReferenceSpan,
    article_count: usize,
    articles: Vec<ReferenceArticle>,
}

#[derive(Debug, Serialize)]
struct ReferenceTap {
    outcome: String,
    context_status: String,
    limits_reached: Vec<String>,
    resolved_position_utf8: u32,
    resolved_position_utf16: u32,
    highlight: Option<ReferenceSpan>,
    words: Vec<ReferenceWord>,
}

#[derive(Debug, Serialize)]
struct ReferenceTag {
    name: String,
    category: String,
    order: i64,
    notes: String,
    score: i64,
}

#[derive(Debug, Serialize)]
struct ReferenceTypedErrors {
    stale_resolution_code: String,
    stale_resolution_request_id: Option<u64>,
    cancelled_code: String,
    cancelled_request_id: Option<u64>,
    missing_snapshot_code: String,
    missing_snapshot_request_id: Option<u64>,
}

#[derive(Debug, Serialize)]
struct ReferenceOutput {
    schema_version: u32,
    cases_sha256: String,
    dictionary_zip_sha256: String,
    analyzer_enabled: bool,
    taps: BTreeMap<String, ReferenceTap>,
    tags: Vec<ReferenceTag>,
    resource_sha256: String,
    resource_byte_len: usize,
    term_meta_item_count: usize,
    analyze_token_count: usize,
    lookup_japanese_at_terms: Vec<String>,
    typed_errors: ReferenceTypedErrors,
}

#[derive(Debug, Serialize)]
struct MeasureOutput {
    variant: String,
    platform: String,
    arch: String,
    cases_sha256: String,
    dictionary_zip_sha256: String,
    analyzer_enabled: bool,
    analyzer_status: String,
    warmup: usize,
    iterations: usize,
    synthetic_rust: BTreeMap<String, MetricSummary>,
    rust_native_session: BTreeMap<String, MetricSummary>,
    rust_host_session: BTreeMap<String, MetricSummary>,
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for b in digest {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

fn build_benchmark_zip(spec: &DictionarySpec) -> Result<Vec<u8>, Box<dyn Error>> {
    let mut buf = Cursor::new(Vec::new());
    {
        let mut zip = ZipWriter::new(&mut buf);
        let opts =
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);

        zip.start_file("index.json", opts)?;
        let index_json = serde_json::json!({
            "title": spec.title,
            "format": 3,
            "revision": spec.revision,
            "sequenced": true
        });
        zip.write_all(serde_json::to_string(&index_json)?.as_bytes())?;

        zip.start_file("tag_bank_1.json", opts)?;
        zip.write_all(
            br#"[["v1","partOfSpeech",1,"Ichidan verb",0],["n","partOfSpeech",2,"Noun",0]]"#,
        )?;

        let mut rows: Vec<serde_json::Value> = vec![
            serde_json::json!(["食べる", "たべる", "v1", "v1", 10, ["to eat"], 1, ""]),
            serde_json::json!(["生", "なま", "n", "", 8, ["raw"], 2, ""]),
            serde_json::json!(["生", "せい", "n", "", 6, ["life"], 3, ""]),
            serde_json::json!(["葡萄", "ぶどう", "n", "", 5, ["grapes"], 4, ""]),
            serde_json::json!(["武道", "ぶどう", "n", "", 5, ["martial arts"], 5, ""]),
        ];
        for idx in 0..spec.large_article_count {
            let body = format!("{idx} {}", "猫".repeat(spec.large_article_repeat));
            rows.push(serde_json::json!([
                "猫",
                "ねこ",
                "n",
                "",
                5,
                [{"type": "structured-content", "content": {"tag": "span", "content": body}}],
                100 + idx,
                ""
            ]));
        }
        zip.start_file("term_bank_1.json", opts)?;
        zip.write_all(serde_json::to_string(&rows)?.as_bytes())?;

        zip.start_file("term_meta_bank_1.json", opts)?;
        let meta = serde_json::json!([
            ["食べる", "freq", {"reading": "たべる", "frequency": 120}],
            ["食べる", "pitch", {"reading": "たべる", "pitches": [{"position": 2}]}],
            ["猫", "freq", {"reading": "ねこ", "frequency": 450}]
        ]);
        zip.write_all(serde_json::to_string(&meta)?.as_bytes())?;

        zip.start_file(&spec.resource_path, opts)?;
        zip.write_all(spec.resource_text.as_bytes())?;

        zip.finish()?;
    }
    Ok(buf.into_inner())
}

fn summarize(mut samples: Vec<u64>) -> MetricSummary {
    samples.sort_unstable();
    let n = samples.len();
    let sum: u128 = samples.iter().map(|&v| u128::from(v)).sum();
    let pct = |num: usize, den: usize| -> u64 {
        let idx = ((n.saturating_sub(1)) * num) / den;
        samples[idx]
    };
    MetricSummary {
        samples: n,
        min_ns: samples[0],
        p50_ns: pct(50, 100),
        p95_ns: pct(95, 100),
        p99_ns: pct(99, 100),
        max_ns: samples[n - 1],
        mean_ns: (sum as f64) / (n as f64),
    }
}

fn time_op<F>(warmup: usize, iterations: usize, mut f: F) -> MetricSummary
where
    F: FnMut(),
{
    for _ in 0..warmup {
        f();
    }
    let mut samples = Vec::with_capacity(iterations);
    for _ in 0..iterations {
        let start = Instant::now();
        f();
        samples.push(start.elapsed().as_nanos() as u64);
    }
    summarize(samples)
}

fn verify_synthetic(cases: &SyntheticCases) -> Result<(), Box<dyn Error>> {
    noop();
    let sum = add_i64(cases.add_i64.a, cases.add_i64.b);
    if sum != cases.add_i64.expected {
        return Err(format!(
            "add_i64 mismatch: got {sum}, expected {}",
            cases.add_i64.expected
        )
        .into());
    }
    for &cp in &cases.string_code_points {
        let s = build_string(cp);
        if s.chars().count() != cp as usize {
            return Err(format!("string {cp} code point mismatch").into());
        }
        let echoed = echo_string(s.clone());
        if echoed != s || checksum_string(s) != checksum_string(prebuilt_string(cp)) {
            return Err(format!("string {cp} roundtrip/checksum mismatch").into());
        }
    }
    for &len in &cases.byte_lengths {
        let b = build_bytes(len);
        if b.len() != len as usize {
            return Err(format!("bytes {len} length mismatch").into());
        }
        let echoed = echo_bytes(b.clone());
        if echoed != b || checksum_bytes(b) != checksum_bytes(prebuilt_bytes(len)) {
            return Err(format!("bytes {len} roundtrip/checksum mismatch").into());
        }
    }
    for &count in &cases.record_counts {
        let r = build_records(count);
        if r.len() != count as usize {
            return Err(format!("records {count} length mismatch").into());
        }
        let echoed = echo_records(r.clone());
        if echoed != r || checksum_records(r) != checksum_records(prebuilt_records(count)) {
            return Err(format!("records {count} roundtrip/checksum mismatch").into());
        }
    }
    let before = live_handle_count();
    {
        let h = BenchHandle::new(cases.handle_seed);
        if h.value() != cases.handle_seed || live_handle_count() != before + 1 {
            return Err("BenchHandle lifecycle mismatch".into());
        }
    }
    if live_handle_count() != before {
        return Err("BenchHandle leaked after drop".into());
    }
    Ok(())
}

fn verify_reader(
    session: &HostSession,
    snapshot_id: &str,
    cases: &ReaderCases,
    tamper_span: bool,
    cases_sha256: &str,
    zip_sha256: &str,
) -> Result<ReferenceOutput, Box<dyn Error>> {
    let cancel = CancellationToken::default();
    let mut tap_refs = BTreeMap::new();

    for (idx, tap) in cases.taps.iter().enumerate() {
        let req = ResolveRequest::new(
            (idx + 1) as u64,
            tap.text.clone(),
            tap.position_utf16,
            CoordinateUnit::Utf16CodeUnits,
        );
        let mut resolved = session.resolve(&req, &cancel)?;
        if tamper_span
            && idx == 0
            && let Some(hl) = resolved.decision.highlight.as_mut()
        {
            hl.utf16.end += 1;
        }
        if resolved.decision.resolved_position.utf8 != tap.expected_resolved_utf8
            || resolved.decision.resolved_position.utf16 != tap.expected_resolved_utf16
        {
            session.release_resolution(&resolved.resolution_id)?;
            return Err(format!(
                "tap '{}' resolved_position mismatch: got utf8={} utf16={}, expected utf8={} utf16={}",
                tap.id,
                resolved.decision.resolved_position.utf8,
                resolved.decision.resolved_position.utf16,
                tap.expected_resolved_utf8,
                tap.expected_resolved_utf16
            )
            .into());
        }
        if let Some([u8s, u8e]) = tap.expected_highlight_utf8 {
            let hl = resolved
                .decision
                .highlight
                .as_ref()
                .ok_or_else(|| format!("tap '{}' missing highlight", tap.id))?;
            if hl.utf8.start != u8s || hl.utf8.end != u8e {
                session.release_resolution(&resolved.resolution_id)?;
                return Err(format!(
                    "tap '{}' utf8 highlight mismatch: got [{}, {}), expected [{u8s}, {u8e})",
                    tap.id, hl.utf8.start, hl.utf8.end
                )
                .into());
            }
        }
        if let Some([u16s, u16e]) = tap.expected_highlight_utf16 {
            let hl = resolved
                .decision
                .highlight
                .as_ref()
                .ok_or_else(|| format!("tap '{}' missing highlight", tap.id))?;
            if hl.utf16.start != u16s || hl.utf16.end != u16e {
                session.release_resolution(&resolved.resolution_id)?;
                return Err(format!(
                    "tap '{}' utf16 highlight mismatch: got [{}, {}), expected [{u16s}, {u16e})",
                    tap.id, hl.utf16.start, hl.utf16.end
                )
                .into());
            }
        }
        if tap.expect_empty {
            if !resolved.words.is_empty() {
                session.release_resolution(&resolved.resolution_id)?;
                return Err(format!("tap '{}' expected empty words", tap.id).into());
            }
        } else {
            if resolved.words.len() < tap.expected_min_words {
                session.release_resolution(&resolved.resolution_id)?;
                return Err(format!(
                    "tap '{}' expected >= {} words, got {}",
                    tap.id,
                    tap.expected_min_words,
                    resolved.words.len()
                )
                .into());
            }
            if let Some(term) = &tap.expected_top_term
                && resolved.words[0].term != *term
            {
                session.release_resolution(&resolved.resolution_id)?;
                return Err(format!(
                    "tap '{}' top term mismatch: got {}, expected {term}",
                    tap.id, resolved.words[0].term
                )
                .into());
            }
            if let Some(reading) = &tap.expected_top_reading
                && resolved.words[0].reading != *reading
            {
                session.release_resolution(&resolved.resolution_id)?;
                return Err(format!(
                    "tap '{}' top reading mismatch: got {}, expected {reading}",
                    tap.id, resolved.words[0].reading
                )
                .into());
            }
        }

        let word_ids = resolved.words.iter().map(|w| w.id.clone()).collect();
        let loaded = session.load_selected(
            &LoadSelectedRequest::new(100 + idx as u64, resolved.resolution_id.clone(), word_ids),
            &cancel,
        )?;
        session.release_resolution(&resolved.resolution_id)?;

        let eager = session.lookup_words(&req, &cancel)?;
        let loaded_details: Vec<_> = loaded.words.iter().map(|w| w.details.clone()).collect();
        if loaded_details != eager.words || loaded.decision != eager.decision {
            return Err(format!("tap '{}' lazy vs eager parity mismatch", tap.id).into());
        }
        if let Some(expected_articles) = tap.expected_article_count {
            let count: usize = eager.words[0]
                .sections
                .iter()
                .map(|s| s.articles.len())
                .sum();
            if count != expected_articles {
                return Err(format!(
                    "tap '{}' article count mismatch: got {count}, expected {expected_articles}",
                    tap.id
                )
                .into());
            }
        }
        let ref_words: Vec<ReferenceWord> = eager
            .words
            .iter()
            .map(|w| {
                let mut articles = Vec::new();
                for sec in &w.sections {
                    for art in &sec.articles {
                        let glossary_repr: Vec<String> = art
                            .glossary
                            .iter()
                            .map(|g| match g {
                                tachibana::contract::GlossaryItem::Text { text } => {
                                    format!("T:{text}")
                                }
                                tachibana::contract::GlossaryItem::StructuredContent {
                                    raw_json,
                                } => format!("S:{raw_json}"),
                                tachibana::contract::GlossaryItem::Image { path, raw_json } => {
                                    format!("I:{path}:{raw_json}")
                                }
                                tachibana::contract::GlossaryItem::FormOf { term, rules } => {
                                    format!("F:{term}:{}", rules.join(","))
                                }
                                _ => "U".to_string(),
                            })
                            .collect();
                        let mut tags = art.definition_tags.clone();
                        tags.extend(art.term_tags.iter().cloned());
                        articles.push(ReferenceArticle {
                            content_sha256: sha256_hex(glossary_repr.join("\n").as_bytes()),
                            tags,
                        });
                    }
                }
                ReferenceWord {
                    term: w.term.clone(),
                    reading: w.reading.clone(),
                    matched_span: ReferenceSpan {
                        utf8: [w.span.utf8.start, w.span.utf8.end],
                        utf16: [w.span.utf16.start, w.span.utf16.end],
                    },
                    article_count: articles.len(),
                    articles,
                }
            })
            .collect();
        tap_refs.insert(
            tap.id.clone(),
            ReferenceTap {
                outcome: eager.decision.outcome.clone(),
                context_status: eager.decision.context_status.clone(),
                limits_reached: eager.decision.limits_reached.clone(),
                resolved_position_utf8: eager.decision.resolved_position.utf8,
                resolved_position_utf16: eager.decision.resolved_position.utf16,
                highlight: eager.decision.highlight.as_ref().map(|h| ReferenceSpan {
                    utf8: [h.utf8.start, h.utf8.end],
                    utf16: [h.utf16.start, h.utf16.end],
                }),
                words: ref_words,
            },
        );
    }

    // 33rd resolution test: acquire + release 32 handles, then verify the 33rd succeeds.
    let tap0 = &cases.taps[0];
    let req0 = ResolveRequest::new(
        900,
        tap0.text.clone(),
        tap0.position_utf16,
        CoordinateUnit::Utf16CodeUnits,
    );
    let mut last_released_id = None;
    for seq in 0..33u64 {
        let mut r = req0.clone();
        r.request_id = 900 + seq;
        let res = session.resolve(&r, &cancel)?;
        session.release_resolution(&res.resolution_id)?;
        last_released_id = Some(res.resolution_id);
    }

    // Typed error parity checks: StaleResolution, Cancelled, NotFound.
    let stale_err = session
        .load_selected(
            &LoadSelectedRequest::new(950, last_released_id.unwrap(), vec![]),
            &cancel,
        )
        .expect_err("released handle must return StaleResolution");
    if stale_err.code != ContractErrorCode::StaleResolution || stale_err.request_id != Some(950) {
        return Err(format!("unexpected stale error: {stale_err:?}").into());
    }

    let cancelled_token = CancellationToken::default();
    cancelled_token.cancel();
    let mut cancelled_req = req0.clone();
    cancelled_req.request_id = 951;
    let cancelled_err = session
        .resolve(&cancelled_req, &cancelled_token)
        .expect_err("cancelled token must return Cancelled");
    if cancelled_err.code != ContractErrorCode::Cancelled || cancelled_err.request_id != Some(951) {
        return Err(format!("unexpected cancelled error: {cancelled_err:?}").into());
    }

    let missing_err = session
        .metadata(&MetadataRequest::new(952, "nonexistent-snapshot"))
        .expect_err("missing snapshot must fail");
    if missing_err.request_id != Some(952) {
        return Err(format!("unexpected missing snapshot error: {missing_err:?}").into());
    }

    let tags_resp = session.tags(&TagsRequest::new(499, snapshot_id.to_string()))?;
    let ref_tags: Vec<ReferenceTag> = tags_resp
        .tags
        .iter()
        .map(|t| ReferenceTag {
            name: t.name.clone(),
            category: t.category.clone(),
            order: t.order,
            notes: t.notes.clone(),
            score: t.score,
        })
        .collect();

    let resource = session.load_resource(&ResourceRequest::new(
        500,
        snapshot_id.to_string(),
        cases.dictionary.resource_path.clone(),
    ))?;
    let resource_bytes = resource
        .bytes
        .as_deref()
        .ok_or("missing benchmark styles.css resource")?;
    if resource_bytes != cases.dictionary.resource_text.as_bytes() {
        return Err("resource bytes mismatch".into());
    }
    let resource_sha256 = sha256_hex(resource_bytes);

    let keys: Vec<TermKey> = cases
        .term_meta_keys
        .iter()
        .map(|k| TermKey {
            term: k.term.clone(),
            reading: k.reading.clone(),
        })
        .collect();
    let term_meta = session.term_meta(&TermMetaRequest::new(501, keys))?;

    let analyze =
        session.analyze_text(&AnalyzeTextRequest::new(502, cases.analyze_text.clone()))?;
    if session.has_context_analyzer() && analyze.tokens.is_empty() {
        return Err("expected Sudachi tokens when analyzer is enabled".into());
    }

    let jp_at = session.lookup_japanese_at(&JapaneseLookupAtRequest::new(
        503,
        cases.lookup_japanese_at.text.clone(),
        cases.lookup_japanese_at.position_utf16,
        CoordinateUnit::Utf16CodeUnits,
    ))?;
    if jp_at.hits.is_empty() || jp_at.hits[0].hit.term != cases.lookup_japanese_at.expected_top_term
    {
        return Err("lookup_japanese_at mismatch".into());
    }

    Ok(ReferenceOutput {
        schema_version: 1,
        cases_sha256: cases_sha256.to_string(),
        dictionary_zip_sha256: zip_sha256.to_string(),
        analyzer_enabled: session.has_context_analyzer(),
        taps: tap_refs,
        tags: ref_tags,
        resource_sha256,
        resource_byte_len: resource_bytes.len(),
        term_meta_item_count: term_meta.items.len(),
        analyze_token_count: analyze.tokens.len(),
        lookup_japanese_at_terms: jp_at.hits.iter().map(|h| h.hit.term.clone()).collect(),
        typed_errors: ReferenceTypedErrors {
            stale_resolution_code: stale_err.code.as_str().to_string(),
            stale_resolution_request_id: stale_err.request_id,
            cancelled_code: cancelled_err.code.as_str().to_string(),
            cancelled_request_id: cancelled_err.request_id,
            missing_snapshot_code: missing_err.code.as_str().to_string(),
            missing_snapshot_request_id: missing_err.request_id,
        },
    })
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = env::args().collect();
    let mut mode = String::new();
    let mut cases_path = PathBuf::from("experiments/ffi-benchmark/fixtures/cases.json");
    let mut sudachi_path: Option<PathBuf> = None;
    let mut output_path: Option<PathBuf> = None;
    let mut reference_path: Option<PathBuf> = None;
    let mut tamper_span = false;
    let mut warmup = 100usize;
    let mut iterations = 500usize;

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--verify" => mode = "verify".into(),
            "--measure" => mode = "measure".into(),
            "--tamper-span" => tamper_span = true,
            "--cases" => {
                i += 1;
                cases_path = PathBuf::from(&args[i]);
            }
            "--sudachi" => {
                i += 1;
                sudachi_path = Some(PathBuf::from(&args[i]));
            }
            "--output" => {
                i += 1;
                output_path = Some(PathBuf::from(&args[i]));
            }
            "--write-reference" => {
                i += 1;
                reference_path = Some(PathBuf::from(&args[i]));
            }
            "--warmup" => {
                i += 1;
                warmup = args[i].parse()?;
            }
            "--iterations" => {
                i += 1;
                iterations = args[i].parse()?;
            }
            other => return Err(format!("unknown argument: {other}").into()),
        }
        i += 1;
    }

    if mode.is_empty() {
        return Err("specify --verify or --measure".into());
    }

    let cases_bytes = fs::read(&cases_path)?;
    let cases_sha256 = sha256_hex(&cases_bytes);
    let cases: CasesFile = serde_json::from_slice(&cases_bytes)?;
    if cases.schema_version != 1 {
        return Err(format!("unsupported cases schema_version {}", cases.schema_version).into());
    }

    let zip_bytes = build_benchmark_zip(&cases.reader.dictionary)?;
    let zip_sha256 = sha256_hex(&zip_bytes);

    let temp = TempDir::new()?;
    let catalog = HostCatalog::open(temp.path())?;
    let installed = catalog.import(
        Cursor::new(&zip_bytes),
        &ImportRequest::new(),
        &ImportJob::new(),
        |_| {},
    )?;
    let snapshot_id = installed.snapshot_id.clone();

    let mut native_engine = Engine::open(temp.path())?;
    let mut host_engine = HostEngine::open(temp.path(), &HostEngineOptions::default())?;
    let mut analyzer_status = "off".to_string();

    if let Some(dic) = &sudachi_path {
        #[cfg(feature = "sudachi")]
        {
            let analyzer: Arc<dyn ContextAnalyzer> = Arc::new(SudachiAnalyzer::open(dic)?);
            native_engine = native_engine.with_context_analyzer(Arc::clone(&analyzer));
            host_engine = host_engine.with_context_analyzer(analyzer);
            analyzer_status = format!("on:{}", dic.display());
        }
        #[cfg(not(feature = "sudachi"))]
        {
            let _ = dic;
            return Err("sudachi feature not compiled in".into());
        }
    }

    let native_session = native_engine.session()?;
    let host_session = host_engine.session()?;

    verify_synthetic(&cases.synthetic)?;
    let reference = verify_reader(
        &host_session,
        &snapshot_id,
        &cases.reader,
        tamper_span,
        &cases_sha256,
        &zip_sha256,
    )?;

    if let Some(ref_out) = reference_path {
        if let Some(parent) = Path::new(&ref_out).parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&ref_out, serde_json::to_string_pretty(&reference)?)?;
    }

    if mode == "verify" {
        println!(
            "rust-control VERIFY OK (cases={}, zip={}, analyzer={})",
            &cases_sha256[..12],
            &zip_sha256[..12],
            analyzer_status
        );
        return Ok(());
    }

    // --measure mode
    let mut synthetic_rust = BTreeMap::new();
    synthetic_rust.insert(
        "noop".into(),
        time_op(warmup, iterations, || {
            noop();
            black_box(());
        }),
    );
    let a = cases.synthetic.add_i64.a;
    let b = cases.synthetic.add_i64.b;
    synthetic_rust.insert(
        "add_i64".into(),
        time_op(warmup, iterations, || {
            black_box(add_i64(black_box(a), black_box(b)));
        }),
    );
    for &cp in &cases.synthetic.string_code_points {
        let s = build_string(cp);
        synthetic_rust.insert(
            format!("echo_string_{cp}"),
            time_op(warmup, iterations, || {
                black_box(echo_string(black_box(s.clone())));
            }),
        );
        synthetic_rust.insert(
            format!("checksum_string_{cp}"),
            time_op(warmup, iterations, || {
                black_box(checksum_string(black_box(s.clone())));
            }),
        );
        synthetic_rust.insert(
            format!("prebuilt_string_{cp}"),
            time_op(warmup, iterations, || {
                black_box(prebuilt_string(black_box(cp)));
            }),
        );
    }
    for &len in &cases.synthetic.byte_lengths {
        let b_in = build_bytes(len);
        let iters = if len >= 1_048_576 {
            iterations.min(200)
        } else {
            iterations
        };
        synthetic_rust.insert(
            format!("echo_bytes_{len}"),
            time_op(warmup.min(20), iters, || {
                black_box(echo_bytes(black_box(b_in.clone())));
            }),
        );
        synthetic_rust.insert(
            format!("checksum_bytes_{len}"),
            time_op(warmup.min(20), iters, || {
                black_box(checksum_bytes(black_box(b_in.clone())));
            }),
        );
        synthetic_rust.insert(
            format!("prebuilt_bytes_{len}"),
            time_op(warmup.min(20), iters, || {
                black_box(prebuilt_bytes(black_box(len)));
            }),
        );
    }
    for &count in &cases.synthetic.record_counts {
        let recs = build_records(count);
        let iters = if count >= 10_000 {
            iterations.min(100)
        } else {
            iterations
        };
        synthetic_rust.insert(
            format!("echo_records_{count}"),
            time_op(warmup.min(10), iters, || {
                black_box(echo_records(black_box(recs.clone())));
            }),
        );
        synthetic_rust.insert(
            format!("checksum_records_{count}"),
            time_op(warmup.min(10), iters, || {
                black_box(checksum_records(black_box(recs.clone())));
            }),
        );
        synthetic_rust.insert(
            format!("prebuilt_records_{count}"),
            time_op(warmup.min(10), iters, || {
                black_box(prebuilt_records(black_box(count)));
            }),
        );
    }
    let seed = cases.synthetic.handle_seed;
    synthetic_rust.insert(
        "handle_lifecycle".into(),
        time_op(warmup, iterations, || {
            let h = BenchHandle::new(black_box(seed));
            black_box(h.value());
        }),
    );

    // Native LookupSession benchmarks
    let tap = &cases.reader.taps[0];
    let mut rust_native_session = BTreeMap::new();
    rust_native_session.insert(
        "resolve".into(),
        time_op(warmup, iterations, || {
            let r = native_session
                .at_utf8(
                    black_box(&tap.text),
                    black_box(tap.expected_resolved_utf8 as usize),
                )
                .resolve()
                .unwrap();
            black_box(r.words().len());
        }),
    );
    rust_native_session.insert("load_selected".into(), {
        let mut samples = Vec::with_capacity(iterations);
        for idx in 0..(warmup + iterations) {
            let res = native_session
                .at_utf8(&tap.text, tap.expected_resolved_utf8 as usize)
                .resolve()
                .unwrap();
            let ids: Vec<_> = res.words().iter().map(|w| w.id()).collect();
            let start = Instant::now();
            let loaded = res.load_selected(&ids).unwrap();
            let elapsed = start.elapsed().as_nanos() as u64;
            black_box(loaded.words().len());
            if idx >= warmup {
                samples.push(elapsed);
            }
        }
        summarize(samples)
    });
    rust_native_session.insert(
        "lookup_words".into(),
        time_op(warmup, iterations, || {
            let loaded = native_session
                .at_utf8(
                    black_box(&tap.text),
                    black_box(tap.expected_resolved_utf8 as usize),
                )
                .load()
                .unwrap();
            black_box(loaded.words().len());
        }),
    );
    let native_cancel = CancellationToken::default();
    let native_jp_opts = JapaneseLookupOptions::default();
    let native_tap_offset = Utf8Offset::new(&tap.text, tap.expected_resolved_utf8 as usize)?;
    let native_snapshot_id = native_session
        .dictionaries()
        .next()
        .ok_or("missing installed dictionary")?
        .snapshot_id
        .clone();
    let native_term_keys: Vec<TermKey> = cases
        .reader
        .term_meta_keys
        .iter()
        .map(|k| TermKey {
            term: k.term.clone(),
            reading: k.reading.clone(),
        })
        .collect();
    rust_native_session.insert(
        "lookup_japanese_at".into(),
        time_op(warmup, iterations, || {
            let hits = native_session
                .lookup_japanese_at(
                    black_box(&tap.text),
                    black_box(native_tap_offset),
                    &native_jp_opts,
                    &native_cancel,
                )
                .unwrap();
            black_box(hits.hits.len());
        }),
    );
    rust_native_session.insert(
        "term_meta".into(),
        time_op(warmup, iterations, || {
            let meta = native_session
                .term_meta(black_box(&native_term_keys))
                .unwrap();
            black_box(meta.len());
        }),
    );
    rust_native_session.insert(
        "load_resource".into(),
        time_op(warmup, iterations, || {
            let res = native_session
                .load_resource(
                    black_box(&native_snapshot_id),
                    black_box(&cases.reader.dictionary.resource_path),
                )
                .unwrap();
            black_box(res.map(|b| b.len()));
        }),
    );

    // HostSession v2 contract benchmarks
    let cancel = CancellationToken::default();
    let resolve_req = ResolveRequest::new(
        1,
        tap.text.clone(),
        tap.position_utf16,
        CoordinateUnit::Utf16CodeUnits,
    );
    let jp_at_req = JapaneseLookupAtRequest::new(
        2,
        cases.reader.lookup_japanese_at.text.clone(),
        cases.reader.lookup_japanese_at.position_utf16,
        CoordinateUnit::Utf16CodeUnits,
    );
    let analyze_req = AnalyzeTextRequest::new(3, cases.reader.analyze_text.clone());
    let term_meta_req = TermMetaRequest::new(
        4,
        cases
            .reader
            .term_meta_keys
            .iter()
            .map(|k| TermKey {
                term: k.term.clone(),
                reading: k.reading.clone(),
            })
            .collect(),
    );
    let resource_req = ResourceRequest::new(
        5,
        snapshot_id.clone(),
        cases.reader.dictionary.resource_path.clone(),
    );

    let mut rust_host_session = BTreeMap::new();
    rust_host_session.insert("resolve".into(), {
        let mut samples = Vec::with_capacity(iterations);
        for idx in 0..(warmup + iterations) {
            let start = Instant::now();
            let res = host_session
                .resolve(black_box(&resolve_req), &cancel)
                .unwrap();
            let elapsed = start.elapsed().as_nanos() as u64;
            black_box(res.words.len());
            host_session.release_resolution(&res.resolution_id).unwrap();
            if idx >= warmup {
                samples.push(elapsed);
            }
        }
        summarize(samples)
    });
    rust_host_session.insert("load_selected".into(), {
        let mut samples = Vec::with_capacity(iterations);
        for idx in 0..(warmup + iterations) {
            let res = host_session.resolve(&resolve_req, &cancel).unwrap();
            let load_req = LoadSelectedRequest::new(
                10,
                res.resolution_id.clone(),
                res.words.iter().map(|w| w.id.clone()).collect(),
            );
            let start = Instant::now();
            let loaded = host_session
                .load_selected(black_box(&load_req), &cancel)
                .unwrap();
            let elapsed = start.elapsed().as_nanos() as u64;
            black_box(loaded.words.len());
            host_session.release_resolution(&res.resolution_id).unwrap();
            if idx >= warmup {
                samples.push(elapsed);
            }
        }
        summarize(samples)
    });
    rust_host_session.insert(
        "lookup_words".into(),
        time_op(warmup, iterations, || {
            let out = host_session
                .lookup_words(black_box(&resolve_req), &cancel)
                .unwrap();
            black_box(out.words.len());
        }),
    );
    rust_host_session.insert(
        "lookup_japanese_at".into(),
        time_op(warmup, iterations, || {
            let out = host_session
                .lookup_japanese_at(black_box(&jp_at_req))
                .unwrap();
            black_box(out.hits.len());
        }),
    );
    rust_host_session.insert(
        "analyze_text".into(),
        time_op(warmup, iterations, || {
            let out = host_session.analyze_text(black_box(&analyze_req)).unwrap();
            black_box(out.tokens.len());
        }),
    );
    rust_host_session.insert(
        "term_meta".into(),
        time_op(warmup, iterations, || {
            let out = host_session.term_meta(black_box(&term_meta_req)).unwrap();
            black_box(out.items.len());
        }),
    );
    rust_host_session.insert(
        "load_resource".into(),
        time_op(warmup, iterations, || {
            let out = host_session
                .load_resource(black_box(&resource_req))
                .unwrap();
            black_box(out.bytes.as_ref().map(Vec::len));
        }),
    );
    rust_host_session.insert(
        "tap_e2e".into(),
        time_op(warmup, iterations, || {
            let res = host_session
                .resolve(black_box(&resolve_req), &cancel)
                .unwrap();
            let load_req = LoadSelectedRequest::new(
                11,
                res.resolution_id.clone(),
                res.words.iter().map(|w| w.id.clone()).collect(),
            );
            let loaded = host_session.load_selected(&load_req, &cancel).unwrap();
            black_box(loaded.words.len());
            host_session.release_resolution(&res.resolution_id).unwrap();
        }),
    );

    let report = MeasureOutput {
        variant: "rust-control".into(),
        platform: env::consts::OS.into(),
        arch: env::consts::ARCH.into(),
        cases_sha256,
        dictionary_zip_sha256: zip_sha256,
        analyzer_enabled: host_session.has_context_analyzer(),
        analyzer_status,
        warmup,
        iterations,
        synthetic_rust,
        rust_native_session,
        rust_host_session,
    };
    let json = serde_json::to_string_pretty(&report)?;
    if let Some(out) = output_path {
        if let Some(parent) = Path::new(&out).parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&out, &json)?;
        println!("wrote {}", out.display());
    } else {
        println!("{json}");
    }
    Ok(())
}
