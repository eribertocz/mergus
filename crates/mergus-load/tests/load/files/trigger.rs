//! MG-REQ-0733.4: a `source` trigger on a files source fires when the listing holds a file
//! that is neither unchanged (MG-REQ-0453.1) nor in the listing of its previous firing.

#![cfg(test)]

use mergus_adapter::VersionRef;
use mergus_load::{SourceCheck, TriggerRegistry, check_source_in};
use mergus_ports::FileSystem;
use mergus_ports::real::RealFileSystem;
use serde_json::json;

use crate::files::world::{World, source};

#[cfg(test)]
fn check(world: &World, previous: &[mergus_load::ListedFile]) -> SourceCheck {
    let orders = source(json!({ "path": "*.csv", "format": "csv", "key": "id" }));
    let version =
        (world.store.commits() > 0).then(|| VersionRef::new(world.store.commits().to_string()));
    let registry = version.as_ref().map(|version| TriggerRegistry {
        store: &world.store,
        version,
    });
    let mut attach =
        |_: &mergus_project::Source| Err(mergus_contracts::Text::verbatim("not a database"));
    check_source_in(
        registry.as_ref(),
        &RealFileSystem,
        &world.root,
        &orders,
        previous,
        &mut attach,
    )
}

#[test]
fn mg_req_0733_triggers_validated_and_fired() {
    let mut world = World::new("trigger");
    let orders = source(json!({ "path": "*.csv", "format": "csv", "key": "id" }));
    world.write("a.csv", b"id,amount\n1,10\n");
    // No `ok` load of the source yet: it fires.
    assert!(matches!(check(&world, &[]), SourceCheck::Fired(_)));
    world.load(&orders).unwrap();
    // Every file is unchanged since the load: nothing new.
    assert_eq!(check(&world, &[]), SourceCheck::Quiet);
    // A new file fires, with the listing of this firing.
    world.write("b.csv", b"id,amount\n2,20\n");
    let SourceCheck::Fired(listing) = check(&world, &[]) else {
        panic!("a new file did not fire");
    };
    let paths: Vec<&str> = listing.iter().map(|file| file.path.as_str()).collect();
    assert_eq!(paths, ["orders/a.csv", "orders/b.csv"]);
    // The same new file, listed at the previous firing, does not fire again.
    assert_eq!(check(&world, &listing), SourceCheck::Quiet);
    // Once loaded it is unchanged; a changed file fires.
    world.load(&orders).unwrap();
    assert_eq!(check(&world, &[]), SourceCheck::Quiet);
    world.write("a.csv", b"id,amount\n1,11\n3,30\n");
    assert!(matches!(check(&world, &listing), SourceCheck::Fired(_)));
    // A location that cannot be listed fails the check, which fires nothing.
    RealFileSystem.remove_dir_all(&world.location()).unwrap();
    assert!(matches!(check(&world, &[]), SourceCheck::Failed(_)));
}
