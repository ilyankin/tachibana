//! `tap.md`: sentence-tap words without the analyzer and with row-recorded analyses, verifying forward ordering of
//! words starting at the tap.

use crate::{Store, cases, tables};
use libtest_mimic::Trial;
use std::sync::Arc;
use tachibana::CancellationToken;
use tachibana::{
    AnalyzedToken, ContextAnalyzer, Engine, Error, Utf8Offset,
    search::{ContextPromotion, JapaneseLookupHit, JapaneseLookupOptions},
};

#[derive(Debug)]
struct Written(Vec<AnalyzedToken>);

impl ContextAnalyzer for Written {
    fn analyze(&self, _: &str) -> Result<Vec<AnalyzedToken>, Error> {
        Ok(self.0.clone())
    }
}

/// A word as the tables write it: the headword and, in parentheses, the text it highlights.
fn word(text: &str, hit: Option<&JapaneseLookupHit>) -> String {
    hit.map_or("—".to_owned(), |hit| {
        format!("{} ({})", hit.hit.term, &text[hit.span.range()])
    })
}

fn words(text: &str, hits: &[JapaneseLookupHit]) -> String {
    let rendered: Vec<_> = hits.iter().map(|hit| word(text, Some(hit))).collect();
    rendered.join(", ")
}

/// The text without ［］ and the byte offset of the tapped character.
fn marked(row: &cases::Row) -> Result<(String, Utf8Offset), String> {
    let marked = row.value("Text");
    let tap = marked
        .find('［')
        .ok_or("mark the tapped character with ［］")?;
    let text = marked.replace(['［', '］'], "");
    let position = Utf8Offset::new(&text, tap).map_err(|e| e.to_string())?;
    Ok((text, position))
}

/// «Text | Analysis | Without analysis | First word | Expression».
fn analyzed(store: &Store, row: &cases::Row) -> Result<(), String> {
    let (text, position) = marked(row)?;
    let analyzer = Written(
        cases::tokens(&text, row.value("Analysis")).map_err(|e| format!("{}: {e}", row.at))?,
    );
    let session = Engine::open(&store.root)
        .unwrap()
        .with_context_analyzer(Arc::new(analyzer))
        .session()
        .unwrap();
    let plain = session
        .lookup_japanese_at(
            &text,
            position,
            &JapaneseLookupOptions::default(),
            &CancellationToken::default(),
        )
        .unwrap();
    let mut options = JapaneseLookupOptions::default();
    options.context.rerank = true;
    let ranked = session
        .lookup_japanese_at(&text, position, &options, &CancellationToken::default())
        .unwrap();
    // The analyzer only reorders the words: the same hits with the same spans and steps come back.
    let keys = |hits: &[JapaneseLookupHit]| {
        let mut keys: Vec<_> = hits.iter().map(|h| format!("{h:?}")).collect();
        keys.sort();
        keys
    };
    if keys(&plain.hits) != keys(&ranked.hits) {
        return Err(format!("{}: analysis changed the set of words", row.at));
    }
    let promoted = ranked
        .context
        .as_ref()
        .unwrap()
        .promotions
        .contains(&ContextPromotion::DictionaryExpressionAtStart);
    cases::compare(
        row,
        &[
            ("Without analysis", word(&text, plain.hits.first())),
            ("First word", word(&text, ranked.hits.first())),
            ("Expression", if promoted { "yes" } else { "no" }.to_owned()),
        ],
    )
}

/// «Text | Words | Words with rule 0017»: every word in order, without the analyzer.
fn forward(store: &Store, row: &cases::Row) -> Result<(), String> {
    let (text, position) = marked(row)?;
    let session = Engine::open(&store.root).unwrap().session().unwrap();
    let mut options = JapaneseLookupOptions::default();
    let by_length = session
        .lookup_japanese_at(&text, position, &options, &CancellationToken::default())
        .unwrap();
    options.forward_span_chars = 2;
    let forward = session
        .lookup_japanese_at(&text, position, &options, &CancellationToken::default())
        .unwrap();
    cases::compare(
        row,
        &[
            ("Words", words(&text, &by_length.hits)),
            ("Words with rule 0017", words(&text, &forward.hits)),
        ],
    )
}

