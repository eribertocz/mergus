//! MG-REQ-0140, INV-01 with the catalog on an object store (MG-REQ-0127): publications whose
//! catalog calls meet the object-store faults the seed draws (errors, latency, partial
//! responses and lost writes) and crashes at the writes of the store and of gold. After each,
//! read without faults, the pointer names a complete manifest whose data gold committed; a
//! failed publication leaves it where it was, unless it died just after moving it.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use mergus_catalog::CatalogStore;
use mergus_ports::{ObjectStore, Random};
use mergus_publish::{PublishError, Published};
use mergus_sim::{
    CrashPoint, CrashingObjectStore, FaultClass, ObjectStoreFaults, Rate, Reached, Scenario,
    SimCrash, SimObjectStore, Violation,
};

use crate::scenarios::pointer::{
    Fault, Publication, checks_of, draw_fault, draw_writes, gold_faults, moved_on,
};
use crate::scenarios::world::{View, World, first};
use crate::scenarios::{Campaign, ensure, guarded, simulate};

/// How many tables a world has.
const TABLES: usize = 2;

/// The crash points of a publication into a catalog on an object store.
const POINTS: [CrashPoint; 4] = [
    CrashPoint::ObjectPut,
    CrashPoint::ObjectPutIf,
    CrashPoint::DatabaseExecute,
    CrashPoint::DatabaseCommit,
];

/// The scenario of INV-01 on an object store.
const CAMPAIGN: Campaign = Campaign {
    name: "object-store",
    points: &POINTS,
    invariants: &["MG-REQ-0140"],
};

/// The faults of a call of the store when a publication meets them: each one call in ten.
const FAULTS: ObjectStoreFaults = ObjectStoreFaults {
    error: Rate::per_million(100_000),
    latency: Rate::per_million(100_000),
    latency_duration: Duration::from_secs(2),
    partial: Rate::per_million(100_000),
    lost_write: Rate::per_million(100_000),
};

/// The prefix of the catalog's keys.
const GOLD: &str = "gold";

/// One publication, and whether its catalog calls meet the faults of the store.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    publication: Publication,
    store_faults: bool,
}

/// INV-01 over publications into a catalog on a faulty object store.
pub struct CatalogOnObjects;

/// A world, its store and what its runs met.
pub struct Stored {
    world: World,
    store: Arc<SimObjectStore>,
    seed: u64,
    runs: u64,
    reached: Reached,
}

impl Scenario for CatalogOnObjects {
    type Step = Step;
    type State = Stored;

    fn generate(&self, random: &dyn Random) -> Vec<Step> {
        let count = 1 + random.next_u64() % 5;
        (0..count)
            .map(|index| {
                let fault = match draw_fault(random) {
                    // The crash of this scenario falls at a point of `POINTS`.
                    Fault::Crash(seed) => Fault::Crash(seed),
                    Fault::StalePin => Fault::None,
                    fault => fault,
                };
                Step {
                    publication: Publication {
                        writes: draw_writes(random, index, TABLES),
                        fault,
                    },
                    store_faults: !random.next_u64().is_multiple_of(3),
                }
            })
            .collect()
    }

    fn start(&self, seed: u64) -> Stored {
        let random = mergus_sim::SimRandom::new(seed);
        let world = World::new(&World::draw_levels(&random, TABLES));
        let store =
            SimObjectStore::new(seed, ObjectStoreFaults::default(), Arc::clone(&world.clock));
        Stored {
            world,
            store: Arc::new(store),
            seed,
            runs: 0,
            reached: Reached::default(),
        }
    }

    fn apply(&self, state: &mut Stored, step: &Step) -> Result<(), Violation> {
        guarded(|| apply(state, step))
    }

    fn reached(&self, state: &Stored) -> Reached {
        let mut reached = state.reached.clone();
        reached.simulated = state.world.simulated();
        reached
    }
}

fn apply(state: &mut Stored, step: &Step) -> Result<(), Violation> {
    state.runs += 1;
    let store = Arc::clone(&state.store);
    let faultless: &dyn ObjectStore = &*store;
    state
        .world
        .end_left_in(&CatalogStore::object(faultless, GOLD))?;
    let before = state
        .world
        .check_in(&CatalogStore::object(faultless, GOLD))?;
    let (result, crash) = publish(state, step, before.is_some());
    let after = state
        .world
        .check_in(&CatalogStore::object(faultless, GOLD))?;
    let ids = |view: &Option<View>| view.as_ref().map(|view| view.id.clone());
    match result {
        Some(Ok(published)) => ensure(ids(&after) == Some(published.manifest_id), || {
            "the pointer does not name the published manifest".to_owned()
        }),
        Some(Err(error)) => ensure(
            ids(&after) == ids(&before) || moved_on(&crash, &before, &after),
            || format!("a failed publication moved the pointer: {error}"),
        ),
        None => ensure(ids(&after) == ids(&before), || {
            "a run that could not open gold moved the pointer".to_owned()
        }),
    }
}

/// Publishes `step` into the catalog on the store, whose calls meet its faults when the step
/// says, records what the run met and restarts the world. The result is `None` when gold
/// could not be opened.
fn publish(
    state: &mut Stored,
    step: &Step,
    published: bool,
) -> (Option<Result<Published, PublishError>>, Arc<SimCrash>) {
    let (world, store) = (&state.world, &state.store);
    let fault = &step.publication.fault;
    let crash = Arc::new(match fault {
        Fault::Crash(seed) => SimCrash::drawn_point(*seed, &POINTS),
        _ => SimCrash::never(),
    });
    let injected = store.injected();
    if step.store_faults {
        store.set_faults(FAULTS);
    }
    let crashing = CrashingObjectStore::new(
        Arc::clone(store) as Arc<dyn ObjectStore>,
        Arc::clone(&crash),
    );
    let seed = state.seed.wrapping_mul(1_000).wrapping_add(state.runs);
    let writes = first(&step.publication.writes, published);
    let (result, catalog_error) = match world.lake.open(&crash, None, gold_faults(fault), seed) {
        Ok(mut gold) => {
            let catalog = CatalogStore::object(&crashing, GOLD);
            let mut checks = checks_of(fault);
            let result = world.publish_to(&catalog, &mut gold, seed, &writes, &mut checks);
            (Some(result), gold.catalog_error())
        }
        Err(_) => (None, true),
    };
    store.set_faults(ObjectStoreFaults::default());
    let mut met: BTreeSet<FaultClass> = store.injected().difference(&injected).copied().collect();
    if catalog_error && *fault == Fault::Gold {
        met.insert(FaultClass::DuckLakeCatalogError);
    }
    state.reached.step(crash.reached(), met);
    world.restart(&crash, seed);
    (result, crash)
}

#[test]
fn mg_req_0127_object_store_faults_keep_the_pointer_complete() {
    simulate(&CAMPAIGN, CatalogOnObjects);
}
