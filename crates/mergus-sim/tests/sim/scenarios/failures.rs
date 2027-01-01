//! MG-REQ-0706 under the simulator: runs of a project of three models through the six
//! stages, each meeting the failure its seed draws in one stage. A failure in stages 1 to 4
//! changes nothing; one in stage 5 leaves gold, the catalog and the manifests unchanged and
//! keeps the complete candidates; one in stage 6 before the pointer moves leaves the previous
//! manifest current; the move itself is atomic, so a crash just after it leaves the new
//! complete manifest current.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use mergus_adapter::WriteMode;
use mergus_catalog::ManifestId;
use mergus_ports::{FileSystem, Random};
use mergus_sim::{Reached, Scenario, SimCrash, SimRandom, Violation, WrittenModel};

use crate::scenarios::files::{AroundPointer, RunFiles};
use crate::scenarios::lake::GoldFaults;
use crate::scenarios::stages::{
    MODELS, at, candidate_rows, candidates, execute, gate, plan, read, tree,
};
use crate::scenarios::world::{Checks, GOLD, World, Write};
use crate::scenarios::{Campaign, PUBLICATION, ensure, guarded, simulate};

/// The scenario of MG-REQ-0706.
const CAMPAIGN: Campaign = Campaign {
    name: "failures",
    points: &PUBLICATION,
    invariants: &[],
};

/// Where a run fails.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    None,
    /// Stage 1: a model file does not parse.
    Read,
    /// Stages 2 and 3: the selection names no model of the project.
    Plan,
    /// Stage 4: a gate blocks.
    Gate,
    /// Stage 5: the model of this index in [`MODELS`] fails.
    Execute(usize),
    /// Stage 6: the process dies at a crash point drawn from this seed.
    Publish(u64),
    /// Stage 6: the process dies just before or just after the pointer moves.
    Pointer(AroundPointer),
}

/// One run: the value its first model selects, which changes its fingerprints, and its fault.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attempt {
    value: i64,
    fault: Fault,
}

/// What a failure must not change: the data versions of gold, the catalog files, the
/// complete candidates and the manifest the pointer names.
#[derive(Debug, PartialEq, Eq)]
struct Snapshot {
    versions: usize,
    catalog: Vec<(PathBuf, Vec<u8>)>,
    candidates: BTreeSet<String>,
    pointer: Option<ManifestId>,
}

/// MG-REQ-0706 over runs that fail in every stage.
pub struct FailureAtEachStage;

pub struct Project {
    world: World,
    runs: u64,
    reached: RefCell<Reached>,
}

impl Scenario for FailureAtEachStage {
    type Step = Attempt;
    type State = Project;

    fn generate(&self, random: &dyn Random) -> Vec<Attempt> {
        (0..1 + random.next_u64() % 5)
            .map(|_| {
                let draw = random.next_u64();
                let pick = draw / 16;
                let fault = match draw % 16 {
                    0..=3 => Fault::None,
                    4 => Fault::Read,
                    5 => Fault::Plan,
                    6 => Fault::Gate,
                    7..=9 => Fault::Execute(usize::try_from(pick % 3).unwrap()),
                    10..=12 => Fault::Publish(pick),
                    13 | 14 => Fault::Pointer(AroundPointer::Before),
                    _ => Fault::Pointer(AroundPointer::After),
                };
                let value = i64::try_from(random.next_u64() % 3).unwrap();
                Attempt { value, fault }
            })
            .collect()
    }

    fn start(&self, seed: u64) -> Project {
        let random = SimRandom::new(seed);
        let names: Vec<String> = MODELS.iter().map(|name| (*name).to_owned()).collect();
        let world = World::named(&names, &World::draw_levels(&random, MODELS.len()));
        world.files.create_dir_all(&at("code/models")).unwrap();
        world
            .save(&at("code/project.toml"), b"name = \"sales\"\n")
            .unwrap();
        let reads = ["gold.sales.stg_orders"];
        let big = "SELECT id FROM stg_orders WHERE id > 1";
        let count = "SELECT count(*) AS n FROM stg_orders";
        for model in [
            WrittenModel::sql(MODELS[0], &reads, &["id: int32"], big),
            WrittenModel::sql(MODELS[1], &reads, &["n: int64"], count),
            WrittenModel::sql(MODELS[2], &[], &["id: int32"], "SELECT 0 AS id"),
        ] {
            for (path, text) in model.files() {
                world.save(&at(&path), text.as_bytes()).unwrap();
            }
        }
        Project {
            world,
            runs: 0,
            reached: RefCell::new(Reached::default()),
        }
    }

