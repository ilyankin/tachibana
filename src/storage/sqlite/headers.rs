use super::Reader;
use crate::{
    CancellationToken, EntryId, Error,
    installation::{EntryHeader, HeaderTag},
    model::SourceLocation,
};
use rusqlite::params_from_iter;
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

// Stay below SQLite's historical default of 999 bound variables.
#[cfg(not(test))]
const HEADER_BATCH_LIMIT: usize = 512;
#[cfg(test)]
const HEADER_BATCH_LIMIT: usize = 2;

impl Reader {
    /// Reads headers for distinct IDs in this snapshot. Missing rows are omitted.
    pub(crate) fn entry_headers(
        &self,
        ids: &[EntryId],
        cancel: &CancellationToken,
    ) -> Result<Vec<(EntryId, EntryHeader)>, Error> {
        cancel.check()?;
        let mut headers = Vec::with_capacity(ids.len());
        for chunk in ids.chunks(HEADER_BATCH_LIMIT) {
            let placeholders = vec!["?"; chunk.len()].join(",");
            let sql = format!(
                "SELECT id,term,reading,bank,row,rules,definition_tags,term_tags
                 FROM entries WHERE id IN ({placeholders})"
            );
            let mut statement = self
                .connection
                .prepare_cached(&sql)
                .map_err(Error::storage)?;
            let rows = statement
                .query_map(params_from_iter(chunk.iter().map(|id| id.0)), |row| {
                    let rules: String = row.get(5)?;
                    let definition_tags: Option<String> = row.get(6)?;
                    let term_tags: String = row.get(7)?;
                    Ok((
                        EntryId(row.get(0)?),
                        EntryHeader {
                            term: row.get(1)?,
                            reading: row.get(2)?,
                            source: SourceLocation {
                                bank: row.get(3)?,
                                row: row.get(4)?,
                            },
                            rules: rules.split_whitespace().map(str::to_owned).collect(),
                            definition_tags: header_tags(
                                definition_tags.as_deref().unwrap_or_default(),
                            ),
                            term_tags: header_tags(&term_tags),
                        },
                    ))
                })
                .map_err(Error::storage)?;
            for row in rows {
                headers.push(row.map_err(Error::storage)?);
            }
            cancel.check()?;
        }
        let names: HashSet<_> = headers
            .iter()
            .flat_map(|(_, header)| header.definition_tags.iter().chain(&header.term_tags))
            .map(|tag| tag.name.as_str())
            .collect();
        let names: Vec<_> = names.into_iter().collect();
        let categories = self.header_tag_categories(&names, cancel)?;
        for (_, header) in &mut headers {
            for tag in header
                .definition_tags
                .iter_mut()
                .chain(&mut header.term_tags)
            {
                tag.category = categories.get(&tag.name).cloned();
            }
        }
        cancel.check()?;
        Ok(headers)
    }

    fn header_tag_categories(
        &self,
        names: &[&str],
        cancel: &CancellationToken,
    ) -> Result<HashMap<String, Arc<str>>, Error> {
        let mut categories = HashMap::new();
        for chunk in names.chunks(HEADER_BATCH_LIMIT) {
            cancel.check()?;
            let placeholders = vec!["?"; chunk.len()].join(",");
            let sql = format!("SELECT name,category FROM tags WHERE name IN ({placeholders})");
            let mut statement = self
                .connection
                .prepare_cached(&sql)
                .map_err(Error::storage)?;
            let rows = statement
                .query_map(params_from_iter(chunk.iter().copied()), |row| {
                    let category: String = row.get(1)?;
                    Ok((row.get(0)?, Arc::from(category)))
                })
                .map_err(Error::storage)?;
            for row in rows {
                let (name, category) = row.map_err(Error::storage)?;
                categories.insert(name, category);
            }
        }
        cancel.check()?;
        Ok(categories)
    }
}

fn header_tags(raw: &str) -> Vec<HeaderTag> {
    raw.split_whitespace()
        .map(|name| HeaderTag {
            name: name.to_owned(),
            category: None,
        })
        .collect()
}

