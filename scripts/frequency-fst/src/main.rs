//! Representation benchmark only. Production storage and its compatibility stay unchanged.
#![forbid(unsafe_code)]

use std::{error::Error, hint::black_box, io::Write, time::Instant};

fn key(term: &str, reading: &str) -> Vec<u8> {
    let mut key = Vec::with_capacity(term.len() + reading.len() + 2);
    for &byte in term.as_bytes() {
        if byte == 0 {
            key.extend_from_slice(&[0, 255]);
        } else {
            key.push(byte);
        }
    }
    key.extend_from_slice(&[0, 0]);
    for &byte in reading.as_bytes() {
        if byte == 0 {
            key.extend_from_slice(&[0, 255]);
        } else {
            key.push(byte);
        }
    }
    key
}

fn encode(value: i64) -> u64 {
    (value as u64) ^ (1 << 63)
}
fn decode(value: u64) -> i64 {
    (value ^ (1 << 63)) as i64
}

#[derive(Clone, Copy)]
struct Entry {
    offset: u32,
    term_len: u16,
    reading_len: u16,
    order_key: i64,
}

impl Entry {
    fn strings<'a>(&self, arena: &'a str) -> (&'a str, &'a str) {
        let start = self.offset as usize;
        let mid = start + self.term_len as usize;
        (
            &arena[start..mid],
            &arena[mid..mid + self.reading_len as usize],
        )
    }
}

fn binary_get(entries: &[Entry], arena: &str, term: &str, reading: &str) -> Option<i64> {
    let start = entries.partition_point(|entry| entry.strings(arena).0 < term);
    let first = entries.get(start)?;
    if first.strings(arena).0 != term {
        return None;
    }
    let fallback = (first.reading_len == 0).then_some(first.order_key);
    if reading.is_empty() {
        return fallback;
    }
    entries[start..]
        .iter()
        .take_while(|entry| entry.strings(arena).0 == term)
        .find(|entry| entry.strings(arena).1 == reading)
        .map(|entry| entry.order_key)
        .or(fallback)
}

fn fst_get(map: &fst::Map<&[u8]>, term: &str, reading: &str) -> Option<i64> {
    map.get(key(term, reading))
        .or_else(|| {
            if reading.is_empty() {
                None
            } else {
                map.get(key(term, ""))
            }
        })
        .map(decode)
}