    fn apply(&self, state: &mut Project, attempt: &Attempt) -> Result<(), Violation> {
        guarded(|| apply(state, attempt))
    }

    fn reached(&self, state: &Project) -> Reached {
        let mut reached = state.reached.borrow().clone();
        reached.simulated = state.world.simulated();
        reached
    }
}

fn snapshot(world: &World) -> Result<Snapshot, Violation> {
    let files: &dyn FileSystem = &*world.files;
    Ok(Snapshot {
        versions: world.lake.committed(),
        catalog: tree(files, Path::new(GOLD)),
        candidates: candidates(files),
        pointer: world.check_pointer()?.map(|view| view.id),
    })
}

fn apply(state: &mut Project, attempt: &Attempt) -> Result<(), Violation> {
    state.runs += 1;
    let world = &state.world;
    let fault = attempt.fault;
    let sql = ["SELECT 0 AS id", "SELECT 1 AS id", "SELECT 2 AS id"];
    let sql = sql[usize::try_from(attempt.value).unwrap()];
    world
        .save(&at("code/models/stg_orders.sql"), sql.as_bytes())
        .map_err(|error| Violation::new(error.text::<mergus_contracts::Text, _>().to_string()))?;
    world.end_left()?;
    let before = snapshot(world)?;
    let unchanged = |stage: &str, expected: Fault| {
        ensure(fault == expected, || {
            format!("stage {stage} failed under {fault:?}")
        })?;
        let after = snapshot(world)?;
        ensure(after == before, || {
            format!("a failure in stage {stage} changed {before:?} into {after:?}")
        })
    };
    let Some(project) = read(world, fault == Fault::Read) else {
        return unchanged("1", Fault::Read);
    };
    let Some(plan) = plan(world, &project, fault == Fault::Plan) else {
        return unchanged("2 or 3", Fault::Plan);
    };
    let Some(cleared) = gate(fault == Fault::Gate) else {
        return unchanged("4", Fault::Gate);
    };
    ensure(
        !matches!(fault, Fault::Read | Fault::Plan | Fault::Gate),
        || format!("{fault:?} did not stop the run"),
    )?;
    let failing = match fault {
        Fault::Execute(index) => Some(MODELS[index]),
        _ => None,
    };
    let run_id = format!("{:032x}", state.runs);
    if let Err(error) = execute(world, &plan, &cleared, attempt.value, failing, &run_id) {
        let failing = failing.ok_or_else(|| Violation::new(format!("stage 5 failed: {error}")))?;
        return stage_five(world, &before, &plan, failing);
    }
    stage_six(state, &before, &plan, fault)
}

/// A failure in stage 5 leaves gold, the catalog and the pointer as they were, and keeps
/// every complete candidate the plan names, those of the steps that finished before the
/// failure included.
fn stage_five(
    world: &World,
    before: &Snapshot,
    plan: &mergus_plan::Plan,
    failing: &str,
) -> Result<(), Violation> {
    let after = snapshot(world)?;
    let published = |snapshot: &Snapshot| {
        (
            snapshot.versions,
            snapshot.catalog.clone(),
            snapshot.pointer.clone(),
        )
    };
    ensure(published(&after) == published(before), || {
        format!("a failure in stage 5 changed gold, the catalog or the pointer: {after:?}")
    })?;
    // The candidates for resuming are those the plan names: of the steps that finished
    // before the failure, or that a previous run left.
    let steps = &plan.document().steps;
    let named: BTreeSet<&String> = steps.iter().map(|step| &step.fingerprint).collect();
    let finished: BTreeSet<String> = steps
        .iter()
        .take_while(|step| step.model != failing)
        .map(|step| step.fingerprint.clone())
        .chain(
            before
                .candidates
                .iter()
                .filter(|candidate| named.contains(candidate))
                .cloned(),
        )
        .collect();
    ensure(after.candidates.is_superset(&finished), || {
        format!("the candidates {finished:?} of the finished steps were not kept: {after:?}")
    })
}

