use jp_dictionary::CancellationToken;
use jp_dictionary::{
    Engine, Error, ImportOptions, Importer, LookupAtLimit, LookupAtOptions, LookupSession,
    MatchKind, Utf8Offset, Utf8Span,
};
use serde_json::json;
use std::assert_matches;
use std::{fs::File, io::Write, path::Path};
use zip::{ZipWriter, write::SimpleFileOptions};

fn install(root: &Path, terms: &[(&str, &str)]) -> jp_dictionary::DictionaryInfo {
    let path = root.parent().unwrap().join("source.zip");
    let rows: Vec<_> = terms
        .iter()
        .enumerate()
        .map(|(id, &(term, reading))| {
            json!([
                term,
                reading,
                "",
                "",
                0,
                [format!("article: {term}")],
                id,
                ""
            ])
        })
        .collect();
    let mut archive = ZipWriter::new(File::create(&path).unwrap());
    for (name, value) in [
        (
            "index.json",
            json!({"title": "test", "revision": "1", "format": 3}),
        ),
        ("term_bank_1.json", json!(rows)),
    ] {
        archive
            .start_file(name, SimpleFileOptions::default())
            .unwrap();
        archive
            .write_all(&serde_json::to_vec(&value).unwrap())
            .unwrap();
    }
    archive.finish().unwrap();
    Importer::new(root)
        .unwrap()
        .import_yomitan(&path, &ImportOptions::default())
        .unwrap()
}

fn lookup(session: &LookupSession, text: &str, byte: usize) -> jp_dictionary::LookupAtResults {
    session
        .lookup_at(
            text,
            Utf8Offset::new(text, byte).unwrap(),
            &LookupAtOptions::default(),
            &CancellationToken::default(),
        )
        .unwrap()
}

#[test]
fn finds_words_from_every_tapped_character_with_original_byte_spans() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    install(
        &root,
        &[
            ("日本語", "にほんご"),
            ("日本", "にほん"),
            ("本", "ほん"),
            ("猫", "ねこ"),
        ],
    );
    let session = Engine::open(&root).unwrap().session().unwrap();
    let text = "🍡日本語。猫";
    for byte in [4, 7, 10] {
        let found = lookup(&session, text, byte);
        assert!(!found.truncated());
        assert_eq!(found.hits[0].hit.term, "日本語");
        assert_eq!(found.hits[0].span.range(), 4..13);
        for hit in found.hits {
            assert!(hit.span.start().get() <= byte && byte < hit.span.end().get());
            assert_eq!(&text[hit.span.range()], hit.hit.term);
            assert!(session.load_article(&hit.hit.entry).is_ok());
        }
    }
    let found = lookup(&session, text, 7);
    assert_eq!(
        found
            .hits
            .iter()
            .map(|hit| hit.hit.term.as_str())
            .collect::<Vec<_>>(),
        ["日本語", "日本", "本"]
    );
    assert_eq!(lookup(&session, text, 16).hits[0].span.range(), 16..19);
    let reading = lookup(&session, "🐈にほんご", 7);
    assert_eq!(reading.hits[0].hit.term, "日本語");
    assert_eq!(reading.hits[0].hit.matched_as, MatchKind::Reading);
    assert_eq!(reading.hits[0].span.range(), 4..16);
}

