//! MG-REQ-0102 under the simulator: a reader polls the pointer while a publication runs,
//! their calls interleaved in an order the seed draws. The publication meets a failure at
//! each step of stage 6 in turn: each step the caller gives, DuckLake catalog errors, a stale
//! pin, a crash at every call of each crash point, and a crash just before or just after the
//! pointer moves.
//! Every read gives one complete manifest, the previous one or the new one, never a mixture.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

use mergus_adapter::WriteMode;
use mergus_catalog::{ManifestId, verify_chain};
use mergus_contracts::generated::mergus_manifest_v1::TableLevel;
use mergus_contracts::validate_manifest;
use mergus_runtime::PublicationStep;
use mergus_sim::{CrashPoint, CrashTiming, SimCrash};

use crate::scenarios::PUBLICATION;
use crate::scenarios::files::{AroundPointer, RunFiles};
use crate::scenarios::lake::GoldFaults;
use crate::scenarios::pointer::{Fault, gold_faults};
use crate::scenarios::turns::{Seat, Turns};
use crate::scenarios::world::{Checks, View, World, Write, catalog, visible};

/// How many reader orders each failure is tried with.
const ORDERS: u64 = 4;

/// The most calls of one crash point a publication takes, a bound on the crash sweep.
const MOST_CALLS: u64 = 40;

/// One failure of a publication.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Failure {
    /// A fault of the pointer scenario.
    Fault(Fault),
    /// The process dies just before the call of this number, from 0, of the crash point.
    Crash(CrashPoint, u64),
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
    let mut gold = world
        .lake
        .open(&crash, None, GoldFaults::default(), 1)
        .unwrap();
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
            let published = publish(world, failure, &seat);
            done.store(true, Ordering::SeqCst);
            published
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

/// Publishes a second time under `failure` from `seat`; the manifest it published, and
/// whether its process died.
fn publish(world: &World, failure: &Failure, seat: &Seat) -> (Result<ManifestId, String>, bool) {
    let crash = Arc::new(match failure {
        Failure::Crash(point, at) => SimCrash::at_point(*point, *at, CrashTiming::Before),
        _ => SimCrash::never(),
    });
    let mut files = RunFiles::new(&world.files, &crash, Some(seat.clone()));
    let mut checks = Checks::default();
    let mut faults = GoldFaults::default();
    match failure {
        Failure::Fault(Fault::Check(step)) => checks.fail = Some(*step),
        Failure::Fault(fault) => faults = gold_faults(fault),
        Failure::Around(at) => files = files.around_pointer(*at),
        Failure::Crash(..) => {}
    }
    let published = world
        .lake
        .open(&crash, Some(seat.clone()), faults, 2)
        .map_err(|error| error.to_string())
        .and_then(|mut gold| {
            world
                .publish(&files, &mut gold, 2, &writes(2), &mut checks)
                .map(|published| published.manifest_id)
                .map_err(|error| error.to_string())
        });
    drop(files);
    world.restart(&crash, 2);
    (published, crash.reached().is_some())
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
    failures.push(Failure::Fault(Fault::Gold));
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
        // A crash before each call of each crash point in turn, until the publication
        // makes no more calls of it.
        let swept: usize = PUBLICATION
            .iter()
            .map(|point| {
                (0..MOST_CALLS)
                    .take_while(|at| check(&Failure::Crash(*point, *at), order))
                    .count()
            })
            .sum();
        assert!(swept > 10, "the crash sweep stopped after {swept} calls");
    }
}
