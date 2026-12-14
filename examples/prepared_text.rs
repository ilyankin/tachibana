//! Prepare a passage once to reuse coordinate maps and morphological analysis across repeated taps.
//! Compiles in a reader-only build (`--no-default-features`).
//!
//! Usage: `cargo run --no-default-features --example prepared_text -- <store-dir>`

use std::{env, error::Error};
use tachibana::{Engine, Error as TachibanaError};

fn main() -> Result<(), Box<dyn Error>> {
    let store = env::args()
        .nth(1)
        .ok_or("usage: prepared_text <store-dir>")?;

    let session = Engine::open(store)?.session()?;
    let passage = "🍡日本語を習っている。";
    let document = session.prepare(passage)?;

    // Coordinate indexing and any analyzer tokens are reused across taps on the same document.
    for utf16_offset in [2, 6] {
        let popup = document.at_utf16(utf16_offset).max_words(3).load_cards()?;
        let terms: Vec<_> = popup.cards().iter().map(|c| c.word().term()).collect();
        println!("UTF-16 offset {utf16_offset}: {terms:?}");
    }

    match document.tokens() {
        Ok(tokens) => println!("Analyzer tokens: {}", tokens.len()),
        Err(TachibanaError::ContextUnavailable) => println!("No analyzer attached"),
        Err(err) => return Err(err.into()),
    }
    Ok(())
}
