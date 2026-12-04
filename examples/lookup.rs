use std::env;
use std::error::Error;
use std::time::Instant;

use jp_dictionary::YomitanArchive;

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = env::args().skip(1);
    let path = args
        .next()
        .ok_or("usage: lookup <dictionary.zip> <word> [word ...]")?;
    let words: Vec<_> = args.collect();
    if words.is_empty() {
        return Err("provide at least one word to look up".into());
    }

    let start = Instant::now();
    let dictionary = YomitanArchive::open(path)?;
    eprintln!(
        "{}: {} entries loaded in {:.2}s",
        dictionary.metadata().title(),
        dictionary.entries().len(),
        start.elapsed().as_secs_f64()
    );
    for word in words {
        println!("\n{word}");
        let mut found = false;
        for entry in dictionary.lookup(&word) {
            found = true;
            println!(
                "{} [{}] #{}",
                entry.term(),
                entry.reading(),
                entry.sequence()
            );
            for meaning in entry.meanings()? {
                println!("  • {meaning}");
            }
            for form in entry.form_of() {
                println!("  → {} ({})", form.term, form.rules.join(" → "));
            }
        }
        if !found {
            println!("  Ничего не найдено");
        }
    }
    Ok(())
}
