use jp_dictionary::CancellationToken;
use jp_dictionary::{
    Engine, FormOfOptions, FormOfOutcome, ImportOptions, Importer, JapaneseLookupOptions,
    NormalizationOptions, Utf8Offset,
};
use serde_json::{Value, value::RawValue};
use std::{
    fs::File,
    io::{BufReader, Read},
    path::Path,
};
use zip::ZipArchive;

#[test]
#[ignore = "imports the complete user-provided Kolobok ZIP into a temporary SQLite installation"]
fn installs_and_reopens_the_complete_kolobok_dictionary() {
    let source =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../jp-ru-kolobok-400k-v1.0.1-yomitan.zip");
    let temporary = tempfile::tempdir().unwrap();
    let info = Importer::open(temporary.path())
        .unwrap()
        .import_file(&source, &ImportOptions::default())
        .unwrap();
    assert_eq!(info.entry_count, 433_885);
    assert_eq!(info.form_of_count, 136_668);
    assert_eq!(
        info.source_sha256,
        "f0e8a6d8823398401994d0c7738aee4dca83b225bf276f9b08282cafbbac68b7"
    );
    assert_eq!(info.uninterpreted_banks, ["tag_bank_1.json"]);
    let session = Engine::open(temporary.path()).unwrap().session().unwrap();
    let mut archive = ZipArchive::new(File::open(source).unwrap()).unwrap();
    let index: Value = serde_json::from_reader(archive.by_name("index.json").unwrap()).unwrap();
    assert_eq!(
        serde_json::to_value(session.metadata(&info.snapshot_id).unwrap()).unwrap(),
        index
    );
    for query in ["食べる", "猫", "日本", "にほん", "ヾ", "Ｎ響"] {
        let results = session.lookup_exact(query, 100).unwrap();
        assert!(!results.hits.is_empty());
        assert!(!results.truncated);
        for hit in results.hits {
            let entry = session.load_article(&hit.entry).unwrap();
            let location = entry.source();
            let bank: Vec<Box<RawValue>> = serde_json::from_reader(BufReader::new(
                archive.by_name(&location.bank_name()).unwrap(),
            ))
            .unwrap();
            let original: Value =
                serde_json::from_str(bank[location.row as usize - 1].get()).unwrap();
            assert_eq!(serde_json::to_value(entry.record()).unwrap(), original);
            if entry.term() == "食べる" {
                assert!(entry.meanings().unwrap().contains(&"есть".to_owned()));
            }
            if entry.term() == "日本" {
                assert!(entry.meanings().unwrap().contains(&"Япония".to_owned()));
            }
        }
    }
    for (source_term, target_term) in [
        ("喰べる", "食べる"),
        ("Ｎ響", "Ｎ響"),
        ("あかーん", "あかん"),
    ] {
        let source = session
            .lookup_exact(source_term, 20)
            .unwrap()
            .hits
            .remove(0);
        let original = session.load_article(&source.entry).unwrap();
        let resolved = session
            .resolve_form_of(
                &source.entry,
                &FormOfOptions::default(),
                &CancellationToken::default(),
            )
            .unwrap();
        assert!(!resolved.truncated());
        assert_eq!(resolved.source, source.entry);
        let path = resolved
            .paths
            .iter()
            .find(|path| {
                matches!(path.outcome, FormOfOutcome::Terminal)
                    && path
                        .steps
                        .last()
                        .is_some_and(|step| step.target.term == target_term)
            })
            .unwrap();
        let step = &path.steps[0];
        assert_eq!(step.link.form, *original.form_of().next().unwrap());
        for path in &resolved.paths {
            for step in &path.steps {
                assert_eq!(step.target.entry.snapshot(), &info.snapshot_id);
            }
        }
        if source_term == "喰べる" {
            assert!(
                session
                    .load_article(&step.target.entry)
                    .unwrap()
                    .meanings()
                    .unwrap()
                    .contains(&"есть".to_owned())
            );
        }
        if source_term == "あかーん" {
            assert!(resolved.paths.len() >= 2);
        }
    }
    // This requires algorithmic deinflection, not following an existing source link.
    assert!(
        session
            .lookup_exact("食べました", 20)
            .unwrap()
            .hits
            .is_empty()
    );
    for (surface, lemma) in [
        ("食べました", "食べる"),
        ("食べさせられた", "食べる"),
        ("食べたくなかった", "食べる"),
        ("食べちゃった", "食べる"),
        ("食べていた", "食べる"),
        ("書かなかった", "書く"),
        ("書かされた", "書く"),
        ("高くなかった", "高い"),
        ("来ました", "来る"),
        ("来させられた", "来る"),
        ("行った", "行く"),
    ] {
        let found = session
            .lookup_japanese(
                surface,
                &JapaneseLookupOptions::default(),
                &CancellationToken::default(),
            )
            .unwrap();
        assert!(!found.truncated());
        let hit = found.hits.iter().find(|hit| hit.hit.term == lemma).unwrap();
        assert_eq!(hit.span.range(), 0..surface.len());
        assert!(!hit.transformations.is_empty());
        assert_eq!(hit.hit.entry.snapshot(), &info.snapshot_id);
        if lemma == "食べる" {
            assert!(
                session
                    .load_article(&hit.hit.entry)
                    .unwrap()
                    .meanings()
                    .unwrap()
                    .contains(&"есть".to_owned())
            );
        }
    }
    let mut with_norm = JapaneseLookupOptions::default();
    with_norm.normalization = Some(NormalizationOptions::default());
    for (surface, lemma) in [("ｶｷﾏｼﾀ", "書く"), ("たかーい", "高い")] {
        let found = session
            .lookup_japanese(surface, &with_norm, &CancellationToken::default())
            .unwrap();
        assert!(!found.truncated());
        let hit = found.hits.iter().find(|hit| hit.hit.term == lemma).unwrap();
        assert_eq!(hit.span.range(), 0..surface.len());
        assert!(!hit.normalizations.is_empty());
    }
    let text = "🍡食べました。";
    let found = session
        .lookup_japanese_at(
            text,
            Utf8Offset::new(text, 7).unwrap(),
            &JapaneseLookupOptions::default(),
            &CancellationToken::default(),
        )
        .unwrap();
    assert!(
        found
            .hits
            .iter()
            .any(|hit| hit.hit.term == "食べる" && hit.span.range() == (4..19))
    );
    let mut with_form_of = JapaneseLookupOptions::default();
    with_form_of.form_of = Some(FormOfOptions::default());
    let variant = session
        .lookup_japanese("喰べました", &with_form_of, &CancellationToken::default())
        .unwrap();
    assert!(!variant.truncated());
    let variant_hit = variant
        .hits
        .iter()
        .find(|hit| hit.hit.term == "喰べる")
        .unwrap();
    assert_eq!(variant_hit.span.range(), 0.."喰べました".len());
    assert!(variant_hit.form_of.iter().any(|path| {
        matches!(path.outcome, FormOfOutcome::Terminal)
            && path
                .steps
                .last()
                .is_some_and(|step| step.target.term == "食べる")
    }));
    for surface in ["行いた", "猫ました"] {
        assert!(
            session
                .lookup_japanese(
                    surface,
                    &JapaneseLookupOptions::default(),
                    &CancellationToken::default()
                )
                .unwrap()
                .hits
                .is_empty(),
            "{surface}"
        );
    }
    // Kolobok explicitly lists 有らない/在らない. Preserve those direct readings;
    // rejecting a regularized analysis must never censor an original entry.
    let literal = session.lookup_exact("あらない", 20).unwrap();
    let analyzed = session
        .lookup_japanese(
            "あらない",
            &JapaneseLookupOptions::default(),
            &CancellationToken::default(),
        )
        .unwrap();
    assert!(!literal.hits.is_empty());
    assert_eq!(
        literal
            .hits
            .iter()
            .map(|hit| &hit.entry)
            .collect::<Vec<_>>(),
        analyzed
            .hits
            .iter()
            .map(|hit| &hit.hit.entry)
            .collect::<Vec<_>>()
    );
    assert!(
        analyzed
            .hits
            .iter()
            .all(|hit| hit.transformations.is_empty())
    );
    let mut css = Vec::new();
    archive
        .by_name("styles.css")
        .unwrap()
        .read_to_end(&mut css)
        .unwrap();
    assert_eq!(
        session
            .load_resource(&info.snapshot_id, "styles.css")
            .unwrap()
            .unwrap(),
        css
    );
    assert!(
        session
            .lookup_exact("__нет_такого_слова__", 10)
            .unwrap()
            .hits
            .is_empty()
    );
}