#[test]
fn preserves_distinct_ranges_and_installed_sources_in_deterministic_order() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    let first = install(&root, &[("ああ", ""), ("あ", ""), ("ああ", "")]);
    let second = install(&root, &[("ああ", "")]);
    let session = Engine::open(&root).unwrap().session().unwrap();
    let found = lookup(&session, "あああ", 3);
    assert!(!found.truncated());
    assert_eq!(
        found
            .hits
            .iter()
            .map(|hit| hit.span.range())
            .collect::<Vec<_>>(),
        [0..6, 0..6, 0..6, 3..9, 3..9, 3..9, 3..6]
    );
    assert_eq!(found.hits[0].hit.entry.snapshot(), &first.snapshot_id);
    assert_eq!(found.hits[2].hit.entry.snapshot(), &second.snapshot_id);
    assert_eq!(found.hits[0].hit.entry, found.hits[3].hit.entry);
    assert_eq!(found.hits[0].hit.matched_as, MatchKind::Both);
    for _ in 0..3 {
        let repeated = lookup(&session, "あああ", 3);
        assert_eq!(
            found
                .hits
                .iter()
                .map(|hit| (&hit.hit.entry, hit.span))
                .collect::<Vec<_>>(),
            repeated
                .hits
                .iter()
                .map(|hit| (&hit.hit.entry, hit.span))
                .collect::<Vec<_>>()
        );
    }
}

#[test]
fn rejects_invalid_coordinates_and_rechecks_offsets_from_another_text() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    install(&root, &[("猫", "")]);
    let session = Engine::open(&root).unwrap().session().unwrap();
    for byte in [1, 2, 4, usize::MAX] {
        assert_matches!(
            Utf8Offset::new("猫", byte),
            Err(Error::InvalidPosition { .. })
        );
    }
    for (text, offset) in [("", 0), ("猫", 3)] {
        assert_matches!(
            session.lookup_at(
                text,
                Utf8Offset::new(text, offset).unwrap(),
                &LookupAtOptions::default(),
                &CancellationToken::default()
            ),
            Err(Error::InvalidPosition { .. })
        );
    }
    let ascii_offset = Utf8Offset::new("abc", 1).unwrap();
    assert_matches!(
        session.lookup_at(
            "猫",
            ascii_offset,
            &LookupAtOptions::default(),
            &CancellationToken::default()
        ),
        Err(Error::InvalidPosition { .. })
    );
    let long_offset = Utf8Offset::new("abcde", 5).unwrap();
    assert_matches!(
        session.lookup_at(
            "猫",
            long_offset,
            &LookupAtOptions::default(),
            &CancellationToken::default()
        ),
        Err(Error::InvalidPosition { .. })
    );
    for (start, end) in [(1, 3), (0, 2), (3, 0), (0, 4)] {
        assert_matches!(
            Utf8Span::new("猫", start..end),
            Err(Error::InvalidSpan { .. })
        );
    }
    assert_eq!(Utf8Span::new("猫", 0..3).unwrap().range(), 0..3);
    assert_eq!(Utf8Span::new("猫", 3..3).unwrap().range(), 3..3);
}

#[test]
fn punctuation_emoji_whitespace_and_untransformed_forms_do_not_match() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    install(
        &root,
        &[
            ("日本", ""),
            ("食べる", ""),
            ("ガク", ""),
            ("猫", ""),
            ("本語", ""),
        ],
    );
    let session = Engine::open(&root).unwrap().session().unwrap();
    for (text, byte) in [
        ("。", 0),
        ("🍡", 0),
        (" ", 0),
        ("\n", 0),
        ("日。本", 0),
        ("日 本", 0),
        ("食べました", 0),
        ("ｶﾞｸ", 0),
        ("unknown", 0),
        ("本語 猫", 0),
    ] {
        let found = lookup(&session, text, byte);
        if text == "本語 猫" {
            assert_eq!(found.hits.len(), 1);
            assert_eq!(found.hits[0].hit.term, "本語");
        } else {
            assert!(found.hits.is_empty(), "{text:?}");
        }
        assert!(!found.truncated());
    }
    // A neighbouring dictionary word does not contain the tapped character.
    assert!(lookup(&session, "日本犬", 6).hits.is_empty());
}

