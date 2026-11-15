//! `ranking.md`: the first card by frequency alone and with the guard that keeps a simple inflection before an extra
//! auxiliary step (decision 0009).

use crate::{Store, cases, forms::chain, tables};
use jp_dictionary::CancellationToken;
use jp_dictionary::{Engine, JapaneseLookupOptions, JapaneseRanking};
use libtest_mimic::Trial;
use std::sync::Arc;

/// «Запрос | По частоте | С защитой | Шаги с защитой | Тоже в списке».
fn ranked(store: &Store, row: &cases::Row) -> Result<(), String> {
    let query = row.value("Запрос");
    let frequency = store.frequency.clone().expect("a «Частота» column");
    let session = Engine::open(&store.root)
        .unwrap()
        .with_frequency(jp_dictionary::FrequencySource::Archive(frequency))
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
    if let Some(also) = row.get("Тоже в списке")
        && !guarded.hits.iter().any(|hit| hit.hit.term == also)
    {
        return Err(format!("{}: {also} пропал из списка", row.at));
    }
    let first = |hits: &[jp_dictionary::JapaneseLookupHit]| {
        hits.first()
            .map_or("—".to_owned(), |hit| hit.hit.term.clone())
    };
    cases::compare(
        row,
        &[
            ("По частоте", first(&plain.hits)),
            ("С защитой", first(&guarded.hits)),
            (
                "Шаги с защитой",
                guarded.hits.first().map_or("—".into(), chain),
            ),
        ],
    )
}

pub(crate) fn trials() -> Vec<Trial> {
    let tables = tables("ranking.md");
    let dictionaries: Vec<_> = tables.iter().filter(|t| t.section == "Словарь").collect();
    let store = Store::new(&dictionaries);
    let mut trials = Vec::new();
    for table in tables.into_iter().filter(|t| t.has("Запрос")) {
        for row in table.rows {
            let (name, store) = (row.name(), Arc::clone(&store));
            trials.push(Trial::test(name, move || Ok(ranked(&store, &row)?)).with_kind("ranking"));
        }
    }
    trials
}
