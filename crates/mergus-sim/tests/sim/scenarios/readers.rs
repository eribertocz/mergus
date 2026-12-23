//! MG-REQ-0144 (INV-05) and MG-REQ-0525 under the simulator: a writer publishes and expires
//! gold while a reader reads through the pointer, their calls interleaved in an order the
//! seed draws, with tables at every level. A reader pinned to a manifest sees only the data
//! of that manifest's version; no reader, at any level, gets rows mixing two versions of a
//! table. A version expired under a reader is an error, never other rows.

use std::sync::Arc;
use std::thread;
use std::time::Duration;

use mergus_adapter::StorageAdapter;
use mergus_catalog::ReadError;
use mergus_ports::{Clock, Random};
use mergus_publish::expire_gold;
use mergus_sim::{ClockFaults, FaultClass, Rate, Reached, Scenario, SimCrash, Violation};

use crate::scenarios::files::RunFiles;
use crate::scenarios::lake::{Gold, GoldFaults, rows};
use crate::scenarios::pointer::draw_writes;
use crate::scenarios::turns::{Seat, Turns};
use crate::scenarios::world::{
    Checks, ENVIRONMENT, LEVELS, World, Write, catalog, first, pinned, visible,
};
use crate::scenarios::{Campaign, guarded, simulate};

/// The scenario of INV-05: its runs do not crash.
const PINNED: Campaign = Campaign {
    name: "readers",
    points: &[],
    invariants: &["MG-REQ-0144"],
};

/// The scenario of MG-REQ-0525.
const LEVELS_CAMPAIGN: Campaign = Campaign {
    name: "mixed-versions",
    points: &[],
    invariants: &[],
};

/// How many tables a world has: one per level for MG-REQ-0525.
const TABLES: usize = 6;

/// The code of a pinned version that has expired.
const EXPIRED: &str = "MG-0204";

/// A writer's publications, each followed by an expiry when asked, and a reader's reads,
/// interleaved by `order`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Session {
    publications: Vec<(Vec<Write>, bool)>,
    reads: u64,
    order: u64,
}

/// What a reader saw in one read: for each table, its rows, its version when pinned, or the
/// error of an expired version.
type Seen = Vec<(String, Option<String>, Result<Vec<i64>, String>)>;

/// INV-05 and MG-REQ-0525 over sessions of one writer and one reader.
pub struct Readers {
    /// Which rule a violation names.
    rule: &'static str,
    /// Whether the world has one table at each level, rather than levels drawn.
    every_level: bool,
}

pub struct Read {
    world: World,
    seed: u64,
    sessions: u64,
    reached: Reached,
}

impl Scenario for Readers {
    type Step = Session;
    type State = Read;

    fn generate(&self, random: &dyn Random) -> Vec<Session> {
        let count = 1 + random.next_u64() % 3;
        (0..count)
            .map(|session| Session {
                publications: (0..1 + random.next_u64() % 3)
                    .map(|index| {
                        let writes = draw_writes(random, session * 10 + index, TABLES);
                        (writes, random.next_u64().is_multiple_of(2))
                    })
                    .collect(),
                reads: 1 + random.next_u64() % 4,
                order: random.next_u64(),
            })
            .collect()
    }

    fn start(&self, seed: u64) -> Read {
        let random = mergus_sim::SimRandom::new(seed);
        let levels = if self.every_level {
            LEVELS.to_vec()
        } else {
            World::draw_levels(&random, TABLES)
        };
        // One seed in two, the wall clock jumps by a day, forwards or back, and runs skewed
        // from the monotonic clock (MG-REQ-0127).
        let faults = if random.next_u64().is_multiple_of(2) {
            ClockFaults {
                jump: Rate::per_million(200_000),
                jump_size: Duration::from_secs(86_400),
                skew_per_million: 2_000 - i64::try_from(random.next_u64() % 4_001).unwrap(),
            }
        } else {
            ClockFaults::default()
        };
        let names: Vec<String> = (0..levels.len()).map(|index| format!("t{index}")).collect();
        let mut world = World::timed(&names, &levels, seed, faults);
        // The writer expires versions that the checks read afterwards.
        world.lake.record_commits();
        Read {
            world,
            seed,
            sessions: 0,
            reached: Reached::default(),
        }
    }

    fn reached(&self, state: &Read) -> Reached {
        let mut reached = state.reached.clone();
        reached.simulated = state.world.simulated();
        let clock = &state.world.clock;
        let mut met = Vec::new();
        if clock.jumps() > 0 {
            met.push(FaultClass::ClockJump);
        }
        if clock.skewed() && reached.simulated > Duration::ZERO {
            met.push(FaultClass::ClockSkew);
        }
        reached.step(None, met);
        reached
    }

    fn apply(&self, state: &mut Read, session: &Session) -> Result<(), Violation> {
        let rule = self.rule;
        guarded(|| apply(state, session).map_err(|why| Violation::new(format!("{rule}: {why}"))))
    }
}

