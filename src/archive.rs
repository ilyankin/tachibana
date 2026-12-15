//! Eager in-memory reader for callers that do not need a persistent installation.

use crate::{DictionaryMetadata, Entry, Error, import};
use std::{
    collections::HashMap,
    fs::File,
    io::{Read, Seek},
    path::Path,
};

/// Eager in-memory ZIP reader without an installation. [`crate::Catalog`] and [`crate::Engine`] keep a persistent one.
#[derive(Debug)]
pub struct YomitanArchive {
    metadata: DictionaryMetadata,
    entries: Vec<Entry>,
    index: HashMap<String, Vec<usize>>,
}

impl YomitanArchive {
    /// Opens the Yomitan ZIP archive at `path` and loads all entries into memory.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, Error> {
        Self::from_reader(File::open(path).map_err(Error::Io)?)
    }

    /// Reads source records directly from ZIP, retaining their complete glossary.
    pub fn from_reader(reader: impl Read + Seek) -> Result<Self, Error> {
        let mut entries = Vec::new();
        let mut index: HashMap<String, Vec<usize>> = HashMap::new();
        let metadata = import::yomitan::read_archive(reader, |location, record| {
            let id = entries.len();
            index.entry(record.term.clone()).or_default().push(id);
            let reading = record.effective_reading();
            if reading != record.term {
                index.entry(reading.to_owned()).or_default().push(id);
            }
            entries.push(Entry::new(location, record));
            Ok(())
        })?;
        Ok(Self {
            metadata,
            entries,
            index,
        })
    }

    /// Parsed `index.json` metadata of the archive.
    pub fn metadata(&self) -> &DictionaryMetadata {
        &self.metadata
    }

    /// All term entries in numeric bank and row order.
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// Exact spelling or effective reading matches in numeric bank/row order.
    /// Does not normalize text, deinflect words, follow FormOf or rank results.
    pub fn lookup(&self, query: &str) -> impl Iterator<Item = &Entry> {
        self.index
            .get(query)
            .into_iter()
            .flatten()
            .map(|&id| &self.entries[id])
    }
}
