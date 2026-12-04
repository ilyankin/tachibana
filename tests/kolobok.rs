use std::{fs::File, io::BufReader, path::Path};

use jp_dictionary::YomitanArchive;
use serde_json::{Value, value::RawValue};
use zip::ZipArchive;

#[test]
#[ignore = "requires the user-provided Kolobok ZIP in the collection root"]
fn reads_the_complete_kolobok_archive() {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../jp-ru-kolobok-400k-v1.0.1-yomitan.zip");
    let dictionary = YomitanArchive::open(&path).unwrap();

    assert_eq!(dictionary.metadata().title(), "Колобок 400k");
    assert_eq!(dictionary.entries().len(), 433_885);
    assert!(dictionary.metadata().attribution().contains("CC BY-SA 4.0"));
    assert!(dictionary.lookup("食べる").any(|entry| {
        entry.reading() == "たべる"
            && entry
                .meanings()
                .unwrap()
                .iter()
                .any(|meaning| meaning == "есть")
    }));
    assert!(dictionary.lookup("猫").any(|entry| {
        entry.reading() == "ねこ"
            && entry
                .meanings()
                .unwrap()
                .iter()
                .any(|meaning| meaning.contains("кошка"))
    }));
    assert!(dictionary.lookup("にほん").any(|entry| {
        entry.term() == "日本"
            && entry
                .meanings()
                .unwrap()
                .iter()
                .any(|meaning| meaning == "Япония")
    }));
    assert!(
        dictionary
            .lookup("ヾ")
            .any(|entry| !entry.meanings().unwrap().is_empty())
    );
    assert!(dictionary.lookup("Ｎ響").any(|entry| {
        entry
            .form_of()
            .any(|form| form.term == "Ｎ響" && form.rules == ["вариант написания: Ｎ響"])
    }));
    assert_eq!(dictionary.lookup("__нет_такого_слова__").count(), 0);

    assert_eq!(
        dictionary
            .entries()
            .iter()
            .flat_map(|entry| entry.form_of())
            .count(),
        136_668
    );

    // Compare independently decoded source rows with the saved source model.
    let mut archive = ZipArchive::new(File::open(path).unwrap()).unwrap();
    let index: Value = serde_json::from_reader(archive.by_name("index.json").unwrap()).unwrap();
    assert_eq!(serde_json::to_value(dictionary.metadata()).unwrap(), index);
    for query in ["食べる", "猫", "ヾ", "Ｎ響"] {
        for entry in dictionary.lookup(query) {
            let source = entry.source();
            let bank: Vec<Box<RawValue>> = serde_json::from_reader(BufReader::new(
                archive.by_name(&source.bank_name()).unwrap(),
            ))
            .unwrap();
            let original: Value =
                serde_json::from_str(bank[source.row as usize - 1].get()).unwrap();
            assert_eq!(serde_json::to_value(entry.record()).unwrap(), original);
        }
    }
}
