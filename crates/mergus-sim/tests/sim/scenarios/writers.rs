//! MG-REQ-0147, INV-08 under the simulator: two runs publish the same environment at once,
//! their calls interleaved in an order the seed draws. When each read the pointer before the
//! other moved it, exactly one publishes; the other ends with `MG-0201`, whose exit code is
//! 4, and has no visible effect: the pointer names the winner's manifest, which follows the
//! one both started from. In some races the first run dies at a crash point the seed draws
//! (MG-REQ-0127): then at most one publishes, and the pointer names a complete manifest.

use std::sync::Arc;
use std::thread;

use mergus_ports::Random;
use mergus_runtime::{PublishError, Published};
use mergus_sim::{FaultClass, Reached, Scenario, SimCrash, Simulator, Violation};

use crate::scenarios::files::RunFiles;
use crate::scenarios::lake::GoldFaults;
use crate::scenarios::pointer::draw_writes;
use crate::scenarios::turns::Turns;
use crate::scenarios::world::{Checks, World, Write, first};
use crate::scenarios::{Campaign, PUBLICATION, ensure, guarded, simulate};

/// The scenario of INV-08, which combines crashes with concurrent writers.
const CAMPAIGN: Campaign = Campaign {
    name: "writers",
    points: &PUBLICATION,
    invariants: &["MG-REQ-0147"],
};

/// How many tables a world has.
const TABLES: usize = 2;

/// The code of a publication that lost the race for the pointer.
const LOST_RACE: &str = "MG-0201";

/// The exit code of `MG-0201` in the error catalog (MG-REQ-0262).
const LOST_RACE_EXIT: &str = "- Exit code: 4";

/// Two publications at once, and the seed of their interleaving.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Race {
    writes: [Vec<Write>; 2],
    order: u64,
    /// The seed of the crash of the first run, when it dies.
    crash: Option<u64>,
}

/// INV-08 over races of two writers.
pub struct OneWriterPublishes;

/// A world and the number of races it ran.
pub struct Raced {
    world: World,
    seed: u64,
    races: u64,
    /// How many races overlapped.
    overlapped: u64,
    reached: Reached,
}

impl Scenario for OneWriterPublishes {
    type Step = Race;
    type State = Raced;

    fn generate(&self, random: &dyn Random) -> Vec<Race> {
        let count = 1 + random.next_u64() % 3;
        (0..count)
            .map(|index| Race {
                writes: [
                    draw_writes(random, 2 * index, TABLES),
                    draw_writes(random, 2 * index + 1, TABLES),
                ],
                order: random.next_u64(),
                crash: {
                    let draw = random.next_u64();
                    draw.is_multiple_of(3).then_some(draw / 3)
                },
            })
            .collect()
    }

    fn start(&self, seed: u64) -> Raced {
        let random = mergus_sim::SimRandom::new(seed);
        Raced {
            world: World::new(&World::draw_levels(&random, TABLES)),
            seed,
            races: 0,
            overlapped: 0,
            reached: Reached::default(),
        }
    }

    fn apply(&self, state: &mut Raced, race: &Race) -> Result<(), Violation> {
        guarded(|| apply(state, race))
    }

    fn reached(&self, state: &Raced) -> Reached {
        let mut reached = state.reached.clone();
        reached.simulated = state.world.simulated();
        reached
    }
}

/// What each run of a race returned, every call taken, by its run, in order, and the crash
/// of the first run.
type Outcome = (
    Vec<Result<Published, PublishError>>,
    Vec<(usize, String)>,
    Arc<SimCrash>,
);

/// Runs both publications of `race` on threads whose calls take turns.
fn run_race(state: &Raced, race: &Race, published: bool) -> Outcome {
    let world = &state.world;
    let turns = Turns::new(race.order, 2);
    let first_crash = Arc::new(match race.crash {
        Some(seed) => SimCrash::drawn_point(seed, &PUBLICATION),
        None => SimCrash::never(),
    });
    let results = thread::scope(|scope| {
        let runs: Vec<_> = (0..2)
            .map(|actor| {
                let turns = &turns;
                let crash = if actor == 0 {
                    Arc::clone(&first_crash)
                } else {
                    Arc::new(SimCrash::never())
                };
                scope.spawn(move || {
                    let (seat, _presence) = turns.enter(actor);
                    let files = RunFiles::new(&world.files, &crash, Some(seat.clone()));
                    let writes = first(&race.writes[actor], published);
                    let seed = state.seed.wrapping_mul(1_000).wrapping_add(state.races * 2);
                    let seed = seed.wrapping_add(u64::try_from(actor).unwrap());
                    let faults = GoldFaults::default();
                    let mut gold = world.lake.open(&crash, Some(seat), faults, seed).ok()?;
                    let result =
                        world.publish(&files, &mut gold, seed, &writes, &mut Checks::default());
                    Some(result)
                })
            })
            .collect();
        runs.into_iter()
            .map(|run| run.join().unwrap())
            .collect::<Vec<_>>()
    });
    let results = results.into_iter().flatten().collect();
    (results, turns.log(), first_crash)
}

