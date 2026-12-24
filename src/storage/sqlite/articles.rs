use super::{BATCH_LIMIT, Reader, parse_body};
use crate::{CancellationToken, Entry, EntryId, Error, SourceLocation};
use rusqlite::params_from_iter;
use std::sync::Arc;

impl Reader {
    /// Fetch distinct rows for this snapshot. The caller restores presentation order by reference.
    pub(crate) fn articles(
        &self,
        ids: &[EntryId],
        cancel: &CancellationToken,
    ) -> Result<Vec<(EntryId, Arc<Entry>)>, Error> {
        cancel.check()?;
        let mut entries = Vec::with_capacity(ids.len());
        let mut missing = Vec::new();
        let mut cache = self.articles.borrow_mut();
        for &id in ids {
            match cache.get(id) {
                Some(article) => entries.push((id, article)),
                None => missing.push(id),
            }
        }
        for chunk in missing.chunks(BATCH_LIMIT) {
            cancel.check()?;
            let placeholders = vec!["?"; chunk.len()].join(",");
            // Keep entries with missing bodies visible as corrupt rows.
            let sql=format!(
                "SELECT e.id,e.bank,e.row,b.json FROM entries e LEFT JOIN bodies b ON b.entry_id=e.id
                 WHERE e.id IN ({placeholders})"
            );
            let mut statement = self
                .connection
                .prepare_cached(&sql)
                .map_err(Error::storage)?;
            let mut rows = statement
                .query(params_from_iter(chunk.iter().map(|id| id.0)))
                .map_err(Error::storage)?;
            while let Some(row) = rows.next().map_err(Error::storage)? {
                cancel.check()?;
                #[cfg(all(test, feature = "import", not(target_family = "wasm")))]
                self.article_reads.set(self.article_reads.get() + 1);
                #[cfg(all(test, feature = "import", not(target_family = "wasm")))]
                super::row_probe::reached(false);
                let id = EntryId(row.get(0).map_err(Error::storage)?);
                let source = SourceLocation {
                    bank: row.get(1).map_err(Error::storage)?,
                    row: row.get(2).map_err(Error::storage)?,
                };
                let json = self.body_json(row.get_ref(3).map_err(Error::storage)?)?;
                let record = parse_body(&json)?;
                let article = Arc::new(Entry::new(source, record));
                cache.insert(id, Arc::clone(&article), json.len());
                entries.push((id, article));
            }
        }
        Ok(entries)
    }
}
