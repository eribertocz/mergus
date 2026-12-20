// size: one scenario: its draws, the two worlds it runs and the comparison of what they show
//! MG-REQ-0198 and MG-REQ-0143: INV-04 under `mergus-sim`.
//!
//! Each seed draws the loads of `sales`, read by chunks, the commit after which the process
//! of each load crashes, if it does, and what its source does mid-extraction
//! ([`faulty`], MG-REQ-0127): it fails at a read of the interrupted world, or, in a load
//! that does not crash, returns partial data or changed rows in both worlds alike. After every load, the world that crashed or
//! failed and resumed must show what an uninterrupted world shows: every row of `__changes`,
//! finished or not, the rows readers see, the current table and `ops.loads`. The crash falls
//! after a commit of raw or ops, stores in memory: no port call writes, so the scenario lists
//! no crash point (MG-REQ-0119).
//!
//! `cargo xtask simulation` chooses the seeds through the environment:
//! `MERGUS_SIMULATION_FIRST_SEED` and `MERGUS_SIMULATION_SEEDS` (by default 16 seeds from 0),
//! and `MERGUS_SIMULATION_COMMIT`, the commit named in the replay command of a failure.

use std::panic::{AssertUnwindSafe, catch_unwind};

use mergus_ports::{Clock, Random};
use mergus_project::Source;
use mergus_sim::{FaultClass, Outcome, Reached, Scenario, Simulator, Violation};
use mergus_source::{DEFAULT_OVERLAP, DeclaredTable};
use serde_json::{Value, json};

use crate::incremental::ALL;
use crate::incremental::faulty::{SourceFault, comparable, faulty};
use crate::incremental::fixture::{Row, attach, attach_after, declared, source};
use crate::incremental::resume::{Snapshot, snapshot};
use crate::incremental::world::{World, texts, versions};
use crate::simulation::{Campaign, replay_command, simulate};

/// The scenario of INV-04.
const CAMPAIGN: Campaign = Campaign {
    name: "exactly-once",
    points: &[],
    invariants: &["MG-REQ-0143"],
};
/// The keys a load can hold.
const KEYS: i64 = 8;
/// Seeds that broke INV-04 once, run before the others: 4608102607500001924 drew a first load
/// of no row, which writes no `__changes` (issue #290).
const REGRESSION_SEEDS: [u64; 1] = [4_608_102_607_500_001_924];

/// INV-04 over incremental loads by chunks, with a crash where the seed says.
struct ExactlyOnce;

/// One load of `sales`: the rows the source holds, the chunk size, and a number that
/// chooses after how many of the load's commits its process crashes; `None` never crashes.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Load {
    rows: Vec<Row>,
    chunk: u32,
    crash: Option<u64>,
    source: SourceFault,
}

/// The same loads applied to two worlds: one never crashes, the other crashes and resumes.
struct Worlds {
    options: Value,
    source: Source,
    table: DeclaredTable,
    whole: World,
    crashed: World,
    /// The `updated_at` hours of the rows earlier loads read, which give the watermarks.
    earlier: Vec<i64>,
    reached: Reached,
}

#[cfg(test)]
impl Scenario for ExactlyOnce {
    type Step = Load;
    type State = Worlds;

    fn generate(&self, random: &dyn Random) -> Vec<Load> {
        let loads = 1 + random.next_u64() % 4;
        (0..loads).map(|index| draw(random, index)).collect()
    }

    fn start(&self, seed: u64) -> Worlds {
        // The delete column, or a `compare` at every run.
        let options = if seed.is_multiple_of(2) {
            json!({ "deletes": "compare", "delete_check": "every_run" })
        } else {
            json!({ "deletes": "column:removed" })
        };
        let source = source(options.clone());
        let table = declared(&source);
        Worlds {
            options,
            source,
            table,
            whole: World::seeded(seed, seed.wrapping_add(1)),
            crashed: World::seeded(seed, seed.wrapping_add(1)),
            earlier: Vec::new(),
            reached: Reached::default(),
        }
    }

