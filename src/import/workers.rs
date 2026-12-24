//! Term banks prepared outside the process of the import, for hosts without threads.
//!
//! A browser runs several instances of the module in Web Workers and passes bytes between them. The importing instance
//! reads the archive and writes to SQLite; a [`BankPreparer`] in each of the others turns a bank into packed rows.

use super::terms::{self, Bank};
use crate::{
    Error, ImportOptions,
    storage::prepared::{EntryStage, pack},
};
use std::{
    pin::pin,
    sync::atomic::AtomicBool,
    task::{Context, Poll, Waker},
};

/// Where an import sends its term banks.
pub trait BankWorkers {
    /// Resolves to the reply of [`BankPreparer::prepare`], or to `None` if the worker failed.
    type Reply: Future<Output = Option<Vec<u8>>>;

    /// Called once, before the first bank, if the archive is large enough. `dictionary` is for [`BankPreparer::new`].
    /// Returns how many banks may wait for a reply at once; 0 leaves them to the importing thread.
    fn start(&self, dictionary: &[u8]) -> usize;

    /// Sends a bank at once, before the reply is awaited.
    fn prepare(&self, bank: u64, max_row_bytes: usize, json: Vec<u8>) -> Self::Reply;
}

/// The worker's side of [`BankWorkers`].
pub struct BankPreparer {
    dictionary: Vec<u8>,
    state: <EntryStage<'static> as terms::TermStage>::State,
}

impl BankPreparer {
    /// Sets up the compression with the dictionary of the import.
    pub fn new(dictionary: Vec<u8>) -> Result<Self, Error> {
        let state = terms::TermStage::state(&EntryStage {
            dictionary: &dictionary,
        })?;
        Ok(Self { dictionary, state })
    }

    /// The packed rows of a bank. `None` if any of them has an error: the importing thread then prepares the bank
    /// again and reports it.
    pub fn prepare(&mut self, bank: u64, max_row_bytes: usize, json: &[u8]) -> Option<Vec<u8>> {
        let mut options = ImportOptions::default();
        options.limits.max_row_bytes = max_row_bytes;
        let bank = Bank {
            number: bank,
            name: String::new(),
            size: json.len() as u64,
        };
        let mut reply = Vec::with_capacity(json.len() / 3);
        terms::parse_bank(
            &bank,
            json,
            &options,
            &EntryStage {
                dictionary: &self.dictionary,
            },
            &mut self.state,
            &AtomicBool::new(false),
            |row| {
                pack(&row, &mut reply);
                Ok(())
            },
        )
        .ok()?;
        Some(reply)
    }
}

/// An import on the calling thread, or on threads of its own.
pub(crate) enum NoWorkers {}

impl BankWorkers for NoWorkers {
    type Reply = std::future::Ready<Option<Vec<u8>>>;

    fn start(&self, _: &[u8]) -> usize {
        match *self {}
    }

    fn prepare(&self, _: u64, _: usize, _: Vec<u8>) -> Self::Reply {
        match *self {}
    }
}

