//! The card of a word no installed dictionary has: what the analyzer knows about the tapped token.
//!
//! The card belongs to a synthetic snapshot, [`SNAPSHOT_ID`], that is not in the session's dictionaries; the requests
//! for its metadata, articles, resources and tags are answered here instead of by the engine ([`is_synthetic`]).
//! The texts of the card are Russian, like the CLI and the README. The contract has no field a host could localise
//! them through, so they all stay in this file.

use super::{
    ContractArticle, ContractEntryRef, ContractGlossaryItem, ContractJapaneseLookupHit,
    ContractLookupHit, ContractMetadata, ContractReaderArticle, ContractReaderCard,
    ContractReaderSection, ContractReaderWord, ContractSourceLocation, ContractTag,
    ContractTermMeta, DualSpan, reader::merge_tags,
};
use crate::{AnalyzedToken, MatchKind, Utf8Span, context::Word, language::kana};

/// Snapshot id of the synthetic dictionary.
pub(super) const SNAPSHOT_ID: &str = "morphology";
/// Dictionary id of the synthetic section.
const DICTIONARY_ID: &str = "sudachi";
const SECTION_TITLE: &str = "Морфологический анализ (Sudachi)";

pub(super) fn is_synthetic(snapshot_id: &str) -> bool {
    snapshot_id == SNAPSHOT_ID
}

pub(super) fn metadata() -> ContractMetadata {
    ContractMetadata {
        snapshot_id: SNAPSHOT_ID.to_owned(),
        title: "Морфологический анализ".to_owned(),
        revision: "1".to_owned(),
        format: 3,
        attribution: "Sudachi".to_owned(),
        description: "Морфологический анализ текста".to_owned(),
        raw_json: String::new(),
    }
}

/// Punctuation, symbols and blanks have no word to show.
pub(super) fn has_word(token: &AnalyzedToken) -> bool {
    !matches!(token.word(), Word::Symbol | Word::Blank)
        && !matches!(first_level(token), "" | "記号")
}

fn first_level(token: &AnalyzedToken) -> &str {
    token.pos.first().map_or("", String::as_str)
}

/// The analyzer's reading in hiragana, or the surface when it gives none.
pub(super) fn reading(token: &AnalyzedToken) -> String {
    let source = if token.reading.is_empty() {
        &token.surface
    } else {
        &token.reading
    };
    kana::to_hiragana(source).into_owned()
}

/// On a closed-class token drops the cards that exist only as an inflected form (これ is not 凝る in the potential).
pub(super) fn drop_inflected_cards(cards: &mut Vec<ContractReaderCard>, token: &AnalyzedToken) {
    if token.is_closed_class() {
        cards.retain(|card| {
            card.word
                .hits
                .iter()
                .any(|hit| hit.transformations.is_empty())
        });
    }
}

/// Some card spans the whole token. When none does, every card is a fragment of the token, and the analyzer's card
/// leads the list ([`keep_unit_fragments`] decides which fragments follow it).
pub(super) fn covers_token(cards: &[ContractReaderCard], token: &AnalyzedToken) -> bool {
    let (start, end) = (token.span.start().get(), token.span.end().get());
    cards.iter().any(|card| {
        card.word.span.utf8.start as usize <= start && card.word.span.utf8.end as usize >= end
    })
}

/// Keeps the fragment cards that are a unit of the token in the analyzer's finer split (国際 of 国際連合) and drops
/// the others, which only share their first characters with the token (こ of これ, 恋 of こいつ). `units` are the
/// spans of the nested A and B units inside the token.
pub(super) fn keep_unit_fragments(cards: &mut Vec<ContractReaderCard>, units: &[Utf8Span]) {
    cards.retain(|card| {
        units.iter().any(|unit| {
            card.word.span.utf8.start as usize == unit.start().get()
                && card.word.span.utf8.end as usize == unit.end().get()
        })
    });
}

