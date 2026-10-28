//! Compares C libzstd and structured-zstd on the article bodies of one installed snapshot (decision 0024): whether each
//! reads the other's frames, the size of the bodies with each trained dictionary, and the time of every step.
//!
//! cargo run --release --example zstd_compare -- <root>/snapshots/<id>/dictionary.sqlite3
//! The snapshot must have `bodies_codec` `zstd-dict-1`, as the import of this build writes it.
use rusqlite::Connection;
use std::time::Instant;
use structured_zstd::{
    decoding::{DictionaryHandle, FrameDecoder},
    dictionary::{FastCoverOptions, FinalizeOptions, optimize_fastcover_dict},
    encoding::{CompressionLevel, FrameCompressor},
};

fn main() {
    let path = std::env::args().nth(1).unwrap();
    let db = Connection::open(&path).unwrap();
    let codec: String = db
        .query_row(
            "SELECT value FROM metadata WHERE key='bodies_codec'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let c_dict: Vec<u8> = db
        .query_row("SELECT dict FROM codec", [], |r| r.get(0))
        .unwrap();
    let mut stmt = db
        .prepare("SELECT json FROM bodies ORDER BY entry_id")
        .unwrap();
    let frames: Vec<Vec<u8>> = stmt
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    println!(
        "codec {codec}, dictionary {} bytes, {} frames, {} bytes",
        c_dict.len(),
        frames.len(),
        frames.iter().map(Vec::len).sum::<usize>()
    );

    // 1. C reads its own frames: the plain bodies.
    let t = Instant::now();
    let mut c_dec = zstd::bulk::Decompressor::with_dictionary(&c_dict).unwrap();
    let bodies: Vec<Vec<u8>> = frames
        .iter()
        .map(|f| {
            let n = zstd::zstd_safe::get_frame_content_size(f).unwrap().unwrap() as usize;
            c_dec.decompress(f, n).unwrap()
        })
        .collect();
    println!(
        "C decompress C frames: {:.2} s, plain {} bytes",
        t.elapsed().as_secs_f64(),
        bodies.iter().map(Vec::len).sum::<usize>()
    );

    // 2. Rust reads the C frames with the C dictionary.
    let t = Instant::now();
    let handle = DictionaryHandle::decode_dict(&c_dict).unwrap();
    let mut dec = FrameDecoder::new();
    let mut same = 0;
    for (f, b) in frames.iter().zip(&bodies) {
        let mut out = vec![0u8; b.len()];
        let n = dec
            .decode_all_with_dict_handle(f, &mut out, &handle)
            .unwrap();
        same += usize::from(n == b.len() && out == *b);
    }
    println!(
        "Rust decompress C frames: {:.2} s, identical {same}/{}",
        t.elapsed().as_secs_f64(),
        bodies.len()
    );

    // 3. Training on the first 4000 bodies, as the importer samples them, and compression at level 3.
    let samples = &bodies[..4000];
    let flat: Vec<u8> = samples.concat();
    let sizes: Vec<usize> = samples.iter().map(Vec::len).collect();
    let t = Instant::now();
    let c_trained = zstd::dict::from_samples(samples, 65_536).unwrap();
    println!(
        "C train: {:.2} s, {} bytes",
        t.elapsed().as_secs_f64(),
        c_trained.len()
    );
    let t = Instant::now();
    let (r_trained, chosen) = optimize_fastcover_dict(
        &flat,
        &sizes,
        65_536,
        &FastCoverOptions::default(),
        FinalizeOptions {
            level: 3,
            ..FinalizeOptions::default()
        },
    )
    .unwrap();
    println!(
        "Rust train: {:.2} s, {} bytes, k={} d={}",
        t.elapsed().as_secs_f64(),
        r_trained.len(),
        chosen.cover.k,
        chosen.cover.d
    );

    let t = Instant::now();
    let mut c_comp = zstd::bulk::Compressor::with_dictionary(3, &c_trained).unwrap();
    let c_frames: Vec<Vec<u8>> = bodies.iter().map(|b| c_comp.compress(b).unwrap()).collect();
    println!(
        "C compress, C dict: {:.2} s, {} bytes",
        t.elapsed().as_secs_f64(),
        c_frames.iter().map(Vec::len).sum::<usize>()
    );
    let t = Instant::now();
    let mut c_comp = zstd::bulk::Compressor::with_dictionary(3, &r_trained).unwrap();
    let total: usize = bodies
        .iter()
        .map(|b| c_comp.compress(b).unwrap().len())
        .sum();
    println!(
        "C compress, Rust dict: {:.2} s, {total} bytes",
        t.elapsed().as_secs_f64()
    );
    for level in [1, 2] {
        let t = Instant::now();
        let mut comp: FrameCompressor<&[u8], Vec<u8>> =
            FrameCompressor::new(CompressionLevel::Level(level));
        comp.set_dictionary_from_bytes(&r_trained).unwrap();
        let total: usize = bodies
            .iter()
            .map(|b| comp.compress_independent_frame(b).len())
            .sum();
        println!(
            "Rust compress level {level}, Rust dict: {:.2} s, {total} bytes",
            t.elapsed().as_secs_f64()
        );
    }
    for (name, dict) in [("Rust dict", &r_trained)] {
        let t = Instant::now();
        let mut comp: FrameCompressor<&[u8], Vec<u8>> =
            FrameCompressor::new(CompressionLevel::Level(3));
        comp.set_dictionary_from_bytes(dict).unwrap();
        let r_frames: Vec<Vec<u8>> = bodies
            .iter()
            .map(|b| comp.compress_independent_frame(b))
            .collect();
        let secs = t.elapsed().as_secs_f64();
        // 4. C reads the Rust frames.
        let mut c_dec = zstd::bulk::Decompressor::with_dictionary(dict).unwrap();
        let mut ok = 0;
        let mut sized = 0;
        for (f, b) in r_frames.iter().zip(&bodies) {
            if let Ok(Some(n)) = zstd::zstd_safe::get_frame_content_size(f) {
                sized += 1;
                if c_dec
                    .decompress(f, n as usize)
                    .map(|o| o == *b)
                    .unwrap_or(false)
                {
                    ok += 1;
                }
            }
        }
        println!(
            "Rust compress, {name}: {secs:.2} s, {} bytes; C reads {ok}/{}, frames with size {sized}",
            r_frames.iter().map(Vec::len).sum::<usize>(),
            bodies.len()
        );
    }
}
