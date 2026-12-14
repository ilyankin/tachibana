//! Whole-text search modes (exact, inflected, extended) and low-level `tachibana::search` operations.
//! Compiles in a reader-only build (`--no-default-features`).
//!
//! Usage: `cargo run --no-default-features --example morphology -- <store-dir>`

use std::{env, error::Error};
use tachibana::{
    CancellationToken, Engine, MatchMode,
    search::{FormOfOptions, FormOfOutcome, JapaneseLookupOptions},
};

fn main() -> Result<(), Box<dyn Error>> {
    let store = env::args().nth(1).ok_or("usage: morphology <store-dir>")?;

    let session = Engine::open(store)?.session()?;

    let exact = session.search("食べる").exact().resolve()?;
    println!("Exact matches: {}", exact.words().len());

    let inflected = session
        .search("食べました")
        .matching(MatchMode::Inflected)
        .resolve()?;
    if let Some(word) = inflected.first() {
        let hit = word.entries()[0].evidence()[0].hit();
        println!(
            "Inflected: {} [{}] via {:?}",
            word.term(),
            word.reading(),
            hit.transformations
        );
    }

    let extended = session.search("ﾈｺ").resolve()?;
    println!("Extended (default) matches: {}", extended.words().len());

    // Low-level retrieval and explicit FormOf traversal live under `tachibana::search`.
    let cancel = CancellationToken::default();
    let low_level = session.lookup_japanese(
        "食べさせられなかった",
        &JapaneseLookupOptions::extended(),
        &cancel,
    )?;
    if let Some(hit) = low_level.hits.first() {
        let links = session.resolve_form_of(&hit.hit.entry, &FormOfOptions::default(), &cancel)?;
        let terminals = links
            .paths
            .iter()
            .filter(|path| matches!(path.outcome, FormOfOutcome::Terminal))
            .count();
        println!(
            "Low-level top hit: {} ({terminals} terminal FormOf paths)",
            hit.hit.term
        );
    }
    Ok(())
}
