//! MG-REQ-1209: an environment whose gold is `prod`'s publishes a manifest that copies the
//! `prod` entries it reuses next to the tables it computed, and every manifest says what it
//! was built from.

use super::super::super::publish::lake;
use super::super::{entry, forget_candidates, manifest_of, step_of};
use super::{FIRST, Git, SECOND, change_big_orders, ran_git, shared};

#[test]
fn mg_req_1209_mixed_manifest_in_prod_store() {
    let Some((gold, database)) = lake("mixed") else {
        return;
    };
    let files = shared(&gold);
    let git = Git::on_main();
    ran_git(&files, &database, &git, 7, &["run", "--json"]);
    let prod = manifest_of(&files, &gold, "prod").unwrap();
    // MG-REQ-1209.3: built from the clean work tree at `FIRST`; MG-REQ-1209.2: `prod` has no
    // base.
    assert_eq!(prod.source_commit.as_deref(), Some(FIRST));
    assert_eq!(prod.base_manifest_id, None);
    forget_candidates(&files);

    // `big_orders` changes in a work tree with a change: `staging` reuses `orders` and
    // `revenue`, computes `big_orders`, and publishes, unlike a gold of its own.
    change_big_orders(&files, 2);
    git.set(|repository| repository.dirty = true);
    let staging = ran_git(
        &files,
        &database,
        &git,
        8,
        &["run", "--env", "staging", "--json"],
    );
    assert!(staging.of("diagnostic").is_empty(), "{staging:?}");
    assert_eq!(step_of(&staging, "orders").1, "result_available");
    assert_eq!(step_of(&staging, "big_orders").0, "compute");
    let mixed = manifest_of(&files, &gold, "staging").expect("staging publishes");
    assert_eq!(staging.of("published")[0]["manifest_id"], mixed.manifest_id);
    assert_eq!(
        mixed.base_manifest_id.as_deref(),
        Some(prod.manifest_id.as_str())
    );
    assert_eq!(mixed.source_commit, None);

    // MG-REQ-1209.1: one snapshot holds every entry, copied and computed.
    assert_eq!(mixed.catalogs.len(), 1, "{mixed:?}");
    let snapshot = &mixed.catalogs[0].snapshot_id;
    for table in &mixed.tables {
        assert_eq!(table.pin.snapshot_id.as_ref(), Some(snapshot), "{table:?}");
    }
    for name in ["gold.sales.orders", "gold.finance.revenue"] {
        let (copy, original) = (entry(&mixed, name), entry(&prod, name));
        assert_eq!(copy.physical, original.physical);
        assert_eq!(copy.definition, original.definition);
        assert_eq!(copy.data_token, original.data_token);
        assert_eq!(copy.row_count, original.row_count);
    }
    let big = entry(&mixed, "gold.sales.big_orders");
    assert_ne!(big.physical, entry(&prod, "gold.sales.big_orders").physical);
    assert_eq!(big.data_token.as_ref(), Some(snapshot));
    // `prod` did not move.
    let current = manifest_of(&files, &gold, "prod").unwrap();
    assert_eq!(current.manifest_id, prod.manifest_id);

    // A clean work tree at `SECOND`: the manifest names it.
    git.set(|repository| {
        repository.dirty = false;
        repository.head = Some(SECOND);
    });
    change_big_orders(&files, 3);
    ran_git(
        &files,
        &database,
        &git,
        9,
        &["run", "--env", "staging", "--json"],
    );
    let clean = manifest_of(&files, &gold, "staging").unwrap();
    assert_eq!(clean.source_commit.as_deref(), Some(SECOND));
    assert_eq!(
        clean.previous_manifest_id.as_deref(),
        Some(mixed.manifest_id.as_str())
    );

    // Outside a Git work tree, no commit.
    git.set(|repository| repository.head = None);
    ran_git(&files, &database, &git, 10, &["run", "--json"]);
    let outside = manifest_of(&files, &gold, "prod").unwrap();
    assert_eq!(outside.source_commit, None);
}
