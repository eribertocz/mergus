//! MG-REQ-0469.4: which parts of an unfinished load the next one goes on from, and which are
//! deleted.

use mergus_load::prune_parts;
use mergus_source::DEFAULT_OVERLAP;
use serde_json::json;

use crate::incremental::ALL;
use crate::incremental::fixture::{attach, declared, source};
use crate::incremental::resume::rows;
use crate::incremental::world::{World, versions};
use crate::work::Dies;

/// The place of the source is a part of what is read; when it may be asked is not.
#[test]
fn mg_req_0469_4_a_source_elsewhere_is_read_again() {
    let own = source(json!({ "deletes": "none" }));
    let table = declared(&own);
    let data = rows(5, 10);
    let resumed = |option: &str, value: &str| {
        let mut world = World::new();
        let whole = || attach(&data, Some(2), DEFAULT_OVERLAP, &ALL);
        let dies = Some(Dies::AfterParts(2));
        world
            .load(&mut whole(), &own, &table, Some(2), dies)
            .unwrap_err();
        let mut now = own.clone();
        now.file.value[option] = json!(value);
        let outcome = world.load(&mut whole(), &now, &table, Some(2), None);
        outcome.unwrap().resumed
    };
    assert!(!resumed("location", "elsewhere.duckdb"));
    assert!(resumed("window", "22:00-06:00"));
}

/// A disk that got full spoils nothing of what is kept, and what cannot be read back is deleted, so
/// that the next load begins again and ends.
#[test]
fn mg_req_0469_4_only_parts_that_cannot_be_read_are_deleted() {
    let source = source(json!({ "deletes": "none" }));
    let table = declared(&source);
    let data = rows(5, 10);
    let load = |world: &mut World, dies: Option<Dies>| {
        let mut attached = attach(&data, Some(2), DEFAULT_OVERLAP, &ALL);
        world.load(&mut attached, &source, &table, Some(2), dies)
    };
    let mut world = World::new();
    load(&mut world, Some(Dies::AfterParts(1))).unwrap_err();
    world.work.is_full = true;
    let error = load(&mut world, None).unwrap_err();
    assert_eq!(error.code(), Some("MG-0106"), "{error}");
    assert!(world.work.holds_a_load());
    world.work.is_full = false;
    assert!(load(&mut world, None).unwrap().resumed);

    let mut world = World::new();
    load(&mut world, Some(Dies::AfterParts(1))).unwrap_err();
    world.work.spoil();
    load(&mut world, None).unwrap_err();
    assert!(!world.work.holds_a_load());
    assert!(!load(&mut world, None).unwrap().resumed);
    assert_eq!(versions(&world.current()).len(), 5);
}

/// What is kept of a table that nothing declares any more is deleted, and no other.
#[test]
fn mg_req_0469_4_the_parts_of_no_table_are_deleted() {
    let source = source(json!({ "deletes": "none" }));
    let mut world = World::new();
    let mut attached = attach(&rows(5, 10), Some(2), DEFAULT_OVERLAP, &ALL);
    let dies = Some(Dies::AfterParts(1));
    world
        .load(&mut attached, &source, &declared(&source), Some(2), dies)
        .unwrap_err();
    let pruned = |world: &World, declared: &[(&str, &str)]| {
        let declared = declared.iter().map(|(source, table)| {
            let (source, table) = (*source, *table);
            (source.to_owned(), table.to_owned())
        });
        let declared: Vec<_> = declared.collect();
        let loads = std::path::Path::new("/work/loads");
        prune_parts(&world.work.files, loads, &declared).unwrap();
        !world.work.holds_a_load()
    };
    assert!(!pruned(&world, &[("erp", "visits"), ("erp", "sales")]));
    assert!(pruned(&world, &[("erp", "visits")]));
    assert!(pruned(&World::new(), &[]));
}
