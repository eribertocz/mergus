//! The stored intermediates of a project over its runs (MG-REQ-0526), on a real DuckLake catalog.
//! Each test returns at once when the `ducklake` extension is not cached and cannot be
//! downloaded, except in CI (`CI` set), where that fails the test.

mod refused;
mod store;
mod watermarks;

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use mergus_cycle::{first_stored, needed_results};
use mergus_load::{InputPorts, RunInputs, SqlCatalog};
use mergus_ports::real::RealFileSystem;
use mergus_ports::{FileSystem, ResultColumn, sql};
use mergus_project::Source;
use mergus_sim::SimRandom;
use mergus_source::SourceCare;

use store::{Store, works};

#[test]
fn mg_req_0526_a_computed_intermediate_is_stored_then_read() {
    let Some(store) = Store::new() else {
        return;
    };
    // A project that never ran has no table, and nothing is created to say so.
    let none = store.stored("prod");
    assert_eq!(none, BTreeMap::new());
    assert!(!RealFileSystem.exists(&store.dir.join("raw")).unwrap());

    let plan = store.plan("prod", &none);
    assert_eq!(first_stored(&plan), Some("codes".to_owned()));
    let read = ["base", "codes", "raw.erp__sales"].map(str::to_owned);
    assert_eq!(needed_results(&plan), BTreeSet::from(read));
    let all = works(&[("base", &[1]), ("codes", &[1, 2]), ("doubled", &[2])]);
    store.run("prod", &plan, all).unwrap();
    let [(model, owner, used)] = store.rows().try_into().unwrap();
    assert_eq!((model.as_str(), owner.as_str()), ("codes", "prod"));

    // The plan made before the run computes its models: it reads no stored table.
    let stored = store.stored("prod");
    assert_eq!(stored.len(), 1);
    let wanted = needed_results(&plan);
    let open = || store.open("prod").unwrap();
    let files = open().stored_files(&plan, &stored, &wanted, &store.dir);
    assert_eq!(files.unwrap(), BTreeMap::new());
    store.clock.advance(Duration::from_secs(60));
    open().mark_used(&plan, &stored).unwrap();
    assert_eq!(store.rows()[0].2, used);

    // The next one skips it, reads its rows and marks it as used.
    let plan = store.plan("prod", &stored);
    assert_eq!(first_stored(&plan), None);
    let files = open().stored_files(&plan, &stored, &BTreeSet::new(), &store.dir);
    assert_eq!(files.unwrap(), BTreeMap::new());
    assert_eq!(store.values(&open(), &plan, &stored), [1, 2]);
    assert_eq!(store.rows()[0].2, used);
    open().mark_used(&plan, &stored).unwrap();
    assert!(store.rows()[0].2 >= used + 60_000_000, "{:?}", store.rows());
}

#[test]
fn mg_req_0526_an_empty_intermediate_keeps_its_columns() {
    let Some(store) = Store::new() else {
        return;
    };
    let plan = store.plan("prod", &BTreeMap::new());
    let all = works(&[("base", &[]), ("codes", &[]), ("doubled", &[])]);
    store.run("prod", &plan, all).unwrap();
    let seen = store.open("prod").unwrap();
    let stored = seen.stored().unwrap();
    assert_eq!(
        store.values(&seen, &store.plan("prod", &stored), &stored),
        Vec::<i64>::new()
    );
}

#[test]
fn mg_req_0526_4_an_environment_replaces_only_its_own_tables() {
    let Some(store) = Store::new() else {
        return;
    };
    let kept = |environment: &str| -> Vec<bool> {
        let tables = store.stored(environment);
        tables.values().map(|table| table.kept).collect()
    };
    let run = |environment: &str, value: i64| {
        // Another load of raw gives `codes` another fingerprint, and the same table.
        store.loads.set(store.loads.get() + 1);
        let plan = store.plan(environment, &BTreeMap::new());
        let all = works(&[
            ("base", &[value]),
            ("codes", &[value]),
            ("doubled", &[value]),
        ]);
        store.run(environment, &plan, all).unwrap();
        let owners = store.rows().into_iter().map(|(_, owner, _)| owner);
        owners.collect::<Vec<String>>()
    };
    assert_eq!(run("dev", 1), ["dev"]);
    assert_eq!(kept("dev"), [false]);
    assert_eq!(kept("prod"), [false]);
    assert_eq!(kept("qa"), [true]);
    // Its own table, that of another environment, then as `prod`.
    let first = store.stored("dev");
    assert_eq!(run("dev", 2), ["dev"]);
    let second = store.stored("dev");
    assert_ne!(second, first);
    assert_eq!(run("qa", 3), ["dev"]);
    assert_eq!(store.stored("dev"), second);
    assert_eq!(run("prod", 4), ["prod"]);
    assert_eq!(kept("dev"), [true]);
}