/// The analyzer's tags of the token on every card, merged by name and category.
pub(super) fn add_tags(cards: &mut [ContractReaderCard], token: &AnalyzedToken) {
    let tags = tags(token);
    for card in cards {
        merge_tags(&mut card.term_tags, tags.iter().cloned());
    }
}

/// The card of the token itself: lemma, forms, reading and part of speech in the article of the synthetic section.
pub(super) fn card(
    token: &AnalyzedToken,
    span: DualSpan,
    meta: ContractTermMeta,
) -> ContractReaderCard {
    let reading = reading(token);
    let entry = ContractEntryRef {
        snapshot_id: SNAPSHOT_ID.to_owned(),
        entry_id: 0,
    };
    let source = ContractSourceLocation { bank: 0, row: 0 };
    ContractReaderCard {
        word: ContractReaderWord {
            term: token.lemma.clone(),
            reading: reading.clone(),
            span,
            hits: vec![ContractJapaneseLookupHit {
                hit: ContractLookupHit {
                    entry: entry.clone(),
                    term: token.lemma.clone(),
                    reading: reading.clone(),
                    source,
                    matched_as: MatchKind::Term,
                },
                span,
                normalizations: Vec::new(),
                transformations: Vec::new(),
                form_of: Vec::new(),
            }],
        },
        meta,
        term_tags: tags(token),
        sections: vec![ContractReaderSection {
            snapshot_id: SNAPSHOT_ID.to_owned(),
            dictionary_id: DICTIONARY_ID.to_owned(),
            title: SECTION_TITLE.to_owned(),
            articles: vec![ContractReaderArticle {
                article: ContractArticle {
                    entry,
                    source,
                    term: token.lemma.clone(),
                    reading: reading.clone(),
                    effective_reading: reading.clone(),
                    definition_tags: None,
                    rules: String::new(),
                    score: "0".to_owned(),
                    score_f64: Some(0.0),
                    glossary: glossary(token, &reading),
                    sequence: 0,
                    term_tags: String::new(),
                    raw_json: String::new(),
                },
                definition_tags: Vec::new(),
            }],
        }],
    }
}

fn glossary(token: &AnalyzedToken, reading: &str) -> Vec<ContractGlossaryItem> {
    let mut lines = Vec::new();
    if token.surface == token.lemma {
        lines.push(format!("Словарная форма: {}", token.lemma));
    } else {
        lines.push(format!("Лемма (словарная форма): {}", token.lemma));
        lines.push(format!("Форма в тексте: {}", token.surface));
    }
    if !token.normalized.is_empty()
        && token.normalized != token.lemma
        && token.normalized != token.surface
    {
        lines.push(format!(
            "Нормализованная (кандзи) форма: {}",
            token.normalized
        ));
    }
    if !reading.is_empty() && reading != token.lemma {
        lines.push(format!("Чтение: {reading}"));
    }
    lines.push(format!("Часть речи: {}", pos_description(&token.pos)));
    lines.push("Статья отсутствует в установленных словарях.".to_owned());
    lines
        .into_iter()
        .map(|text| ContractGlossaryItem::Text { text })
        .collect()
}

fn pos_description(pos: &[String]) -> String {
    let main = pos.first().map_or("Неизвестно", String::as_str);
    let ru = match main {
        "名詞" => "Существительное",
        "代名詞" => "Местоимение",
        "動詞" => "Глагол",
        "形容詞" => "И-прилагательное",
        "形状詞" => "На-прилагательное",
        "副詞" => "Наречие",
        "連体詞" => "Преноминальное определение",
        "接続詞" => "Союз",
        "感動詞" => "Междометие",
        "接頭辞" => "Префикс",
        "接尾辞" => "Суффикс",
        "助詞" => "Частица",
        "助動詞" => "Вспомогательный глагол",
        _ => main,
    };
    let levels: Vec<&str> = pos
        .iter()
        .map(String::as_str)
        .filter(|&level| level != "*")
        .collect();
    if levels.len() > 1 {
        format!("{ru} ({})", levels.join(" / "))
    } else {
        format!("{ru} ({main})")
    }
}

