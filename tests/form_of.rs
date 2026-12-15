use serde_json::{Value, json};
use std::assert_matches;
use std::{fs::File, io::Write, path::Path};
use tachibana::CancellationToken;
use tachibana::{
    Catalog, Engine, Error, ImportOptions, LookupSession, Utf8Offset,
    search::{
        FormOfLimit, FormOfOptions, FormOfOutcome, FormOfResolution, LookupAtOptions, MatchKind,
    },
};
use zip::{ZipWriter, write::SimpleFileOptions};

fn row(term: &str, reading: &str, glossary: Value) -> Value {
    // Repeated sequence numbers must not become graph identity.
    json!([term, reading, null, "uninterpreted-pos", 0, glossary, 1, ""])
}

fn install(
    root: &Path,
    rows: Value,
    replace: Option<tachibana::DictionaryId>,
) -> tachibana::DictionaryInfo {
    let source = root.parent().unwrap().join("source.zip");
    let mut archive = ZipWriter::new(File::create(&source).unwrap());
    for (name, value) in [
        (
            "index.json",
            json!({"title":"same title", "revision":"1", "format":3}),
        ),
        ("term_bank_1.json", rows),
    ] {
        archive
            .start_file(name, SimpleFileOptions::default())
            .unwrap();
        archive
            .write_all(&serde_json::to_vec(&value).unwrap())
            .unwrap();
    }
    archive.finish().unwrap();
    Catalog::open(root)
        .unwrap()
        .import_file(&source, &{
            let mut options = ImportOptions::default();
            options.replace = replace;
            options
        })
        .unwrap()
}

fn resolve(session: &LookupSession, term: &str, options: &FormOfOptions) -> FormOfResolution {
    let hit = session.lookup_exact(term, 20).unwrap().hits.remove(0);
    session
        .resolve_form_of(&hit.entry, options, &CancellationToken::default())
        .unwrap()
}

fn chain() -> Value {
    json!([
        row("A", "", json!([["B", ["first"]]])),
        row(
            "B",
            "",
            json!(["intermediate meaning", ["C", ["second", "third"]]])
        ),
        row("C", "", json!([])),
    ])
}

#[test]
fn resolves_dictionary_form_preserving_rules_source_and_original_text_span() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    let original = row(
        "食べました",
        "たべました",
        json!(["source note", ["食べる", ["polite", "past"]]]),
    );
    let info = install(
        &root,
        json!([original, row("食べる", "たべる", json!(["есть"]))]),
        None,
    );
    let session = Engine::open(&root).unwrap().session().unwrap();
    let text = "🍡食べました。";
    let hits = session
        .lookup_at(
            text,
            Utf8Offset::new(text, 7).unwrap(),
            &LookupAtOptions::default(),
            &CancellationToken::default(),
        )
        .unwrap();
    let source = hits
        .hits
        .iter()
        .find(|hit| hit.hit.term == "食べました")
        .unwrap();
    let result = session
        .resolve_form_of(
            &source.hit.entry,
            &FormOfOptions::default(),
            &CancellationToken::default(),
        )
        .unwrap();
    assert_eq!(source.span.range(), 4..19);
    assert_eq!(&text[source.span.range()], "食べました");
    assert_eq!(result.source, source.hit.entry);
    assert_eq!((result.links_read, result.targets_followed), (1, 1));
    assert!(!result.is_truncated());
    assert_eq!(result.paths.len(), 1);
    let path = &result.paths[0];
    assert_matches!(path.outcome, FormOfOutcome::Terminal);
    assert_eq!(path.steps.len(), 1);
    let step = &path.steps[0];
    assert_eq!(step.link.source, result.source);
    assert_eq!(step.link.position, 0); // Source glossary position is 1.
    assert_eq!(step.link.form.term, "食べる");
    assert_eq!(step.link.form.rules, ["polite", "past"]);
    assert_eq!(step.target.entry.snapshot(), &info.snapshot_id);
    assert_eq!(step.target.matched_as, MatchKind::Term);
    assert_eq!(
        session
            .load_article(&step.target.entry)
            .unwrap()
            .meanings()
            .unwrap(),
        ["есть"]
    );
    let source_record = session.load_article(&result.source).unwrap();
    assert_eq!(
        serde_json::to_value(source_record.record()).unwrap(),
        original
    );
    assert_eq!(source_record.meanings().unwrap(), ["source note"]);
}