/// «Text | Analysis | Words | Words with policy …»: every word in order, with the same analyzer, without and
/// with one policy (`particle_pairs` for 0043, `kana_expressions`, `split_pairs` on top of 0043). The policy only moves hits, so the set of hits
/// has to stay the same. The base is what the reader profile `contextual` sets besides `context_ranking` when no
/// frequency dictionary is attached: the order by span length is left to the analyzer (`forward_span_chars = 0`).
fn with_policy(
    store: &Store,
    row: &cases::Row,
    column: &str,
    enable: Enable,
) -> Result<(), String> {
    let (text, position) = marked(row)?;
    let analyzer = Written(
        cases::tokens(&text, row.value("Analysis")).map_err(|e| format!("{}: {e}", row.at))?,
    );
    let session = Engine::open(&store.root)
        .unwrap()
        .with_context_analyzer(Arc::new(analyzer))
        .session()
        .unwrap();
    let mut options = JapaneseLookupOptions::default();
    options.context.rerank = true;
    options.forward_span_chars = 0;
    let before = session
        .lookup_japanese_at(&text, position, &options, &CancellationToken::default())
        .unwrap();
    enable(&mut options);
    let after = session
        .lookup_japanese_at(&text, position, &options, &CancellationToken::default())
        .unwrap();
    let keys = |hits: &[JapaneseLookupHit]| {
        let mut keys: Vec<_> = hits.iter().map(|h| format!("{h:?}")).collect();
        keys.sort();
        keys
    };
    if keys(&before.hits) != keys(&after.hits) {
        return Err(format!("{}: the policy changed the set of words", row.at));
    }
    cases::compare(
        row,
        &[
            ("Words", words(&text, &before.hits)),
            (column, words(&text, &after.hits)),
        ],
    )
}

/// Turns one policy on in the options.
type Enable = fn(&mut JapaneseLookupOptions);

/// Policy columns of the tables and the option each one turns on.
const POLICIES: [(&str, Enable); 4] = [
    ("Words with normalized_spelling", |o| {
        o.context.normalized_spelling = true
    }),
    ("Words with policy 0043", |o| {
        o.context.particle_pairs = true
    }),
    ("Words with kana_expressions", |o| {
        o.context.kana_expressions = true
    }),
    ("Words with 0043 and split_pairs", |o| {
        o.context.particle_pairs = true;
        o.context.split_pairs = true;
    }),
];

pub(crate) fn trials() -> Vec<Trial> {
    let tables = tables("tap.md");
    let shared: Vec<_> = tables
        .iter()
        .filter(|t| t.section == "Shared dictionary")
        .collect();
    let mut sections: Vec<&str> = Vec::new();
    for table in &tables {
        if table.has("Text") && !sections.contains(&table.section.as_str()) {
            sections.push(&table.section);
        }
    }
    let mut trials = Vec::new();
    for section in sections {
        let mut dictionaries = shared.clone();
        dictionaries.extend(
            tables
                .iter()
                .filter(|t| t.section == section && t.has("Word")),
        );
        let store = Store::new(&dictionaries);
        for table in tables
            .iter()
            .filter(|t| t.section == section && t.has("Text"))
        {
            for row in table.rows.clone() {
                let (name, store) = (row.name(), Arc::clone(&store));
                let trial = if let Some(&(column, enable)) =
                    POLICIES.iter().find(|(column, _)| table.has(column))
                {
                    Trial::test(name, move || Ok(with_policy(&store, &row, column, enable)?))
                } else if table.has("Analysis") {
                    Trial::test(name, move || Ok(analyzed(&store, &row)?))
                } else {
                    Trial::test(name, move || Ok(forward(&store, &row)?))
                };
                trials.push(trial.with_kind("tap"));
            }
        }
    }
    trials
}
