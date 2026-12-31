//! Tests of incremental loads by chunks, written through storage adapters in memory, from a
//! source answered by the simulated `Database` port (MG-REQ-0412, MG-REQ-0413, MG-REQ-0415,
//! MG-REQ-0469, MG-REQ-0420, MG-REQ-0143), and INV-04 under `mergus-sim` (MG-REQ-0198).

use crate::raw::memory;

mod added_column;
mod bound;
mod bounded;
mod case_names;
mod comparing;
mod deletes;
mod faulty;
pub(crate) mod fixture;
mod names;
mod parts;
mod repeated;
mod resume;
mod simulation;
mod world;

use std::time::Duration;

use mergus_source::DEFAULT_OVERLAP;
use serde_json::json;

use fixture::{at, attach, declared, row, source};
use world::{World, texts, versions};

use crate::work::Dies;

const ALL: [&str; 4] = ["sale_id", "amount", "updated_at", "removed"];

#[test]
fn mg_req_0412_overlap_rereads_without_duplicates() {
    let source = source(json!({ "deletes": "none" }));
    let table = declared(&source);
    let mut world = first_load(&source, &table);
    // From `10:00 − 1h`: row 2 is re-read unchanged; row 6, changed inside the overlap, is
    // seen only because of it; row 3 changed and row 5 is new; row 1, older, is not read.
    // Rows 3, 5 and 6 are new versions, row 2 is not (MG-REQ-0412.3).
    let second = [
        row(1, 10, Some(8)),
        row(2, 20, Some(9)),
        row(3, 31, Some(10)),
        row(5, 50, Some(11)),
        row(6, 61, Some(9)),
    ];
    let mut attached = attach(&second, None, DEFAULT_OVERLAP, &ALL);
    let outcome = world
        .load(&mut attached, &source, &table, None, None)
        .unwrap();
    // `rows` counts the rows read, not those appended (MG-REQ-0514).
    assert_eq!(outcome.rows, 4);
    assert_eq!(outcome.watermark, Some(at(11)));
    assert_eq!(
        versions(&world.changes(&table)),
        [
            (1, 10, false),
            (2, 20, false),
            (3, 30, false),
            (3, 31, false),
            (4, 40, false),
            (5, 50, false),
            (6, 60, false),
            (6, 61, false)
        ]
    );
    assert_eq!(
        versions(&world.current()),
        [
            (1, 10, false),
            (2, 20, false),
            (3, 31, false),
            (4, 40, false),
            (5, 50, false),
            (6, 61, false)
        ]
    );
    assert_registry(&world);
}

#[cfg(test)]
/// The first load of `sales`: a NULL incremental value is loaded and does not move the
/// watermark (MG-REQ-0412.1).
fn first_load(source: &mergus_project::Source, table: &mergus_source::DeclaredTable) -> World {
    let mut world = World::new();
    let first = [
        row(1, 10, Some(8)),
        row(2, 20, Some(9)),
        row(3, 30, Some(10)),
        row(4, 40, None),
        row(6, 60, Some(9)),
    ];
    let mut attached = attach(&first, None, DEFAULT_OVERLAP, &ALL);
    let outcome = world
        .load(&mut attached, source, table, None, None)
        .unwrap();
    assert_eq!(outcome.watermark, Some(at(10)));
    world
}

#[cfg(test)]
/// MG-REQ-0413: the watermarks recorded in `mergus.loads`.
fn assert_registry(world: &World) {
    let registry = world.registry();
    assert_eq!(texts(&registry, "watermark_before"), [None, Some(at(10))]);
    assert_eq!(
        texts(&registry, "watermark_after"),
        [Some(at(10)), Some(at(11))]
    );
    assert_eq!(
        texts(&registry, "mode"),
        [Some("full".to_owned()), Some("incremental".to_owned())]
    );
}

#[test]
fn mg_req_0413_watermark_after_commit() {
    let source = source(json!({ "deletes": "none" }));
    let table = declared(&source);
    let mut world = World::new();
    let first = [row(1, 10, Some(8))];
    let mut attached = attach(&first, Some(2), DEFAULT_OVERLAP, &ALL);
    world
        .load(&mut attached, &source, &table, Some(2), None)
        .unwrap();

    // Commits of the second load: 2 chunks, then its last rows with its row of
    // `mergus.loads`.
    let second = [
        row(1, 10, Some(8)),
        row(2, 20, Some(12)),
        row(3, 30, Some(13)),
    ];
    for crash in 0..3 {
        let mut copy = World::new();
        let mut attached = attach(&first, Some(2), DEFAULT_OVERLAP, &ALL);
        copy.load(&mut attached, &source, &table, Some(2), None)
            .unwrap();
        let mut attached = attach(&second, Some(2), DEFAULT_OVERLAP, &ALL);
        copy.load(
            &mut attached,
            &source,
            &table,
            Some(2),
            Some(Dies::AfterParts(crash)),
        )
        .unwrap_err();
        // Until its row of `mergus.loads` is committed, the watermark stays where it was.
        let last = copy.loads().last.unwrap();
        assert_eq!(
            last.watermark_after,
            Some(at(8)),
            "crash after {crash} commits"
        );
    }
    let mut attached = attach(&second, Some(2), DEFAULT_OVERLAP, &ALL);
    world
        .load(&mut attached, &source, &table, Some(2), None)
        .unwrap();
    assert_eq!(world.loads().last.unwrap().watermark_after, Some(at(13)));
}

