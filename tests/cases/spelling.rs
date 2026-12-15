//! `spelling.md`: a query in another spelling (kanji variant, width, kana, iteration marks, prolonged sound) finds the
//! dictionary word through named normalization steps.

use crate::{
    Store, cases,
    forms::{chain, whole},
    tables,
};
use libtest_mimic::Trial;
use std::sync::Arc;
use tachibana::CancellationToken;
use tachibana::{
    Engine, LookupSession,
    search::{
        JapaneseLookupHit, JapaneseLookupOptions, JapaneseRanking, NormalizationOptions,
        NormalizationRule,
    },
};

/// Normalization steps in order, as the tables write them: `HalfwidthKatakana → KatakanaToHiragana`.
fn steps(hit: &JapaneseLookupHit) -> String {
    let steps: Vec<_> = hit
        .normalizations
        .iter()
        .map(|step| format!("{:?}", step.rule))
        .collect();
    if steps.is_empty() {
        "—".to_owned()
    } else {
        steps.join(" → ")
    }
}

fn normalized(normalization: Option<NormalizationOptions>) -> JapaneseLookupOptions {
    let mut options = JapaneseLookupOptions::default();
    options.normalization = normalization;
    options
}

fn finds(
    session: &LookupSession,
    query: &str,
    word: &str,
    options: &JapaneseLookupOptions,
) -> bool {
    let found = session
        .lookup_japanese(query, options, &CancellationToken::default())
        .unwrap();
    whole(&found.hits, query).any(|hit| hit.hit.term == word)
}

/// «Query | Word | Normalization | Steps | First word | v3».
fn spelled(store: &Store, row: &cases::Row) -> Result<(), String> {
    let (query, word) = (row.value("Query"), row.value("Word"));
    let session = Engine::open(&store.root).unwrap().session().unwrap();
    if finds(&session, query, word, &normalized(None)) {
        return Err(format!(
            "{}: {word} also matches without normalization, so this row does not test it",
            row.at
        ));
    }
    let found = session
        .lookup_japanese(
            query,
            &normalized(Some(NormalizationOptions::default())),
            &CancellationToken::default(),
        )
        .unwrap();
    let hits: Vec<_> = whole(&found.hits, query)
        .filter(|hit| hit.hit.term == word)
        .collect();
    let Some(&first) = hits.first() else {
        return Err(format!("{}: {word} did not match", row.at));
    };
    // Verify the written normalization/inflection path even when another valid trace wins the ranked result.
    // First-card and retrieval assertions below still use the ranked lookup.
    let mut all_paths = normalized(Some(NormalizationOptions::default()));
    all_paths.ranking = JapaneseRanking::SourceOrder;
    let paths = session
        .lookup_japanese(query, &all_paths, &CancellationToken::default())
        .unwrap();
    if paths.is_truncated() {
        return Err(format!(
            "{}: paths were truncated: {:?}",
            row.at, paths.limits_reached
        ));
    }
    let paths: Vec<_> = whole(&paths.hits, query)
        .filter(|hit| hit.hit.term == word)
        .collect();
    // The hit with the written normalization and steps, then with the written normalization, otherwise the first one.
    // A `?` cell matches any hit.
    let written = |column: &str, value: String| {
        matches!(row.get(column), Some("?")) || row.get(column).unwrap_or("—") == value
    };
    let same = |hit: &&&JapaneseLookupHit, steps_too: bool| {
        written("Normalization", steps(hit)) && (!steps_too || written("Steps", chain(hit)))
    };
    let hit = paths
        .iter()
        .find(|hit| same(hit, true))
        .or_else(|| paths.iter().find(|hit| same(hit, false)))
        .copied()
        .unwrap_or(first);
    let v3 = finds(
        &session,
        query,
        word,
        &normalized(Some(crate::common::presets::context_retrieval_v3())),
    );
    cases::compare(
        row,
        &[
            ("Normalization", steps(hit)),
            ("Steps", chain(hit)),
            (
                "First word",
                found
                    .hits
                    .first()
                    .map_or("—".into(), |h| h.hit.term.clone()),
            ),
            ("v3", if v3 { "yes" } else { "no" }.to_owned()),
        ],
    )
}

/// «Query | First word | Katakana also listed»: the reading in kana wins, the katakana word stays in the list.
fn fallback(store: &Store, row: &cases::Row) -> Result<(), String> {
    let (query, katakana) = (row.value("Query"), row.value("Katakana also listed"));
    let session = Engine::open(&store.root).unwrap().session().unwrap();
    let mut options = normalized(Some(NormalizationOptions::default()));
    let mut firsts = Vec::new();
    for ranking in [JapaneseRanking::Lexical, JapaneseRanking::SourceOrder] {
        options.ranking = ranking;
        let found = session
            .lookup_japanese(query, &options, &CancellationToken::default())
            .unwrap();
        let reversed = found.hits.iter().any(|hit| {
            hit.hit.term == katakana
                && hit
                    .normalizations
                    .iter()
                    .any(|step| step.rule == NormalizationRule::HiraganaToKatakana)
        });
        if !reversed {
            return Err(format!(
                "{}: {katakana} did not match as a reverse reading under {ranking:?}",
                row.at
            ));
        }
        firsts.push(
            found
                .hits
                .first()
                .map_or("—".to_owned(), |hit| hit.hit.term.clone()),
        );
    }
    if firsts[0] != firsts[1] {
        return Err(format!(
            "{}: the first word depends on the ranking: {firsts:?}",
            row.at
        ));
    }
    cases::compare(row, &[("First word", firsts.swap_remove(0))])
}

/// «Query | Why»: nothing with normalization on.
fn absent(store: &Store, row: &cases::Row) -> Result<(), String> {
    let query = row.value("Query");
    let session = Engine::open(&store.root).unwrap().session().unwrap();
    let found = session
        .lookup_japanese(
            query,
            &normalized(Some(NormalizationOptions::default())),
            &CancellationToken::default(),
        )
        .unwrap();
    if found.hits.is_empty() {
        return Ok(());
    }
    let wrong: Vec<_> = found
        .hits
        .iter()
        .map(|hit| format!("{} [{}]", hit.hit.term, &query[hit.span.range()]))
        .collect();
    Err(format!("{}: expected no matches, got {wrong:?}", row.at))
}

pub(crate) fn trials() -> Vec<Trial> {
    let tables = tables("spelling.md");
    let dictionaries: Vec<_> = tables
        .iter()
        .filter(|t| t.section == "Dictionary")
        .collect();
    let store = Store::new(&dictionaries);
    let mut trials = Vec::new();
    for table in tables.into_iter().filter(|t| t.has("Query")) {
        let (spelled_table, fallback_table) = (table.has("Word"), table.has("First word"));
        for row in table.rows {
            let (name, store) = (row.name(), Arc::clone(&store));
            let trial = if spelled_table {
                Trial::test(name, move || Ok(spelled(&store, &row)?))
            } else if fallback_table {
                Trial::test(name, move || Ok(fallback(&store, &row)?))
            } else {
                Trial::test(name, move || Ok(absent(&store, &row)?))
            };
            trials.push(trial.with_kind("spelling"));
        }
    }
    trials
}
