//! Resolve without reading article bodies, load a single word or subset, and detach a resolution.
//! Compiles in a reader-only build (`--no-default-features`).
//!
//! Usage: `cargo run --no-default-features --example lazy_loading -- <store-dir>`

use std::{env, error::Error};
use tachibana::{CancellationToken, Engine};

fn main() -> Result<(), Box<dyn Error>> {
    let store = env::args()
        .nth(1)
        .ok_or("usage: lazy_loading <store-dir>")?;

    let session = Engine::open(store)?.session()?;
    let text = "日本語を習っている。";

    // Resolve selects words and entries while keeping article bodies unread.
    let result = session.at_utf8(text, 12).max_words(10).resolve()?;
    for word in result.words() {
        println!(
            "{} [{}] ({} entries)",
            word.term(),
            word.reading(),
            word.entries().len()
        );
    }

    // Load only the leading word.
    if let Some(first) = result.first() {
        let loaded = first.load()?;
        println!("Loaded leading word: {} sections", loaded.sections().len());
    }

    // Load a subset in resolution order, collapsing duplicates and preserving the original highlight.
    let selected_ids: Vec<_> = result.words().iter().take(2).map(|w| w.id()).collect();
    let subset = result.load_selected(&selected_ids)?;
    println!(
        "Loaded {} selected words (highlight={:?})",
        subset.words().len(),
        subset.highlight()
    );

    // Detach the selection to outlive the borrow, then reload against a compatible session.
    let saved = result.into_owned();
    let cancel = CancellationToken::default();
    let reloaded = session.load_selected_with_cancellation(&saved, &selected_ids, &cancel)?;
    println!(
        "Reloaded {} words from owned resolution",
        reloaded.words().len()
    );
    Ok(())
}