#[test]
fn follows_multiple_links_without_claiming_that_a_terminal_has_a_translation() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    install(&root, chain(), None);
    let session = Engine::open(&root).unwrap().session().unwrap();
    let result = resolve(&session, "A", &FormOfOptions::default());
    let path = &result.paths[0];
    assert_matches!(path.outcome, FormOfOutcome::Terminal);
    assert_eq!(
        path.steps
            .iter()
            .map(|step| step.target.term.as_str())
            .collect::<Vec<_>>(),
        ["B", "C"]
    );
    assert_eq!(path.steps[1].link.form.rules, ["second", "third"]);
    assert_eq!(path.steps[1].link.source, path.steps[0].target.entry);
    assert_eq!(
        session
            .load_article(&path.steps[0].target.entry)
            .unwrap()
            .meanings()
            .unwrap(),
        ["intermediate meaning"]
    );
    assert!(
        session
            .load_article(&path.steps[1].target.entry)
            .unwrap()
            .meanings()
            .unwrap()
            .is_empty()
    );
    let leaf = resolve(&session, "C", &FormOfOptions::default());
    assert_eq!(leaf.paths.len(), 1);
    assert!(leaf.paths[0].steps.is_empty());
    assert_matches!(leaf.paths[0].outcome, FormOfOutcome::Terminal);
    assert!(!leaf.is_truncated());
}

#[test]
fn preserves_missing_empty_and_duplicate_links_in_source_order() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    install(
        &root,
        json!([
            row(
                "A",
                "",
                json!([
                    "own meaning",
                    ["B", ["one"]],
                    ["", []],
                    ["missing", ["unknown rule"]],
                    ["B", ["two"]]
                ])
            ),
            row("B", "", json!(["target meaning"]))
        ]),
        None,
    );
    let session = Engine::open(&root).unwrap().session().unwrap();
    let result = resolve(&session, "A", &FormOfOptions::default());
    assert_eq!(result.paths.len(), 4);
    assert!(!result.is_truncated());
    assert_matches!(result.paths[0].outcome, FormOfOutcome::Terminal);
    assert_matches!(&result.paths[1].outcome, FormOfOutcome::MissingTarget(link) if link.position == 1 && link.form.term.is_empty());
    assert_matches!(&result.paths[2].outcome, FormOfOutcome::MissingTarget(link) if link.position == 2 && link.form.rules == ["unknown rule"]);
    assert_matches!(result.paths[3].outcome, FormOfOutcome::Terminal);
    assert_eq!(
        result.paths[0].steps[0].target.entry,
        result.paths[3].steps[0].target.entry
    );
    assert_eq!(result.paths[0].steps[0].link.position, 0);
    assert_eq!(result.paths[3].steps[0].link.position, 3);
    assert_eq!(result.paths[3].steps[0].link.form.rules, ["two"]);
    assert_eq!(
        session
            .load_article(&result.source)
            .unwrap()
            .meanings()
            .unwrap(),
        ["own meaning"]
    );
}

