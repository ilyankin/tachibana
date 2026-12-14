//! Install multiple term dictionaries and a frequency archive, set dictionary order, and inspect sections.
//!
//! Usage: `cargo run --example multiple_dictionaries -- <store-dir> <dict-a.zip> <dict-b.zip> [frequency.zip]`

use std::{env, error::Error};
use tachibana::{Catalog, Engine, FrequencySource, ImportOptions};

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = env::args().skip(1);
    let store = args.next().ok_or(
        "usage: multiple_dictionaries <store-dir> <dict-a.zip> <dict-b.zip> [frequency.zip]",
    )?;
    let first_zip = args.next().ok_or(
        "usage: multiple_dictionaries <store-dir> <dict-a.zip> <dict-b.zip> [frequency.zip]",
    )?;
    let second_zip = args.next().ok_or(
        "usage: multiple_dictionaries <store-dir> <dict-a.zip> <dict-b.zip> [frequency.zip]",
    )?;
    let frequency_zip = args.next();

    let catalog = Catalog::open(&store)?;
    let first = catalog.import_file(&first_zip, &ImportOptions::default())?;
    let second = catalog.import_file(&second_zip, &ImportOptions::default())?;
    if let Some(freq) = frequency_zip {
        catalog.import_file(&freq, &ImportOptions::default())?;
    }

    // Prioritize the second dictionary ahead of the first.
    let mut order: Vec<_> = catalog
        .list()?
        .into_iter()
        .map(|info| info.dictionary_id)
        .collect();
    order.retain(|id| id != &first.dictionary_id && id != &second.dictionary_id);
    order.insert(0, first.dictionary_id);
    order.insert(0, second.dictionary_id);
    catalog.set_order(&order)?;

    let engine = Engine::open(&store)?.with_frequency(FrequencySource::Installed {
        preferred: None,
        mode: None,
    });
    let session = engine.session()?;
    let loaded = session.at_utf8("食べる", 0).load()?;

    if let Some(entry) = loaded.first() {
        println!(
            "{} [{}] ({} frequency badges)",
            entry.word().term(),
            entry.word().reading(),
            entry.meta().frequencies.len()
        );
        for section in entry.sections() {
            println!(
                "  Section: {} ({} articles)",
                section.title(),
                section.articles().len()
            );
        }
    }
    Ok(())
}