#[test]
fn preserves_supplementary_kanji_and_combining_mark_bytes_without_normalizing() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    install(&root, &[("𠮷野家", ""), ("か\u{3099}く", ""), ("ｶﾞｸ", "")]);
    let session = Engine::open(&root).unwrap().session().unwrap();
    for term in ["𠮷野家", "か\u{3099}く", "ｶﾞｸ"] {
        let text = format!("🧑‍💻{term}。");
        let start = "🧑‍💻".len();
        for (relative, _) in term.char_indices() {
            let found = lookup(&session, &text, start + relative);
            assert_eq!(found.hits[0].hit.term, term);
            assert_eq!(found.hits[0].span.range(), start..start + term.len());
        }
    }
}

#[test]
fn reports_candidate_word_length_and_result_limits_without_false_truncation() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    install(&root, &[("日本語", ""), ("日本", ""), ("本", "")]);
    let session = Engine::open(&root).unwrap().session().unwrap();
    let mut options = LookupAtOptions::default();
    options.limit = 3;
    let position = Utf8Offset::new("日本語", 3).unwrap();
    let exact = session
        .lookup_at("日本語", position, &options, &CancellationToken::default())
        .unwrap();
    assert_eq!(exact.hits.len(), 3);
    assert!(!exact.truncated());
    assert_eq!(exact.candidates_searched, 4);
    options.limit = 2;
    let limited = session
        .lookup_at("日本語", position, &options, &CancellationToken::default())
        .unwrap();
    assert_eq!(limited.hits.len(), 2);
    assert_eq!(limited.limits_reached, [LookupAtLimit::Results]);
    options.limit = 20;
    options.max_candidates = 1;
    let limited = session
        .lookup_at("日本語", position, &options, &CancellationToken::default())
        .unwrap();
    assert_eq!(limited.candidates_searched, 1);
    assert_eq!(limited.hits[0].hit.term, "日本語");
    assert_eq!(limited.limits_reached, [LookupAtLimit::Candidates]);
    let missed = session
        .lookup_at("未本", position, &options, &CancellationToken::default())
        .unwrap();
    assert!(missed.hits.is_empty());
    assert_eq!(missed.limits_reached, [LookupAtLimit::Candidates]);
    options.max_candidates = 4;
    assert!(
        !session
            .lookup_at("日本語", position, &options, &CancellationToken::default())
            .unwrap()
            .truncated()
    );
    options.max_candidates = 1024;
    options.max_word_chars = 2;
    let limited = session
        .lookup_at("日本語", position, &options, &CancellationToken::default())
        .unwrap();
    assert_eq!(limited.hits[0].hit.term, "日本");
    assert_eq!(limited.limits_reached, [LookupAtLimit::WordLength]);
    // Empty output still reports an incomplete search.
    let miss = session
        .lookup_at("未知語", position, &options, &CancellationToken::default())
        .unwrap();
    assert!(miss.hits.is_empty());
    assert!(miss.truncated());
    options.max_word_chars = 32;
    let text = "未".repeat(1_000_000);
    let bounded = session
        .lookup_at(
            &text,
            Utf8Offset::new(&text, 1_500_000).unwrap(),
            &options,
            &CancellationToken::default(),
        )
        .unwrap();
    assert_eq!(bounded.candidates_searched, 528);
    assert_eq!(bounded.limits_reached, [LookupAtLimit::WordLength]);
}