#[test]
fn keeps_homographs_and_reading_matches_as_separate_target_paths() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    install(
        &root,
        json!([
            row("A", "", json!([["生", []], ["せい", []]])),
            row("生", "せい", json!(["first"])),
            row("生", "なま", json!(["second"])),
            row("性", "せい", json!(["third"]))
        ]),
        None,
    );
    let session = Engine::open(&root).unwrap().session().unwrap();
    let result = resolve(&session, "A", &FormOfOptions::default());
    assert_eq!(result.paths.len(), 4);
    let targets: Vec<_> = result
        .paths
        .iter()
        .map(|path| &path.steps[0].target)
        .collect();
    assert_eq!(
        targets
            .iter()
            .map(|hit| hit.reading.as_str())
            .collect::<Vec<_>>(),
        ["せい", "なま", "せい", "せい"]
    );
    assert_eq!(targets[0].entry, targets[2].entry);
    assert_ne!(targets[0].entry, targets[1].entry);
    assert_eq!(targets[0].matched_as, MatchKind::Term);
    assert_eq!(targets[2].matched_as, MatchKind::Reading);
    assert_eq!(targets[3].term, "性");
    for _ in 0..3 {
        let repeated = resolve(&session, "A", &FormOfOptions::default());
        assert_eq!(
            repeated
                .paths
                .iter()
                .map(|path| path.steps[0].target.entry.clone())
                .collect::<Vec<_>>(),
            targets
                .iter()
                .map(|hit| hit.entry.clone())
                .collect::<Vec<_>>()
        );
    }
}

#[test]
fn detects_self_and_multi_entry_cycles_without_suppressing_diamond_paths() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    install(
        &root,
        json!([
            row("self", "", json!([["self", []]])),
            row("A", "", json!([["B", []], ["C", []]])),
            row("B", "", json!([["D", ["via B"]]])),
            row("C", "", json!([["D", ["via C"]]])),
            row("D", "", json!(["leaf"])),
            row("X", "", json!([["Y", []]])),
            row("Y", "", json!([["X", []]]))
        ]),
        None,
    );
    let session = Engine::open(&root).unwrap().session().unwrap();
    for (term, length) in [("self", 1), ("X", 2)] {
        let result = resolve(&session, term, &FormOfOptions::default());
        assert_eq!(result.paths.len(), 1);
        assert_matches!(result.paths[0].outcome, FormOfOutcome::Cycle);
        assert_eq!(result.paths[0].steps.len(), length);
        assert_eq!(
            result.paths[0].steps.last().unwrap().target.entry,
            result.source
        );
        assert!(!result.is_truncated());
    }
    let diamond = resolve(&session, "A", &FormOfOptions::default());
    assert_eq!(diamond.paths.len(), 2);
    assert!(
        diamond
            .paths
            .iter()
            .all(|path| matches!(path.outcome, FormOfOutcome::Terminal))
    );
    assert_eq!(
        diamond.paths[0].steps[1].target.entry,
        diamond.paths[1].steps[1].target.entry
    );
    assert_eq!(diamond.paths[0].steps[0].target.term, "B");
    assert_eq!(diamond.paths[1].steps[0].target.term, "C");
    assert!(!diamond.is_truncated());
}

#[test]
fn stays_in_the_sources_pinned_snapshot_and_rejects_a_reference_from_another_session() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    let rows = json!([row("A", "", json!([["B", []]]))]);
    let first = install(&root, rows.clone(), None);
    install(
        &root,
        json!([row("B", "", json!(["other dictionary"]))]),
        None,
    );
    let engine = Engine::open(&root).unwrap();
    let old = engine.session().unwrap();
    let old_result = resolve(&old, "A", &FormOfOptions::default());
    assert_matches!(old_result.paths[0].outcome, FormOfOutcome::MissingTarget(_));
    let next = install(
        &root,
        json!([rows[0], row("B", "", json!(["replacement"]))]),
        Some(first.dictionary_id),
    );
    assert_matches!(
        old.resolve_form_of(
            &old_result.source,
            &FormOfOptions::default(),
            &CancellationToken::default()
        )
        .unwrap()
        .paths[0]
            .outcome,
        FormOfOutcome::MissingTarget(_)
    );
    let new = engine.session().unwrap();
    let new_result = resolve(&new, "A", &FormOfOptions::default());
    assert_matches!(new_result.paths[0].outcome, FormOfOutcome::Terminal);
    let target = &new_result.paths[0].steps[0].target;
    assert_eq!(target.entry.snapshot(), &next.snapshot_id);
    assert_eq!(
        new.load_article(&target.entry).unwrap().meanings().unwrap(),
        ["replacement"]
    );
    assert_matches!(
        new.resolve_form_of(
            &old_result.source,
            &FormOfOptions::default(),
            &CancellationToken::default()
        ),
        Err(Error::SnapshotUnavailable(_))
    );
}

