//! MG-REQ-0140, INV-01 under the simulator: publications, each meeting the fault its seed
//! draws, and after each one the pointer names a complete manifest, valid against its
//! schema, whose data the lake committed. A gold that pins a version it did not commit is
//! stopped by the runtime check of INV-01, as an internal error, with nothing published.
//! A crash after the pointer moved, while the pending record is deleted, leaves the
//! publication done and the record in place (MG-REQ-0902.2).

use std::sync::Arc;

use mergus_adapter::WriteMode;
use mergus_contracts::generated::mergus_manifest_v1::TableLevel;
use mergus_ports::Random;
use mergus_runtime::PublicationStep;
use mergus_sim::{Scenario, SimCrash, Violation};

use crate::invariants::files::RunFiles;
use crate::invariants::lake::{GoldFaults, SimGold};
use crate::invariants::world::{Checks, ENVIRONMENT, World, Write, catalog, first};
use crate::invariants::{ensure, guarded, simulate};

/// How many tables a world has.
const TABLES: usize = 3;

/// The fault one publication meets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fault {
    None,
    /// The process dies before the port call of this number, gold and catalog together.
    Crash(u64),
    /// A step the caller gives fails.
    Check(PublicationStep),
    /// The DuckLake catalog fails on the gold call of this name.
    Gold(&'static str),
    /// The gold pins the tables at a version it did not commit.
    StalePin,
}

/// One publication: what it writes to each table and the fault it meets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Publication {
    pub writes: Vec<Write>,
    pub fault: Fault,
}

/// The writes of publication `index` to `TABLES` tables: kept one time in four, else rows
/// unique to the publication, replacing or appended.
pub fn draw_writes(random: &dyn Random, index: u64, tables: usize) -> Vec<Write> {
    (0..tables)
        .map(|table| {
            let draw = random.next_u64();
            let base = i64::try_from(index * 1_000 + u64::try_from(table).unwrap() * 100).unwrap();
            let rows = (0..i64::try_from(draw / 4 % 4).unwrap())
                .map(|n| base + n)
                .collect();
            let mode = if (draw / 16).is_multiple_of(3) {
                WriteMode::Append
            } else {
                WriteMode::Replace
            };
            (!draw.is_multiple_of(4)).then_some((mode, rows))
        })
        .collect()
}

pub fn draw_fault(random: &dyn Random) -> Fault {
    let draw = random.next_u64();
    let pick = draw / 8;
    match draw % 8 {
        0..=2 => Fault::None,
        3 | 4 => Fault::Crash(pick % 40),
        5 => Fault::Check(
            [
                PublicationStep::Tests,
                PublicationStep::Integrity,
                PublicationStep::Summaries,
                PublicationStep::Documents,
            ][usize::try_from(pick % 4).unwrap()],
        ),
        6 => Fault::Gold(["write", "commit", "pin"][usize::try_from(pick % 3).unwrap()]),
        _ => Fault::StalePin,
    }
}

/// INV-01 over publications that crash, fail or pin a version gold did not commit.
pub struct PointerAdvances;

/// A world and the number of publications it ran.
pub struct Pointed {
    world: World,
    seed: u64,
    runs: u64,
}

impl Scenario for PointerAdvances {
    type Step = Publication;
    type State = Pointed;

    fn generate(&self, random: &dyn Random) -> Vec<Publication> {
        let count = 1 + random.next_u64() % 6;
        (0..count)
            .map(|index| Publication {
                writes: draw_writes(random, index, TABLES),
                fault: draw_fault(random),
            })
            .collect()
    }

    fn start(&self, seed: u64) -> Pointed {
        let random = mergus_sim::SimRandom::new(seed);
        Pointed {
            world: World::new(&World::draw_levels(&random, TABLES)),
            seed,
            runs: 0,
        }
    }

    fn apply(&self, state: &mut Pointed, step: &Publication) -> Result<(), Violation> {
        guarded(|| apply(state, step))
    }
}

/// The faults of the gold under `fault`.
pub fn gold_faults(fault: &Fault) -> GoldFaults {
    GoldFaults {
        call: match fault {
            Fault::Gold(call) => Some((*call).to_owned()),
            _ => None,
        },
        stale_pin: *fault == Fault::StalePin,
    }
}

