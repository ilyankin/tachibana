//! `forms.md`: a whole form, without a sentence around it, is explained as a dictionary word by a chain of steps.

use crate::{Store, cases, tables};
use libtest_mimic::Trial;
use std::sync::Arc;
use tachibana::CancellationToken;
use tachibana::{
    Engine, LookupSession,
    search::{JapaneseLookupHit, JapaneseLookupOptions, JapaneseRanking},
};

/// Steps from the dictionary form outward, as the tables write them: `Causative → Passive → Past`.
pub(crate) fn chain(hit: &JapaneseLookupHit) -> String {
    let steps: Vec<_> = hit
        .transformations
        .iter()
        .rev()
        .map(|step| format!("{:?}", step.inflection))
        .collect();
    if steps.is_empty() {
        "—".to_owned()
    } else {
        steps.join(" → ")
    }
}

pub(crate) fn whole<'a>(
    hits: &'a [JapaneseLookupHit],
    form: &str,
) -> impl Iterator<Item = &'a JapaneseLookupHit> {
    hits.iter()
        .filter(move |hit| hit.span.range() == (0..form.len()))
}

/// A trace explains the form step by step (normalizations, then inflections) and ends at the headword or its reading.
pub(crate) fn coherent(hit: &JapaneseLookupHit, form: &str) -> bool {
    let mut current = form;
    for step in &hit.normalizations {
        if step.from != current {
            return false;
        }
        current = &step.to;
    }
    for step in &hit.transformations {
        if step.from != current {
            return false;
        }
        current = &step.to;
    }
    (hit.normalizations.is_empty() && hit.transformations.is_empty())
        || current == hit.hit.term
        || current == hit.hit.reading
}

/// Options with the default rule groups and the group the row names; `on == false` switches that group off instead.
fn options(rules: Option<&str>, on: bool) -> Result<JapaneseLookupOptions, String> {
    let mut options = JapaneseLookupOptions::default();
    match rules {
        None => {}
        Some("extended") => options.morphology.extended = on,
        Some("stem") => options.morphology.stem = on,
        Some("connective") => options.morphology.connective = on,
        Some("auxiliary") => options.morphology.auxiliary = on,
        Some("kansai") => options.morphology.kansai = on,
        Some(other) => return Err(format!("unknown rule group «{other}»")),
    }
    Ok(options)
}

fn session(store: &Store) -> LookupSession {
    Engine::open(&store.root).unwrap().session().unwrap()
}

/// «Form | Lemma | Steps | Rules».
fn form(store: &Store, row: &cases::Row) -> Result<(), String> {
    let (form, lemma, rules) = (row.value("Form"), row.value("Lemma"), row.get("Rules"));
    let session = session(store);
    let found = session
        .lookup_japanese(form, &options(rules, true)?, &CancellationToken::default())
        .unwrap();
    if found.is_truncated() {
        return Err(format!(
            "{}: lookup reached a limit {:?}",
            row.at, found.limits_reached
        ));
    }
    let hits: Vec<_> = whole(&found.hits, form)
        .filter(|hit| hit.hit.term == lemma)
        .collect();
    if hits.is_empty() {
        let others: Vec<_> = whole(&found.hits, form)
            .map(|hit| format!("{} ({})", hit.hit.term, chain(hit)))
            .collect();
        return Err(format!("{}: expected {lemma}, got {others:?}", row.at));
    }
    if let Some(hit) = hits.iter().find(|hit| !coherent(hit, form)) {
        return Err(format!(
            "{}: inflection chain does not reach the lemma: {:?}",
            row.at, hit.transformations
        ));
    }
    if let Some(group) = rules {
        let without = session
            .lookup_japanese(form, &options(rules, false)?, &CancellationToken::default())
            .unwrap();
        if without.hits.iter().any(|hit| hit.hit.term == lemma) {
            return Err(format!(
                "{}: also matches without the rule group «{group}»",
                row.at
            ));
        }
    }
    // Ranked results retain one trace per article. SourceOrder also exposes the alternative analyses that these
    // tables verify, such as Potential beside Passive. Keep the ranked lookup above to check the public result too.
    let mut all_paths = options(rules, true)?;
    all_paths.ranking = JapaneseRanking::SourceOrder;
    let paths = session
        .lookup_japanese(form, &all_paths, &CancellationToken::default())
        .unwrap();
    if paths.is_truncated() {
        return Err(format!(
            "{}: paths were truncated: {:?}",
            row.at, paths.limits_reached
        ));
    }
    let paths: Vec<_> = whole(&paths.hits, form)
        .filter(|hit| hit.hit.term == lemma)
        .collect();
    if paths.iter().any(|hit| !coherent(hit, form)) {
        return Err(format!(
            "{}: the alternate inflection chain does not reach the lemma",
            row.at
        ));
    }
    let chains: Vec<_> = paths.iter().map(|hit| chain(hit)).collect();
    let wanted = row.value("Steps");
    let answer = chains
        .iter()
        .find(|c| *c == wanted)
        .unwrap_or(&chains[0])
        .clone();
    cases::compare(row, &[("Steps", answer)])
}

/// «Query | Why»: nothing at all; «Query | Lemma | Why»: no hit (of the lemma) covers the whole query.
fn absent(store: &Store, row: &cases::Row, whole_only: bool) -> Result<(), String> {
    let query = row.value("Query");
    let mut options = JapaneseLookupOptions::default();
    options.morphology.kansai = true;
    let found = session(store)
        .lookup_japanese(query, &options, &CancellationToken::default())
        .unwrap();
    let wrong: Vec<_> = if whole_only {
        let lemma = row.get("Lemma");
        whole(&found.hits, query)
            .filter(|hit| lemma.is_none_or(|lemma| hit.hit.term == lemma))
            .map(|hit| format!("{} ({})", hit.hit.term, chain(hit)))
            .collect()
    } else {
        found
            .hits
            .iter()
            .map(|hit| format!("{} [{}]", hit.hit.term, &query[hit.span.range()]))
            .collect()
    };
    if wrong.is_empty() {
        Ok(())
    } else {
        Err(format!("{}: expected no matches, got {wrong:?}", row.at))
    }
}

pub(crate) fn trials() -> Vec<Trial> {
    let tables = tables("forms.md");
    let dictionaries: Vec<_> = tables
        .iter()
        .filter(|t| t.section == "Dictionary")
        .collect();
    let store = Store::new(&dictionaries);
    let mut trials = Vec::new();
    for table in tables {
        let (form_table, absent_table, whole_only) =
            (table.has("Form"), table.has("Query"), table.has("Lemma"));
        for row in table.rows {
            let (name, store) = (row.name(), Arc::clone(&store));
            let trial = if form_table {
                Trial::test(name, move || Ok(form(&store, &row)?))
            } else if absent_table {
                Trial::test(name, move || Ok(absent(&store, &row, whole_only)?))
            } else {
                continue;
            };
            trials.push(trial.with_kind("forms"));
        }
    }
    trials
}