    fn apply(&self, worlds: &mut Worlds, load: &Load) -> Result<(), Violation> {
        let mut met = Vec::new();
        if load.crash.is_some() {
            met.push(FaultClass::Crash);
        }
        met.extend(match load.source {
            SourceFault::None => None,
            SourceFault::Fails(_) => Some(FaultClass::SourceFailure),
            SourceFault::Partial(_) => Some(FaultClass::SourcePartialData),
            SourceFault::Changes(_) => Some(FaultClass::SourceChange),
        });
        worlds.reached.step(None, met);
        catch_unwind(AssertUnwindSafe(|| apply(worlds, load)))
            .unwrap_or_else(|panic| Err(Violation::new(format!("panicked: {}", message(&*panic)))))
    }

    fn reached(&self, worlds: &Worlds) -> Reached {
        let mut reached = worlds.reached.clone();
        reached.simulated = worlds.whole.clock.monotonic().elapsed();
        reached
    }
}

#[cfg(test)]
/// The message of `panic`, or an empty text when it carries none.
fn message(panic: &(dyn std::any::Any + Send)) -> String {
    panic
        .downcast_ref::<String>()
        .cloned()
        .or_else(|| panic.downcast_ref::<&str>().map(|text| (*text).to_owned()))
        .unwrap_or_default()
}

#[cfg(test)]
/// Runs `run` on the world `name`, a panic becoming a violation that names that world.
fn in_world<T>(name: &str, run: impl FnOnce() -> T) -> Result<T, Violation> {
    catch_unwind(AssertUnwindSafe(run))
        .map_err(|panic| Violation::new(format!("the {name} world panicked: {}", message(&*panic))))
}

#[cfg(test)]
/// Draws the load `index`: each key is present three times in four, an `updated_at` near
/// `10:00 + 2h × index` or NULL, and removed one time in eight.
fn draw(random: &dyn Random, index: u64) -> Load {
    let base = 9 + 2 * i64::try_from(index).unwrap();
    let rows = (1..=KEYS)
        .filter_map(|id| {
            let draw = random.next_u64();
            (!draw.is_multiple_of(4)).then(|| Row {
                id,
                amount: id * 10 + i64::try_from(draw / 4 % 3).unwrap(),
                hour: (!(draw / 12).is_multiple_of(10))
                    .then(|| base + i64::try_from(draw / 120 % 3).unwrap()),
                removed: (draw / 360).is_multiple_of(8),
            })
        })
        .collect();
    let chunk = 1 + u32::try_from(random.next_u64() % 3).unwrap();
    let crash = random.next_u64();
    let source = random.next_u64();
    let source = match source % 8 {
        0 => SourceFault::Fails(source / 8 % 4),
        1 => SourceFault::Partial(source / 8),
        2 => SourceFault::Changes(source / 8),
        _ => SourceFault::None,
    };
    // A source that served partial data or changed rows answers a resumed load's reads with
    // other rows than it gave the uninterrupted one: only a load that does not crash meets it.
    let crashes =
        !crash.is_multiple_of(4) && matches!(source, SourceFault::None | SourceFault::Fails(_));
    Load {
        rows,
        chunk,
        crash: crashes.then_some(crash / 4),
        source,
    }
}