#[test]
fn applies_result_limit_globally_and_checks_cancellation_and_invalid_budgets() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    install(&root, &[("猫", ""), ("猫", "")]);
    install(&root, &[("猫", "")]);
    let session = Engine::open(&root).unwrap().session().unwrap();
    let position = Utf8Offset::new("猫", 0).unwrap();
    let mut options = LookupAtOptions::default();
    options.limit = 2;
    let limited = session
        .lookup_at("猫", position, &options, &CancellationToken::default())
        .unwrap();
    assert_eq!(limited.hits.len(), 2);
    assert_eq!(limited.limits_reached, [LookupAtLimit::Results]);
    options.limit = 3;
    assert!(
        !session
            .lookup_at("猫", position, &options, &CancellationToken::default())
            .unwrap()
            .truncated()
    );
    for limit in [0, u32::MAX] {
        options.limit = limit;
        assert_matches!(
            session.lookup_at("猫", position, &options, &CancellationToken::default()),
            Err(Error::InvalidLimit)
        );
    }
    options.limit = u32::MAX - 1;
    assert!(
        !session
            .lookup_at("猫", position, &options, &CancellationToken::default())
            .unwrap()
            .truncated()
    );
    options.limit = 20;
    for max_word_chars in [0, 257, u32::MAX] {
        options.max_word_chars = max_word_chars;
        assert_matches!(
            session.lookup_at("猫", position, &options, &CancellationToken::default()),
            Err(Error::InvalidLookupOptions(_))
        );
    }
    options.max_word_chars = 32;
    options.max_candidates = 0;
    assert_matches!(
        session.lookup_at("猫", position, &options, &CancellationToken::default()),
        Err(Error::InvalidLookupOptions(_))
    );
    options.max_candidates = 1024;
    let cancelled = CancellationToken::default();
    cancelled.cancel();
    assert_matches!(
        session.lookup_at("猫", position, &options, &cancelled),
        Err(Error::Cancelled)
    );
    assert_eq!(session.lookup_exact("猫", 10).unwrap().hits.len(), 3);
}

#[test]
fn text_lookup_is_lazy_and_keeps_the_sessions_snapshot_after_replacement() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    let first = install(&root, &[("日本", "")]);
    let snapshot = root
        .join("snapshots")
        .join(first.snapshot_id.as_str())
        .join("dictionary.sqlite3");
    // Deliberate corruption in a disposable fixture proves the header-only path. It goes in before the session
    // opens, because a session keeps its snapshot locked against writers.
    let connection = rusqlite::Connection::open(snapshot).unwrap();
    connection
        .execute("UPDATE bodies SET json = 'not-json'", [])
        .unwrap();
    drop(connection);
    let engine = Engine::open(&root).unwrap();
    let old = engine.session().unwrap();
    let found = lookup(&old, "🍡日本", 7);
    assert_eq!(found.hits[0].hit.term, "日本");
    assert!(old.load_article(&found.hits[0].hit.entry).is_err());

    // Replace the source ZIP but publish under the existing dictionary ID.
    install(&temporary.path().join("other-store"), &[("猫", "")]);
    let next = Importer::new(&root)
        .unwrap()
        .import_yomitan(
            temporary.path().join("source.zip"),
            &ImportOptions {
                dictionary_id: Some(first.dictionary_id),
                ..Default::default()
            },
        )
        .unwrap();
    let old_result = lookup(&old, "日本", 3);
    assert_eq!(old_result.hits[0].hit.entry.snapshot(), &first.snapshot_id);
    let new = engine.session().unwrap();
    assert!(lookup(&new, "日本", 3).hits.is_empty());
    assert_eq!(
        lookup(&new, "猫", 0).hits[0].hit.entry.snapshot(),
        &next.snapshot_id
    );
}

#[test]
fn cli_looks_up_the_original_span_and_rejects_a_byte_inside_an_emoji() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    install(&root, &[("日本", "にほん")]);
    let run = |offset: &str| {
        std::process::Command::new(env!("CARGO_BIN_EXE_jpdict"))
            .arg("at")
            .arg(&root)
            .arg(offset)
            .arg("🍡日本へ行く。")
            .output()
            .unwrap()
    };
    let valid = run("7");
    assert!(
        valid.status.success(),
        "{}",
        String::from_utf8_lossy(&valid.stderr)
    );
    let output = String::from_utf8_lossy(&valid.stdout);
    assert!(output.contains("4..10: 日本 → 日本 [にほん]"), "{output}");
    assert!(output.contains("article: 日本"));
    let invalid = run("1");
    assert!(!invalid.status.success());
    assert!(String::from_utf8_lossy(&invalid.stderr).contains("invalid UTF-8 lookup position"));
}
