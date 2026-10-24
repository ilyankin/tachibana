//! Text projections do not replace the original glossary stored in the model.
use crate::model::{GlossaryKind, TermEntry};
use serde_json::Value;

/// Translations according to Kolobok/Jitendex semantic markers.
/// Images, unknown values and FormOf remain in the model, without rendering here.
pub fn kolobok_meanings(record: &TermEntry) -> serde_json::Result<Vec<String>> {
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
                    Some("glossary") => {
                        if let Value::Array(items) = content {
                            for item in items {
                                push_text(meanings, &plain_text(item));
                            }
                        } else {
                            push_text(meanings, &plain_text(content));
                        }
                    }
                    Some("info-gloss-content") => push_text(meanings, &plain_text(content)),
                    _ => extract_marked_meanings(content, meanings),
                }
            }
        }
        _ => {}
    }
}

fn plain_text(node: &Value) -> String {
    fn append(node: &Value, text: &mut String) {
        match node {
            Value::String(value) => text.push_str(value),
            Value::Array(nodes) => {
                for node in nodes {
                    append(node, text);
                }
            }
            Value::Object(object) => {
                let tag = object.get("tag").and_then(Value::as_str).unwrap_or("");
                if matches!(tag, "rt" | "rp") {
                    return;
                }
                let block = matches!(tag, "br" | "div" | "p" | "li" | "ul" | "ol");
                if block && !text.is_empty() && !text.ends_with('\n') {
                    text.push('\n');
                }
                if let Some(content) = object.get("content") {
                    append(content, text);
                }
                if block && !text.ends_with('\n') {
                    text.push('\n');
                }
            }
            _ => {}
        }
    }
    let mut text = String::new();
    append(node, &mut text);
    text.trim().to_owned()
}

fn push_text(values: &mut Vec<String>, text: &str) {
    let text = text.trim();
    if !text.is_empty() {
        values.push(text.to_owned());
    }
}
