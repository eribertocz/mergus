//! What stage 6 says when it cannot start, on simulated ports: the gold catalog cannot be
//! attached (MG-REQ-1053.1), or the published manifest cannot be read (MG-REQ-0905.5).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use mergus_cycle::plan_project;
use mergus_plan::PlanRequest;
use mergus_ports::{DuckLakeCatalog, FileSystem};
use mergus_sim::{DatabaseFaults, Rate, SimDatabase, SimFileSystem};

use super::duckdb_tests::{project, with_ports};
use super::tables::Tables;
use super::{PublishTarget, publish_run};
use crate::PublishError;

/// A target of the project's own gold, attached encrypted when `encrypted`.
fn target(encrypted: bool) -> PublishTarget {
    use mergus_adapter_ducklake::{Catalog, Clients, Profile, Zone, ZoneStorage};
    PublishTarget {
        gold: ZoneStorage {
            zone: Zone::Gold,
            profile: Profile::Local,
            location: "gold".to_owned(),
            catalog: Catalog::DuckDb {
                file: "gold/catalog.ducklake".to_owned(),
            },
            data_path: "gold/data/".to_owned(),
            clients: Clients::OneProcess,
        },
        model: Some(PathBuf::from("/p/ossie/model.yaml")),
        menura: "menura".to_owned(),
        encrypted,
    }
}

/// Why the gold of [`target`] cannot be opened on `database`.
fn refused(database: &SimDatabase, encrypted: bool) -> PublishError {
    let catalog = DuckLakeCatalog {
        alias: "gold".to_owned(),
        metadata: "/p/gold/catalog.ducklake".to_owned(),
        data_path: "/p/gold/data/".to_owned(),
    };
    let files = SimFileSystem::new();
    let opened = with_ports((&files, database), &|_| Ok(()), |ports| {
        let tables = Tables {
            planned: Vec::new(),
            kept: Vec::new(),
            levels: BTreeMap::new(),
            crossed: BTreeSet::new(),
            lineage: BTreeMap::new(),
        };
        let target = target(encrypted);
        super::gold::open(ports, "/p/gold", catalog, (&target, &tables, None))
    });
    opened.err().unwrap()
}

#[test]
fn mg_req_1053_1_only_an_unencrypted_catalog_is_called_so() {
    let database = SimDatabase::new(0, DatabaseFaults::default());
    database.record_unencrypted("/p/gold/catalog.ducklake");
    let error = refused(&database, true);
    let PublishError::Unencrypted { catalog } = &error else {
        panic!("{error}");
    };
    assert_eq!(catalog, "gold/catalog.ducklake");

    let failing = DatabaseFaults {
        error: Rate::ALWAYS,
    };
    for encrypted in [true, false] {
        let error = refused(&SimDatabase::new(0, failing), encrypted);
        assert!(matches!(error, PublishError::Gold { .. }), "{error}");
    }
}

#[test]
fn mg_req_0905_5_an_unreadable_published_manifest_stops_stage_6_before_the_gold() {
    let files = SimFileSystem::new();
    let environment = Path::new("/p/gold/catalog/envs/dev");
    files.create_dir_all(environment).unwrap();
    files.write(&environment.join("latest"), b"?").unwrap();
    let read = project();
    let request = PlanRequest::new("0.8.0", "dev", BTreeSet::new());
    let plan = plan_project(&read, &request, &BTreeSet::new()).unwrap();
    let database = SimDatabase::new(0, DatabaseFaults::default());
    let published = with_ports((&files, &database), &|_| Ok(()), |ports| {
        publish_run(ports, &read, &plan, &target(false))
    });
    let error = published.unwrap_err();
    assert!(matches!(error, PublishError::Catalog { .. }), "{error}");
    assert!(database.attached().is_empty());
}