/// Whether each run read the pointer before the other moved it.
fn overlapped(log: &[(usize, String)]) -> bool {
    let at = |actor: usize, operation: &str| {
        log.iter().position(|(who, what)| {
            *who == actor && what.starts_with(operation) && what.ends_with("latest")
        })
    };
    let before = |read: Option<usize>, moved: Option<usize>| match (read, moved) {
        (Some(read), Some(moved)) => read < moved,
        (Some(_), None) => true,
        (None, _) => false,
    };
    before(at(0, "read"), at(1, "rename")) && before(at(1, "read"), at(0, "rename"))
}

fn apply(state: &mut Raced, race: &Race) -> Result<(), Violation> {
    state.races += 1;
    let before = state.world.check_pointer()?;
    let (results, log, crash) = run_race(state, race, before.is_some());
    state
        .reached
        .step(crash.reached(), [FaultClass::ConcurrentWritersAndReaders]);
    let seed = state.seed.wrapping_add(state.races);
    state.world.restart(&crash, seed);
    let after = state.world.check_pointer()?;
    let started = before.as_ref().map(|view| view.id.as_str().to_owned());
    if crash.crashed() || results.len() < 2 {
        // A run died: at most one of two overlapping runs publishes, and what the pointer
        // names is complete, as `check_pointer` checked.
        let winners = results.iter().filter(|result| result.is_ok()).count();
        return ensure(winners <= 1 || !overlapped(&log), || {
            format!("INV-08: {winners} concurrent runs published: {results:?}")
        });
    }
    if !overlapped(&log) {
        // One ran after the other: both publish, in turn.
        return ensure(results.iter().all(Result::is_ok), || {
            format!("runs one after the other failed: {results:?}")
        });
    }
    state.overlapped += 1;
    let winners: Vec<&Published> = results.iter().filter_map(|r| r.as_ref().ok()).collect();
    let [winner] = winners.as_slice() else {
        return Err(Violation::new(format!(
            "INV-08: {} concurrent runs published: {results:?}",
            winners.len()
        )));
    };
    let loser = results.iter().find_map(|r| r.as_ref().err());
    ensure(loser.is_some_and(|error| error.code() == LOST_RACE), || {
        format!("INV-08: the other run did not end with {LOST_RACE}: {loser:?}")
    })?;
    let after = after.ok_or_else(|| Violation::new("INV-08: no manifest is visible"))?;
    ensure(after.id == winner.manifest_id, || {
        "INV-08: the pointer does not name the winner's manifest".to_owned()
    })?;
    ensure(after.manifest.previous_manifest_id == started, || {
        "INV-08: the winner's manifest does not follow the one both started from".to_owned()
    })
}

#[test]
fn mg_req_0147_one_concurrent_writer_publishes() {
    assert!(include_str!("../../../../mergus-cli/errors/MG-0201.md").contains(LOST_RACE_EXIT));
    simulate(&CAMPAIGN, OneWriterPublishes);
}

#[test]
fn mg_req_0147_most_races_overlap() {
    // Most seeds interleave the two runs so that both read the pointer before either moves
    // it, so the race is really run.
    let simulator = Simulator::new(OneWriterPublishes);
    let (mut races, mut overlapped) = (0, 0);
    for seed in 0..40 {
        let mut state = OneWriterPublishes.start(seed);
        for race in simulator.steps(seed) {
            apply(&mut state, &race).unwrap();
        }
        races += state.races;
        overlapped += state.overlapped;
    }
    assert!(
        overlapped * 2 > races,
        "{overlapped} of {races} races overlapped"
    );
}

#[test]
fn mg_req_0147_pending_record_deleted_by_the_winner() {
    // The seed of #498: the loser listed the winner's pending record, which the winner
    // deleted when it published, before the loser read it.
    let seed = 4_759_261_454_600_131_373;
    let simulator = Simulator::new(OneWriterPublishes);
    if let mergus_sim::Outcome::Failed(failure) = simulator.run(seed) {
        panic!("seed {seed}: {}", failure.violation);
    }
}
