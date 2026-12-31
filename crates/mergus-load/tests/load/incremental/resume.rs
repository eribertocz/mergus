//! MG-REQ-0469 and MG-REQ-0143: a load enters in one commit, and one that was interrupted goes on
//! after its last part.

use mergus_ports::FileSystem as _;
use mergus_source::DEFAULT_OVERLAP;
use serde_json::json;

use crate::incremental::ALL;
use mergus_ports::SqlValue;

use crate::incremental::faulty::{SourceFault, faulty};
use crate::incremental::fixture::{Row, attach, attach_after, attach_with, declared, row, source};
use crate::incremental::world::{World, flags, ints, texts, versions};
use crate::work::Dies;

#[cfg(test)]
fn rows(count: i64, hour: i64) -> Vec<Row> {
    (1..=count).map(|id| row(id, id * 10, Some(hour))).collect()
}

/// Until the commit nothing of a load is in the store, not even a mark: what it read is in the
/// work folder, and the next load goes on from there, with the same id, after key 4. One commit
/// then writes its rows, the current ones and its mark, and its parts go.
#[test]
fn mg_req_0469_load_enters_in_one_commit() {
    let source = source(json!({ "deletes": "none" }));
    let table = declared(&source);
    let mut world = World::new();
    let data = rows(5, 10);
    // Chunks of 2 rows: the process dies after it kept the first two.
    let mut attached = attach(&data, Some(2), DEFAULT_OVERLAP, &ALL);
    let dies = Some(Dies::AfterParts(2));
    world
        .load(&mut attached, &source, &table, Some(2), dies)
        .unwrap_err();
    assert_eq!(world.store.commits(), 0);
    assert!(world.work.holds_a_load());
    let mut attached = attach(&data, Some(2), DEFAULT_OVERLAP, &ALL);
    let outcome = world
        .load(&mut attached, &source, &table, Some(2), None)
        .unwrap();
    assert!(outcome.resumed);
    // Nothing read is asked for again: one part, that of key 5, was missing.
    assert_eq!(world.work.kept(), 1);
    assert_eq!(world.store.commits(), 1);
    assert!(!world.work.holds_a_load());
    let changes = world.changes(&table);
    assert_eq!(versions(&changes), versions(&world.current()));
    let expected: Vec<(i64, i64, bool)> = (1..=5).map(|id| (id, id * 10, false)).collect();
    assert_eq!(versions(&changes), expected);
    let ids = texts(&changes, "_load_id");
    assert!(ids.iter().all(|id| id.as_ref() == Some(&outcome.load_id)));
    let extracted = texts(&changes, "_extracted_at");
    assert!(extracted.iter().all(|at| at == &extracted[0]));
    assert_eq!(texts(&world.registry(), "result"), [Some("ok".to_owned())]);
    assert_eq!(ints(&world.registry(), "rows"), [5]);
}

/// A load that fails leaves the table as it was, with its mark in a commit of its own, and the
/// next one goes on from it: its mark takes the place of the one of the failure.
#[test]
fn mg_req_0469_a_failed_load_leaves_the_table_and_is_gone_on_from() {
    let source = source(json!({ "deletes": "none" }));
    let table = declared(&source);
    let mut world = World::new();
    let first = rows(3, 10);
    let mut attached = attach(&first, Some(2), DEFAULT_OVERLAP, &ALL);
    world
        .load(&mut attached, &source, &table, Some(2), None)
        .unwrap();
    let before = versions(&world.current());
    let next = rows(5, 11);
    let fault = SourceFault::Fails(1);
    let mut attached = faulty(
        attach_after(&next, &[10], Some(2), DEFAULT_OVERLAP, &ALL, Vec::new()),
        fault,
    );
    world
        .load(&mut attached, &source, &table, Some(2), None)
        .unwrap_err();
    assert_eq!(versions(&world.current()), before);
    assert_eq!(versions(&world.changes(&table)), before);
    let results = [Some("ok".to_owned()), Some("failed".to_owned())];
    assert_eq!(texts(&world.registry(), "result"), results);
    let failed = texts(&world.registry(), "load_id").pop().unwrap();
    let mut attached = attach_after(&next, &[10], Some(2), DEFAULT_OVERLAP, &ALL, Vec::new());
    let outcome = world
        .load(&mut attached, &source, &table, Some(2), None)
        .unwrap();
    assert!(outcome.resumed);
    assert_eq!(Some(outcome.load_id), failed);
    assert_eq!(
        texts(&world.registry(), "result"),
        [results[0].clone(), results[0].clone()]
    );
    assert_eq!(versions(&world.current()).len(), 5);
}

