//! Term banks of an archive: parsed and prepared on several threads, delivered in archive order.
//!
//! The importing thread inflates the banks and takes the finished rows; everything between the two needs only the bytes
//! of one bank. The order of the rows, the errors and the limits do not depend on the number of threads.

use super::rows::BankRows;
use super::yomitan::read_file;
use crate::{
    Error, ImportOptions,
    model::{SourceLocation, TermEntry},
};
use std::{
    collections::VecDeque,
    io::{Read, Seek},
    num::NonZero,
    sync::{
        Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
};
use zip::ZipArchive;

/// The importing thread writes to SQLite about as long as two workers prepare rows, so more of them only wait.
const MAX_THREADS: usize = 3;
/// JSON of the banks that are read but not delivered yet. One larger bank still passes, alone. Twice as much saved 2%
/// of a Kolobok import for 30 MB of memory.
const MAX_BYTES_AHEAD: u64 = 16 * 1024 * 1024;
/// Below this much JSON, threads cost more than they save.
const MIN_PARALLEL_BYTES: u64 = 1024 * 1024;

/// What happens to a parsed row before the importing thread takes it.
pub(crate) trait TermStage: Sync {
    type Row: Send;
    /// Buffers of one thread.
    type State;

    fn state(&self) -> Result<Self::State, Error>;
    fn prepare(
        &self,
        state: &mut Self::State,
        location: SourceLocation,
        record: TermEntry,
    ) -> Result<Self::Row, Error>;
}

/// Delivers the records as they are.
pub(super) struct Records;

impl TermStage for Records {
    type Row = (SourceLocation, TermEntry);
    type State = ();

    fn state(&self) -> Result<(), Error> {
        Ok(())
    }

    fn prepare(
        &self,
        (): &mut (),
        location: SourceLocation,
        record: TermEntry,
    ) -> Result<Self::Row, Error> {
        Ok((location, record))
    }
}

#[derive(Clone)]
pub(super) struct Bank {
    pub number: u64,
    pub name: String,
    /// Declared uncompressed size.
    pub size: u64,
}

pub(super) struct TermRow<T> {
    pub row: T,
    /// FormOf links of the row.
    pub form_of: u64,
    /// Bytes of the bank up to the end of the row.
    pub position: u64,
}

pub(super) fn thread_count(banks: &[Bank]) -> usize {
    let bytes = banks.iter().map(|bank| bank.size).sum::<u64>();
    if bytes < MIN_PARALLEL_BYTES {
        return 1;
    }
    thread::available_parallelism()
        .map_or(1, NonZero::get)
        .min(MAX_THREADS)
        .min(banks.len())
}

/// Calls `accept` with every row of the banks in order, and with `None` at the end of each bank.
pub(super) fn visit<R: Read + Seek, S: TermStage>(
    archive: &mut ZipArchive<R>,
    options: &ImportOptions,
    banks: &[Bank],
    threads: usize,
    stage: &S,
    total: &mut u64,
    mut accept: impl FnMut(&Bank, Option<TermRow<S::Row>>) -> Result<(), Error>,
) -> Result<(), Error> {
    let stopped = AtomicBool::new(false);
    let (jobs, queue) = mpsc::channel::<Job<S::Row>>();
    let queue = Mutex::new(queue);
    thread::scope(|scope| {
        // Dropping the sender lets the workers finish.
        let jobs = jobs;
        let mut workers = 0;
        if threads > 1 {
            while workers < threads
                && thread::Builder::new()
                    .name("tachibana-import".into())
                    .spawn_scoped(scope, || work(&queue, options, stage, &stopped))
                    .is_ok()
            {
                workers += 1;
            }
        }
        let outcome = if workers == 0 {
            // Row by row, so that a browser holds one bank and no finished rows.
            visit_inline(archive, options, banks, stage, total, &mut accept)
        } else {
            Feed {
                archive,
                options,
                banks: banks.iter(),
                jobs,
                pending: VecDeque::new(),
                bytes_ahead: 0,
                max_pending: workers * 2,
            }
            .run(total, &mut accept)
        };
        if outcome.is_err() {
            stopped.store(true, Ordering::Relaxed);
        }
        outcome
    })
}

fn visit_inline<R: Read + Seek, S: TermStage>(
    archive: &mut ZipArchive<R>,
    options: &ImportOptions,
    banks: &[Bank],
    stage: &S,
    total: &mut u64,
    accept: &mut impl FnMut(&Bank, Option<TermRow<S::Row>>) -> Result<(), Error>,
) -> Result<(), Error> {
    let mut state = stage.state()?;
    for bank in banks {
        let bytes = read_file(archive, &bank.name, options, total)?;
        parse_bank(
            bank,
            &bytes,
            options,
            stage,
            &mut state,
            &AtomicBool::new(false),
            |row| accept(bank, Some(row)),
        )?;
        accept(bank, None)?;
    }
    Ok(())
}

struct Job<T> {
    bank: Bank,
    bytes: Vec<u8>,
    done: mpsc::Sender<Prepared<T>>,
}

/// The rows of a bank up to its first error.
struct Prepared<T> {
    rows: Vec<TermRow<T>>,
    outcome: Result<(), Error>,
}

fn work<S: TermStage>(
    queue: &Mutex<mpsc::Receiver<Job<S::Row>>>,
    options: &ImportOptions,
    stage: &S,
    stopped: &AtomicBool,
) {
    let mut state = None;
    loop {
        let job = queue.lock().unwrap_or_else(PoisonError::into_inner).recv();
        let Ok(job) = job else {
            return;
        };
        let mut rows = Vec::new();
        let outcome = match &mut state {
            Some(state) => Ok(state),
            None => stage.state().map(|new| state.insert(new)),
        }
        .and_then(|state| {
            parse_bank(
                &job.bank,
                &job.bytes,
                options,
                stage,
                state,
                stopped,
                |row| {
                    rows.push(row);
                    Ok(())
                },
            )
        });
        // The receiver is gone after an error in an earlier bank.
        let _ = job.done.send(Prepared { rows, outcome });
    }
}

struct Pending<'a, T> {
    bank: &'a Bank,
    bytes: u64,
    /// A bank that could not be read fails in its turn, after the rows before it.
    prepared: Result<mpsc::Receiver<Prepared<T>>, Error>,
}