#[test]
fn mg_req_0420_very_late_rows_reported() {
    let source = source(json!({ "deletes": "compare", "delete_check": "every_run" }));
    let table = declared(&source);
    let mut world = World::new();
    let first = [row(1, 10, Some(10))];
    let mut attached = attach(&first, None, DEFAULT_OVERLAP, &ALL);
    assert_eq!(
        world
            .load(&mut attached, &source, &table, None, None)
            .unwrap()
            .late,
        None
    );

    // Rows 2 and 3 arrive with values older than `10:00 − 1h`: they are counted, not loaded.
    let second = [
        row(1, 10, Some(10)),
        row(2, 20, Some(7)),
        row(3, 30, Some(5)),
        row(4, 40, Some(11)),
    ];
    let mut attached = attach(&second, None, DEFAULT_OVERLAP, &ALL);
    let late = world
        .load(&mut attached, &source, &table, None, None)
        .unwrap()
        .late
        .unwrap();
    assert_eq!(
        (late.count, late.since.as_str(), late.oldest.as_str()),
        (2, "2026-01-01 09:00:00", "2026-01-01 05:00:00")
    );
    assert_eq!(late.code(), "MG-0412");
    assert_eq!(
        late.to_string(),
        "table erp.sales: 2 rows older than 2026-01-01 09:00:00 arrived late; run mergus \
         backfill --source erp --table sales --from 2026-01-01 05:00:00"
    );
    assert_eq!(versions(&world.current()), [(1, 10, false), (4, 40, false)]);
}

#[test]
fn mg_req_0420_overlap_covers_late_rows() {
    let first = [row(1, 10, Some(10))];
    let second = [
        row(1, 10, Some(10)),
        row(2, 20, Some(7)),
        row(3, 30, Some(5)),
        row(4, 40, Some(11)),
    ];
    // A longer overlap reads them: nothing is late.
    let wide = source_with_overlap("6 hours");
    let table = declared(&wide);
    let mut world = World::new();
    let mut attached = attach(&first, None, Duration::from_secs(6 * 3_600), &ALL);
    world
        .load(&mut attached, &wide, &table, None, None)
        .unwrap();
    let mut attached = attach(&second, None, Duration::from_secs(6 * 3_600), &ALL);
    let outcome = world
        .load(&mut attached, &wide, &table, None, None)
        .unwrap();
    assert_eq!(outcome.late, None);
    assert_eq!(versions(&world.current()).len(), 4);
}

#[cfg(test)]
fn source_with_overlap(overlap: &str) -> mergus_project::Source {
    source(json!({ "deletes": "compare", "delete_check": "every_run", "overlap": overlap }))
}

/// The store of a developer has the loads of a table whose rows it holds under a former name: it
/// is read whole again under the new one, and goes on from there.
#[test]
fn mg_req_0390_3_a_table_renamed_elsewhere_is_read_whole() {
    let source = source(json!({ "deletes": "none" }));
    let table = declared(&source);
    let mut world = first_load(&source, &table);
    let renamed = mergus_source::DeclaredTable {
        raw_name: "sold".to_owned(),
        ..table
    };
    let rows = [row(1, 10, Some(8)), row(5, 50, Some(11))];
    // The clock of this computer is behind that of the former load, whose id stays the first.
    world.clock = World::new().clock;
    let mut load = || {
        let mut attached = attach(&rows, None, DEFAULT_OVERLAP, &ALL);
        world.load(&mut attached, &source, &renamed, None, None)
    };
    assert_eq!(load().unwrap().rows, 2);
    assert_eq!(load().unwrap().rows, 1);
    let modes = texts(&world.registry(), "mode");
    let modes: Vec<&str> = modes.iter().flatten().map(String::as_str).collect();
    assert_eq!(modes, ["full", "full", "incremental"]);
    let ids = texts(&world.registry(), "load_id");
    assert!(ids.is_sorted(), "{ids:?}");
}

/// A load that reads whole a table renamed elsewhere, and that a crash stops, reads the rest of it
/// too, though they are before the last mark of the former name.
#[test]
fn mg_req_0390_3_a_renamed_table_is_read_whole_after_a_crash() {
    let source = source(json!({ "deletes": "none" }));
    let table = declared(&source);
    let mut world = first_load(&source, &table);
    let renamed = mergus_source::DeclaredTable {
        raw_name: "sold".to_owned(),
        ..table
    };
    let rows = [
        row(1, 10, Some(1)),
        row(2, 20, Some(1)),
        row(5, 50, Some(2)),
    ];
    let mut load = |crash| {
        let mut attached = attach(&rows, Some(1), DEFAULT_OVERLAP, &ALL);
        world.load(&mut attached, &source, &renamed, Some(1), crash)
    };
    load(Some(Dies::AfterParts(1))).unwrap_err();
    assert_eq!(load(None).unwrap().rows, 3);
    assert_eq!(world.store.latest("raw.sold").num_rows(), 3);
}