fn apply(state: &mut Pointed, step: &Publication) -> Result<(), Violation> {
    state.runs += 1;
    let world = &state.world;
    let before = world.check_pointer()?;
    let crash = Arc::new(match step.fault {
        Fault::Crash(at) => SimCrash::at(at),
        _ => SimCrash::never(),
    });
    let files = RunFiles::new(&world.files, &crash, None);
    let mut gold = SimGold::new(&world.lake, &crash, None).with_faults(gold_faults(&step.fault));
    let mut checks = Checks {
        fail: match step.fault {
            Fault::Check(failing) => Some(failing),
            _ => None,
        },
    };
    let writes = first(&step.writes, before.is_some());
    let seed = state.seed.wrapping_mul(1_000).wrapping_add(state.runs);
    let result = world.publish(&files, &mut gold, seed, &writes, &mut checks);
    let after = world.check_pointer()?;
    let names =
        |view: &Option<crate::invariants::world::View>| view.as_ref().map(|view| view.id.clone());
    match &result {
        Ok(published) => {
            let files: &dyn mergus_ports::FileSystem = &*world.files;
            let record_kept = !catalog(files).pending(ENVIRONMENT).unwrap().is_empty();
            ensure(
                step.fault == Fault::None || !crash.crashed() || record_kept,
                || format!("{:?} did not stop the publication", step.fault),
            )?;
            ensure(names(&after) == Some(published.manifest_id.clone()), || {
                "the pointer does not name the published manifest".to_owned()
            })
        }
        Err(error) => {
            ensure(names(&after) == names(&before), || {
                format!("a failed publication moved the pointer: {error}")
            })?;
            // A stale pin is refused where a check meets it first: the snapshot of the
            // catalog at the tokens, or else the runtime check of INV-01.
            let refused =
                error.code() == "MG-1304" || error.step() == Some(PublicationStep::Tokens);
            ensure(step.fault != Fault::StalePin || refused, || {
                format!("a stale pin was not refused: {error}")
            })
        }
    }
}

#[test]
fn mg_req_0140_pointer_advances_only_to_complete_manifest() {
    simulate("INV-01", PointerAdvances);
}

#[test]
fn mg_req_0140_manifest_of_uncommitted_data_is_not_published() {
    // The gold pins every table at the version before its commit: the manifest would name
    // data that is not the data committed. At levels C and C+ no earlier check sees it: the
    // runtime check of INV-01 stops the run as an internal error, and nothing is published.
    let mut state = Pointed {
        world: World::new(&[TableLevel::C, TableLevel::CPlus, TableLevel::C]),
        seed: 3,
        runs: 0,
    };
    let writes = vec![Some((WriteMode::Replace, vec![1, 2])); TABLES];
    let clean = Publication {
        writes: writes.clone(),
        fault: Fault::None,
    };
    apply(&mut state, &clean).unwrap();
    let before = state.world.check_pointer().unwrap();
    let crash = Arc::new(SimCrash::never());
    let files = RunFiles::new(&state.world.files, &crash, None);
    let stale = GoldFaults {
        call: None,
        stale_pin: true,
    };
    let mut gold = SimGold::new(&state.world.lake, &crash, None).with_faults(stale);
    let error = state
        .world
        .publish(&files, &mut gold, 99, &writes, &mut Checks::default())
        .unwrap_err();
    assert_eq!(error.code(), "MG-1304");
    assert!(
        error.to_string().starts_with("internal error: INV-01"),
        "{error}"
    );
    assert_eq!(state.world.check_pointer().unwrap(), before);
}

#[test]
fn mg_req_0140_seeds_draw_every_fault() {
    let simulator = mergus_sim::Simulator::new(PointerAdvances);
    let faults: Vec<Fault> = (0..100)
        .flat_map(|seed| simulator.steps(seed))
        .map(|step| step.fault)
        .collect();
    for wanted in [Fault::None, Fault::StalePin] {
        assert!(faults.contains(&wanted), "{wanted:?}");
    }
    assert!(faults.iter().any(|fault| matches!(fault, Fault::Crash(_))));
    assert!(faults.iter().any(|fault| matches!(fault, Fault::Check(_))));
    assert!(faults.iter().any(|fault| matches!(fault, Fault::Gold(_))));
}
