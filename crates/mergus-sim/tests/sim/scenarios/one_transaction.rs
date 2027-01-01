//! MG-REQ-0906 under the simulator: a run that writes two tables and keeps a third dies before each
//! call of each crash point in turn. What readers see is the publication before until the pointer
//! moves; the next command ends the publication when it was committed, and otherwise there is
//! nothing of it; and the run after that publishes on what it finds.

use std::sync::Arc;

use mergus_adapter::WriteMode;
use mergus_contracts::generated::mergus_manifest_v1::TableLevel;
use mergus_sim::{CrashPoint, CrashTiming, SimCrash};

use crate::scenarios::PUBLICATION;
use crate::scenarios::files::RunFiles;
use crate::scenarios::lake::GoldFaults;
use crate::scenarios::world::{Checks, View, World, Write, pinned};

/// The most calls of one crash point a publication takes, a bound on the sweep.
const MOST_CALLS: u64 = 40;

/// Rows of `generation` for the first two tables; the third is kept but in the first one.
fn writes(generation: i64) -> Vec<Write> {
    (0..3)
        .map(|table| {
            let row = generation * 100 + table;
            (table < 2 || generation == 1).then_some((WriteMode::Replace, vec![row]))
        })
        .collect()
}

/// The rows that a reader of `world` sees in each table.
fn seen(world: &World) -> Vec<Vec<i64>> {
    let View { manifest, .. } = world.check_pointer().unwrap().unwrap();
    let rows = |table| {
        let version = pinned(table).unwrap();
        world.lake.rows_at(&table.physical, version.as_str())
    };
    manifest.tables.iter().map(|t| rows(t).unwrap()).collect()
}

/// The rows of the publication of `generation`.
fn of(generation: i64) -> Vec<Vec<i64>> {
    let row = |table| vec![generation * 100 + table];
    vec![row(0), row(1), vec![102]]
}

/// Publishes `generation`, dying as `crash` says; whether it published.
fn publish(world: &World, crash: SimCrash, generation: i64) -> bool {
    let crash = Arc::new(crash);
    let seed = u64::try_from(generation).unwrap();
    let files = RunFiles::new(&world.files, &crash, None);
    let opened = world.lake.open(&crash, None, GoldFaults::default(), seed);
    let published = opened.is_ok_and(|mut gold| {
        let (writes, mut checks) = (writes(generation), Checks::default());
        let result = world.publish(&files, &mut gold, seed, &writes, &mut checks);
        result.is_ok()
    });
    drop(files);
    world.restart(&crash, seed);
    published
}

/// Runs the case of a stop at the call `at` of `point`; whether the run got as far, and whether it
/// left a publication to end.
fn stopped(point: CrashPoint, at: u64, timing: CrashTiming) -> Option<bool> {
    let world = World::new(&[TableLevel::A, TableLevel::A, TableLevel::A]);
    assert!(publish(&world, SimCrash::never(), 1));
    let versions = world.lake.committed();
    if publish(&world, SimCrash::at_point(point, at, timing), 2) {
        assert_eq!(seen(&world), of(2));
        return None;
    }
    let case = format!("{point:?} {at} {timing:?}");
    let committed = world.lake.committed() > versions;
    let moved = seen(&world) == of(2);
    assert!(moved || seen(&world) == of(1), "{case}: {:?}", seen(&world));
    assert!(committed || !moved, "{case}");
    let ended = world.end_left().unwrap().is_some();
    assert_eq!(ended, committed && !moved, "{case}");
    let now = if committed { of(2) } else { of(1) };
    assert_eq!(seen(&world), now, "{case}");
    assert!(world.end_left().unwrap().is_none(), "{case}");
    assert!(publish(&world, SimCrash::never(), 3), "{case}");
    assert_eq!(seen(&world), of(3), "{case}");
    Some(ended)
}

#[test]
fn mg_req_0906_publication_is_one_transaction() {
    let (mut stops, mut ended) = (0, 0);
    for point in PUBLICATION {
        for timing in [CrashTiming::Before, CrashTiming::After] {
            let cases = (0..MOST_CALLS).map_while(|at| stopped(point, at, timing));
            for left in cases {
                stops += 1;
                ended += u32::from(left);
            }
        }
    }
    // Before the commit there is nothing to end; between it and the pointer there is.
    assert!(ended > 5 && stops > ended + 10, "{ended} of {stops}");
}
