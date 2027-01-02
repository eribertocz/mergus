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
    check_of(world, &orders, previous)
}

#[cfg(test)]
fn check_of(
    world: &World,
    orders: &mergus_project::Source,
    previous: &[mergus_load::ListedFile],
) -> SourceCheck {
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
        orders,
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

/// A source that no run loaded fires whatever was listed before. One read directly is never
/// loaded, so only its files tell.
#[test]
fn mg_req_0733_4_a_source_that_was_never_loaded_fires_unless_it_is_read_directly() {
    let mut world = World::new("trigger-never");
    world.write("a.csv", b"id,amount\n1,10\n");
    let table = json!({ "path": "*.csv", "format": "csv", "key": "id" });
    world.load(&source(table.clone())).unwrap();
    let mut never = source(table);
    never.name = "never".to_owned();
    let SourceCheck::Fired(listing) = check_of(&world, &never, &[]) else {
        panic!("a source that was never loaded did not fire");
    };
    assert_eq!(listing.len(), 1);
    assert!(matches!(
        check_of(&world, &never, &listing),
        SourceCheck::Fired(_)
    ));
    never.file.value["raw"] = json!(false);
    assert!(matches!(
        check_of(&world, &never, &[]),
        SourceCheck::Fired(_)
    ));
    assert_eq!(check_of(&world, &never, &listing), SourceCheck::Quiet);
    // The same for a database, which answers nothing here: only the one read directly is asked.
    never.file.value = json!({ "kind": "duckdb", "tables": { "orders": { "key": "id" } } });
    assert!(matches!(
        check_of(&world, &never, &[]),
        SourceCheck::Fired(_)
    ));
    never.file.value["raw"] = json!(false);
    assert!(matches!(
        check_of(&world, &never, &[]),
        SourceCheck::Failed(_)
    ));
}