#[cfg(test)]
/// Runs `load` on both worlds and compares what they show.
fn apply(worlds: &mut Worlds, load: &Load) -> Result<(), Violation> {
    // Partial data and changes reach both worlds alike; a failure, the interrupted one only.
    let shared = match load.source {
        SourceFault::Fails(_) => SourceFault::None,
        fault => fault,
    };
    let Worlds {
        options,
        source,
        table,
        whole,
        crashed,
        earlier,
        ..
    } = worlds;
    let source_of = |fault| faulty(attached(load, earlier), fault);
    let before = commits(whole);
    let mut attached = source_of(shared);
    let uninterrupted = in_world(UNINTERRUPTED, || {
        whole.load(&mut attached, source, table, Some(load.chunk), None)
    })?;
    if let Err(error) = &uninterrupted
        && shared == SourceFault::None
    {
        let message = format!("the uninterrupted load failed: {error}");
        return Err(Violation::new(message));
    }
    let made = commits(whole) - before;
    let load_in = |fault, crash| {
        let mut attached = source_of(fault);
        in_world(CRASHED, || {
            crashed.load(&mut attached, source, table, Some(load.chunk), crash)
        })
    };
    let resumed = interrupted(load, shared, made, load_in)?;
    if resumed.is_ok() != uninterrupted.is_ok() {
        return Err(Violation::new(format!(
            "the resumed load ended with {resumed:?}, the uninterrupted one with {uninterrupted:?}"
        )));
    }
    earlier.extend(load.rows.iter().filter_map(|row| row.hour));
    compare(options, whole, crashed, shared)
}

#[cfg(test)]
/// The interrupted world's load: it crashes where the load says, fails where its source
/// does, then resumes. `load_in` runs one attempt on a source with a fault, crashing after a
/// number of commits when given.
fn interrupted(
    load: &Load,
    shared: SourceFault,
    made: usize,
    mut load_in: impl FnMut(SourceFault, Option<usize>) -> Result<Loaded, Violation>,
) -> Result<Loaded, Violation> {
    if let Some(crash) = load.crash
        && made > 0
    {
        let after = usize::try_from(crash % u64::try_from(made).unwrap()).unwrap();
        if load_in(shared, Some(after))?.is_ok() {
            return Err(Violation::new(format!(
                "the load did not crash after {after} of its {made} commits"
            )));
        }
    }
    if let SourceFault::Fails(at) = load.source {
        // The attempt fails mid-extraction, or ends before the read that would fail, and
        // then needs no other.
        let attempt = load_in(SourceFault::Fails(at), None)?;
        if attempt.is_ok() {
            return Ok(attempt);
        }
    }
    load_in(shared, None)
}

#[cfg(test)]
/// What a load returns.
type Loaded = Result<mergus_runtime::LoadOutcome, mergus_runtime::LoadError>;

#[cfg(test)]
/// Compares what the two worlds show, as INV-04 sees it: the rows, whatever loads failed on
/// the way, and whatever count of rows a load read from a faulty source.
fn compare(
    options: &Value,
    whole: &World,
    crashed: &World,
    shared: SourceFault,
) -> Result<(), Violation> {
    let mut expected = in_world(UNINTERRUPTED, || shown(whole))?;
    let mut seen = in_world(CRASHED, || shown(crashed))?;
    let uncounted = shared != SourceFault::None;
    comparable(&mut expected.0, &mut expected.2, uncounted);
    comparable(&mut seen.0, &mut seen.2, uncounted);
    if seen == expected {
        Ok(())
    } else {
        Err(Violation::new(format!(
            "{options}: after a crash the world shows {seen:?}, an uninterrupted one {expected:?}"
        )))
    }
}

#[cfg(test)]
/// The source holding the rows of `load`, which also answers reads from the watermarks of
/// the `earlier` hours.
fn attached(load: &Load, earlier: &[i64]) -> mergus_source::AttachedSource {
    let chunk = Some(load.chunk);
    attach_after(
        &load.rows,
        earlier,
        chunk,
        DEFAULT_OVERLAP,
        None,
        &ALL,
        Vec::new(),
    )
}

/// The name of the world that never crashes, in violations.
const UNINTERRUPTED: &str = "uninterrupted";
/// The name of the world that crashes and resumes, in violations.
const CRASHED: &str = "crashed";

/// [`snapshot`], `(sale_id, amount, _deleted)` of every row of `__changes`, `None` while the
/// table does not exist, and each load's `result`.
type Shown = (Snapshot, Option<Vec<(i64, i64, bool)>>, Vec<Option<String>>);

