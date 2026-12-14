//! Install multiple term dictionaries and a frequency archive, set dictionary order, and inspect card sections.
//!
//! Usage: `cargo run --example multiple_dictionaries -- <store-dir> <dict-a.zip> <dict-b.zip> [frequency.zip]`

use std::{env, error::Error};
use tachibana::{Engine, FrequencySource, ImportOptions, Importer};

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

    let importer = Importer::open(&store)?;
    let first = importer.import_file(&first_zip, &ImportOptions::default())?;
    let second = importer.import_file(&second_zip, &ImportOptions::default())?;
    if let Some(freq) = frequency_zip {
        importer.import_file(&freq, &ImportOptions::default())?;
    }

    // Prioritize the second dictionary ahead of the first.
    let mut order: Vec<_> = importer
        .list()?
        .into_iter()
        .map(|info| info.dictionary_id)
        .collect();
    order.retain(|id| id != &first.dictionary_id && id != &second.dictionary_id);
    order.insert(0, first.dictionary_id);
    order.insert(0, second.dictionary_id);
    importer.set_order(&order)?;

    let engine = Engine::open(&store)?.with_frequency(FrequencySource::Installed {
        preferred: None,
        mode: None,
    });
    let session = engine.session()?;
    let popup = session.at_utf8("食べる", 0).load_cards()?;

    if let Some(card) = popup.first() {
        println!(
            "{} [{}] ({} frequency badges)",
            card.word().term(),
            card.word().reading(),
            card.meta().frequencies.len()
        );
        for section in card.sections() {
            println!(
                "  Section: {} ({} articles)",
                section.title(),
                section.articles().len()
            );
        }
    }
    Ok(())
}
