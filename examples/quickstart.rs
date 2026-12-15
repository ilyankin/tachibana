//! Import a Yomitan ZIP into a SQLite installation and load dictionary words at a UTF-16 offset.
//!
//! Usage: `cargo run --example quickstart -- <dictionary.zip> <store-dir>`

use std::{env, error::Error};
use tachibana::{Catalog, Engine, ImportOptions};

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = env::args().skip(1);
    let archive = args
        .next()
        .ok_or("usage: quickstart <dictionary.zip> <store-dir>")?;
    let store = args
        .next()
        .ok_or("usage: quickstart <dictionary.zip> <store-dir>")?;

    // Install once; subsequent processes only need Engine::open and a session.
    Catalog::open(&store)?.import_file(&archive, &ImportOptions::default())?;

    let session = Engine::open(&store)?.session()?;
    let text = "日本語を習っている。";
    let loaded = session.at_utf16(text, 4).load()?;

    if let Some(highlight) = loaded.highlight() {
        println!("Highlight: {}", &text[highlight.range()]);
    }
    if let Some(entry) = loaded.first() {
        println!("{} [{}]", entry.word().term(), entry.word().reading());
        for section in entry.sections() {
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