/// The importing thread's side: reads banks ahead and delivers the finished ones in order.
struct Feed<'a, R, T> {
    archive: &'a mut ZipArchive<R>,
    options: &'a ImportOptions,
    banks: std::slice::Iter<'a, Bank>,
    jobs: mpsc::Sender<Job<T>>,
    pending: VecDeque<Pending<'a, T>>,
    bytes_ahead: u64,
    max_pending: usize,
}

impl<R: Read + Seek, T> Feed<'_, R, T> {
    fn run(
        mut self,
        total: &mut u64,
        accept: &mut impl FnMut(&Bank, Option<TermRow<T>>) -> Result<(), Error>,
    ) -> Result<(), Error> {
        loop {
            self.read_ahead(total);
            let Some(next) = self.pending.pop_front() else {
                return Ok(());
            };
            let prepared = next
                .prepared?
                .recv()
                .expect("an import worker answers every bank unless it panics");
            for row in prepared.rows {
                accept(next.bank, Some(row))?;
            }
            prepared.outcome?;
            accept(next.bank, None)?;
            self.bytes_ahead -= next.bytes;
        }
    }

    fn read_ahead(&mut self, total: &mut u64) {
        while self.pending.len() < self.max_pending
            && self.pending.back().is_none_or(|last| last.prepared.is_ok())
        {
            let Some(bank) = self.banks.as_slice().first() else {
                return;
            };
            if !self.pending.is_empty() && self.bytes_ahead + bank.size > MAX_BYTES_AHEAD {
                return;
            }
            self.banks.next();
            let mut bytes_read = 0;
            let prepared = read_file(self.archive, &bank.name, self.options, total).map(|bytes| {
                bytes_read = bytes.len() as u64;
                let (done, prepared) = mpsc::channel();
                // Workers leave only after the sender is dropped, or by a panic that the scope passes on.
                let _ = self.jobs.send(Job {
                    bank: bank.clone(),
                    bytes,
                    done,
                });
                prepared
            });
            self.bytes_ahead += bytes_read;
            self.pending.push_back(Pending {
                bank,
                bytes: bytes_read,
                prepared,
            });
        }
    }
}

