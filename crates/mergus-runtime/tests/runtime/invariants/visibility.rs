//! MG-REQ-0102 under the simulator: a reader polls the pointer while a publication runs,
//! their calls interleaved in an order the seed draws. The publication meets a failure at
//! each step of stage 6 in turn: each step the caller gives, each gold call, a stale pin, a
//! crash before every port call, and a crash just before or just after the pointer moves.
//! Every read gives one complete manifest, the previous one or the new one, never a mixture.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

use mergus_adapter::WriteMode;
use mergus_catalog::{ManifestId, verify_chain};
use mergus_contracts::generated::mergus_manifest_v1::TableLevel;
use mergus_contracts::validate_manifest;
use mergus_runtime::PublicationStep;
use mergus_sim::SimCrash;

use crate::invariants::files::{AroundPointer, RunFiles};
use crate::invariants::lake::SimGold;
use crate::invariants::pointer::{Fault, gold_faults};
use crate::invariants::turns::Turns;
use crate::invariants::world::{Checks, View, World, Write, catalog, visible};

/// How many reader orders each failure is tried with.
const ORDERS: u64 = 4;

/// The most port calls one publication takes, a bound on the crash sweep.
const MOST_CALLS: u64 = 200;

/// One failure of a publication.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Failure {
    /// A fault of the pointer scenario.
    Fault(Fault),
    /// The process dies just before or just after the pointer moves.
    Around(AroundPointer),
}

/// What happened in one case: the publication's result, and what the reader saw.
struct Outcome {
    published: Result<ManifestId, String>,
    crashed: bool,
    seen: Vec<Result<View, String>>,
}

/// A world with one clean publication, so that a previous manifest is visible.
fn published_world() -> World {
    let world = World::new(&[TableLevel::A, TableLevel::C, TableLevel::CPlus]);
    let crash = Arc::new(SimCrash::never());
    let files = RunFiles::new(&world.files, &crash, None);
    let mut gold = SimGold::new(&world.lake, &crash, None);
    world
        .publish(&files, &mut gold, 1, &writes(1), &mut Checks::default())
        .unwrap();
    world
}

/// Rows unique to `generation` for every table, replacing what it held.
fn writes(generation: i64) -> Vec<Write> {
    (0..3)
        .map(|table| Some((WriteMode::Replace, vec![generation * 100 + table])))
        .collect()
}

/// Publishes a second time under `failure` while a reader polls the pointer, in `order`.
fn run(world: &World, failure: &Failure, order: u64) -> Outcome {
    let turns = Turns::new(order, 2);
    let done = AtomicBool::new(false);
    thread::scope(|scope| {
        let writer = scope.spawn(|| {
            let (seat, _presence) = turns.enter(0);
            let crash = Arc::new(match failure {
                Failure::Fault(Fault::Crash(at)) => SimCrash::at(*at),
                _ => SimCrash::never(),
            });
            let mut files = RunFiles::new(&world.files, &crash, Some(seat.clone()));
            let mut gold = SimGold::new(&world.lake, &crash, Some(seat));
            let mut checks = Checks::default();
            match failure {
                Failure::Fault(Fault::Check(step)) => checks.fail = Some(*step),
                Failure::Fault(fault) => gold = gold.with_faults(gold_faults(fault)),
                Failure::Around(at) => files = files.around_pointer(*at),
            }
            let published = world
                .publish(&files, &mut gold, 2, &writes(2), &mut checks)
                .map(|published| published.manifest_id)
                .map_err(|error| error.to_string());
            done.store(true, Ordering::SeqCst);
            (published, crash.crashed())
        });
        let reader = scope.spawn(|| {
            let (seat, _presence) = turns.enter(1);
            let crash = Arc::new(SimCrash::never());
            let files = RunFiles::new(&world.files, &crash, Some(seat));
            let mut seen = Vec::new();
            loop {
                let last = done.load(Ordering::SeqCst);
                seen.push(visible(&files).and_then(|view| view.ok_or_else(nothing)));
                if last {
                    return seen;
                }
            }
        });
        let (published, crashed) = writer.join().unwrap();
        Outcome {
            published,
            crashed,
            seen: reader.join().unwrap(),
        }
    })
}

fn nothing() -> String {
    "the pointer names no manifest".to_owned()
}

/// Checks that `view` is a complete manifest: its chain verifies, it is valid against its
/// schema and it names every table of the world.
fn complete(world: &World, view: &View) -> Result<(), String> {
    verify_chain(&catalog(&*world.files), &view.id).map_err(|error| error.to_string())?;
    validate_manifest(&view.manifest).map_err(|error| error.to_string())?;
    let names: Vec<&String> = view.manifest.tables.iter().map(|t| &t.name).collect();
    if names.iter().copied().eq(world.levels.keys()) {
        Ok(())
    } else {
        Err(format!("the manifest has only the tables {names:?}"))
    }
}

/// Runs one case and checks MG-REQ-0102; returns whether the publication crashed.
fn check(failure: &Failure, order: u64) -> bool {
    let world = published_world();
    let before = world.check_pointer().unwrap().unwrap().id;
    let outcome = run(&world, failure, order);
    let after = world.check_pointer().unwrap().unwrap().id;
    let case = format!("{failure:?}, order {order}");
    match &outcome.published {
        Ok(id) => assert_eq!(&after, id, "{case}: the pointer misses the publication"),
        Err(error) if *failure != Failure::Around(AroundPointer::After) => {
            assert_eq!(
                after, before,
                "{case}: a failure moved the pointer: {error}"
            );
        }
        Err(_) => {}
    }
    for read in &outcome.seen {
        let view = read
            .as_ref()
            .unwrap_or_else(|error| panic!("{case}: a reader saw no manifest: {error}"));
        assert!(
            view.id == before || view.id == after,
            "{case}: a reader saw {:?}, neither {before:?} nor {after:?}",
            view.id
        );
        complete(&world, view).unwrap_or_else(|error| panic!("{case}: {error}"));
    }
    outcome.crashed
}

/// Every failure of a step of stage 6 other than a crash.
fn step_failures() -> Vec<Failure> {
    let checks = [
        PublicationStep::Tests,
        PublicationStep::Integrity,
        PublicationStep::Summaries,
        PublicationStep::Documents,
    ];
    let mut failures = vec![Failure::Fault(Fault::None)];
    failures.extend(checks.map(|step| Failure::Fault(Fault::Check(step))));
    failures.extend(["write", "commit", "pin"].map(|call| Failure::Fault(Fault::Gold(call))));
    failures.push(Failure::Fault(Fault::StalePin));
    failures.extend([AroundPointer::Before, AroundPointer::After].map(Failure::Around));
    failures
}

#[test]
fn mg_req_0102_reader_never_sees_partial_publication() {
    for order in 0..ORDERS {
        for failure in step_failures() {
            check(&failure, order);
        }
        // A crash before each port call in turn, until the publication takes no more calls.
        let swept = (0..MOST_CALLS)
            .take_while(|at| check(&Failure::Fault(Fault::Crash(*at)), order))
            .count();
        assert!(swept > 10, "the crash sweep stopped after {swept} calls");
    }
}
