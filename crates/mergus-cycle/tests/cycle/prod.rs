//! What a run of another environment takes from `prod` (MG-REQ-1203), and an instant promotion
//! (MG-REQ-1222, MG-REQ-1223), on the project of `mergus diff`. A test returns at once when the
//! extension `ducklake` is not cached and cannot be downloaded, except in CI.

#![cfg(test)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;

use mergus_cycle::{
    ProdProject, PromoteError, PromotePorts, PromoteProject, Promotion, ReadPorts, ReusePorts,
    plan_project, prod_manifest, promote, read_project, read_reused, read_source,
};
use mergus_plan::{Plan, PlanRequest};
use mergus_ports::FileSystem;
use mergus_ports::real::{RealClock, RealFileSystem, RealRandom, RealSqlParser};
use mergus_project::{ReadProject, read_configuration};

use crate::diff::{PROD_MANIFEST, database, gold, project, publish_both, write_tables};

/// Reads the project at `root` with the gold model `orders`, which `big_orders` reads.
fn read(root: &Path) -> ReadProject {
    for (path, text) in [
        ("models/gold/sales/orders.sql", "SELECT 1 AS id"),
        ("models/big_orders.sql", "SELECT id FROM orders"),
    ] {
        let path = root.join(path);
        RealFileSystem
            .create_dir_all(path.parent().unwrap())
            .unwrap();
        RealFileSystem.write(&path, text.as_bytes()).unwrap();
    }
    let ports = ReadPorts {
        files: &RealFileSystem,
        parser: &RealSqlParser::new(),
        python: None,
        database: None,
    };
    read_project(&ports, root).unwrap()
}

/// The plan of `staging` that takes `orders` from `prod` and computes `big_orders`.
fn plan(read: &ReadProject) -> Plan {
    let names = ["orders", "big_orders"].map(str::to_owned);
    let mut request = PlanRequest::new("0.8.0", "staging", BTreeSet::from(names));
    let first = plan_project(read, &request, &BTreeSet::new()).unwrap();
    let definition = first.definition("orders").unwrap().to_owned();
    request.reuse = BTreeMap::from([("orders".to_owned(), definition)]);
    plan_project(read, &request, &BTreeSet::new()).unwrap()
}

#[test]
fn mg_req_1203_2_a_reused_model_is_read_at_the_version_prod_pinned() {
    let Some(database) = database() else {
        return;
    };
    let root = project();
    let read = read(&root);
    let current = || prod_manifest(&RealFileSystem, &root, &read.configuration).unwrap();
    assert!(current().is_none());

    let (catalog, location) = gold(&root);
    let snapshot = write_tables(&database, &catalog);
    publish_both(&root, &location, &snapshot);
    let prod = current().unwrap();
    assert_eq!(prod.manifest_id, PROD_MANIFEST);

    let ports = ReusePorts {
        files: &RealFileSystem,
        database: &database,
        clock: Arc::new(RealClock::new()),
    };
    let project = ProdProject {
        root: &root,
        configuration: &read.configuration,
        layout: &read.layout,
    };
    let (plan, none) = (plan(&read), BTreeSet::new());
    let scratch = root.join("scratch");
    let found = read_reused(&ports, project, &plan, (&prod, &none), &scratch).unwrap();
    let path = scratch.join("pinned").join("orders.arrow");
    assert_eq!(found, BTreeMap::from([("orders".to_owned(), path.clone())]));
    let file = RealFileSystem.open(&path).unwrap();
    let rows = arrow::ipc::reader::FileReader::try_new(file, None).unwrap();
    let rows: usize = rows.map(|batch| batch.unwrap().num_rows()).sum();
    // The three orders of `prod`, not the four of `staging`.
    assert_eq!(rows, 3);
}

#[test]
fn mg_req_1222_an_environment_of_the_prod_store_is_promoted_into_it() {
    let root = project();
    let configuration = read_configuration(&RealFileSystem, &root).unwrap();
    let project = PromoteProject {
        root: &root,
        configuration: &configuration,
    };
    let source = |environment| read_source(&RealFileSystem, project, environment);
    let never = source("staging").unwrap_err();
    assert!(matches!(never, PromoteError::NeverPublished { .. }));

    publish_both(&root, "ducklake:unread", "1");
    let staging = source("staging").unwrap();
    assert_eq!(staging.prod_id(), Some(PROD_MANIFEST));
    assert!(staging.instant());
    let clock = RealClock::new();
    let ports = PromotePorts {
        files: &RealFileSystem,
        clock: &clock,
        random: &RealRandom::new(),
    };
    let promotion = Promotion {
        run_id: "2cf7651916cd43dd8448eb211c80319c",
        mergus_version: "0.8.0",
    };
    let promoted = promote(ports, project, &staging, promotion).unwrap();
    assert_eq!(promoted.tables, 3);
    let prod = prod_manifest(&RealFileSystem, &root, &configuration).unwrap();
    let prod = prod.unwrap();
    assert_eq!(prod.manifest_id, promoted.manifest_id);
    assert_eq!(prod.previous_manifest_id.as_deref(), Some(PROD_MANIFEST));
    assert_eq!(prod.base_manifest_id, None);
    assert_eq!(prod.run_id, promotion.run_id);

    // `prod` moved, so the same source is no longer promoted instantly.
    let moved = promote(ports, project, &source("staging").unwrap(), promotion);
    assert!(matches!(moved, Err(PromoteError::ProdMoved { .. })));
}
