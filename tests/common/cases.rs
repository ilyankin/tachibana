//! Reads test cases written as Markdown tables, so that a reader who knows the language but not Rust can review them.
//!
//! A table is a run of lines that start with `|`: the header, the `|---|` separator and the rows. Every table belongs to
//! the `##` heading above it. An empty cell and `—` both mean "no value". A `?` cell asks for the engine's answer:
//! [`compare`] fails the row and prints it filled in, or, with `CASES_UPDATE=1`, [`write_answers`] writes the answer
//! into the file. Written values are never overwritten, a changed answer stays a failure.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::Mutex,
};

pub(crate) struct Table {
    pub section: String,
    pub headers: Vec<String>,
    pub rows: Vec<Row>,
}

#[derive(Clone)]
pub(crate) struct Row {
    /// `file:line`, for failure messages and test names.
    pub at: String,
    path: PathBuf,
    line: usize,
    cells: Vec<(String, String)>,
}

impl Table {
    pub(crate) fn has(&self, header: &str) -> bool {
        self.headers.iter().any(|h| h == header)
    }
}

impl Row {
    /// The cell under `header`; `None` when it is empty or `—`. Panics when the table has no such column.
    pub(crate) fn get(&self, header: &str) -> Option<&str> {
        let (_, value) = self
            .cells
            .iter()
            .find(|(h, _)| h == header)
            .unwrap_or_else(|| panic!("{}: no column «{header}»", self.at));
        Some(value.as_str()).filter(|v| !v.is_empty() && *v != "—")
    }

    /// The cell under `header`, which must not be empty.
    pub(crate) fn value(&self, header: &str) -> &str {
        self.get(header)
            .unwrap_or_else(|| panic!("{}: empty «{header}»", self.at))
    }

    /// A test name: `file:line` and the first cell.
    pub(crate) fn name(&self) -> String {
        format!("{} {}", self.at, self.cells[0].1)
    }

    fn render(&self, answers: &[(&str, String)]) -> String {
        let cells: Vec<_> = self
            .cells
            .iter()
            .map(
                |(header, value)| match answers.iter().find(|(h, _)| h == header) {
                    Some((_, answer)) if value == "?" => answer.as_str(),
                    _ => value.as_str(),
                },
            )
            .collect();
        format!("| {} |", cells.join(" | "))
    }
}

/// Splits `| a | b |` into trimmed cells.
fn cells(line: &str) -> Vec<String> {
    let inner = line.trim().trim_start_matches('|').trim_end_matches('|');
    inner
        .split('|')
        .map(|cell| cell.trim().to_owned())
        .collect()
}

pub(crate) fn read(path: &Path) -> Vec<Table> {
    let text = fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let name = path.file_name().unwrap().to_string_lossy().into_owned();
    let mut tables: Vec<Table> = Vec::new();
    let mut section = String::new();
    let mut open = false;
    let mut lines = text.lines().enumerate().peekable();
    while let Some((index, line)) = lines.next() {
        if let Some(heading) = line.strip_prefix("## ") {
            section = heading.trim().to_owned();
        }
        if !line.trim_start().starts_with('|') {
            open = false;
            continue;
        }
        if !open {
            let separator = lines.next().map(|(_, l)| l).unwrap_or_default();
            assert!(
                separator.contains("---"),
                "{name}:{}: a table header must be followed by |---|",
                index + 1
            );
            tables.push(Table {
                section: section.clone(),
                headers: cells(line),
                rows: Vec::new(),
            });
            open = true;
            continue;
        }
        let table = tables.last_mut().unwrap();
        let values = cells(line);
        assert_eq!(
            values.len(),
            table.headers.len(),
            "{name}:{}: {} cells under {} headers",
            index + 1,
            values.len(),
            table.headers.len()
        );
        table.rows.push(Row {
            at: format!("{name}:{}", index + 1),
            path: path.to_owned(),
            line: index,
            cells: table.headers.iter().cloned().zip(values).collect(),
        });
    }
    tables
}

/// Rows whose `?` cells got an answer under `CASES_UPDATE=1`: file, line index and the filled line.
static ANSWERS: Mutex<Vec<(PathBuf, usize, String)>> = Mutex::new(Vec::new());

fn updating() -> bool {
    std::env::var_os("CASES_UPDATE").is_some_and(|v| v == "1")
}

/// Compares the engine's answer, column by column, with the row. `?` cells take the answer (see the module comment).
pub(crate) fn compare(row: &Row, answers: &[(&str, String)]) -> Result<(), String> {
    let asked = answers
        .iter()
        .any(|(column, _)| row.get(column) == Some("?"));
    let wrong: Vec<_> = answers
        .iter()
        .filter_map(|(column, answer)| {
            let wanted = row.get(column).unwrap_or("—");
            (wanted != "?" && wanted != answer)
                .then(|| format!("{column}: expected {wanted}, got {answer}"))
        })
        .collect();
    if asked && updating() {
        ANSWERS
            .lock()
            .unwrap()
            .push((row.path.clone(), row.line, row.render(answers)));
    }
    match (asked && !updating(), wrong.is_empty()) {
        (false, true) => Ok(()),
        (true, true) => Err(format!(
            "{}: engine output:\n{}",
            row.at,
            row.render(answers)
        )),
        (_, false) => Err(format!("{}: {}", row.at, wrong.join("; "))),
    }
}

/// Writes the answers that [`compare`] collected under `CASES_UPDATE=1` into their files.
pub(crate) fn write_answers() {
    let answers = std::mem::take(&mut *ANSWERS.lock().unwrap());
    let mut files: Vec<&PathBuf> = answers.iter().map(|(path, _, _)| path).collect();
    files.sort();
    files.dedup();
    for path in files {
        let text = fs::read_to_string(path).unwrap();
        let mut lines: Vec<&str> = text.split('\n').collect();
        for (_, line, filled) in answers.iter().filter(|(p, _, _)| p == path) {
            lines[*line] = filled;
        }
        fs::write(path, lines.join("\n")).unwrap();
        eprintln!("CASES_UPDATE: wrote answers to {}", path.display());
    }
}

/// `surface/lemma/normalized:POS1.POS2.POS3` per token, separated by spaces, consecutive from the start of `text`.
/// The lemma defaults to the surface and the normalized form to the lemma; missing POS levels are `*`; a trailing `?`
/// marks a token the analyzer does not know (OOV).
pub(crate) fn tokens(text: &str, written: &str) -> Result<Vec<tachibana::AnalyzedToken>, String> {
    use tachibana::{AnalyzedToken, Utf8Span};
    let mut start = 0;
    let mut tokens = Vec::new();
    for token in written.split_whitespace() {
        let (token, oov) = token
            .strip_suffix('?')
            .map_or((token, false), |t| (t, true));
        let (forms, pos) = token
            .split_once(':')
            .ok_or_else(|| format!("«{token}»: missing part of speech after `:`"))?;
        let mut forms = forms.split('/');
        let surface = forms.next().unwrap();
        let lemma = forms.next().unwrap_or(surface);
        let normalized = forms.next().unwrap_or(lemma);
        let mut levels: Vec<String> = pos.split('.').map(str::to_owned).collect();
        levels.resize(6, "*".to_owned());
        if !text[start..].starts_with(surface) {
            return Err(format!(
                "analysis does not match the text: «{surface}» at byte {start}"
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
        return Err("analysis ends before the text".into());
    }
    Ok(tokens)
}
