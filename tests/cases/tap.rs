//! `tap.md`: sentence-tap cards without the analyzer and with row-recorded analyses, verifying forward ordering of
//! words starting at the tap.

use crate::{Store, cases, tables};
use libtest_mimic::Trial;
use std::sync::Arc;
use tachibana::CancellationToken;
use tachibana::{
    AnalyzedToken, ContextAnalyzer, ContextPromotion, Engine, Error, JapaneseLookupHit,
    JapaneseLookupOptions, Utf8Offset, Utf8Span,
};

#[derive(Debug)]
struct Written(Vec<AnalyzedToken>);

impl ContextAnalyzer for Written {
    fn analyze(&self, _: &str) -> Result<Vec<AnalyzedToken>, Error> {
        Ok(self.0.clone())
    }
}

/// `surface/lemma/normalized:POS1.POS2.POS3` per token, separated by spaces, consecutive from the start of `text`.
/// The lemma defaults to the surface and the normalized form to the lemma; missing POS levels are `*`; a trailing `?`
/// marks a token the analyzer does not know (OOV).
fn tokens(text: &str, written: &str) -> Result<Vec<AnalyzedToken>, String> {
    let mut start = 0;
    let mut tokens = Vec::new();
    for token in written.split_whitespace() {
        let (token, oov) = token
            .strip_suffix('?')
            .map_or((token, false), |t| (t, true));
        let (forms, pos) = token
            .split_once(':')
            .ok_or_else(|| format!("«{token}»: нет части речи после `:`"))?;
        let mut forms = forms.split('/');
        let surface = forms.next().unwrap();
        let lemma = forms.next().unwrap_or(surface);
        let normalized = forms.next().unwrap_or(lemma);
        let mut levels: Vec<String> = pos.split('.').map(str::to_owned).collect();
        levels.resize(6, "*".to_owned());
        if !text[start..].starts_with(surface) {
            return Err(format!(
                "разбор не совпадает с текстом: «{surface}» с байта {start}"
            ));
        }
        let span = Utf8Span::new(text, start..start + surface.len()).map_err(|e| e.to_string())?;
        start += surface.len();
        tokens.push(
            AnalyzedToken::new(surface, span)
                .with_lemma(lemma)
                .with_normalized(normalized)
                .with_pos(levels)
                .with_oov(oov),
        );
    }
    if start != text.len() {
        return Err("разбор кончается раньше текста".into());
    }
    Ok(tokens)
}

/// A card as the tables write it: the headword and, in parentheses, the text it highlights.
fn card(text: &str, hit: Option<&JapaneseLookupHit>) -> String {
    hit.map_or("—".to_owned(), |hit| {
        format!("{} ({})", hit.hit.term, &text[hit.span.range()])
    })
}

fn cards(text: &str, hits: &[JapaneseLookupHit]) -> String {
    let cards: Vec<_> = hits.iter().map(|hit| card(text, Some(hit))).collect();
    cards.join(", ")
}

/// The text without ［］ and the byte offset of the tapped character.
fn marked(row: &cases::Row) -> Result<(String, Utf8Offset), String> {
    let marked = row.value("Текст");
    let tap = marked
        .find('［')
        .ok_or("отметь тапнутый символ скобками ［］")?;
    let text = marked.replace(['［', '］'], "");
    let position = Utf8Offset::new(&text, tap).map_err(|e| e.to_string())?;
    Ok((text, position))
}

/// «Текст | Разбор | Без разбора | Первая карточка | Выражение».
fn analyzed(store: &Store, row: &cases::Row) -> Result<(), String> {
    let (text, position) = marked(row)?;
    let analyzer =
        Written(tokens(&text, row.value("Разбор")).map_err(|e| format!("{}: {e}", row.at))?);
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
    // The analyzer only reorders the cards: the same hits with the same spans and steps come back.
    let keys = |hits: &[JapaneseLookupHit]| {
        let mut keys: Vec<_> = hits.iter().map(|h| format!("{h:?}")).collect();
        keys.sort();
        keys
    };
    if keys(&plain.hits) != keys(&ranked.hits) {
        return Err(format!(
            "{}: разбор изменил набор карточек, а не только порядок",
            row.at
        ));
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
            ("Без разбора", card(&text, plain.hits.first())),
            ("Первая карточка", card(&text, ranked.hits.first())),
            ("Выражение", if promoted { "да" } else { "нет" }.to_owned()),
        ],
    )
}

/// «Текст | Карточки | Карточки с правилом 0017»: every card in order, without the analyzer.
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
            ("Карточки", cards(&text, &by_length.hits)),
            ("Карточки с правилом 0017", cards(&text, &forward.hits)),
        ],
    )
}

/// «Текст | Разбор | Карточки | Карточки с политикой …»: every card in order, with the same analyzer, without and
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
    let analyzer =
        Written(tokens(&text, row.value("Разбор")).map_err(|e| format!("{}: {e}", row.at))?);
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
        return Err(format!(
            "{}: политика изменила набор карточек, а не только порядок",
            row.at
        ));
    }
    cases::compare(
        row,
        &[
            ("Карточки", cards(&text, &before.hits)),
            (column, cards(&text, &after.hits)),
        ],
    )
}

/// Turns one policy on in the options.
type Enable = fn(&mut JapaneseLookupOptions);

/// Policy columns of the tables and the option each one turns on.
const POLICIES: [(&str, Enable); 3] = [
    ("Карточки с политикой 0043", |o| {
        o.context.particle_pairs = true
    }),
    ("Карточки с kana_expressions", |o| {
        o.context.kana_expressions = true
    }),
    ("Карточки с 0043 и split_pairs", |o| {
        o.context.particle_pairs = true;
        o.context.split_pairs = true;
    }),
];

pub(crate) fn trials() -> Vec<Trial> {
    let tables = tables("tap.md");
    let shared: Vec<_> = tables
        .iter()
        .filter(|t| t.section == "Общий словарь")
        .collect();
    let mut sections: Vec<&str> = Vec::new();
    for table in &tables {
        if table.has("Текст") && !sections.contains(&table.section.as_str()) {
            sections.push(&table.section);
        }
    }
    let mut trials = Vec::new();
    for section in sections {
        let mut dictionaries = shared.clone();
        dictionaries.extend(
            tables
                .iter()
                .filter(|t| t.section == section && t.has("Слово")),
        );
        let store = Store::new(&dictionaries);
        for table in tables
            .iter()
            .filter(|t| t.section == section && t.has("Текст"))
        {
            for row in table.rows.clone() {
                let (name, store) = (row.name(), Arc::clone(&store));
                let trial = if let Some(&(column, enable)) =
                    POLICIES.iter().find(|(column, _)| table.has(column))
                {
                    Trial::test(name, move || Ok(with_policy(&store, &row, column, enable)?))
                } else if table.has("Разбор") {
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
