//! Tests for the JSON-backed custom scan directory store.

use std::fs;

use rsfont_core::{ConfigError, CustomDirStore};
use rsfont_infra::JsonCustomDirs;

#[test]
fn a_missing_file_is_an_empty_list_and_writes_nothing() {
    let temp = tempfile::tempdir().expect("tempdir");
    let store = JsonCustomDirs::new(temp.path());
    assert!(store.list().unwrap().is_empty());
    assert!(
        fs::read_dir(temp.path()).unwrap().next().is_none(),
        "listing must not create the file"
    );
}

#[test]
fn entries_round_trip_and_persist_across_instances() {
    let temp = tempfile::tempdir().expect("tempdir");
    let first = temp.path().join("first");
    let second = temp.path().join("second");

    let mut store = JsonCustomDirs::new(temp.path());
    assert!(store.add(&first).unwrap());
    assert!(
        !store.add(&first).unwrap(),
        "adding the same folder twice is a no-op"
    );
    assert!(store.add(&second).unwrap());
    assert_eq!(store.list().unwrap(), vec![first.clone(), second.clone()]);

    // A fresh instance (new process) sees the same list.
    let reopened = JsonCustomDirs::new(temp.path());
    assert_eq!(
        reopened.list().unwrap(),
        vec![first.clone(), second.clone()]
    );

    let mut store = JsonCustomDirs::new(temp.path());
    assert!(store.remove(&first).unwrap());
    assert!(
        !store.remove(&first).unwrap(),
        "removing an absent folder reports false"
    );
    assert_eq!(store.list().unwrap(), vec![second]);
}

#[test]
fn a_malformed_file_is_reported_as_a_config_error() {
    let temp = tempfile::tempdir().expect("tempdir");
    fs::write(temp.path().join("custom_dirs.json"), b"not json at all").unwrap();
    let store = JsonCustomDirs::new(temp.path());
    let error = store.list().unwrap_err();
    assert!(matches!(error, ConfigError::Malformed { .. }));
    assert!(
        error.to_string().contains("custom_dirs.json"),
        "the error should name the broken file: {error}"
    );
}