#[test]
fn reports_depth_limit_with_the_unfollowed_link_and_does_not_mark_an_exact_boundary() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    install(&root, chain(), None);
    let session = Engine::open(&root).unwrap().session().unwrap();
    let mut options = FormOfOptions::default();
    for depth in [0, 1] {
        options.max_depth = depth;
        let result = resolve(&session, "A", &options);
        assert_eq!(result.limits_reached, [FormOfLimit::Depth]);
        assert_eq!(result.paths[0].steps.len(), depth as usize);
        assert_matches!(&result.paths[0].outcome, FormOfOutcome::DepthLimit(link) if link.form.term == if depth == 0 { "B" } else { "C" });
    }
    options.max_depth = 2;
    let result = resolve(&session, "A", &options);
    assert!(!result.is_truncated());
    assert_eq!(result.paths[0].steps.len(), 2);
}

#[test]
fn bounds_global_link_reads_without_reporting_unexamined_entries_as_terminal() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    install(
        &root,
        json!([
            row("A", "", json!([["B", []], ["C", []], ["D", []]])),
            row("B", "", json!([])),
            row("C", "", json!([])),
            row("D", "", json!([])),
        ]),
        None,
    );
    let session = Engine::open(&root).unwrap().session().unwrap();
    let mut options = FormOfOptions::default();
    options.max_links = 2;
    let result = resolve(&session, "A", &options);
    assert_eq!(result.links_read, 2);
    assert_eq!(result.paths.len(), 3);
    assert_eq!(result.limits_reached, [FormOfLimit::Links]);
    assert_matches!(&result.paths[2].outcome, FormOfOutcome::LinkLimit(entry) if entry == &result.source);
    options.max_links = 3;
    assert!(!resolve(&session, "A", &options).is_truncated());
    install(&temporary.path().join("chain"), chain(), None);
    let chain_session = Engine::open(temporary.path().join("chain"))
        .unwrap()
        .session()
        .unwrap();
    options.max_links = 1;
    let stopped = resolve(&chain_session, "A", &options);
    assert_eq!(stopped.paths[0].steps.len(), 1);
    assert_matches!(stopped.paths[0].outcome, FormOfOutcome::LinkLimit(_));
}

#[test]
fn bounds_targets_across_all_links_and_distinguishes_missing_from_unexplored_targets() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    install(
        &root,
        json!([
            row("A", "", json!([["B", []]])),
            row("B", "", json!([])),
            row("B", "", json!([])),
            row("B", "", json!([])),
            row(
                "missing-after-full-budget",
                "",
                json!([["C", []], ["missing", []]])
            ),
            row("C", "", json!([]))
        ]),
        None,
    );
    let session = Engine::open(&root).unwrap().session().unwrap();
    let mut options = FormOfOptions::default();
    options.max_targets = 2;
    let result = resolve(&session, "A", &options);
    assert_eq!(result.targets_followed, 2);
    assert_eq!(result.paths.len(), 3);
    assert_eq!(result.limits_reached, [FormOfLimit::Targets]);
    assert_matches!(result.paths[2].outcome, FormOfOutcome::TargetLimit(_));
    options.max_targets = 3;
    assert!(!resolve(&session, "A", &options).is_truncated());
    options.max_targets = 1;
    let missing = resolve(&session, "missing-after-full-budget", &options);
    assert_matches!(missing.paths[1].outcome, FormOfOutcome::MissingTarget(_));
    assert!(!missing.is_truncated());
}

