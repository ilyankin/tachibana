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
    CancellationToken, ContextAnalyzer, ContextMode, Engine, FrequencyDictionary, FrequencySource,
    contract::{CoordinateUnit, HostEngine, HostSession, ResolveRequest},
};
use tachibana_sudachi::SudachiAnalyzer;

const USAGE: &str = "usage: reader_taps <installation> <corpus.txt> <system.dic> <frequency.zip> \
[--cards] [--context automatic|disabled|required] [--profile contextual|extended] \
[--max-words N] [--lines N] [--all-chars] digest|dump|time <seconds>";

struct Taps {
    session: HostSession,
    context: ContextMode,
    max_words: Option<u32>,
    cards: bool,
    taps: Vec<(String, u32)>,
}

impl Taps {
    fn request(&self, id: u64, (text, position): &(String, u32)) -> ResolveRequest {
        let mut request =
            ResolveRequest::new(id, text.clone(), *position, CoordinateUnit::Utf8Bytes);
        request.context = Some(self.context);
        request.max_words = self.max_words;
        request
    }

    fn response(
        &self,
        id: u64,
        tap: &(String, u32),
    ) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
        let request = self.request(id, tap);
        let cancel = CancellationToken::default();
        Ok(if self.cards {
            serde_json::to_vec(&self.session.lookup_cards(&request, &cancel)?)?
        } else {
            let resolved = self.session.resolve(&request, &cancel)?;
            let encoded = serde_json::to_vec(&resolved)?;
            self.session.release_resolution(&resolved.resolution_id)?;
            encoded
        })
    }

    /// One lookup without serializing it, so that `time` measures the engine only.
    fn lookup(&self, id: u64, tap: &(String, u32)) -> Result<(), Box<dyn std::error::Error>> {
        let request = self.request(id, tap);
        let cancel = CancellationToken::default();
        if self.cards {
            std::hint::black_box(self.session.lookup_cards(&request, &cancel)?);
        } else {
            let resolved = self.session.resolve(&request, &cancel)?;
            self.session.release_resolution(&resolved.resolution_id)?;
            std::hint::black_box(resolved);
        }
        Ok(())
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut positional = Vec::new();
    let (mut cards, mut context, mut lines) = (false, ContextMode::Automatic, 3000);
    let mut max_words = None;
    let mut all_chars = false;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--cards" => cards = true,
            "--all-chars" => all_chars = true,
            "--context" => {
                context = match args.next().as_deref() {
                    Some("automatic") => ContextMode::Automatic,
                    Some("disabled") => ContextMode::Disabled,
                    Some("required") => ContextMode::Required,
                    _ => return Err(USAGE.into()),
                }
            }
            "--profile" => {
                context = match args.next().as_deref() {
                    Some("contextual") => ContextMode::Automatic,
                    Some("extended") => ContextMode::Disabled,
                    _ => return Err(USAGE.into()),
                }
            }
            "--max-words" => max_words = Some(args.next().ok_or(USAGE)?.parse()?),
            "--lines" => lines = args.next().ok_or(USAGE)?.parse()?,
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
        context,
        max_words,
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
