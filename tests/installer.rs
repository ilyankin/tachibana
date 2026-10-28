use crate::common;

use jp_dictionary::Engine;
use jp_dictionary::contract::{
    ContractDictionaryKind, ContractErrorCode, ContractImportPhase, HostInstaller, ImportJob,
};
use std::path::Path;

fn add(installer: &HostInstaller, root: &Path, title: &str, rows: usize) -> String {
    let zip = root.join(format!("{title}.zip"));
    common::synthetic_zip(&zip, title, rows);
    installer
        .import(&zip, &ImportJob::new())
        .unwrap()
        .dictionary_id
}

fn titles(root: &Path) -> Vec<String> {
    let session = Engine::open(root).unwrap().session().unwrap();
    session.dictionaries().map(|d| d.title.clone()).collect()
}

#[test]
fn empty_installation_lists_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let installer = HostInstaller::open(dir.path()).unwrap();
    assert!(installer.list().unwrap().is_empty());
}

#[test]
fn import_reports_done_phase_counts_and_terms_kind() {
    let dir = tempfile::tempdir().unwrap();
    let installer = HostInstaller::open(dir.path()).unwrap();
    let zip = dir.path().join("a.zip");
    common::synthetic_zip(&zip, "a", 5);
    let job = ImportJob::new();
    let installed = installer.import(&zip, &job).unwrap();
    assert_eq!(installed.title, "a");
    assert_eq!(installed.entry_count, 5);
    assert_eq!(installed.kinds, [ContractDictionaryKind::Terms]);
    assert!(installed.enabled);
    assert_eq!(job.progress().phase, ContractImportPhase::Done);
    assert_eq!(job.progress().entries, 5);
}

#[test]
fn cancelled_job_leaves_the_installation_unchanged() {
    let dir = tempfile::tempdir().unwrap();
    let installer = HostInstaller::open(dir.path()).unwrap();
    let zip = dir.path().join("a.zip");
    common::synthetic_zip(&zip, "a", 5);
    let job = ImportJob::new();
    job.cancel();
    let error = installer.import(&zip, &job).unwrap_err();
    assert_eq!(error.code, ContractErrorCode::Cancelled);
    assert!(installer.list().unwrap().is_empty());
}

#[test]
fn list_reports_order_enabled_and_size() {
    let dir = tempfile::tempdir().unwrap();
    let installer = HostInstaller::open(dir.path()).unwrap();
    add(&installer, dir.path(), "a", 3);
    add(&installer, dir.path(), "b", 4);
    let list = installer.list().unwrap();
    let names: Vec<_> = list.iter().map(|d| d.title.as_str()).collect();
    assert_eq!(names, ["a", "b"]);
    assert!(list.iter().all(|d| d.enabled && d.size_bytes > 0));
    assert_eq!(list[1].entry_count, 4);
}

#[test]
fn set_order_changes_new_sessions_only() {
    let dir = tempfile::tempdir().unwrap();
    let installer = HostInstaller::open(dir.path()).unwrap();
    let a = add(&installer, dir.path(), "a", 3);
    let b = add(&installer, dir.path(), "b", 3);
    let old_session = Engine::open(dir.path()).unwrap().session().unwrap();
    installer.set_order(&[b, a]).unwrap();
    assert_eq!(titles(dir.path()), ["b", "a"]);
    let old: Vec<_> = old_session
        .dictionaries()
        .map(|d| d.title.clone())
        .collect();
    assert_eq!(old, ["a", "b"]);
    let listed: Vec<_> = installer
        .list()
        .unwrap()
        .into_iter()
        .map(|d| d.title)
        .collect();
    assert_eq!(listed, ["b", "a"]);
}

#[test]
fn set_order_rejects_missing_and_unknown_ids() {
    let dir = tempfile::tempdir().unwrap();
    let installer = HostInstaller::open(dir.path()).unwrap();
    let a = add(&installer, dir.path(), "a", 3);
    let b = add(&installer, dir.path(), "b", 3);
    let missing = installer.set_order(std::slice::from_ref(&b)).unwrap_err();
    assert_eq!(missing.code, ContractErrorCode::InvalidId);
    let unknown = installer
        .set_order(&[
            a.clone(),
            b.clone(),
            "00000000-0000-4000-8000-000000000000".into(),
        ])
        .unwrap_err();
    assert_eq!(unknown.code, ContractErrorCode::UnknownDictionary);
    assert_eq!(titles(dir.path()), ["a", "b"]);
}

#[test]
fn disabled_dictionary_is_listed_but_absent_from_new_sessions() {
    let dir = tempfile::tempdir().unwrap();
    let installer = HostInstaller::open(dir.path()).unwrap();
    let a = add(&installer, dir.path(), "a", 3);
    add(&installer, dir.path(), "b", 3);
    installer.set_enabled(&a, false).unwrap();
    assert_eq!(titles(dir.path()), ["b"]);
    let list = installer.list().unwrap();
    assert_eq!(list.len(), 2);
    assert!(!list[0].enabled);
    installer.set_enabled(&a, true).unwrap();
    assert_eq!(titles(dir.path()), ["a", "b"]);
    let unknown = installer
        .set_enabled("00000000-0000-4000-8000-000000000000", true)
        .unwrap_err();
    assert_eq!(unknown.code, ContractErrorCode::UnknownDictionary);
}

#[test]
fn delete_keeps_an_open_session_working_and_hides_the_dictionary_from_new_ones() {
    let dir = tempfile::tempdir().unwrap();
    let installer = HostInstaller::open(dir.path()).unwrap();
    let a = add(&installer, dir.path(), "a", 3);
    add(&installer, dir.path(), "b", 3);
    let snapshot_dir = dir
        .path()
        .join("snapshots")
        .join(installer.list().unwrap()[0].snapshot_id.clone());
    assert!(snapshot_dir.is_dir());
    let mut old_session = Engine::open(dir.path()).unwrap().session().unwrap();
    installer.delete(&a).unwrap();
    assert!(!old_session.lookup_exact("語0", 10).unwrap().hits.is_empty());
    assert_eq!(titles(dir.path()), ["b"]);
    assert_eq!(installer.list().unwrap().len(), 1);
    assert!(!snapshot_dir.exists());
}

#[test]
fn open_removes_staging_directories_and_unreferenced_snapshots() {
    let dir = tempfile::tempdir().unwrap();
    let installer = HostInstaller::open(dir.path()).unwrap();
    add(&installer, dir.path(), "a", 3);
    let snapshots = dir.path().join("snapshots");
    std::fs::create_dir(snapshots.join(".staging-leftover")).unwrap();
    std::fs::create_dir(snapshots.join("00000000-0000-4000-8000-0000000000aa")).unwrap();
    let active = installer.list().unwrap()[0].snapshot_id.clone();
    let reopened = HostInstaller::open(dir.path()).unwrap();
    let mut left: Vec<_> = std::fs::read_dir(&snapshots)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    left.sort();
    assert_eq!(left, [active]);
    assert_eq!(reopened.list().unwrap().len(), 1);
}
