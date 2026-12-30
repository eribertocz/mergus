//! What stage 6 says when it cannot start, on simulated ports: the store cannot be
//! attached (MG-REQ-1053.1), or the published manifest cannot be read (MG-REQ-0905.5).

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use mergus_cycle::plan_project;
use mergus_plan::PlanRequest;
use mergus_ports::FileSystem;
use mergus_sim::{DatabaseFaults, Rate, SimDatabase, SimFileSystem};

use super::duckdb_tests::{project, target, with_ports};
use super::publish_run;
use super::tables::Tables;
use crate::PublishError;

/// Why the store of the project cannot be opened on `database`.
fn refused(database: &SimDatabase) -> PublishError {
    let files = SimFileSystem::new();
    let store = target().stores.own.catalog;
    let opened = with_ports((&files, database), &|_| Ok(()), |ports| {
        let tables = Tables {
            planned: Vec::new(),
            kept: Vec::new(),
            levels: BTreeMap::new(),
            crossed: BTreeSet::new(),
            lineage: BTreeMap::new(),
        };
        super::gold::open(ports, ("/p/warehouse", &store), (&tables, None))
    });
    opened.err().unwrap()
}

/// MG-REQ-0543.3: a store that is encrypted another way is called so, and no other failure is.
#[test]
fn mg_req_1053_1_only_a_store_encrypted_otherwise_is_called_so() {
    let store = target().stores.own.catalog;
    let database = SimDatabase::new(0, DatabaseFaults::default());
    database.record_encryption(store.metadata, !store.encrypted);
    let error = refused(&database);
    assert_eq!(error.code(), "MG-0512", "{error}");

    let failing = DatabaseFaults {
        error: Rate::ALWAYS,
    };
    let error = refused(&SimDatabase::new(0, failing));
    assert!(matches!(error, PublishError::Gold { .. }), "{error}");
    assert_ne!(error.code(), "MG-0512", "{error}");
}

#[test]
fn mg_req_0905_5_an_unreadable_published_manifest_stops_stage_6_before_the_gold() {
    let files = SimFileSystem::new();
    let environment = Path::new("/p/mergus/published/catalog/envs/dev");
    files.create_dir_all(environment).unwrap();
    files.write(&environment.join("latest"), b"?").unwrap();
    let read = project();
    let request = PlanRequest::new("0.8.0", "dev", BTreeSet::new());
    let plan = plan_project(&read, &request, &BTreeSet::new()).unwrap();
    let database = SimDatabase::new(0, DatabaseFaults::default());
    let published = with_ports((&files, &database), &|_| Ok(()), |ports| {
        publish_run(ports, &read, &plan, &target())
    });
    let error = published.unwrap_err();
    assert!(matches!(error, PublishError::Catalog { .. }), "{error}");
    assert!(database.attached().is_empty());
}
