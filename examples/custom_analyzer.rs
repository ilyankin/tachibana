//! Implement a custom `ContextAnalyzer` with optional nested A/B units and attach it to `Engine`.
//! Compiles in a reader-only build (`--no-default-features`).
//!
//! Usage: `cargo run --no-default-features --example custom_analyzer -- <store-dir>`

use std::{env, error::Error, sync::Arc};
use tachibana::{
    AnalysisMode, AnalyzedToken, AnalyzedUnit, ContextAnalysis, ContextAnalyzer, ContextMode,
    Engine, Error as TachibanaError, Utf8Span,
};

#[derive(Debug)]
struct StaticCompoundAnalyzer;

impl ContextAnalyzer for StaticCompoundAnalyzer {
    fn analyze(&self, text: &str) -> Result<Vec<AnalyzedToken>, TachibanaError> {
        let span = Utf8Span::new(text, 0..text.len())?;
        Ok(vec![
            AnalyzedToken::new(text, span).with_lemma(text).with_pos(
                ["名詞", "普通名詞", "*", "*", "*", "*"]
                    .map(String::from)
                    .to_vec(),
            ),
        ])
    }

    fn analyze_with_units(&self, text: &str) -> Result<ContextAnalysis, TachibanaError> {
        let tokens = self.analyze(text)?;
        let mut units = Vec::new();
        if text == "国際連合" {
            let parent = tokens[0].span;
            units.push(AnalyzedUnit::new(
                parent,
                AnalysisMode::A,
                vec![
                    AnalyzedToken::new("国際", Utf8Span::new(text, 0..6)?)
                        .with_pos(vec!["名詞".into()]),
                    AnalyzedToken::new("連合", Utf8Span::new(text, 6..12)?)
                        .with_pos(vec!["名詞".into()]),
                ],
            ));
        }
        Ok(ContextAnalysis::new(tokens).with_units(units))
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let store = env::args()
        .nth(1)
        .ok_or("usage: custom_analyzer <store-dir>")?;

    let engine = Engine::open(store)?.with_context_analyzer(Arc::new(StaticCompoundAnalyzer));
    let session = engine.session()?;

    let text = "国際連合";
    let analysis = session.analyze(text)?;
    println!(
        "Analyzed {} primary tokens, {} unit groups",
        analysis.tokens().len(),
        analysis.units().len()
    );

    let popup = session
        .at_utf8(text, 0)
        .context(ContextMode::Required)
        .load_cards()?;
    println!(
        "Status: {:?}, cards: {}",
        popup.context_status(),
        popup.cards().len()
    );
    Ok(())
}