#[test]
fn mg_req_0526_3_a_plan_reads_the_rows_it_was_made_from() {
    let Some(store) = Store::new() else {
        return;
    };
    let run = |environment: &str, value: i64| {
        store.loads.set(store.loads.get() + 1);
        let plan = store.plan(environment, &BTreeMap::new());
        let all = works(&[
            ("base", &[value]),
            ("codes", &[value]),
            ("doubled", &[value]),
        ]);
        store.run(environment, &plan, all).unwrap();
    };
    run("prod", 1);
    let staging = store.open("staging").unwrap();
    let stored = staging.stored().unwrap();
    let plan = store.plan("staging", &stored);
    // Another run replaces the same table before this one reads it.
    run("prod", 2);
    assert_eq!(store.values(&staging, &plan, &stored), [1]);
    // A run that starts now sees the new rows.
    let now = store.open("staging").unwrap();
    let latest = now.stored().unwrap();
    assert_ne!(latest, stored);
    let plan = store.plan("staging", &latest);
    assert_eq!(store.values(&now, &plan, &latest), [2]);
}

#[test]
fn mg_req_0526_7_a_result_that_cannot_be_stored_fails_its_step() {
    let Some(store) = Store::new() else {
        return;
    };
    // The place of the catalog is taken by a file that is not one.
    let raw = store.dir.join("raw");
    RealFileSystem.create_dir_all(&raw).unwrap();
    let catalog = raw.join("catalog.ducklake");
    RealFileSystem.write(&catalog, b"not a catalog").unwrap();
    let plan = store.plan("prod", &BTreeMap::new());
    let all = works(&[("base", &[1]), ("codes", &[1]), ("doubled", &[1])]);
    let error = store.run("prod", &plan, all).unwrap_err().to_string();
    assert!(error.contains("codes"), "{error}");
    assert!(
        error.contains("its result cannot be stored in `intermediate.codes__"),
        "{error}"
    );
    assert!(error.contains("the database cannot attach `"), "{error}");
    let failure = store.open("prod").unwrap().stored().unwrap_err();
    assert_eq!(failure.name, "raw");
    assert!(
        failure.message.to_string().contains("cannot be attached"),
        "{failure:?}"
    );
}

#[test]
fn mg_req_0526_7_a_project_without_raw_has_no_store() {
    let Some(store) = Store::new() else {
        return;
    };
    assert!(store.open("prod").is_some());
    let gold = store.dir.join("gold").display().to_string();
    store.write(
        "project.toml",
        &format!("name = \"sales\"\n[gold]\nprofile = \"local\"\nlocation = '{gold}'\n"),
    );
    assert!(store.open("prod").is_none());
}

#[test]
fn mg_req_0680_raw_is_described_as_the_last_loads_left_it() {
    let Some(store) = Store::new() else {
        return;
    };
    let project = store.read();
    let plan = store.plan("dev", &BTreeMap::new());
    let raw = store.dir.join("raw");
    let random = SimRandom::new(7);
    let columns = |catalog: Option<&SqlCatalog>| {
        let ports = InputPorts {
            database: &store.database,
            files: &RealFileSystem,
            clock: &store.clock,
            random: &random,
            environment: "dev",
        };
        let mut attach = |_: &Source, _: &SourceCare| panic!("a source kept in raw is not read");
        let inputs = RunInputs::as_loaded(&ports, &project, &plan, catalog, &mut attach).unwrap();
        inputs.columns().clone()
    };
    let catalog = SqlCatalog {
        catalog: Store::catalog(&raw),
        name: "raw".to_owned(),
    };
    // Raw was never written, and stays so.
    assert_eq!(columns(Some(&catalog)), BTreeMap::new());
    assert!(!RealFileSystem.exists(&raw).unwrap());
    RealFileSystem.create_dir_all(&raw).unwrap();
    let mut session = store.attach(&raw, false).unwrap();
    // Raw holds another table only.
    let create = sql!("CREATE TABLE raw.main.erp__orders AS SELECT 1 AS order_id");
    session.execute(&create, &[]).unwrap();
    drop(session);
    assert_eq!(columns(Some(&catalog)), BTreeMap::new());
    let mut session = store.attach(&raw, false).unwrap();
    let create = sql!("CREATE TABLE raw.main.erp__sales AS SELECT 1::BIGINT AS sale_id");
    session.execute(&create, &[]).unwrap();
    drop(session);
    assert_eq!(columns(None), BTreeMap::new());
    let expected = ResultColumn {
        name: "sale_id".to_owned(),
        data_type: "BIGINT".to_owned(),
    };
    let expected = BTreeMap::from([("raw.erp__sales".to_owned(), vec![expected])]);
    assert_eq!(columns(Some(&catalog)), expected);
}
