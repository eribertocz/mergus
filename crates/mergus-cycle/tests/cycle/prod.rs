//! An instant promotion (MG-REQ-1222, MG-REQ-1223), on the project of `mergus diff`.

#![cfg(test)]

use std::path::Path;

use mergus_catalog::CatalogStore;
use mergus_contracts::generated::mergus_manifest_v1::MergusManifest;
use mergus_cycle::{PromoteError, PromotePorts, PromoteProject, Promotion, promote, read_source};
use mergus_ports::real::{RealClock, RealFileSystem, RealRandom};
use mergus_project::{PROD, read_configuration};
use mergus_publish::{Previous, gold_lake, prod_gold};

use crate::diff::{PROD_MANIFEST, project, publish_both};

/// The current manifest of `prod` in the gold of the project at `root`.
fn prod_manifest(root: &Path) -> MergusManifest {
    let catalog = CatalogStore::local(&RealFileSystem, &root.join("gold"));
    let current = Previous::read(&catalog, PROD).unwrap().unwrap();
    current.manifest().clone()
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

    // The place gold has today: one that moved needs a DuckDB (MG-REQ-0530.3).
    let lake = gold_lake(&root, &prod_gold(&configuration).unwrap()).unwrap();
    publish_both(&root, &format!("ducklake:{}", lake.metadata), "1");
    let staging = source("staging").unwrap();
    assert_eq!(staging.prod_id(), Some(PROD_MANIFEST));
    assert!(staging.instant());
    let clock = RealClock::new();
    let ports = PromotePorts {
        files: &RealFileSystem,
        clock: &clock,
        random: &RealRandom::new(),
        database: None,
    };
    let promotion = Promotion {
        run_id: "2cf7651916cd43dd8448eb211c80319c",
        mergus_version: "0.8.0",
    };
    let promoted = promote(ports, project, &staging, promotion).unwrap();
    assert_eq!(promoted.tables, 3);
    let prod = prod_manifest(&root);
    assert_eq!(prod.manifest_id, promoted.manifest_id);
    assert_eq!(prod.previous_manifest_id.as_deref(), Some(PROD_MANIFEST));
    assert_eq!(prod.base_manifest_id, None);
    assert_eq!(prod.run_id, promotion.run_id);

    // `prod` moved, so the same source is no longer promoted instantly.
    let moved = promote(ports, project, &source("staging").unwrap(), promotion);
    assert!(matches!(moved, Err(PromoteError::ProdMoved { .. })));
}
