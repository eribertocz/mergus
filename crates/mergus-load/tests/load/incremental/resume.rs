//! MG-REQ-0418 and MG-REQ-0143: an interrupted load resumes from its last committed chunk.

use mergus_source::DEFAULT_OVERLAP;
use serde_json::json;

use crate::incremental::ALL;
use mergus_ports::SqlValue;

use crate::incremental::fixture::{Row, attach, attach_with, declared, row, source};
use crate::incremental::world::{World, flags, texts, versions};

#[cfg(test)]
fn rows(count: i64, hour: i64) -> Vec<Row> {
    (1..=count).map(|id| row(id, id * 10, Some(hour))).collect()
}

#[test]
fn mg_req_0418_extraction_resumes_from_last_chunk() {
    let source = source(json!({ "deletes": "none" }));
    let table = declared(&source);
    let mut world = World::new();
    let data = rows(5, 10);
    // Chunks of 2 rows: the process crashes after the first two chunks are committed.
    let mut attached = attach(&data, Some(2), DEFAULT_OVERLAP, &ALL);
    world
        .load(&mut attached, &source, &table, Some(2), Some(2))
        .unwrap_err();
    assert_eq!(world.store.at("raw.erp__sales__changes", 2).num_rows(), 4);
    let unfinished = world.every_change();
    assert_eq!(versions(&unfinished).len(), 4);
    let load_id = texts(&unfinished, "_load_id")[0].clone().unwrap();
    // Readers ignore the unfinished load (MG-REQ-0518.1), which is not recorded as failed.
    assert_eq!(world.changes(&table).num_rows(), 0);
    assert!(!world.has_marks());

    // The next extraction resumes it with the same load id, after its largest key, 4.
    let mut attached = attach(&data, Some(2), DEFAULT_OVERLAP, &ALL);
    let outcome = world
        .load(&mut attached, &source, &table, Some(2), None)
        .unwrap();
    assert!(outcome.resumed);
    assert_eq!(outcome.load_id, load_id);
    let changes = world.changes(&table);
    assert_eq!(versions(&changes), versions(&world.current()));
    assert_eq!(
        versions(&changes),
        [
            (1, 10, false),
            (2, 20, false),
            (3, 30, false),
            (4, 40, false),
            (5, 50, false)
        ]
    );
    let ids = texts(&changes, "_load_id");
    assert!(ids.iter().all(|id| id.as_deref() == Some(load_id.as_str())));
    let extracted = texts(&changes, "_extracted_at");
    assert!(extracted.iter().all(|at| at == &extracted[0]));
    assert_eq!(texts(&world.registry(), "result"), [Some("ok".to_owned())]);
}

