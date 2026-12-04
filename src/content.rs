//! Text projections do not replace the original glossary stored in the model.
use crate::model::{GlossaryKind, TermEntry};
use serde_json::Value;

/// `data.content` of the structured-content node that holds the translations of one sense (Jitendex).
const GLOSSARY_MARKER: &str = "glossary";
/// `data.content` of the node that holds a note on a sense, which also reads as a translation (Jitendex).
const NOTE_MARKER: &str = "info-gloss-content";

/// Translations of the glossary items that carry semantic markers: plain text items, and the nodes of structured
/// content marked by `data.content` as `glossary` or `info-gloss-content`. These markers are the convention of
/// Jitendex and of the dictionaries built on it (Колобок); the Yomitan format does not define them. A dictionary
/// whose structured content has no such markers gives an empty list for it: `glossary_summary` and
/// `glossary_text` read any dictionary. Images, unknown values and FormOf remain in the model, without rendering
/// here.
pub(crate) fn marked_meanings(record: &TermEntry) -> serde_json::Result<Vec<String>> {
    let mut meanings = Vec::new();
    for gloss in &record.glossary {
        match gloss.kind() {
            GlossaryKind::Text(text) => push_text(&mut meanings, text),
            GlossaryKind::StructuredContent => {
                let value = gloss.json()?;
                if let Some(content) = value.get("content") {
                    extract_marked_meanings(content, &mut meanings);
                }
            }
            _ => {}
        }
    }
    Ok(meanings)
}

fn extract_marked_meanings(node: &Value, meanings: &mut Vec<String>) {
    match node {
        Value::Array(nodes) => {
            for node in nodes {
                extract_marked_meanings(node, meanings);
            }
        }
        Value::Object(object) => {
            let kind = node.pointer("/data/content").and_then(Value::as_str);
            if let Some(content) = object.get("content") {
                match kind {
                    Some(GLOSSARY_MARKER) => {
                        if let Value::Array(items) = content {
                            for item in items {
                                push_text(meanings, &plain_text(item));
                            }
                        } else {
                            push_text(meanings, &plain_text(content));
                        }
                    }
                    Some(NOTE_MARKER) => push_text(meanings, &plain_text(content)),
                    _ => extract_marked_meanings(content, meanings),
                }
            }
        }
        _ => {}
    }
}

/// Plain text of all supported glossary items, including structured content without semantic markers.
/// Ruby annotations are omitted; the base text, block boundaries and image alternative text are retained.
/// FormOf links and unknown glossary item kinds remain available in the source model.
pub(crate) fn glossary_text(record: &TermEntry) -> serde_json::Result<Vec<String>> {
    project_glossary(record, false)
}

/// Text for a compact article display: semantic meanings where recognized, plain text for other glossary items.
/// Each item is projected independently, so a plain definition never hides adjacent unmarked structured content.
pub(crate) fn glossary_summary(record: &TermEntry) -> serde_json::Result<Vec<String>> {
    project_glossary(record, true)
}

fn project_glossary(record: &TermEntry, prefer_meanings: bool) -> serde_json::Result<Vec<String>> {
    let mut text = Vec::new();
    for gloss in &record.glossary {
        match gloss.kind() {
            GlossaryKind::Text(value) => push_text(&mut text, value),
            GlossaryKind::StructuredContent => {
                let value = gloss.json()?;
                if let Some(content) = value.get("content") {
                    let before = text.len();
                    if prefer_meanings {
                        extract_marked_meanings(content, &mut text);
                    }
                    if text.len() == before {
                        push_text(&mut text, &project_text(content, true));
                    }
                }
            }
            GlossaryKind::Image { .. } => {
                let value = gloss.json()?;
                if let Some(alt) = value
                    .get("alt")
                    .or_else(|| value.get("description"))
                    .or_else(|| value.get("title"))
                    .and_then(Value::as_str)
                {
                    push_text(&mut text, alt);
                }
            }
            _ => {}
        }
    }
    Ok(text)
}

fn plain_text(node: &Value) -> String {
    project_text(node, false)
}

fn project_text(node: &Value, detailed: bool) -> String {
    fn append(node: &Value, text: &mut String, detailed: bool) {
        match node {
            Value::String(value) => text.push_str(value),
            Value::Array(nodes) => {
                for node in nodes {
                    append(node, text, detailed);
                }
            }
            Value::Object(object) => {
                let tag = object.get("tag").and_then(Value::as_str).unwrap_or("");
                if matches!(tag, "rt" | "rp") {
                    return;
                }
                let block = matches!(tag, "br" | "div" | "p" | "li" | "ul" | "ol")
                    || (detailed && tag == "tr");
                if block && !text.is_empty() && !text.ends_with('\n') {
                    text.push('\n');
                }
                if let Some(content) = object.get("content") {
                    append(content, text, detailed);
                }
                if detailed
                    && tag == "img"
                    && let Some(alt) = object.get("alt").and_then(Value::as_str)
                {
                    text.push_str(alt);
                }
                if detailed && matches!(tag, "td" | "th") && !text.ends_with(char::is_whitespace) {
                    text.push(' ');
                }
                if block && !text.ends_with('\n') {
                    if detailed {
                        text.truncate(text.trim_end_matches(' ').len());
                    }
                    text.push('\n');
                }
            }
            _ => {}
        }
    }
    let mut text = String::new();
    append(node, &mut text, detailed);
    text.trim().to_owned()
}

fn push_text(values: &mut Vec<String>, text: &str) {
    let text = text.trim();
    if !text.is_empty() {
        values.push(text.to_owned());
    }
}
