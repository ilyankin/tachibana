//! Reproduce analyzer evidence for the WSD pilot without assigning sense labels.

#[cfg(feature = "sudachi")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use jp_dictionary::{AnalyzedToken, ContextAnalyzer, SudachiAnalyzer};
    use serde_json::json;
    use sha2::{Digest, Sha256};
    let path = std::env::args().nth(1).ok_or("expected system.dic path")?;
    let analyzer = SudachiAnalyzer::open(&path)?;
    let token = |t: &AnalyzedToken| json!({"surface":t.surface, "lemma":t.lemma, "normalized":t.normalized, "pos":t.pos, "span_utf8":[t.span.start().get(),t.span.end().get()], "oov":t.oov});
    let mut cases = Vec::new();
    for text in [
        "じかんがたつ",
        "ともだちにあう",
        "事故に遭う",
        "手紙を書く",
        "礼儀を欠く",
        "😀国家公務員です",
    ] {
        let analysis = analyzer.analyze_with_units(text)?;
        assert_eq!(analyzer.analyze(text)?, analysis.tokens);
        cases.push(json!({"text":text, "tokens":analysis.tokens.iter().map(token).collect::<Vec<_>>(), "units":analysis.units.iter().map(|unit| json!({"parent_utf8":[unit.parent.start().get(),unit.parent.end().get()], "mode":format!("{:?}",unit.mode), "tokens":unit.tokens.iter().map(token).collect::<Vec<_>>() })).collect::<Vec<_>>() }));
    }
    println!(
        "{}",
        serde_json::to_string_pretty(
            &json!({"dictionary_sha256": Sha256::digest(std::fs::read(path)?).iter().map(|b| format!("{b:02x}")).collect::<String>(), "status":"diagnostic evidence; no human sense labels", "cases":cases})
        )?
    );
    Ok(())
}

#[cfg(not(feature = "sudachi"))]
fn main() {
    eprintln!("requires --features sudachi");
    std::process::exit(1);
}
