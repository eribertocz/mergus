//! A publication of what is published already (MG-REQ-0757.4).

use mergus_contracts::names::MENURA_CATALOG_STATE;
use serde_json::json;

use super::World;
use crate::stage6::documents::state;

use super::Does::{Keep, Write};

/// A run that brings nothing new writes nothing: no version, no manifest (MG-REQ-0757.4).
#[test]
fn mg_req_0757_4_a_publication_that_changes_nothing_writes_nothing() {
    let mut world = World::new();
    world.schema_kept = true;
    let first = world.run([Write(1), Write(10)], None).unwrap();
    let from = world.log.entries().len();
    world.clock.advance(std::time::Duration::from_secs(3_600));
    let same = world.run([Keep(1), Keep(10)], None).unwrap();
    assert_eq!((same.version, same.manifest_id), (None, first.manifest_id));
    assert_eq!(world.lake.versions.len(), 1);
    let log = world.log.entries().split_off(from);
    assert!(
        !log.iter().any(|entry| entry.starts_with("file ")),
        "{log:?}"
    );
    // Another definition of the metrics, one table with other rows, or another state is published.
    world.schema_kept = false;
    assert!(
        world
            .run([Keep(1), Keep(10)], None)
            .unwrap()
            .version
            .is_some()
    );
    world.schema_kept = true;
    assert!(
        world
            .run([Write(2), Keep(10)], None)
            .unwrap()
            .version
            .is_some()
    );
    let mut other = state(MENURA_CATALOG_STATE);
    other["document_id"]["origin"] = json!("ducklake:other");
    world.state = Some(other);
    let published = world.run([Keep(2), Keep(10)], None).unwrap();
    assert!(published.version.is_some());
}