#[test]
fn wide_graphs_share_budgets_instead_of_resetting_them_for_each_branch() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    let links: Vec<_> = (0..1000).map(|_| json!(["B", []])).collect();
    install(
        &root,
        json!([
            row("A", "", json!(links)),
            row("B", "", json!([])),
            row("B", "", json!([])),
            row("B", "", json!([]))
        ]),
        None,
    );
    let session = Engine::open(&root).unwrap().session().unwrap();
    let mut options = FormOfOptions::default();
    options.max_links = 10;
    options.max_targets = 7;
    let result = resolve(&session, "A", &options);
    assert_eq!(result.links_read, 10);
    assert_eq!(result.targets_followed, 7);
    assert!(result.limits_reached.contains(&FormOfLimit::Links));
    assert!(result.limits_reached.contains(&FormOfLimit::Targets));
    assert_eq!(
        result
            .paths
            .iter()
            .filter(|path| matches!(path.outcome, FormOfOutcome::Terminal))
            .count(),
        7
    );
    assert!(result.paths.len() <= 18);
}

#[test]
fn reads_link_metadata_without_hydrating_bodies_and_propagates_corrupt_links() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    let info = install(&root, chain(), None);
    let path = root
        .join("snapshots")
        .join(info.snapshot_id.as_str())
        .join("dictionary.sqlite3");
    let connection = rusqlite::Connection::open(&path).unwrap();
    connection
        .execute("UPDATE bodies SET json='broken-json'", [])
        .unwrap();
    let session = Engine::open(&root).unwrap().session().unwrap();
    let result = resolve(&session, "A", &FormOfOptions::default());
    assert_matches!(result.paths[0].outcome, FormOfOutcome::Terminal);
    assert!(session.load_article(&result.source).is_err());
    // A session keeps its snapshot locked against writers, so the links are damaged after it is dropped.
    drop(session);
    connection
        .execute("UPDATE form_of SET rules_json='broken-json'", [])
        .unwrap();
    let session = Engine::open(&root).unwrap().session().unwrap();
    assert!(
        session
            .resolve_form_of(
                &result.source,
                &FormOfOptions::default(),
                &CancellationToken::default()
            )
            .is_err()
    );
}

#[test]
fn validates_budgets_checks_cancellation_and_rejects_a_missing_source_entry() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    let info = install(&root, chain(), None);
    let session = Engine::open(&root).unwrap().session().unwrap();
    let source = session.lookup_exact("A", 20).unwrap().hits.remove(0).entry;
    let mut options = FormOfOptions::default();
    for budget in [0, u32::MAX] {
        options.max_links = budget;
        assert_matches!(
            session.resolve_form_of(&source, &options, &CancellationToken::default()),
            Err(Error::InvalidLookupOptions(_))
        );
        options.max_links = 64;
        options.max_targets = budget;
        assert_matches!(
            session.resolve_form_of(&source, &options, &CancellationToken::default()),
            Err(Error::InvalidLookupOptions(_))
        );
        options.max_targets = 128;
    }
    options.max_depth = 65;
    assert_matches!(
        session.resolve_form_of(&source, &options, &CancellationToken::default()),
        Err(Error::InvalidLookupOptions(_))
    );
    options.max_depth = 8;
    let cancelled = CancellationToken::default();
    cancelled.cancel();
    assert_matches!(
        session.resolve_form_of(&source, &options, &cancelled),
        Err(Error::Cancelled)
    );
    // A session keeps its snapshot locked against writers, so the entries are deleted after it is dropped.
    drop(session);
    let connection = rusqlite::Connection::open(
        root.join("snapshots")
            .join(info.snapshot_id.as_str())
            .join("dictionary.sqlite3"),
    )
    .unwrap();
    connection
        .execute_batch("PRAGMA foreign_keys=OFF; DELETE FROM entries")
        .unwrap();
    let session = Engine::open(&root).unwrap().session().unwrap();
    assert_matches!(
        session.resolve_form_of(
            &source,
            &FormOfOptions::default(),
            &CancellationToken::default()
        ),
        Err(Error::EntryNotFound(_))
    );
}