/// Stage 6 with the fault of the run: before the pointer moves, the previous manifest stays
/// current; once it moved, the new manifest is current, complete, and follows the previous.
fn stage_six(
    state: &Project,
    before: &Snapshot,
    plan: &mergus_plan::Plan,
    fault: Fault,
) -> Result<(), Violation> {
    let world = &state.world;
    let writes = MODELS
        .iter()
        .map(|model| {
            let rows = candidate_rows(&*world.files, plan, model)?;
            Ok(Some((WriteMode::Replace, rows)))
        })
        .collect::<Result<Vec<Write>, String>>()
        .map_err(Violation::new)?;
    let previous_view = world.check_pointer()?;
    let (result, crash) = publish_six(state, fault, &writes);
    let after = world.check_pointer()?;
    let current = after.as_ref().map(|view| view.id.clone());
    match result {
        Ok(published) => ensure(current == Some(published.manifest_id), || {
            "the pointer does not name the published manifest".to_owned()
        }),
        Err(_) if fault == Fault::Pointer(AroundPointer::After) => {
            let previous = after.and_then(|view| view.manifest.previous_manifest_id);
            let previous = previous.and_then(|id| ManifestId::parse(&id));
            ensure(
                current != before.pointer && previous == before.pointer,
                || {
                    "a crash after the pointer moved did not leave the new manifest current"
                        .to_owned()
                },
            )
        }
        Err(error) => ensure(
            current == before.pointer
                || crate::scenarios::pointer::moved_on(&crash, &previous_view, &after),
            || format!("a failure in stage 6 before the pointer moved changed it: {error}"),
        ),
    }
}

/// Publishes `writes` in stage 6 under `fault`, and restarts the world after a crash.
fn publish_six(
    state: &Project,
    fault: Fault,
    writes: &[Write],
) -> (Result<mergus_publish::Published, String>, Arc<SimCrash>) {
    let world = &state.world;
    let crash = Arc::new(match fault {
        Fault::Publish(seed) => SimCrash::drawn_point(seed, &PUBLICATION),
        _ => SimCrash::never(),
    });
    let mut files = RunFiles::new(&world.files, &crash, None);
    if let Fault::Pointer(around) = fault {
        files = files.around_pointer(around);
    }
    let mut checks = Checks::default();
    let opened = world
        .lake
        .open(&crash, None, GoldFaults::default(), state.runs);
    let result = opened
        .map_err(|error| error.to_string())
        .and_then(|mut gold| {
            world
                .publish(&files, &mut gold, state.runs, writes, &mut checks)
                .map_err(|error| error.to_string())
        });
    drop(files);
    state.reached.borrow_mut().step(crash.reached(), []);
    world.restart(&crash, state.runs);
    (result, crash)
}

#[test]
fn mg_req_0706_failure_at_each_stage() {
    simulate(&CAMPAIGN, FailureAtEachStage);
}

#[test]
fn mg_req_0706_every_stage_fails() {
    // The seeds draw a failure in each stage, and around the pointer move.
    let simulator = mergus_sim::Simulator::new(FailureAtEachStage);
    let faults: Vec<Fault> = (0..100)
        .flat_map(|seed| simulator.steps(seed))
        .map(|attempt| attempt.fault)
        .collect();
    for wanted in [
        Fault::None,
        Fault::Read,
        Fault::Plan,
        Fault::Gate,
        Fault::Execute(0),
        Fault::Pointer(AroundPointer::Before),
        Fault::Pointer(AroundPointer::After),
    ] {
        assert!(faults.contains(&wanted), "{wanted:?}");
    }
    assert!(
        faults
            .iter()
            .any(|fault| matches!(fault, Fault::Publish(_)))
    );
    // A run of each stage's failure keeps the invariants on a fresh project.
    for fault in [Fault::Read, Fault::Plan, Fault::Gate, Fault::Execute(2)] {
        let mut state = FailureAtEachStage.start(0);
        let clean = Attempt {
            value: 0,
            fault: Fault::None,
        };
        apply(&mut state, &clean).unwrap();
        apply(&mut state, &Attempt { value: 1, fault }).unwrap();
    }
}
