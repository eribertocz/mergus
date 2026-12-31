//! Tests of failed loads in `mergus.loads` and their codes (MG-REQ-0514.1).

use std::path::Path;

use mergus_load::{CatalogSecrets, InputError, LOADS, load_raw, store_of};
use mergus_sim::{SimEnvironment, SimFileSystem, SimKeychain};
use serde_json::json;

use super::memory::Memory;
use super::registry::{clock_at, marks, optional_texts};
use super::retention::configuration;
use super::{FIRST_AT, load, sales, texts};

#[test]
fn mg_req_0514_every_failed_load_has_a_code() {
    // MG-0505: the rows lack a column of the key.
    let mut store = Memory::default();
    let mut rows = load(&["shop"], "l1", FIRST_AT, sales(&[(1, 10)]), Vec::new());
    rows.table.key = vec!["shop".to_owned()];
    let (clock, marks) = (clock_at(FIRST_AT), marks(None, None));
    let error = load_raw((&mut store, None), &clock, &rows, None, &marks);
    assert_eq!(error.unwrap_err().code(), Some("MG-0505"));
    assert_eq!(texts(&store.latest(LOADS), "result"), ["failed"]);
    let codes = optional_texts(&store.latest(LOADS), "error_code");
    assert_eq!(codes, [Some("MG-0505".to_owned())]);

    // MG-0506: the store refuses the commit, and then has no mark either (MG-REQ-0542.1).
    store.fail_commits = true;
    let stored = load(&["sale_id"], "l2", FIRST_AT, sales(&[(1, 10)]), Vec::new());
    let error = load_raw((&mut store, None), &clock, &stored, None, &marks);
    assert_eq!(error.unwrap_err().code(), Some("MG-0506"));
    assert_eq!(texts(&store.latest(LOADS), "result"), ["failed"]);
}

/// The secret of a catalog in PostgreSQL has no value: nothing is opened, and the message names
/// the reference.
#[test]
fn mg_req_0532_a_catalog_without_its_secret_is_not_opened() {
    let secrets = CatalogSecrets {
        environment: &SimEnvironment::new::<_, String, String>([], None),
        keychain: &SimKeychain::new(),
        clock: std::sync::Arc::new(clock_at(FIRST_AT)),
        witness: None,
        writer: None,
    };
    let refused = |catalog: &str| {
        let mut project = configuration(&[]);
        project.project.value = json!({"warehouse": {"catalog": catalog}});
        let root = Path::new("/project");
        let opened = store_of(&project, root, &secrets, &SimFileSystem::new());
        opened.err().unwrap()
    };
    let error = refused("{ secret = \"lake\" }");
    assert!(error.to_string().contains("lake"), "{error}");
    // What is not a reference has no value either.
    let error = refused("postgres");
    let InputError::Raw(raw) = &error else {
        panic!("{error}");
    };
    assert_eq!(raw.code(), Some("MG-0507"));
}