fn tag(name: &str, category: &str, order: i64, notes: &str) -> ContractTag {
    ContractTag {
        name: name.to_owned(),
        category: category.to_owned(),
        order,
        notes: notes.to_owned(),
        score: 0,
    }
}

/// The part of speech of the token, the conjugation type of a verb and the conjugation form, as the dictionary tags
/// of the same categories (`partOfSpeech`, `name`, `rule`).
fn tags(token: &AnalyzedToken) -> Vec<ContractTag> {
    if !has_word(token) {
        return Vec::new();
    }
    let level = |index: usize| token.pos.get(index).map_or("", String::as_str);
    let pos0 = first_level(token);
    let (name, category, notes) = match pos0 {
        "名詞" => match (level(1), level(2)) {
            ("固有名詞", "人名") => ("人名", "name", "Имя собственное (персона)"),
            ("固有名詞", "地名") => ("地名", "name", "Имя собственное (топоним)"),
            ("固有名詞", _) => ("固有名詞", "name", "Имя собственное"),
            ("数詞", _) => ("数詞", "partOfSpeech", "Числительное"),
            _ => ("名詞", "partOfSpeech", "Существительное"),
        },
        "代名詞" => ("代名詞", "partOfSpeech", "Местоимение"),
        "動詞" => ("動詞", "partOfSpeech", "Глагол"),
        "形容詞" => (
            "形容詞",
            "partOfSpeech",
            "Предикативное прилагательное (и-прил.)",
        ),
        "形状詞" => (
            "形状詞",
            "partOfSpeech",
            "Полупредикативное прилагательное (на-прил.)",
        ),
        "副詞" => ("副詞", "partOfSpeech", "Наречие"),
        "連体詞" => ("連体詞", "partOfSpeech", "Определительное слово (рентайси)"),
        "接続詞" => ("接続詞", "partOfSpeech", "Союз"),
        "助詞" => ("助詞", "partOfSpeech", "Частица"),
        "助動詞" => ("助動詞", "partOfSpeech", "Вспомогательный глагол / связка"),
        "接頭辞" => ("接頭辞", "partOfSpeech", "Префикс"),
        "接尾辞" => ("接尾辞", "partOfSpeech", "Суффикс"),
        "感動詞" => ("感動詞", "partOfSpeech", "Междометие"),
        other => (other, "partOfSpeech", "Часть речи"),
    };
    let mut tags = vec![tag(name, category, 0, notes)];

    if matches!(pos0, "動詞" | "助動詞") {
        let conjugation_type = level(4);
        let conjugation = if conjugation_type.contains("一段") {
            Some(("一段", "Глагол 1-го спряжения (ichidan)"))
        } else if conjugation_type.contains("五段") {
            Some(("五段", "Глагол 2-го спряжения (godan)"))
        } else if conjugation_type.contains("サ行変格") || conjugation_type.contains("サ変") {
            Some(("サ変", "Неправильный глагол (са-хэн)"))
        } else if conjugation_type.contains("カ行変格") || conjugation_type.contains("カ変") {
            Some(("カ変", "Неправильный глагол (ка-хэн)"))
        } else {
            None
        };
        if let Some((name, notes)) = conjugation {
            tags.push(tag(name, "partOfSpeech", 1, notes));
        }
    }

    let form = level(5).split('-').next().unwrap_or_default();
    let notes = match form {
        "未然形" => Some("1-я основа (незавершённая / отрицательная)"),
        "連用形" => Some("2-я основа (соединительная)"),
        "連体形" => Some("4-я основа (определительная)"),
        "仮定形" => Some("5-я основа (условная)"),
        "命令形" => Some("Повелительная форма"),
        "意志推量形" => Some("Волеизъявительная / предположительная форма"),
        _ => None,
    };
    if let Some(notes) = notes {
        tags.push(tag(form, "rule", 2, notes));
    }
    tags
}
