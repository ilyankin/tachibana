//! Public types for installed dictionaries, independent of SQLite's representation.

use serde::{Deserialize, Serialize};
use std::{
    fmt,
    str::FromStr,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use crate::{Error, model::SourceLocation};

macro_rules! uuid_id {
    ($name:ident) => {
        #[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name(String);
        impl $name {
            pub(crate) fn new() -> Self {
                Self(uuid::Uuid::new_v4().to_string())
            }
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }
        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                self.0.fmt(f)
            }
        }
        impl FromStr for $name {
            type Err = Error;
            fn from_str(value: &str) -> Result<Self, Error> {
                uuid::Uuid::parse_str(value)
                    .map(|id| Self(id.to_string()))
                    .map_err(|_| Error::InvalidId(value.to_owned()))
            }
        }
    };
}

uuid_id!(DictionaryId);
uuid_id!(SnapshotId);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EntryId(pub(crate) i64);

impl EntryId {
    pub fn get(self) -> i64 {
        self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntryRef {
    pub(crate) snapshot: SnapshotId,
    pub(crate) entry: EntryId,
}

impl EntryRef {
    pub fn snapshot(&self) -> &SnapshotId {
        &self.snapshot
    }
    pub fn id(&self) -> EntryId {
        self.entry
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MatchKind {
    Term,
    Reading,
    Both,
}

#[derive(Debug, Clone)]
pub struct LookupHit {
    pub entry: EntryRef,
    pub term: String,
    pub reading: String,
    pub source: SourceLocation,
    pub matched_as: MatchKind,
}

#[derive(Debug)]
pub struct LookupResults {
    pub hits: Vec<LookupHit>,
    pub truncated: bool,
}

#[derive(Debug, Clone)]
pub struct DictionaryInfo {
    pub dictionary_id: DictionaryId,
    pub snapshot_id: SnapshotId,
    pub title: String,
    pub revision: String,
    pub entry_count: u64,
    pub form_of_count: u64,
    pub resource_count: u64,
    pub source_sha256: String,
    /// Preserved as raw resources, not interpreted as semantic banks.
    pub uninterpreted_banks: Vec<String>,
    pub kinds: Vec<DictionaryKind>,
    /// Rows of the interpreted `term_meta` banks (frequency, pitch, IPA).
    pub meta_count: u64,
    /// `frequencyMode` of `index.json`: `rank-based` or `occurrence-based`.
    pub frequency_mode: Option<String>,
}

/// What an installed dictionary contains, in canonical order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DictionaryKind {
    Terms,
    Frequency,
    Pitch,
    Ipa,
    Kanji,
}

#[derive(Debug, Clone, Default)]
pub struct CancellationToken(Arc<AtomicBool>);

impl CancellationToken {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }
    pub(crate) fn check(&self) -> Result<(), Error> {
        if self.0.load(Ordering::Relaxed) {
            Err(Error::Cancelled)
        } else {
            Ok(())
        }
    }
}

#[derive(Debug, Clone)]
pub struct ImportLimits {
    pub max_files: usize,
    pub max_file_bytes: u64,
    pub max_total_bytes: u64,
    pub max_row_bytes: usize,
    pub max_entries: u64,
}

impl Default for ImportLimits {
    fn default() -> Self {
        Self {
            max_files: 4096,
            max_file_bytes: 32 * 1024 * 1024,
            max_total_bytes: 2 * 1024 * 1024 * 1024,
            max_row_bytes: 16 * 1024 * 1024,
            max_entries: 2_000_000,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct ImportOptions {
    /// None installs a new dictionary; Some publishes a new version of that ID.
    pub dictionary_id: Option<DictionaryId>,
    pub limits: ImportLimits,
    pub cancellation: CancellationToken,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportPhase {
    Terms,
    Meta,
    Resources,
    ReadyToPublish,
    Publishing,
}

#[derive(Debug, Clone, Copy)]
pub struct ImportProgress {
    pub phase: ImportPhase,
    pub entries: u64,
    pub meta_rows: u64,
}
