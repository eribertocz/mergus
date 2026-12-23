//! The raw token of a table (MG-REQ-0711.1), read from raw and ops on the real DuckDB; the
//! test returns at once when an extension is not cached and cannot be downloaded, except in
//! CI.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use mergus_ports::Environment;
use mergus_ports::FileSystem;
use mergus_ports::real::{RealClock, RealDatabase, RealEnvironment, RealFileSystem};
use mergus_runtime::{
    CatalogSecrets, TriggerCheck, Watermarks, load_raw, open_ops, open_raw, zone_storage,
};
use mergus_sim::SimKeychain;
use serde_json::json;

use crate::raw::retention::configuration;
use crate::run_cycle::raw_inputs::{clock, extension_unavailable, orders, scratch};

#[test]
fn mg_req_0711_1_a_token_is_the_last_load_that_changed_a_row() {
    let in_ci = RealEnvironment.var("CI").is_some();
    let Some(cache) = RealEnvironment.cache_dir() else {
        assert!(!in_ci, "no user cache directory in CI");
        return;
    };
    let (database, dir) = (RealDatabase::new(&cache), scratch());
    let root = dir.join("project");
    RealFileSystem.create_dir_all(&root).unwrap();
    let mut project = configuration(&[(
        "app",
        json!({"kind": "database", "engine": "duckdb", "location": "app.duckdb",
            "tables": {"orders": {"key": "id"}}}),
    )]);
    let place = |zone: &str| {
        let location = dir.join(zone);
        RealFileSystem
            .create_dir_all(&location.join("data"))
            .unwrap();
        json!({"profile": "local", "location": location.display().to_string()})
    };
    project.project.value = json!({"raw": place("raw"), "ops": place("ops")});
    let zones = zone_storage(&project);
    let (raw, ops) = (&zones[0], &zones[1]);
    match open_raw(&database, &RealFileSystem, raw, &root, None, clock()) {
        Ok(adapter) => drop(adapter),
        Err(error) if extension_unavailable(&error) => {
            assert!(!in_ci, "an extension is unavailable in CI: {error}");
            return;
        }
        Err(error) => panic!("{error}"),
    }
    let marks = Watermarks {
        before: None,
        after: None,
        deletes_checked_at: None,
    };
    let load = |id: &str, rows: &[(i64, &str)]| {
        let mut raw = open_raw(&database, &RealFileSystem, raw, &root, None, clock()).unwrap();
        let mut ops = open_ops(&database, &RealFileSystem, ops, &root, None, clock()).unwrap();
        let previous = raw.latest().unwrap();
        let mut load = orders(rows);
        id.clone_into(&mut load.load_id);
        let clock = RealClock::new();
        load_raw(&mut raw, &mut ops, &clock, &load, previous.as_ref(), &marks).unwrap();
    };
    let keychain = SimKeychain::new();
    let secrets = CatalogSecrets {
        environment: &RealEnvironment,
        keychain: &keychain,
        clock: Arc::new(RealClock::new()),
        witness: None,
    };
    let check = TriggerCheck {
        database: &database,
        files: &RealFileSystem,
        secrets: &secrets,
        root: &root,
        configuration: &project,
    };
    let token = || {
        let inputs = BTreeSet::from(["raw.app__orders".to_owned()]);
        check.raw_tokens(&[], &inputs).unwrap()
    };
    let expected = |id: &str| BTreeMap::from([("raw.app__orders".to_owned(), Some(id.to_owned()))]);
    load("l1", &[(1, "PE")]);
    assert_eq!(token(), expected("l1"));
    load("l2", &[(1, "CL")]);
    assert_eq!(token(), expected("l2"));
    // A load without a changed row keeps the token.
    load("l3", &[]);
    assert_eq!(token(), expected("l2"));
}