fn main() -> Result<(), Box<dyn Error>> {
    let input = std::env::args().nth(1).ok_or("expected JPFI input")?;
    let output = std::env::args().nth(2).ok_or("expected new FST output")?;
    let bytes = std::fs::read(input)?;
    if bytes.len() < 12 || &bytes[..4] != b"JPFI" {
        return Err("invalid JPFI header".into());
    }
    let count = u32::from_le_bytes(bytes[4..8].try_into()?) as usize;
    let arena_len = u32::from_le_bytes(bytes[8..12].try_into()?) as usize;
    if bytes.len() != 12 + arena_len + count * 12 {
        return Err("invalid JPFI length".into());
    }
    let start = Instant::now();
    let arena = std::str::from_utf8(&bytes[12..12 + arena_len])?;
    let mut entries = Vec::with_capacity(count);
    let mut offset = 0u32;
    for raw in bytes[12 + arena_len..].as_chunks::<12>().0 {
        let term_len = u16::from_le_bytes(raw[0..2].try_into()?);
        let reading_len = u16::from_le_bytes(raw[2..4].try_into()?);
        let next = offset as usize + term_len as usize + reading_len as usize;
        if next > arena.len()
            || !arena.is_char_boundary(next)
            || !arena.is_char_boundary(offset as usize + term_len as usize)
        {
            return Err("invalid JPFI boundaries".into());
        }
        entries.push(Entry {
            offset,
            term_len,
            reading_len,
            order_key: i64::from_le_bytes(raw[4..12].try_into()?),
        });
        offset = next.try_into()?;
    }
    if offset as usize != arena.len() {
        return Err("unreferenced JPFI arena tail".into());
    }
    let parse_ms = start.elapsed().as_secs_f64() * 1000.0;
    let start = Instant::now();
    let mut pairs: Vec<_> = entries
        .iter()
        .map(|entry| {
            let (term, reading) = entry.strings(arena);
            (key(term, reading), encode(entry.order_key))
        })
        .collect();
    pairs.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    let mut builder = fst::MapBuilder::memory();
    for (key, value) in pairs {
        builder.insert(key, value)?;
    }
    let compiled = builder.into_inner()?;
    let build_ms = start.elapsed().as_secs_f64() * 1000.0;
    let start = Instant::now();
    let map = fst::Map::new(compiled.as_slice())?;
    let open_ms = start.elapsed().as_secs_f64() * 1000.0;
    let mut fallback_checks = 0;
    for entry in &entries {
        let (term, reading) = entry.strings(arena);
        assert_eq!(fst_get(&map, term, reading), Some(entry.order_key));
        for query in ["", "__missing_reading__"] {
            assert_eq!(
                fst_get(&map, term, query),
                binary_get(&entries, arena, term, query)
            );
            fallback_checks += 1;
        }
    }
    let probes: Vec<_> = entries
        .iter()
        .step_by((count / 10000).max(1))
        .map(|entry| entry.strings(arena))
        .collect();
    let iterations = 10;
    let start = Instant::now();
    for _ in 0..iterations {
        for &(term, reading) in &probes {
            black_box(binary_get(
                &entries,
                arena,
                black_box(term),
                black_box(reading),
            ));
        }
    }
    let binary_ns = start.elapsed().as_nanos() as f64 / (iterations * probes.len()) as f64;
    let start = Instant::now();
    for _ in 0..iterations {
        for &(term, reading) in &probes {
            black_box(fst_get(&map, black_box(term), black_box(reading)));
        }
    }
    let fst_ns = start.elapsed().as_nanos() as f64 / (iterations * probes.len()) as f64;
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(output)?
        .write_all(&compiled)?;
    println!(
        "{}",
        serde_json::to_string_pretty(
            &serde_json::json!({"entries":count,"arena_bytes":arena_len,"jpfi_encoded_bytes":bytes.len(),"jpfi_resident_payload_bytes":arena_len + entries.len() * std::mem::size_of::<Entry>(),"fst_bytes":compiled.len(),"jpfi_decode_ms":parse_ms,"fst_build_ms":build_ms,"fst_open_buffer_ms":open_ms,"binary_lookup_mean_ns":binary_ns,"fst_lookup_mean_ns":fst_ns,"exact_checks":count,"fallback_checks":fallback_checks,"probes_per_iteration":probes.len(),"iterations":iterations,"scope":"native representation prototype; I/O, zstd decompression and Wasm excluded"})
        )?
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn signed_keys_roundtrip_and_keep_order_including_extremes() {
        let values = [i64::MIN, -123, -1, 0, 1, 123, i64::MAX];
        for value in values {
            assert_eq!(decode(encode(value)), value);
        }
        assert!(
            values
                .windows(2)
                .all(|pair| encode(pair[0]) < encode(pair[1]))
        );
    }
    #[test]
    fn pair_keys_distinguish_embedded_nuls_and_fallbacks() {
        let pairs = [("a", "b\0c", -1), ("a\0b", "c", 3), ("a", "", 5)];
        let mut encoded: Vec<_> = pairs
            .iter()
            .map(|&(t, r, v)| (key(t, r), encode(v)))
            .collect();
        encoded.sort();
        let map = fst::Map::from_iter(encoded).unwrap();
        let view = fst::Map::new(map.as_fst().as_bytes()).unwrap();
        for (term, reading, value) in pairs {
            assert_eq!(fst_get(&view, term, reading), Some(value));
        }
        assert_eq!(fst_get(&view, "a", "absent"), Some(5));
        assert_eq!(fst_get(&view, "absent", ""), None);
    }
}
