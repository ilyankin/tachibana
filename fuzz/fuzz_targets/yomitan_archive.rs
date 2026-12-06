#![no_main]

use libfuzzer_sys::fuzz_target;
use std::io::Cursor;
use tachibana::YomitanArchive;

fuzz_target!(|data: &[u8]| {
    let _ = YomitanArchive::from_reader(Cursor::new(data));
});
