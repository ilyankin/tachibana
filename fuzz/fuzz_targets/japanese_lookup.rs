#![no_main]

use arbitrary::Arbitrary;
use libfuzzer_sys::fuzz_target;
use std::{
    cell::RefCell,
    io::{Cursor, Write},
    sync::OnceLock,
};
use tachibana::{
    CancellationToken, Catalog, Engine, ImportOptions, LookupSession, Utf8Offset, Utf16Offset,
    search::{JapaneseLookupOptions, LookupAtOptions, NormalizationOptions},
};
use tempfile::TempDir;
use zip::{ZipWriter, write::SimpleFileOptions};

#[derive(Debug, Arbitrary)]
struct Input {
    text: String,
    utf8_pos: usize,
    utf16_pos: usize,
    normalize: bool,
    prolonged_sound: bool,
    kanji_variants: bool,
}

fn engine() -> &'static Engine {
    static STATE: OnceLock<(TempDir, Engine)> = OnceLock::new();
    &STATE
        .get_or_init(|| {
            let dir = tempfile::tempdir().expect("tempdir");
            let mut buffer = Cursor::new(Vec::new());
            {
                let mut archive = ZipWriter::new(&mut buffer);
                let opts = SimpleFileOptions::default();
                archive.start_file("index.json", opts).unwrap();
                archive
                    .write_all(br#"{"title":"fuzz","revision":"1","format":3}"#)
                    .unwrap();
                archive.start_file("term_bank_1.json", opts).unwrap();
                archive
                    .write_all(
                        r#"[
                            ["食べる","たべる","v1","v1",0,["to eat"],1,""],
                            ["行く","いく","v5k-s","v5k-s",0,["to go"],2,""],
                            ["コーヒー","","n","",0,["coffee"],3,""],
                            ["国","くに","n","",0,["country"],4,""],
                            ["大きい","おおきい","adj-i","adj-i",0,["big"],5,""],
                            ["日本","にほん","n","",0,["Japan"],6,""]
                        ]"#
                        .as_bytes(),
                    )
                    .unwrap();
                archive.finish().unwrap();
            }
            buffer.set_position(0);
            Catalog::open(dir.path())
                .unwrap()
                .import_reader(buffer, &ImportOptions::default(), |_| {})
                .unwrap();
            let engine = Engine::open(dir.path()).unwrap();
            (dir, engine)
        })
        .1
}

thread_local! {
    static SESSION: RefCell<LookupSession> = RefCell::new(engine().session().expect("session"));
}

fuzz_target!(|input: Input| {
    let text = input.text.as_str();
    let cancel = CancellationToken::default();

    let mut options = JapaneseLookupOptions::default();
    if input.normalize {
        let mut norm = NormalizationOptions::default();
        norm.prolonged_sound = input.prolonged_sound;
        norm.kanji_variants = input.kanji_variants;
        options.normalization = Some(norm);
    }

    SESSION.with(|cell| {
        let session = cell.borrow();

        if let Ok(found) = session.lookup_japanese(text, &options, &cancel) {
            for hit in &found.hits {
                let _ = &text[hit.span.range()];
            }
        }

        if let Ok(offset) = Utf8Offset::new(text, input.utf8_pos) {
            if let Ok(found) = session.lookup_japanese_at(text, offset, &options, &cancel) {
                for hit in &found.hits {
                    let _ = &text[hit.span.range()];
                }
            }
            if let Ok(found) = session.lookup_at(text, offset, &LookupAtOptions::default(), &cancel)
            {
                for hit in &found.hits {
                    let _ = &text[hit.span.range()];
                }
            }
        }

        if let Ok(offset) = Utf16Offset::new(text, input.utf16_pos) {
            if let Ok(found) = session.lookup_japanese_at(text, offset, &options, &cancel) {
                for hit in &found.hits {
                    let _ = &text[hit.span.range()];
                }
            }
        }
    });
});
