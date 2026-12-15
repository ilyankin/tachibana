//! Inspect stage-by-stage lookup decisions and events via `PositionQuery::explain()`.
//! Compiles in a reader-only build (`--no-default-features`).
//!
//! Usage: `cargo run --no-default-features --example diagnostics -- <store-dir> <text> <utf8-byte>`

use std::{env, error::Error};
use tachibana::Engine;

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = env::args().skip(1);
    let store = args
        .next()
        .ok_or("usage: diagnostics <store-dir> <text> <utf8-byte>")?;
    let text = args.next().unwrap_or_else(|| "来ました".to_owned());
    let byte: usize = args.next().map(|raw| raw.parse()).transpose()?.unwrap_or(3);

    let session = Engine::open(store)?.session()?;
    let explanation = session.at_utf8(&text, byte).explain()?;

    println!("Direct hits: {}", explanation.direct_hits().len());
    println!(
        "Pre-filter groups: {}",
        explanation.pre_filter_groups().len()
    );
    for event in explanation.events() {
        println!(
            "  [{:?}] {} rank={:?}->{:?} span={:?}->{:?}",
            event.stage,
            event.reason.as_str(),
            event.old_rank,
            event.new_rank,
            event.old_span,
            event.new_span,
        );
    }

    let selected = explanation.resolution();
    let first_id: Vec<_> = selected.words().iter().take(1).map(|w| w.id()).collect();
    let loaded = session.load_selected(selected, &first_id)?;
    println!(
        "Loaded {} word(s) from explained selection",
        loaded.words().len()
    );
    Ok(())
}
