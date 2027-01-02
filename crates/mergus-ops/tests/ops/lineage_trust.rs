//! How far the lineage of each node can be trusted (MG-REQ-1129.5).

use std::collections::{BTreeMap, BTreeSet};

use mergus_contracts::generated::mergus_lineage_v1::NodeLineage;
use mergus_contracts::generated::mergus_manifest_v1::TableLineage;
use mergus_ops::{Direction, Traced, lineage};
use serde_json::{Value, json};

use crate::common::{FILES, database, settings, temp_root};
use crate::lineage::{history, manifest};

/// A published table says what its manifest does, which it was made with, and another model what the
/// project does.
#[test]
fn mg_req_1129_5_each_node_says_how_far_its_lineage_is_trusted() {
    let root = temp_root("lineage-trust");
    history(&root);
    let mut manifest = manifest();
    manifest.tables[0].lineage = Some(TableLineage::Partial);
    manifest.tables[0].lineage_cause = Some("a name of two tables".to_owned());
    manifest.tables[1].lineage = Some(TableLineage::Complete);
    manifest
        .tables
        .retain(|table| table.name != "gold.sales.scores");
    let of_project = (NodeLineage::None, Some("it reads two tables".to_owned()));
    let trust = ["gold.sales.scores", "gold.sales.orders"]
        .map(|name| (name.to_owned(), of_project.clone()));
    let (trust, loaded, polars) = (BTreeMap::from(trust), BTreeMap::new(), BTreeSet::new());
    let traced = |model| {
        let traced = Traced {
            trust: &trust,
            manifest: &manifest,
            loaded: &loaded,
            polars: &polars,
            model,
            column: None,
            direction: Direction::Upstream,
        };
        let found = lineage(&database(), &FILES, &settings(&root), &traced).unwrap();
        let nodes = found.value()["nodes"].as_array().unwrap().clone();
        let node = nodes.into_iter().find(|node| node["name"] == json!(model));
        let node = node.unwrap();
        [&node["lineage"], &node["lineage_cause"]].map(Value::clone)
    };
    let orders = [json!("partial"), json!("a name of two tables")];
    assert_eq!(traced("gold.sales.orders"), orders);
    assert_eq!(
        traced("gold.sales.revenue"),
        [json!("complete"), json!(null)]
    );
    assert_eq!(
        traced("gold.sales.scores"),
        [json!("none"), json!("it reads two tables")]
    );
}
