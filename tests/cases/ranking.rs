//! `ranking.md`: top card order by raw frequency versus `FrequencyGuarded`, which keeps a simpler inflection ahead
//! of an extra auxiliary step.

use crate::{Store, cases, forms::chain, tables};
use libtest_mimic::Trial;
use std::sync::Arc;
use tachibana::CancellationToken;
use tachibana::{
    Engine,
    search::{JapaneseLookupOptions, JapaneseRanking},
};

/// «Query | By frequency | With guard | Guarded steps | Also listed».
fn ranked(store: &Store, row: &cases::Row) -> Result<(), String> {
    let query = row.value("Query");
    let frequency = store.frequency.clone().expect("a «Frequency» column");
    let session = Engine::open(&store.root)
        .unwrap()
        .with_frequency(tachibana::FrequencySource::Archive(frequency))
        .session()
        .unwrap();
    let mut options = JapaneseLookupOptions::default();
    options.ranking = JapaneseRanking::Frequency;
    let plain = session
        .lookup_japanese(query, &options, &CancellationToken::default())
        .unwrap();
    options.ranking = JapaneseRanking::FrequencyGuarded;
    let guarded = session
        .lookup_japanese(query, &options, &CancellationToken::default())
        .unwrap();
    if let Some(also) = row.get("Also listed")
        && !guarded.hits.iter().any(|hit| hit.hit.term == also)
    {
        return Err(format!("{}: {also} is missing from the results", row.at));
    }
    let first = |hits: &[tachibana::search::JapaneseLookupHit]| {
        hits.first()
            .map_or("—".to_owned(), |hit| hit.hit.term.clone())
    };
    cases::compare(
        row,
        &[
            ("By frequency", first(&plain.hits)),
            ("With guard", first(&guarded.hits)),
            (
                "Guarded steps",
                guarded.hits.first().map_or("—".into(), chain),
            ),
        ],
    )
}

pub(crate) fn trials() -> Vec<Trial> {
    let tables = tables("ranking.md");
    let dictionaries: Vec<_> = tables
        .iter()
        .filter(|t| t.section == "Dictionary")
        .collect();
    let store = Store::new(&dictionaries);
    let mut trials = Vec::new();
    for table in tables.into_iter().filter(|t| t.has("Query")) {
        for row in table.rows {
            let (name, store) = (row.name(), Arc::clone(&store));
            trials.push(Trial::test(name, move || Ok(ranked(&store, &row)?)).with_kind("ranking"));
        }
    }
    trials
}