#[cfg(test)]
/// What `world` shows: [`snapshot`], every row of `__changes`, finished or not, or that it
/// does not exist, and the
/// `result` of each row of `ops.loads`.
fn shown(world: &World) -> Shown {
    let results = texts(&world.registry(), "result");
    let changes = world.recorded_changes().as_ref().map(versions);
    (snapshot(world), changes, results)
}

#[cfg(test)]
/// The commits of raw and ops together.
fn commits(world: &World) -> usize {
    world.raw.commits() + world.ops.commits()
}

#[test]
fn mg_req_0143_resume_is_exactly_once_under_the_simulator() {
    simulate(&CAMPAIGN, ExactlyOnce, &REGRESSION_SEEDS);
}

#[test]
fn mg_req_0198_failure_names_its_replay_command() {
    let command = replay_command(42);
    assert!(command.starts_with("cargo xtask simulation --seed 42"));
}

#[test]
fn mg_req_0198_every_load_crashes_where_its_seed_says() {
    // Seeds draw loads with and without a crash, by chunks of one row or more, with removed
    // rows and NULL incremental values.
    let simulator = Simulator::new(ExactlyOnce);
    let steps: Vec<Load> = (0..200).flat_map(|seed| simulator.steps(seed)).collect();
    assert!(steps.iter().any(|load| load.crash.is_none()));
    assert!(steps.iter().any(|load| load.crash.is_some()));
    assert!(steps.iter().any(|load| load.chunk == 1));
    assert!(
        steps
            .iter()
            .any(|load| load.rows.iter().any(|row| row.removed))
    );
    assert!(
        steps
            .iter()
            .any(|load| load.rows.iter().any(|row| row.hour.is_none()))
    );
    // The same seed draws the same loads.
    assert_eq!(simulator.steps(7), simulator.steps(7));
}

#[test]
fn mg_req_0198_a_duplicated_load_is_a_violation() {
    // A world that ran one load twice differs from the uninterrupted world.
    let simulator = Simulator::new(ExactlyOnce);
    let load = simulator.steps(0).remove(0);
    let mut worlds = ExactlyOnce.start(0);
    let mut attached = attach(&load.rows, Some(load.chunk), DEFAULT_OVERLAP, None, &ALL);
    let (source, table) = (worlds.source.clone(), worlds.table.clone());
    worlds
        .crashed
        .load(&mut attached, &source, &table, Some(load.chunk), None)
        .unwrap();
    let violation = ExactlyOnce.apply(&mut worlds, &load).unwrap_err();
    assert!(
        violation
            .message()
            .contains("after a crash the world shows")
    );
}

#[test]
fn mg_req_0143_resume_is_exactly_once_after_a_load_of_no_rows() {
    // The minimal case of seed 4608102607500001924: a first load that reads no row, whose
    // process crashes at its first commit, under both delete policies.
    let load = Load {
        rows: Vec::new(),
        chunk: 2,
        crash: Some(998_423_305_015_648_030),
        source: SourceFault::None,
    };
    for seed in [0, 1] {
        let mut worlds = ExactlyOnce.start(seed);
        ExactlyOnce.apply(&mut worlds, &load).unwrap();
        // Neither world has `__changes`: no row was ever written to it.
        assert!(worlds.whole.recorded_changes().is_none());
        assert!(worlds.crashed.recorded_changes().is_none());
        assert_eq!(shown(&worlds.whole), shown(&worlds.crashed));
    }
}

#[test]
fn mg_req_0143_resume_is_exactly_once_for_the_regression_seeds() {
    let simulator = Simulator::new(ExactlyOnce);
    for seed in REGRESSION_SEEDS {
        let outcome = simulator.run(seed);
        assert!(
            matches!(outcome, Outcome::Passed { .. }),
            "seed {seed}: {outcome:?}"
        );
    }
}

#[test]
fn mg_req_0198_a_panic_names_its_world() {
    let violation = in_world(CRASHED, || -> () { panic!("no table") }).unwrap_err();
    assert_eq!(violation.message(), "the crashed world panicked: no table");
    assert_eq!(in_world(UNINTERRUPTED, || 7).unwrap(), 7);
}
