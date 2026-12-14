//! Reader taps over a text corpus, for checking that a change keeps every response and for timing it.
//!
//! By default, tap each Sudachi token start except punctuation and blanks in the first `--lines` lines.
//! With `--all-chars`, tap every non-whitespace character, including punctuation and positions inside tokens.
//! `digest` prints one FNV-1a hash of the serialized responses of all
//! taps, `dump` prints one JSON line per tap for `diff`, and `time` repeats the taps for the given seconds and prints
//! p50, p95 and p99 of the lookups without serialization. See “Compare tap output before and after a change” in `tests/README.md`.

use std::{
    io::{BufRead, Write},
    sync::Arc,
    time::{Duration, Instant},
};
use tachibana::{
    ContextAnalyzer, Engine, FrequencyDictionary, FrequencySource,
    contract::{
        CoordinateUnit, HostEngine, HostSession, ReaderLookupOptions, ReaderLookupProfile,
        ReaderLookupRequest,
    },
};
use tachibana_sudachi::SudachiAnalyzer;

const USAGE: &str = "usage: reader_taps <installation> <corpus.txt> <system.dic> <frequency.zip> \
[--cards] [--profile contextual|extended] [--lines N] [--all-chars] [--normalized-spelling true|false] \
[--drop-particle-homophones true|false] digest|dump|time <seconds>";

struct Taps {
    session: HostSession,
    config: ReaderLookupOptions,
    cards: bool,
    taps: Vec<(String, u32)>,
}

impl Taps {
    fn request(id: u64, (text, position): &(String, u32)) -> ReaderLookupRequest {
        ReaderLookupRequest::new(id, text.clone(), *position, CoordinateUnit::Utf8Bytes)
    }

    fn response(
        &self,
        id: u64,
        tap: &(String, u32),
    ) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
        let request = Self::request(id, tap);
        Ok(if self.cards {
            serde_json::to_vec(
                &self
                    .session
                    .lookup_reader_cards(&request.clone().with_options(self.config.clone()))?,
            )?
        } else {
            serde_json::to_vec(
                &self
                    .session
                    .lookup_reader(&request.clone().with_options(self.config.clone()))?,
            )?
        })
    }

    /// One lookup without serializing it, so that `time` measures the engine only.
    fn lookup(&self, id: u64, tap: &(String, u32)) -> Result<(), Box<dyn std::error::Error>> {
        let request = Self::request(id, tap);
        if self.cards {
            std::hint::black_box(
                self.session
                    .lookup_reader_cards(&request.clone().with_options(self.config.clone()))?,
            );
        } else {
            std::hint::black_box(
                self.session
                    .lookup_reader(&request.clone().with_options(self.config.clone()))?,
            );
        }
        Ok(())
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut positional = Vec::new();
    let (mut cards, mut profile, mut lines) = (false, ReaderLookupProfile::Contextual, 3000);
    let mut drop_homophones = None;
    let mut normalized_spelling = None;
    let mut all_chars = false;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--cards" => cards = true,
            "--all-chars" => all_chars = true,
            "--normalized-spelling" => {
                normalized_spelling = Some(args.next().ok_or(USAGE)?.parse()?)
            }
            "--profile" => {
                profile = match args.next().as_deref() {
                    Some("contextual") => ReaderLookupProfile::Contextual,
                    Some("extended") => ReaderLookupProfile::Extended,
                    _ => return Err(USAGE.into()),
                }
            }
            "--lines" => lines = args.next().ok_or(USAGE)?.parse()?,
            "--drop-particle-homophones" => {
                drop_homophones = Some(args.next().ok_or(USAGE)?.parse()?);
            }
            _ => positional.push(arg),
        }
    }
    let [store, corpus, system, frequency, mode, rest @ ..] = positional.as_slice() else {
        return Err(USAGE.into());
    };
    let analyzer = Arc::new(SudachiAnalyzer::open(system)?);
    let frequency = FrequencyDictionary::open(frequency, None)?
        .ok_or("the frequency archive declares no frequencyMode")?;
    let engine = Engine::open(store)?
        .with_context_analyzer(analyzer.clone())
        .with_frequency(FrequencySource::Archive(Arc::new(frequency)));
    let mut config = ReaderLookupOptions::default();
    config.profile = profile;
    config.normalized_spelling = normalized_spelling;
    config.drop_particle_homophones = drop_homophones;
    let mut taps = Vec::new();
    let reader = std::io::BufReader::new(std::fs::File::open(corpus)?);
    for line in reader.lines().take(lines) {
        let text = line?;
        if all_chars {
            for (byte, ch) in text.char_indices() {
                if !ch.is_whitespace() {
                    taps.push((text.clone(), u32::try_from(byte)?));
                }
            }
            continue;
        }
        for token in analyzer.analyze(&text)? {
            if token.span.start() < token.span.end()
                && !matches!(token.pos[0].as_str(), "補助記号" | "空白")
            {
                taps.push((text.clone(), u32::try_from(token.span.start().get())?));
            }
        }
    }
    let taps = Taps {
        session: HostEngine::from(engine).session()?,
        config,
        cards,
        taps,
    };
    let mut out = std::io::stdout().lock();
    match (mode.as_str(), rest) {
        ("digest", []) => {
            let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
            for (id, tap) in (1..).zip(&taps.taps) {
                for byte in taps.response(id, tap)? {
                    hash = (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
                }
            }
            writeln!(out, "digest {hash:016x} taps {}", taps.taps.len())?;
        }
        ("dump", []) => {
            for (id, tap) in (1..).zip(&taps.taps) {
                out.write_all(&taps.response(id, tap)?)?;
                out.write_all(b"\n")?;
            }
        }
        ("time", [seconds]) => {
            if taps.taps.is_empty() {
                return Err("no taps to time".into());
            }
            let budget = Duration::from_secs(seconds.parse()?);
            let (start, mut times) = (Instant::now(), Vec::new());
            'taps: for id in 1.. {
                for tap in &taps.taps {
                    let started = Instant::now();
                    taps.lookup(id, tap)?;
                    times.push(started.elapsed());
                    if start.elapsed() > budget {
                        break 'taps;
                    }
                }
            }
            times.sort();
            let quantile =
                |q: f64| times[((times.len() - 1) as f64 * q) as usize].as_secs_f64() * 1e3;
            writeln!(
                out,
                "taps {} timed {} p50 {:.3} ms p95 {:.3} ms p99 {:.3} ms",
                taps.taps.len(),
                times.len(),
                quantile(0.5),
                quantile(0.95),
                quantile(0.99)
            )?;
        }
        _ => return Err(USAGE.into()),
    }
    Ok(())
}