#[test]
fn contested_form_of_hit_inherits_target_score_over_homophone_in_ranked_lookup() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    install(
        &root,
        json!([
            [
                "喰べる",
                "たべる",
                "",
                "v1",
                0,
                [["食べる", ["form"]]],
                1,
                ""
            ],
            ["食べる", "たべる", "", "v1", 500, ["to eat"], 2, ""],
            ["喰べる", "たべる", "", "v1", 50, ["rare homograph"], 3, ""],
        ]),
        None,
    );
    let session = Engine::open(&root).unwrap().session().unwrap();
    let cancel = CancellationToken::default();

    let mut with_form_of = tachibana::search::JapaneseLookupOptions::default();
    with_form_of.form_of = Some(FormOfOptions::default());
    let ranked = session
        .lookup_japanese("喰べる", &with_form_of, &cancel)
        .unwrap();
    assert_eq!(ranked.hits[0].hit.source.row, 1);
    assert_eq!(ranked.hits[0].form_of[0].steps[0].target.term, "食べる");

    let mut without_form_of = tachibana::search::JapaneseLookupOptions::default();
    without_form_of.form_of = None;
    let unlinked = session
        .lookup_japanese("喰べる", &without_form_of, &cancel)
        .unwrap();
    assert_eq!(unlinked.hits[0].hit.source.row, 3);
}

#[test]
fn contested_form_of_ranking_respects_link_and_target_budgets() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("store");
    install(
        &root,
        json!([
            [
                "喰べる",
                "たべる",
                "",
                "v1",
                0,
                [["食べる", ["form"]], ["食す", ["form"]]],
                1,
                ""
            ],
            ["食べる", "たべる", "", "v1", 0, ["first target"], 2, ""],
            ["食べる", "たべる", "", "v1", 500, ["second target"], 3, ""],
            ["食す", "しょくす", "", "v5", 600, ["later link"], 4, ""],
            ["喰べる", "たべる", "", "v1", 50, ["homograph"], 5, ""],
            ["喰べる", "たべる", "", "v1", 0, [["食す", ["form"]]], 6, ""]
        ]),
        None,
    );
    let session = Engine::open(&root).unwrap().session().unwrap();
    let cancel = CancellationToken::default();
    let mut options = tachibana::search::JapaneseLookupOptions::extended();
    let mut budget = FormOfOptions::default();
    budget.max_links = 1;
    budget.max_targets = 1;
    options.form_of = Some(budget);

    let bounded = session
        .lookup_japanese("喰べる", &options, &cancel)
        .unwrap();
    assert_eq!(bounded.hits[0].hit.source.row, 5);
    let stub = &bounded.hits[1];
    assert_eq!(stub.form_of.iter().flat_map(|p| &p.steps).count(), 1);
    let other_stub = &bounded.hits[2];
    assert_eq!(other_stub.hit.source.row, 6);
    assert_matches!(&other_stub.form_of[0].outcome, FormOfOutcome::LinkLimit(_));
    assert_eq!(
        (
            bounded.stats.form_of_links_read,
            bounded.stats.form_of_targets_followed
        ),
        (1, 1)
    );
    assert!(
        bounded
            .limits_reached
            .contains(&tachibana::search::JapaneseLookupLimit::FormOfLinks)
    );
    assert!(
        bounded
            .limits_reached
            .contains(&tachibana::search::JapaneseLookupLimit::FormOfTargets)
    );

    options.form_of.as_mut().unwrap().max_targets = 2;
    let expanded = session
        .lookup_japanese("喰べる", &options, &cancel)
        .unwrap();
    assert_eq!(expanded.hits[0].hit.source.row, 1);
    assert_eq!(
        expanded.hits[0]
            .form_of
            .iter()
            .flat_map(|p| &p.steps)
            .count(),
        2
    );
    assert_eq!(
        (
            expanded.stats.form_of_links_read,
            expanded.stats.form_of_targets_followed
        ),
        (1, 2)
    );
}
