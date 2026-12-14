//! Import a Yomitan ZIP into a SQLite installation and load reader cards at a UTF-16 tap.
//!
//! Usage: `cargo run --example quickstart -- <dictionary.zip> <store-dir>`

use std::{env, error::Error};
use tachibana::{Engine, ImportOptions, Importer};

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = env::args().skip(1);
    let archive = args
        .next()
        .ok_or("usage: quickstart <dictionary.zip> <store-dir>")?;
    let store = args
        .next()
        .ok_or("usage: quickstart <dictionary.zip> <store-dir>")?;

    // Install once; subsequent processes only need Engine::open and a session.
    Importer::open(&store)?.import_file(&archive, &ImportOptions::default())?;

    let session = Engine::open(&store)?.session()?;
    let text = "日本語を習っている。";
    let popup = session.at_utf16(text, 4).load_cards()?;

    if let Some(highlight) = popup.highlight() {
        println!("Highlight: {}", &text[highlight.range()]);
    }
    if let Some(card) = popup.first() {
        println!("{} [{}]", card.word().term(), card.word().reading());
        for section in card.sections() {
            println!("  [{}]", section.title());
            for article in section.articles() {
                for gloss in article.body().glossary_text()? {
                    println!("    • {gloss}");
                }
            }
        }
    }
    Ok(())
}
