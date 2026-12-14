//! Tap lookup in an existing installation with ruby annotations and outcome handling.
//! Compiles in a reader-only build (`--no-default-features`).
//!
//! Usage: `cargo run --no-default-features --example reader -- <store-dir>`

use std::{env, error::Error};
use tachibana::{ContextMode, Engine, LookupOutcome, Ruby, Utf8Span};

fn main() -> Result<(), Box<dyn Error>> {
    let store = env::args().nth(1).ok_or("usage: reader <store-dir>")?;

    let session = Engine::open(store)?.session()?;
    let text = "🍡皆なの前";
    let base = Utf8Span::of(text, "皆").expect("base slice belongs to text");
    let ruby = [Ruby::new(base, "みん")];

    let resolution = session
        .at_utf16(text, 2)
        .context(ContextMode::Automatic)
        .with_ruby(&ruby)
        .max_words(5)
        .resolve()?;

    println!("Context status: {:?}", resolution.context_status());
    println!("Truncated: {}", resolution.is_truncated());

    match resolution.outcome() {
        LookupOutcome::Found(found) => {
            if let Some(span) = resolution.highlight() {
                println!("Highlight: {}", &text[span.range()]);
            }
            let first = found.first().load_card()?;
            println!(
                "First: {} [{}]",
                first.word().term(),
                first.word().reading()
            );
            println!("Alternatives: {}", found.alternatives().len());
        }
        LookupOutcome::TokenOnly(token) => {
            println!("No dictionary card; analyzer token: {}", token.lemma);
        }
        LookupOutcome::NoMatch => {
            println!("No matches");
        }
        _ => {}
    }
    Ok(())
}