#[cfg(all(test, feature = "import", not(target_family = "wasm")))]
mod tests {
    use super::Reader;
    use crate::{
        CancellationToken, EntryId, Error, Importer, engine::header_batch::install,
        storage::Location,
    };
    use rusqlite::functions::FunctionFlags;
    use serde_json::json;

    fn snapshot(root: &std::path::Path) -> Reader {
        let importer = Importer::open(root).unwrap();
        let info = install(
            &importer,
            "Batch fixture",
            json!([
                [
                    "食べる",
                    "たべる",
                    "common\tunknown　common",
                    "v1",
                    0,
                    ["eat"],
                    1,
                    "w'ord misc common"
                ],
                ["飲む", "のむ", "", "v5", 0, ["drink"], 2, ""],
                ["読む", "よむ", null, "v5", 0, ["read"], 3, ""]
            ]),
            json!([
                ["common", "frequency", 0, "", 0],
                ["w'ord", "partOfSpeech", 0, "", 0],
                ["misc", "", 0, "", 0],
                ["unused", "frequency", 0, "", 0]
            ]),
            None,
        );
        Reader::open(
            &Location::Directory(root.into()),
            &info.dictionary_id,
            &info.snapshot_id,
            None,
        )
        .unwrap()
    }

    #[test]
    fn header_batch_reads_only_referenced_categories() {
        let temp = tempfile::tempdir().unwrap();
        let reader = snapshot(temp.path());
        // Reading an unrelated category, a note, or a body must fail this test.
        reader.connection.execute_batch(
            "CREATE TEMP VIEW tags AS
             SELECT name, CASE WHEN name = 'unused' THEN json('invalid category') ELSE category END AS category,
                    ord, json('invalid note') AS notes, score
             FROM main.tags;
             CREATE TEMP VIEW bodies AS SELECT entry_id, json('invalid body') AS json FROM main.bodies;"
        ).unwrap();
        let headers = reader
            .entry_headers(
                &[EntryId(2), EntryId(9), EntryId(1), EntryId(3)],
                &CancellationToken::default(),
            )
            .unwrap();
        assert_eq!(headers.len(), 3);
        assert_eq!(reader.article_reads(), 0);
        let (_, tagged) = headers.iter().find(|(id, _)| *id == EntryId(1)).unwrap();
        assert!(
            tagged
                .definition_tags
                .iter()
                .map(|tag| tag.category.as_deref())
                .eq([Some("frequency"), None, Some("frequency")])
        );
        assert!(
            tagged
                .term_tags
                .iter()
                .map(|tag| tag.category.as_deref())
                .eq([Some("partOfSpeech"), Some(""), Some("frequency")])
        );
    }

    #[test]
    fn header_batch_checks_cancellation_before_and_between_chunks() {
        let temp = tempfile::tempdir().unwrap();
        let reader = snapshot(temp.path());
        let cancel = CancellationToken::default();
        let signal = cancel.clone();
        reader
            .connection
            .create_scalar_function(
                "cancel_and_return",
                1,
                FunctionFlags::SQLITE_UTF8,
                move |ctx| {
                    signal.cancel();
                    ctx.get::<String>(0)
                },
            )
            .unwrap();
        reader.connection.execute_batch(
            "CREATE TEMP VIEW entries AS
             SELECT id, bank, row, CASE WHEN id = 3 THEN json('second chunk') ELSE cancel_and_return(term) END AS term,
                    reading, rules, definition_tags, term_tags
             FROM main.entries;"
        ).unwrap();
        assert!(reader.entry_headers(&[], &cancel).unwrap().is_empty());
        assert!(matches!(
            reader.entry_headers(&[EntryId(1), EntryId(2), EntryId(3)], &cancel),
            Err(Error::Cancelled)
        ));
        assert!(cancel.is_cancelled());
        assert!(matches!(
            reader.entry_headers(&[EntryId(3)], &cancel),
            Err(Error::Cancelled)
        ));
        assert_eq!(reader.article_reads(), 0);
    }
}