/// A table without `key` begins again, whatever an interruption left.
#[test]
fn mg_req_0469_table_without_key_reads_again() {
    let source = source(json!({ "key": null, "incremental": null }));
    let table = declared(&source);
    let mut world = World::new();
    let data = rows(3, 10);
    // The read is one chunk; the process dies before its commit.
    let mut attached = attach(&data, None, DEFAULT_OVERLAP, &ALL);
    let dies = Some(Dies::AfterParts(1));
    world
        .load(&mut attached, &source, &table, None, dies)
        .unwrap_err();
    assert!(world.work.holds_a_load());
    let mut attached = attach(&data, None, DEFAULT_OVERLAP, &ALL);
    let outcome = world
        .load(&mut attached, &source, &table, None, None)
        .unwrap();
    assert!(!outcome.resumed);
    assert_eq!(world.every_change().num_rows(), 3);
    assert_eq!(versions(&world.changes(&table)), versions(&world.current()));
}

/// What was read is of no use once the declaration reads something else, once another load of the
/// table ended, or once the source has other columns, and losing it only makes the load begin
/// again. How much is asked at once changes nothing of what is read.
#[test]
fn mg_req_0469_parts_of_another_read_are_not_used() {
    let options = json!({ "deletes": "none" });
    let data = rows(5, 10);
    let interrupted = || {
        let source = source(options.clone());
        let mut world = World::new();
        let mut attached = attach(&data, Some(2), DEFAULT_OVERLAP, &ALL);
        let dies = Some(Dies::AfterParts(2));
        world
            .load(&mut attached, &source, &declared(&source), Some(2), dies)
            .unwrap_err();
        world
    };
    let next = |world: &mut World, options: &serde_json::Value, columns: &[&str]| {
        let source = source(options.clone());
        let mut attached = attach(&data, Some(2), DEFAULT_OVERLAP, columns);
        let table = declared(&source);
        let outcome = world.load(&mut attached, &source, &table, Some(2), None);
        assert_eq!(versions(&world.current()).len(), 5);
        outcome.unwrap().resumed
    };
    assert!(next(&mut interrupted(), &options, &ALL));
    let other = json!({ "deletes": { "column": "removed" } });
    assert!(!next(&mut interrupted(), &other, &ALL));
    let mut world = interrupted();
    let folder = world.work.parts().folder.to_path_buf();
    world.work.files.remove_dir_all(&folder).unwrap();
    assert!(!next(&mut world, &options, &ALL));
    // Another program loaded the table meanwhile.
    let mut world = interrupted();
    let kept = std::mem::take(&mut world.work);
    assert!(!next(&mut world, &options, &ALL));
    world.work = kept;
    let source = source(options.clone());
    let mut attached = attach_after(&data, &[10], Some(2), DEFAULT_OVERLAP, &ALL, Vec::new());
    let table = declared(&source);
    let outcome = world.load(&mut attached, &source, &table, Some(2), None);
    assert!(!outcome.unwrap().resumed);
}

/// Before it reads, a load checks that the disk has room for its estimate, here that of the rows
/// of the last load, and says what is missing.
#[test]
fn mg_req_0469_a_disk_with_no_room_reads_nothing() {
    let source = source(json!({ "deletes": "none" }));
    let table = declared(&source);
    let mut world = World::new();
    let data = rows(5, 10);
    let mut attached = attach(&data, Some(2), DEFAULT_OVERLAP, &ALL);
    world
        .load(&mut attached, &source, &table, Some(2), None)
        .unwrap();
    let disk = |free| mergus_ports::Disk {
        free: Some(free),
        ..mergus_ports::Disk::default()
    };
    world
        .work
        .files
        .set_disk(std::path::Path::new("/"), disk(1));
    // A source that answers no read of rows.
    let load = |world: &mut World| {
        let mut attached = attach_after(&data, &[10], Some(2), DEFAULT_OVERLAP, &ALL, Vec::new());
        world.load(&mut attached, &source, &table, Some(2), None)
    };
    let error = load(&mut world).unwrap_err();
    assert_eq!(error.code(), Some("MG-0429"), "{error}");
    assert!(!world.work.holds_a_load());
    assert_eq!(versions(&world.current()).len(), 5);
    world
        .work
        .files
        .set_disk(std::path::Path::new("/"), disk(1 << 30));
    load(&mut world).unwrap();
}

#[cfg(test)]
/// The two loads of an exactly-once scenario, read in chunks of 2: row 1 is unchanged inside
/// the overlap, row 3 is marked removed with the largest incremental value, row 5 is gone and
/// rows 6 and 7 are new.
fn loads() -> [Vec<Row>; 2] {
    let first = rows(5, 10);
    let mut second: Vec<Row> = rows(7, 11);
    second[0] = row(1, 10, Some(10));
    second[2].removed = true;
    second[2].hour = Some(12);
    second.remove(4);
    [first, second]
}

