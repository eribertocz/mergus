//! MG-REQ-0518: a key that a source returns twice fails the load; and MG-REQ-0542: a load and its mark
//! are one commit.

use mergus_ports::SqlValue;
use mergus_source::DEFAULT_OVERLAP;
use serde_json::json;

use crate::incremental::ALL;
use crate::incremental::fixture::{attach, attach_with, declared, row, source};
use crate::incremental::resume::rows;
use crate::incremental::world::{World, texts, versions};
use crate::work::Dies;

#[test]
fn mg_req_0518_key_repeated_across_chunks_fails_the_load() {
    let source = source(json!({ "deletes": "none" }));
    let table = declared(&source);
    let mut world = World::new();
    let data = rows(3, 10);
    // The second chunk returns key 2 again, already read by the first.
    let after =
        "SELECT * FROM \"erp\".\"sales\" WHERE \"sale_id\" > ? ORDER BY \"sale_id\" LIMIT ?";
    let again = vec![crate::incremental::fixture::batch(&[
        row(2, 20, Some(10)),
        row(3, 30, Some(10)),
    ])];
    let bound = vec![SqlValue::Integer(2), SqlValue::Integer(2)];
    // The failed load's first chunk holds a version of row 1 the next load does not read.
    let first_chunk = "SELECT * FROM \"erp\".\"sales\" ORDER BY \"sale_id\" LIMIT ?";
    let odd = vec![crate::incremental::fixture::batch(&[
        row(1, 999, Some(10)),
        row(2, 20, Some(10)),
    ])];
    let first = vec![
        (after.to_owned(), bound, again),
        (first_chunk.to_owned(), vec![SqlValue::Integer(2)], odd),
    ];
    let mut attached = attach_with(&data, Some(2), DEFAULT_OVERLAP, &ALL, first);
    let error = world
        .load(&mut attached, &source, &table, Some(2), None)
        .unwrap_err();
    assert_eq!(error.code(), Some("MG-0504"));
    // Nothing of the load is in the store but its mark, and the next one begins again.
    assert!(!world.work.holds_a_load());
    assert!(world.recorded_changes().is_none());
    let registry = world.registry();
    assert_eq!(texts(&registry, "result"), [Some("failed".to_owned())]);
    assert_eq!(texts(&registry, "error_code"), [Some("MG-0504".to_owned())]);
    // The next load is a new one, not a resume of the failed load.
    let mut attached = attach(&data, Some(2), DEFAULT_OVERLAP, &ALL);
    let outcome = world
        .load(&mut attached, &source, &table, Some(2), None)
        .unwrap();
    assert!(!outcome.resumed);
    assert_eq!(
        versions(&world.current()),
        [(1, 10, false), (2, 20, false), (3, 30, false)]
    );
    assert_eq!(versions(&world.changes(&table)), versions(&world.current()));
    assert_eq!(world.every_change().num_rows(), 3);
}

/// A load that goes on knows the last key it kept: a source that returns it again repeats a key,
/// as in a load no crash interrupted (MG-REQ-0469.2, MG-REQ-0518.3).
#[test]
fn mg_req_0518_key_repeated_after_a_resume_fails_the_load() {
    let source = source(json!({ "deletes": "none" }));
    let table = declared(&source);
    let mut world = World::new();
    let data = rows(4, 10);
    let mut attached = attach(&data, Some(2), DEFAULT_OVERLAP, &ALL);
    world
        .load(
            &mut attached,
            &source,
            &table,
            Some(2),
            Some(Dies::AfterParts(1)),
        )
        .unwrap_err();
    let after =
        "SELECT * FROM \"erp\".\"sales\" WHERE \"sale_id\" > ? ORDER BY \"sale_id\" LIMIT ?";
    let again = vec![crate::incremental::fixture::batch(&[
        row(2, 20, Some(10)),
        row(3, 30, Some(10)),
    ])];
    let bound = vec![SqlValue::Integer(2), SqlValue::Integer(2)];
    let answers = vec![(after.to_owned(), bound, again)];
    let mut attached = attach_with(&data, Some(2), DEFAULT_OVERLAP, &ALL, answers);
    let error = world
        .load(&mut attached, &source, &table, Some(2), None)
        .unwrap_err();
    assert_eq!(error.code(), Some("MG-0504"), "{error}");
}

/// MG-REQ-0542.1: in no version of the store are the rows of a load without its row of
/// `mergus.loads`, or that row without them, wherever the program ends.
#[test]
fn mg_req_0542_load_mark_written_with_its_rows() {
    let source = source(json!({ "deletes": "none" }));
    let table = declared(&source);
    let data = rows(5, 10);
    for crash in 0..=4 {
        let mut world = World::new();
        let mut attached = attach(&data, Some(2), DEFAULT_OVERLAP, &ALL);
        let dies = Some(Dies::AfterParts(crash));
        let ended = world.load(&mut attached, &source, &table, Some(2), dies);
        assert_eq!(ended.is_ok(), crash == 4, "crash {crash}");
        assert_eq!(world.store.commits(), usize::from(crash == 4));
        if crash == 4 {
            assert_eq!(world.store.held("raw.sales", 1), 5);
            assert_eq!(world.store.held("mergus.loads", 1), 1);
            continue;
        }
        let mut attached = attach(&data, Some(2), DEFAULT_OVERLAP, &ALL);
        let next = world.load(&mut attached, &source, &table, Some(2), None);
        assert!(next.unwrap().resumed, "crash {crash}");
        assert_eq!(versions(&world.current()).len(), 5);
    }
}