fn parse_bank<S: TermStage>(
    bank: &Bank,
    bytes: &[u8],
    options: &ImportOptions,
    stage: &S,
    state: &mut S::State,
    stopped: &AtomicBool,
    mut emit: impl FnMut(TermRow<S::Row>) -> Result<(), Error>,
) -> Result<(), Error> {
    let mut rows = BankRows::new(bytes);
    let mut number = 0;
    while let Some(row) = rows.next().map_err(|source| Error::Json {
        file: bank.name.clone(),
        source,
    })? {
        if number <= 64 || number % 256 == 0 {
            options.cancellation.check()?;
            if stopped.load(Ordering::Relaxed) {
                return Err(Error::Cancelled);
            }
        }
        number += 1;
        if row.byte_len() > options.limits.max_row_bytes {
            return Err(Error::LimitExceeded {
                what: "row bytes",
                limit: options.limits.max_row_bytes as u64,
            });
        }
        let location = SourceLocation {
            bank: bank.number,
            row: number,
        };
        let record = row
            .into_record()
            .map_err(|source| Error::InvalidEntry { location, source })?;
        if record.term.is_empty() && record.reading.is_empty() {
            return Err(Error::InvalidArchive(format!(
                "{}, row {number}: term and reading are both empty",
                bank.name
            )));
        }
        let form_of = record.form_of().count() as u64;
        emit(TermRow {
            row: stage.prepare(state, location, record)?,
            form_of,
            position: (rows.position() as u64).min(bank.size),
        })?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Write};

    fn archive(banks: &[String]) -> (ZipArchive<Cursor<Vec<u8>>>, Vec<Bank>) {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let mut list = Vec::new();
        for (number, bank) in (1..).zip(banks) {
            let name = format!("term_bank_{number}.json");
            zip.start_file(&name, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(bank.as_bytes()).unwrap();
            list.push(Bank {
                number,
                name,
                size: bank.len() as u64,
            });
        }
        (ZipArchive::new(zip.finish().unwrap()).unwrap(), list)
    }

    /// Banks of different sizes, so that later ones finish first.
    fn banks() -> Vec<String> {
        (0..40)
            .map(|bank| {
                let rows: Vec<String> = (0..(bank * 37) % 90)
                    .map(|row| format!(r#"["語{bank}-{row}","","","",{row},["x"],{row},""]"#))
                    .collect();
                format!("[{}]", rows.join(","))
            })
            .collect()
    }

    /// What the importing thread sees, and the error that ends it.
    fn events(
        banks: &[String],
        options: &ImportOptions,
        threads: usize,
        mut fail_at: impl FnMut(usize) -> bool,
    ) -> (Vec<String>, Option<String>) {
        let (mut archive, list) = archive(banks);
        let mut events = Vec::new();
        let outcome = visit(
            &mut archive,
            options,
            &list,
            threads,
            &Records,
            &mut 0,
            |bank, row| {
                events.push(match row {
                    Some(row) => format!("{} {} {:?}", bank.name, row.position, row.row),
                    None => format!("{} end", bank.name),
                });
                if fail_at(events.len()) {
                    return Err(Error::InvalidLimit);
                }
                Ok(())
            },
        );
        (events, outcome.err().map(|error| error.to_string()))
    }

    #[test]
    fn threads_deliver_the_rows_in_archive_order() {
        let banks = banks();
        let options = ImportOptions::default();
        let inline = events(&banks, &options, 1, |_| false);
        assert_eq!(inline.1, None);
        for threads in [2, 3, 8] {
            assert_eq!(events(&banks, &options, threads, |_| false), inline);
        }
    }

    #[test]
    fn the_first_error_in_archive_order_wins() {
        let mut banks = banks();
        // A long bank fails at its end, while the broken ones after it fail at once.
        banks[11] = banks[11]
            .replace(']', "] ")
            .replacen("[\"x\"] ,10,", "5,10,", 1);
        assert_ne!(banks[11], self::banks()[11]);
        banks[12] = "{".into();
        banks[13] = r#"[["","","","",0,[],0,""]]"#.into();
        let mut small = ImportOptions::default();
        // Hit while reading ahead, but only reported after the banks before it.
        small.limits.max_total_bytes = banks[..11].iter().map(|bank| bank.len() as u64).sum();
        let mut rows = ImportOptions::default();
        rows.limits.max_row_bytes = 41;
        for options in [ImportOptions::default(), small, rows] {
            let inline = events(&banks, &options, 1, |_| false);
            assert!(inline.1.is_some());
            for threads in [2, 8] {
                assert_eq!(events(&banks, &options, threads, |_| false), inline);
            }
        }
    }

    #[test]
    fn an_error_or_a_cancellation_on_the_importing_thread_ends_the_workers() {
        let banks = banks();
        for threads in [1, 8] {
            let (seen, error) = events(&banks, &ImportOptions::default(), threads, |n| n == 100);
            assert_eq!(seen.len(), 100);
            assert_eq!(error, Some(Error::InvalidLimit.to_string()));

            let options = ImportOptions::default();
            let token = options.cancellation.clone();
            let (_, error) = events(&banks, &options, threads, |n| {
                if n == 100 {
                    token.cancel();
                }
                false
            });
            assert_eq!(error, Some(Error::Cancelled.to_string()));
        }
    }
}
