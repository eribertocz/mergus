//! The stored results of a project over its runs (MG-REQ-0531), on a real DuckLake catalog.
//! Each test returns at once when the `ducklake` extension is not cached and cannot be
//! downloaded, except in CI (`CI` set), where that fails the test.

mod refused;
mod store;

use std::collections::{BTreeMap, BTreeSet};

use mergus_cycle::needed_results;
use mergus_load::{InputPorts, RunInputs, SqlCatalog};
use mergus_ports::real::RealFileSystem;
use mergus_ports::{FileSystem, ResultColumn, sql};
use mergus_project::Source;
use mergus_sim::SimRandom;
use mergus_source::SourceCare;

use store::Store;

#[test]
fn mg_req_0531_2_a_stored_result_is_read_and_not_computed() {
    let Some(store) = Store::new() else {
        return;
    };
    // A project that never ran has no table, and nothing is created to say so.
    let none = store.stored();
    assert_eq!(none, BTreeMap::new());
    assert!(!RealFileSystem.exists(&store.dir.join("store")).unwrap());

    let plan = store.plan("prod", &none);
    let read = ["intermediate.base", "intermediate.codes", "raw.sales"].map(str::to_owned);
    assert_eq!(needed_results(&plan), BTreeSet::from(read));
    store.keep("prod", &plan, &all(&[1, 2]));

    // The plan made before computes its models: it reads no stored table.
    let stored = store.stored();
    assert_eq!(stored.len(), 3);
    let wanted = needed_results(&plan);
    let files = store
        .open()
        .stored_files(&plan, &stored, &wanted, &store.dir);
    assert_eq!(files.unwrap(), BTreeMap::new());

    // The next one skips them, and reads only the rows that a model or a test wants.
    let plan = store.plan("prod", &stored);
    assert_eq!(needed_results(&plan), BTreeSet::new());
    let files = store
        .open()
        .stored_files(&plan, &stored, &BTreeSet::new(), &store.dir);
    assert_eq!(files.unwrap(), BTreeMap::new());
    assert_eq!(store.values(&store.open(), &plan, &stored), [1, 2]);
    // Another environment that shares the store reads the same tables.
    assert_eq!(needed_results(&store.plan("dev", &stored)), BTreeSet::new());
}

/// Every model of the project, with the rows `ids`.
fn all(ids: &[i64]) -> [(&'static str, &[i64]); 3] {
    [
        "intermediate.base",
        "intermediate.codes",
        "intermediate.doubled",
    ]
    .map(|model| (model, ids))
}

#[test]
fn mg_req_0531_an_empty_intermediate_keeps_its_columns() {
    let Some(store) = Store::new() else {
        return;
    };
    store.keep("prod", &store.plan("prod", &BTreeMap::new()), &all(&[]));
    let seen = store.open();
    let stored = seen.stored().unwrap().fingerprints();
    assert_eq!(
        store.values(&seen, &store.plan("prod", &stored), &stored),
        Vec::<i64>::new()
    );
}

#[test]
fn mg_req_0531_2_a_plan_reads_the_rows_it_was_made_from() {
    let Some(store) = Store::new() else {
        return;
    };
    let run = |value: i64| {
        // Another load of raw gives every model another fingerprint, and the same table.
        store.loads.set(store.loads.get() + 1);
        let plan = store.plan("prod", &BTreeMap::new());
        store.keep("prod", &plan, &all(&[value]));
    };
    run(1);
    let seen = store.open();
    let stored = seen.stored().unwrap().fingerprints();
    let plan = store.plan("staging", &stored);
    // Another run replaces the same tables before this one reads them.
    run(2);
    assert_eq!(store.values(&seen, &plan, &stored), [1]);
    // A run that starts now sees the new rows.
    let now = store.open();
    let latest = now.stored().unwrap().fingerprints();
    assert_ne!(latest, stored);
    let plan = store.plan("staging", &latest);
    assert_eq!(store.values(&now, &plan, &latest), [2]);
}

#[test]
fn mg_req_0531_a_store_that_cannot_be_read_stops_the_plan() {
    let Some(store) = Store::new() else {
        return;
    };
    // The place of the catalog is taken by a file that is not one.
    let place = store.dir.join("store");
    RealFileSystem.create_dir_all(&place).unwrap();
    let catalog = place.join("catalog.sqlite");
    RealFileSystem.write(&catalog, b"not a catalog").unwrap();
    let failure = store.open().stored().unwrap_err();
    assert_eq!(failure.name, "raw");
    assert!(
        failure.message.to_string().contains("DuckLake"),
        "{failure:?}"
    );
}

// size: one story: raw never written, with another table, and with this one
#[test]
fn mg_req_0680_raw_is_described_as_the_last_loads_left_it() {
    let Some(store) = Store::new() else {
        return;
    };
    let project = store.read();
    let plan = store.plan("dev", &BTreeMap::new());
    let place = store.dir.join("store");
    let random = SimRandom::new(7);
    let columns = |catalog: Option<&SqlCatalog>| {
        let ports = InputPorts {
            database: &store.database,
            files: &RealFileSystem,
            clock: &store.clock,
            random: &random,
            environment: "dev",
            work: &store.dir,
        };
        let mut attach = |_: &Source, _: &SourceCare| panic!("a source kept in raw is not read");
        let inputs = RunInputs::as_loaded(&ports, &project, &plan, catalog, &mut attach).unwrap();
        inputs.columns().clone()
    };
    let catalog = SqlCatalog {
        catalog: Store::catalog(&place),
        name: "store".to_owned(),
        snapshot: None,
    };
    // Raw was never written, and stays so.
    assert_eq!(columns(None), BTreeMap::new());
    assert!(!RealFileSystem.exists(&place).unwrap());
    RealFileSystem.create_dir_all(&place).unwrap();
    let mut session = store.attach(&place, false).unwrap();
    // Raw holds another table only.
    for create in [
        sql!("CREATE SCHEMA mergus_store.raw"),
        sql!("CREATE TABLE mergus_store.raw.orders AS SELECT 1 AS order_id"),
    ] {
        session.execute(&create, &[]).unwrap();
    }
    drop(session);
    assert_eq!(columns(Some(&catalog)), BTreeMap::new());
    let mut session = store.attach(&place, false).unwrap();
    let create = sql!("CREATE TABLE mergus_store.raw.sales AS SELECT 1::BIGINT AS sale_id");
    session.execute(&create, &[]).unwrap();
    drop(session);
    let expected = ResultColumn {
        name: "sale_id".to_owned(),
        data_type: "BIGINT".to_owned(),
    };
    let expected = BTreeMap::from([("raw.sales".to_owned(), vec![expected])]);
    assert_eq!(columns(Some(&catalog)), expected);
}