#[cfg(test)]
/// Runs both loads with `options`, the process of the load `crash.0` dying after `crash.1` writes
/// and then run again by a new one; returns the world and the writes of each load that ended.
fn run(options: &serde_json::Value, crash: Option<(usize, usize)>) -> (World, Vec<usize>) {
    let source = source(options.clone());
    let table = declared(&source);
    let mut world = World::new();
    let mut writes = Vec::new();
    for (index, rows) in loads().iter().enumerate() {
        if let Some((_, after)) = crash.filter(|(load, _)| *load == index) {
            let mut attached = attach(rows, Some(2), DEFAULT_OVERLAP, &ALL);
            world
                .load(
                    &mut attached,
                    &source,
                    &table,
                    Some(2),
                    Some(Dies::AfterWrites(after)),
                )
                .unwrap_err();
        }
        let mut attached = attach(rows, Some(2), DEFAULT_OVERLAP, &ALL);
        world
            .load(&mut attached, &source, &table, Some(2), None)
            .unwrap();
        writes.push(world.work.writes());
    }
    (world, writes)
}

/// One row of `__changes` or of the current table, its load told by its rank in `mergus.loads`.
pub type Seen = (i64, i64, bool, usize, bool);

/// The rows of `__changes`, `None` while the table does not exist, the rows of the current
/// table, and each load's watermark, whether it compared and its rows read.
pub type Snapshot = (
    Option<Vec<Seen>>,
    Vec<Seen>,
    Vec<(Option<String>, bool, i64)>,
);

#[cfg(test)]
/// What readers see of `world`: every row with the rank of its load and whether
/// `_deleted_at` is its load's `_extracted_at` exactly for deletes, then each load's
/// `watermark_after` and whether it compared.
pub fn snapshot(world: &World) -> Snapshot {
    let registry = world.registry();
    let ids = texts(&registry, "load_id");
    let rank = |id: &Option<String>| ids.iter().position(|known| known == id).unwrap();
    let rows = |batch: &arrow::array::RecordBatch| -> Vec<Seen> {
        let loads = texts(batch, "_load_id");
        let (at, deleted_at) = (texts(batch, "_extracted_at"), texts(batch, "_deleted_at"));
        versions(batch)
            .into_iter()
            .enumerate()
            .map(|(row, (id, amount, deleted))| {
                let stamped = if deleted {
                    deleted_at[row] == at[row]
                } else {
                    deleted_at[row].is_none()
                };
                (id, amount, deleted, rank(&loads[row]), stamped)
            })
            .collect()
    };
    let table = declared(&source(json!({})));
    let marks = texts(&registry, "watermark_after")
        .into_iter()
        .zip(texts(&registry, "deletes_checked_at"))
        .zip(crate::incremental::world::ints(&registry, "rows"))
        .map(|((mark, checked), rows)| (mark, checked.is_some(), rows))
        .collect();
    let changes = world.finished(&table).as_ref().map(rows);
    (changes, rows(&world.current()), marks)
}

#[test]
fn mg_req_0143_resume_is_exactly_once() {
    // The delete column, then a `compare` at every run.
    let policies = [
        json!({ "deletes": { "column": "removed" } }),
        json!({ "deletes": "compare", "delete_check": "every_run" }),
    ];
    for options in &policies {
        let (whole, writes) = run(options, None);
        let expected = snapshot(&whole);
        // The second load reads its 6 rows; under `column:removed` its watermark is that of
        // the deleted row 3 (MG-REQ-0412.1).
        assert_eq!(expected.2[1].2, 6);
        assert_eq!(expected.2[1].0, Some(crate::incremental::fixture::at(12)));
        assert_eq!(texts(&whole.registry(), "result").len(), 2);
        assert!(
            flags(&whole.current(), "_deleted")
                .iter()
                .all(|deleted| !deleted)
        );
        assert_eq!(whole.store.commits(), 2);
        // The last write to the folder deletes the parts, after the commit: a process that dies
        // before it ended the load, and one that dies before the commit did not.
        for (load, writes) in writes.into_iter().enumerate() {
            for crash in 0..writes {
                let (world, _) = run(options, Some((load, crash)));
                assert_eq!(
                    snapshot(&world),
                    expected,
                    "{options}: load {load}, crash after {crash}"
                );
                assert_eq!(texts(&world.registry(), "result").len(), 2);
            }
        }
    }
}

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