/// The writer: each publication, then the expiry of gold when asked.
fn write(state: &Read, seat: Seat, session: &Session) -> Result<(), String> {
    let world = &state.world;
    let crash = Arc::new(SimCrash::never());
    let files = RunFiles::new(&world.files, &crash, Some(seat.clone()));
    let seed = state.seed.wrapping_mul(1_000).wrapping_add(state.sessions);
    let mut gold = world
        .lake
        .open(&crash, Some(seat), GoldFaults::default(), seed)
        .map_err(|error| error.to_string())?;
    for (index, (writes, expire)) in session.publications.iter().enumerate() {
        let published = visible(&files)?.is_some();
        let seed = state
            .seed
            .wrapping_mul(1_000)
            .wrapping_add(state.sessions * 10);
        let seed = seed.wrapping_add(u64::try_from(index).unwrap());
        let writes = first(writes, published);
        world
            .publish(&files, &mut gold, seed, &writes, &mut Checks::default())
            .map_err(|error| error.to_string())?;
        if *expire {
            world.clock.advance(Duration::from_secs(8 * 86_400));
            let now = world.clock.now();
            let window = Duration::from_secs(7 * 86_400);
            expire_gold(&mut gold, &catalog(&files), ENVIRONMENT, now, window)
                .map_err(|error| error.to_string())?;
        }
    }
    Ok(())
}

/// One read through the pointer: the manifest it names, then every table, pinned or live.
fn read(files: &RunFiles, gold: &Gold) -> Result<Option<Seen>, String> {
    let Some(view) = visible(files)? else {
        return Ok(None);
    };
    let catalog = catalog(files);
    let mut seen = Vec::new();
    for table in &view.manifest.tables {
        let version = pinned(table);
        let read = match &version {
            Some(version) => catalog
                .read_pinned(gold, ENVIRONMENT, &table.physical, version)
                .map_err(|error| expired(&error))
                .and_then(rows),
            None => {
                let last = gold.latest().to_string();
                gold.read_at(&table.physical, &mergus_adapter::VersionRef::new(last))
                    .map_err(|error| error.to_string())
                    .and_then(rows)
            }
        };
        let version = version.map(|version| version.as_str().to_owned());
        seen.push((table.physical.clone(), version, read));
    }
    Ok(Some(seen))
}

/// `EXPIRED` for an expired version; any other error is shown in full.
fn expired(error: &ReadError) -> String {
    if error.code() == Some(EXPIRED) {
        EXPIRED.to_owned()
    } else {
        error.to_string()
    }
}

/// Checks one read: pinned tables are all read at one version, their manifest's, and give
/// exactly that version's rows; every table gives the rows of one committed version.
fn check(state: &Read, seen: &Seen) -> Result<(), String> {
    let versions: std::collections::BTreeSet<&String> = seen
        .iter()
        .filter_map(|(_, version, _)| version.as_ref())
        .collect();
    if versions.len() > 1 {
        return Err(format!(
            "INV-05: one manifest pins several versions: {versions:?}"
        ));
    }
    let lake = &state.world.lake;
    for (table, version, read) in seen {
        let rows = match read {
            Ok(rows) => rows,
            Err(error) if error == EXPIRED => continue,
            Err(error) => return Err(format!("`{table}` cannot be read: {error}")),
        };
        let matches = |at: usize| {
            lake.at(&at.to_string())
                .is_some_and(|contents| contents.get(table).unwrap_or(&Vec::new()) == rows)
        };
        let exact = match version {
            Some(version) => version.parse().is_ok_and(matches),
            None => (1..=lake.committed()).any(matches),
        };
        if !exact {
            return Err(format!(
                "`{table}` read at {version:?} gave {rows:?}, which no single version holds"
            ));
        }
    }
    Ok(())
}

fn apply(state: &mut Read, session: &Session) -> Result<(), String> {
    state.sessions += 1;
    let turns = Turns::new(session.order, 2);
    let (written, reads) = {
        let state = &*state;
        thread::scope(|scope| {
            let writer = scope.spawn(|| {
                let (seat, _presence) = turns.enter(0);
                write(state, seat, session)
            });
            let reader = scope.spawn(|| {
                let (seat, _presence) = turns.enter(1);
                let crash = Arc::new(SimCrash::never());
                let files = RunFiles::new(&state.world.files, &crash, Some(seat.clone()));
                let faults = GoldFaults::default();
                let gold = state
                    .world
                    .lake
                    .open(&crash, Some(seat), faults, 0)
                    .map_err(|error| error.to_string())?;
                (0..session.reads)
                    .map(|_| read(&files, &gold))
                    .collect::<Result<Vec<_>, String>>()
            });
            (writer.join().unwrap(), reader.join().unwrap())
        })
    };
    written?;
    state
        .reached
        .step(None, [FaultClass::ConcurrentWritersAndReaders]);
    for seen in reads?.iter().flatten() {
        check(state, seen)?;
    }
    Ok(())
}

#[test]
fn mg_req_0144_pinned_reader_sees_one_version() {
    simulate(
        &PINNED,
        Readers {
            rule: "MG-REQ-0144",
            every_level: false,
        },
    );
}

#[test]
fn mg_req_0525_no_mixed_versions_at_any_level() {
    let readers = Readers {
        rule: "MG-REQ-0525",
        every_level: true,
    };
    simulate(&LEVELS_CAMPAIGN, readers);
}