#[test]
fn mg_req_0418_table_without_key_reads_again() {
    let source = source(json!({ "key": null, "incremental": null }));
    let table = declared(&source);
    let mut world = World::new();
    let data = rows(3, 10);
    // The read is one chunk; the crash comes before its last commit.
    let mut attached = attach(&data, None, DEFAULT_OVERLAP, &ALL);
    world
        .load(&mut attached, &source, &table, None, Some(1))
        .unwrap_err();
    let mut attached = attach(&data, None, DEFAULT_OVERLAP, &ALL);
    let outcome = world
        .load(&mut attached, &source, &table, None, None)
        .unwrap();
    assert!(!outcome.resumed);
    // The unfinished rows stay in `__changes`, ignored by every reader (MG-REQ-0418.3).
    assert_eq!(world.every_change().num_rows(), 6);
    let changes = world.changes(&table);
    assert_eq!(versions(&changes), versions(&world.current()));
    assert_eq!(changes.num_rows(), 3);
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
/// Runs both loads with `options`, the load `crash.0` crashing after `crash.1` commits and
/// then run again by a new process.
fn run(options: &serde_json::Value, crash: Option<(usize, usize)>) -> World {
    let source = source(options.clone());
    let table = declared(&source);
    let mut world = World::new();
    for (index, rows) in loads().iter().enumerate() {
        if let Some((_, after)) = crash.filter(|(load, _)| *load == index) {
            let mut attached = attach(rows, Some(2), DEFAULT_OVERLAP, &ALL);
            world
                .load(&mut attached, &source, &table, Some(2), Some(after))
                .unwrap_err();
        }
        let mut attached = attach(rows, Some(2), DEFAULT_OVERLAP, &ALL);
        world
            .load(&mut attached, &source, &table, Some(2), None)
            .unwrap();
    }
    world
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
        let whole = run(options, None);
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
        // Each load commits its chunks, then its last rows with its row of `mergus.loads`.
        let total = whole.store.commits();
        let firsts = commits_of_first(options);
        for (load, commits) in [(0, firsts), (1, total - firsts)] {
            for crash in 0..commits {
                let world = run(options, Some((load, crash)));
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

#[cfg(test)]
/// The commits of the first load of the scenario.
fn commits_of_first(options: &serde_json::Value) -> usize {
    let source = source(options.clone());
    let table = declared(&source);
    let mut world = World::new();
    let mut attached = attach(&loads()[0], Some(2), DEFAULT_OVERLAP, &ALL);
    world
        .load(&mut attached, &source, &table, Some(2), None)
        .unwrap();
    world.store.commits()
}

/// MG-REQ-0542.1: the last rows of a load and its row of `mergus.loads` are one commit: a crash
/// leaves both or neither.
#[test]
fn mg_req_0418_the_last_rows_and_the_record_are_one_commit() {
    let source = source(json!({ "deletes": "none" }));
    let table = declared(&source);
    let mut world = World::new();
    let data = rows(3, 10);
    // The 2 chunks are committed; the crash comes before the last commit.
    let mut attached = attach(&data, Some(2), DEFAULT_OVERLAP, &ALL);
    world
        .load(&mut attached, &source, &table, Some(2), Some(2))
        .unwrap_err();
    assert_eq!(world.store.commits(), 2);
    assert_eq!(world.changes(&table).num_rows(), 0);
    let mut attached = attach(&data, Some(2), DEFAULT_OVERLAP, &ALL);
    let outcome = world
        .load(&mut attached, &source, &table, Some(2), None)
        .unwrap();
    assert!(outcome.resumed);
    assert_eq!(world.store.commits(), 3);
    assert_eq!(outcome.watermark, Some(crate::incremental::fixture::at(10)));
    assert_eq!(versions(&world.changes(&table)).len(), 3);
    assert_eq!(world.loads().ok.len(), 1);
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
    // The first chunk was committed, but the load is recorded `failed`: readers ignore it.
    assert_eq!(world.every_change().num_rows(), 2);
    let registry = world.registry();
    assert_eq!(texts(&registry, "result"), [Some("failed".to_owned())]);
    assert_eq!(texts(&registry, "error_code"), [Some("MG-0504".to_owned())]);
    assert_eq!(world.changes(&table).num_rows(), 0);
    // The next load is a new one, not a resume of the failed load.
    let mut attached = attach(&data, Some(2), DEFAULT_OVERLAP, &ALL);
    let outcome = world
        .load(&mut attached, &source, &table, Some(2), None)
        .unwrap();
    assert!(!outcome.resumed);
    // The failed load's committed chunk reaches no reader: not the current table, not the
    // compare of re-read rows, not `__changes` as readers see it (MG-REQ-0518.1).
    assert_eq!(
        versions(&world.current()),
        [(1, 10, false), (2, 20, false), (3, 30, false)]
    );
    assert_eq!(versions(&world.changes(&table)), versions(&world.current()));
    assert!(versions(&world.every_change()).contains(&(1, 999, false)));
}

/// A resumed load knows the last key it committed: a source that returns it again repeats a key,
/// as in a load no crash interrupted (MG-REQ-0418.2, MG-REQ-0518.3).
#[test]
fn mg_req_0518_key_repeated_after_a_resume_fails_the_load() {
    let source = source(json!({ "deletes": "none" }));
    let table = declared(&source);
    let mut world = World::new();
    let data = rows(4, 10);
    let mut attached = attach(&data, Some(2), DEFAULT_OVERLAP, &ALL);
    world
        .load(&mut attached, &source, &table, Some(2), Some(1))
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

/// MG-REQ-0542.1: in no version of the store are the last rows of a load without its row of
/// `mergus.loads`, or that row without them, wherever the program ends; and a load that failed is a
/// commit of its own, whose rows no reader takes.
#[test]
fn mg_req_0542_load_mark_written_with_its_rows() {
    let source = source(json!({ "deletes": "none" }));
    let table = declared(&source);
    let data = rows(5, 10);
    for crash in 0..=4 {
        let mut world = World::new();
        let mut attached = attach(&data, Some(2), DEFAULT_OVERLAP, &ALL);
        let ended = world.load(&mut attached, &source, &table, Some(2), Some(crash));
        assert_eq!(ended.is_ok(), crash == 4, "crash {crash}");
        let last = world.store.commits();
        assert_eq!(last, crash, "crash {crash}");
        for version in 1..=last {
            // Each chunk is a commit of its own (MG-REQ-0418.1), of a load that is not finished
            // yet; the last rows are those of the current table.
            let rows = world.store.held("raw.erp__sales", version);
            let marks = world.store.held("mergus.loads", version);
            assert_eq!(marks == 1, rows == 5, "crash {crash}, version {version}");
        }
        // What ended is known from the store alone, and the next load goes on from it.
        let ended = if world.has_marks() {
            world.loads().ok.len()
        } else {
            0
        };
        assert_eq!(ended, usize::from(crash == 4));
        let mut attached = attach(&data, Some(2), DEFAULT_OVERLAP, &ALL);
        let next = world.load(&mut attached, &source, &table, Some(2), None);
        assert_eq!(
            next.unwrap().resumed,
            (1..4).contains(&crash),
            "crash {crash}"
        );
        assert_eq!(versions(&world.current()).len(), 5);
    }
}
