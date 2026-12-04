//! Explicit fixture export for the isolated FST experiment; no production dependency on fst.

use super::*;

#[test]
#[ignore = "exports pinned frequency data; requires JPDICT_FREQUENCY_PROBE_INPUT and JPDICT_FREQUENCY_PROBE_OUTPUT"]
fn export_frequency_probe_fixture() {
    use std::io::Write;
    let input = std::env::var_os("JPDICT_FREQUENCY_PROBE_INPUT").expect("input ZIP path");
    let output = std::env::var_os("JPDICT_FREQUENCY_PROBE_OUTPUT").expect("new output JPFI path");
    let dictionary = FrequencyDictionary::open_yomitan(Path::new(&input), None)
        .unwrap()
        .expect("the fixture declares its direction");
    let mut builder = FrequencyBuilder::default();
    for entry in &dictionary.entries {
        let number = match dictionary.info.mode {
            FrequencyMode::Rank => entry.order_key,
            FrequencyMode::Occurrence => -entry.order_key,
        };
        builder
            .insert_raw(
                entry.term(&dictionary.arena),
                entry.reading(&dictionary.arena),
                number,
            )
            .unwrap();
    }
    let raw = builder.encode(dictionary.info.mode);
    let roundtrip = FrequencyDictionary::from_bytes(dictionary.info.clone(), &raw)
        .unwrap()
        .unwrap();
    for entry in &dictionary.entries {
        assert_eq!(
            roundtrip.order_key(
                entry.term(&dictionary.arena),
                entry.reading(&dictionary.arena)
            ),
            Some(entry.order_key)
        );
    }
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(output)
        .unwrap()
        .write_all(&raw)
        .unwrap();
    println!(
        "{}",
        serde_json::json!({"source_sha256":dictionary.info.source_sha256, "entries":dictionary.info.entries, "arena_bytes":dictionary.arena.len(), "entry_bytes":std::mem::size_of_val(dictionary.entries.as_ref()), "jpfi_bytes":raw.len(), "jpfi_sha256":crate::importer::hex_digest(&Sha256::digest(&raw))})
    );
}