/// Runs an import without workers, which are all it could wait for.
#[expect(clippy::unreachable, reason = "only the reply of a worker is pending")]
pub(crate) fn run<T>(import: impl Future<Output = T>) -> T {
    match pin!(import).poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(value) => value,
        Poll::Pending => unreachable!("an import without workers does not wait"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Catalog;
    use rusqlite::types::Value;
    use std::{
        cell::RefCell,
        io::{Cursor, Write},
    };

    /// Prepares banks as a browser worker does, except those of `lost`.
    struct Local {
        preparer: RefCell<Option<BankPreparer>>,
        lost: fn(u64) -> bool,
        prepared: RefCell<Vec<u64>>,
    }

    impl Local {
        fn new(lost: fn(u64) -> bool) -> Self {
            Self {
                preparer: RefCell::default(),
                lost,
                prepared: RefCell::default(),
            }
        }
    }

    impl BankWorkers for Local {
        type Reply = std::future::Ready<Option<Vec<u8>>>;

        fn start(&self, dictionary: &[u8]) -> usize {
            *self.preparer.borrow_mut() = Some(BankPreparer::new(dictionary.to_vec()).unwrap());
            4
        }

        fn prepare(&self, bank: u64, max_row_bytes: usize, json: Vec<u8>) -> Self::Reply {
            let mut preparer = self.preparer.borrow_mut();
            let reply = match &mut *preparer {
                Some(preparer) if !(self.lost)(bank) => {
                    preparer.prepare(bank, max_row_bytes, &json)
                }
                _ => None,
            };
            if reply.is_some() {
                self.prepared.borrow_mut().push(bank);
            }
            std::future::ready(reply)
        }
    }

    /// Banks with every kind of field, large enough for workers.
    fn banks() -> Vec<String> {
        (0..6)
            .map(|bank| {
                let filler = "語".repeat(500);
                let rows: Vec<String> = (0..300)
                    .map(|row| match row % 4 {
                        0 => format!(r#"["語{row}","ご","n P","v1 vt",{row},["{filler}{bank}"],{row},"t"]"#),
                        1 => format!(r#"["語{row}","",null,"",-1.5e3,["{filler}"],-{row},""]"#),
                        2 => format!(r#"["語{row}","","","",9223372036854775807,[["辞書",["v5","過去"]]],0,""]"#),
                        _ => format!(r#"["","よ{row}",null,"",0,["a \"b\" c",{{"new":{row}}}],-9223372036854775808,""]"#),
                    })
                    .collect();
                format!("[{}]", rows.join(","))
            })
            .collect()
    }

    fn archive(banks: &[String]) -> Cursor<Vec<u8>> {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default();
        zip.start_file("index.json", options).unwrap();
        zip.write_all(br#"{"title":"T","revision":"1","format":3}"#)
            .unwrap();
        for (number, bank) in (1..).zip(banks) {
            zip.start_file(format!("term_bank_{number}.json"), options)
                .unwrap();
            zip.write_all(bank.as_bytes()).unwrap();
        }
        zip.finish().unwrap()
    }

    /// The rows of the snapshot and the progress, or the error.
    fn import(
        banks: &[String],
        options: &ImportOptions,
        workers: Option<&Local>,
    ) -> Result<(Vec<Vec<Value>>, Vec<String>), String> {
        let root = tempfile::tempdir().unwrap();
        let catalog = Catalog::open(root.path()).unwrap();
        let mut progress = Vec::new();
        let observe = |step| progress.push(format!("{step:?}"));
        let info = match workers {
            Some(_) => run(catalog.import_with(archive(banks), options, observe, workers)),
            None => catalog.import_reader(archive(banks), options, observe),
        }
        .map_err(|error| error.to_string())?;
        let path = root
            .path()
            .join("snapshots")
            .join(info.snapshot_id.as_str())
            .join(crate::storage::sqlite::FILE);
        let database = rusqlite::Connection::open(path).unwrap();
        let mut rows = Vec::new();
        for table in ["entries", "bodies", "form_of", "codec"] {
            let mut query = database.prepare(&format!("SELECT * FROM {table}")).unwrap();
            let columns = query.column_count();
            let table = query
                .query_map([], |row| (0..columns).map(|at| row.get(at)).collect())
                .unwrap();
            rows.extend(table.map(Result::unwrap));
        }
        Ok((rows, progress))
    }

    #[test]
    fn workers_change_neither_the_snapshot_nor_the_progress() {
        let banks = banks();
        let options = ImportOptions::default();
        let expected = import(&banks, &options, None).unwrap();
        assert!(expected.0.len() > 3600);
        for (lost, prepared) in [
            ((|_| false) as fn(u64) -> bool, vec![1, 2, 3, 4, 5, 6]),
            (|bank| bank % 2 == 0, vec![1, 3, 5]),
            (|_| true, vec![]),
        ] {
            let workers = Local::new(lost);
            assert!(import(&banks, &options, Some(&workers)).unwrap() == expected);
            assert_eq!(*workers.prepared.borrow(), prepared);
        }
    }

    #[test]
    fn workers_change_no_error() {
        let mut broken = banks();
        broken[3] = broken[3].replacen(r#""ご""#, "5", 1);
        broken[4] = "{".into();
        let mut entries = ImportOptions::default();
        entries.limits.max_entries = 700;
        let mut bytes = ImportOptions::default();
        bytes.limits.max_row_bytes = 1200;
        let mut total = ImportOptions::default();
        total.limits.max_total_bytes = 600_000;
        for (banks, options) in [
            (&broken, ImportOptions::default()),
            (&banks(), entries),
            (&banks(), bytes),
            (&banks(), total),
        ] {
            let expected = import(banks, &options, None).unwrap_err();
            let workers = Local::new(|_| false);
            assert_eq!(
                import(banks, &options, Some(&workers)).unwrap_err(),
                expected
            );
        }
    }
}
