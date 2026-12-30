//! MG-REQ-1209: an environment whose gold is `prod`'s publishes a manifest that copies the
//! `prod` entries it reuses next to the tables it computed, and every manifest says what it
//! was built from.

use mergus_contracts::generated::mergus_manifest_v1::MergusManifest;

use super::super::{entry, step_of};
use super::{FIRST, SECOND, World};

#[test]
fn mg_req_1209_mixed_manifest_in_prod_store() {
    let Some(world) = World::new("mixed") else {
        return;
    };
    world.ran(7, &["run", "--json"]);
    let prod = world.manifest("prod");
    // MG-REQ-1209.3: built from the clean work tree at `FIRST`; MG-REQ-1209.2: `prod` has no
    // base.
    assert_eq!(prod.source_commit.as_deref(), Some(FIRST));
    assert_eq!(prod.base_manifest_id, None);

    // `big_orders` changes in a work tree with a change: `staging` reuses `orders` and
    // `revenue`, computes `big_orders`, and publishes, unlike a gold of its own.
    world.git.set(|repository| repository.dirty = true);
    let staging = world.changed("staging", 2, 8);
    assert!(staging.of("diagnostic").is_empty(), "{staging:?}");
    assert_eq!(step_of(&staging, "gold.sales.orders").1, "result_available");
    assert_eq!(step_of(&staging, "gold.sales.big_orders").0, "compute");
    let mixed = world.manifest("staging");
    assert_eq!(staging.of("published")[0]["manifest_id"], mixed.manifest_id);
    let base = mixed.base_manifest_id.as_deref();
    assert_eq!(base, Some(prod.manifest_id.as_str()));
    assert_eq!(mixed.source_commit, None);
    one_snapshot(&mixed, &prod);
    // `prod` did not move.
    assert_eq!(world.manifest("prod").manifest_id, prod.manifest_id);
    commits(&world, &mixed);
}

/// MG-REQ-1209.1: one snapshot holds every entry of `mixed`, copied from `prod` and computed.
fn one_snapshot(mixed: &MergusManifest, prod: &MergusManifest) {
    assert_eq!(mixed.catalogs.len(), 1, "{mixed:?}");
    let snapshot = &mixed.catalogs[0].snapshot_id;
    for table in &mixed.tables {
        assert_eq!(table.pin.snapshot_id.as_ref(), Some(snapshot), "{table:?}");
    }
    for name in ["gold.sales.orders", "gold.finance.revenue"] {
        let (copy, original) = (entry(mixed, name), entry(prod, name));
        assert_eq!(copy.physical, original.physical);
        assert_eq!(copy.definition, original.definition);
        assert_eq!(copy.data_token, original.data_token);
        assert_eq!(copy.row_count, original.row_count);
    }
    let big = entry(mixed, "gold.sales.big_orders");
    assert_ne!(big.physical, entry(prod, "gold.sales.big_orders").physical);
    assert_eq!(big.data_token.as_ref(), Some(snapshot));
}

/// MG-REQ-1209.3: a clean work tree names its commit; outside a work tree, none.
fn commits(world: &World, mixed: &MergusManifest) {
    world.git.set(|repository| {
        repository.dirty = false;
        repository.head = Some(SECOND);
    });
    world.changed("staging", 3, 9);
    let clean = world.manifest("staging");
    assert_eq!(clean.source_commit.as_deref(), Some(SECOND));
    let previous = clean.previous_manifest_id.as_deref();
    assert_eq!(previous, Some(mixed.manifest_id.as_str()));

    world.git.set(|repository| repository.head = None);
    world.ran(10, &["run", "--json"]);
    assert_eq!(world.manifest("prod").source_commit, None);
}
