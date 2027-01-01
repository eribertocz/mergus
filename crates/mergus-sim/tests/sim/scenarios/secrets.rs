//! MG-REQ-0145, INV-06 under the simulator: publications, each meeting the fault its seed
//! draws, by a process that read a secret value. The value is one stage 6 would write, the
//! the gold's origin, which the catalog documents and the manifest hold, or one it writes
//! nowhere. After each, no file the run wrote and no error holds the value; a
//! publication that would have written it ends with the internal error of INV-06, `MG-1304`,
//! unless another fault stopped it first, and a publication of a value written nowhere is
//! not refused for it.

use std::path::Path;

use mergus_ports::{Environment, FileSystem, Random};
use mergus_security::{SecretRef, Witness};
use mergus_sim::{Reached, Scenario, SimEnvironment, Violation};

use crate::scenarios::pointer::{Fault, Publication, checks_of, draw_fault, draw_writes, run};
use crate::scenarios::stages::tree;
use crate::scenarios::world::{World, first};
use crate::scenarios::{Campaign, PUBLICATION, ensure, guarded, simulate};

/// How many tables a world has.
const TABLES: usize = 2;

/// The scenario of INV-06.
const CAMPAIGN: Campaign = Campaign {
    name: "secrets",
    points: &PUBLICATION,
    invariants: &["MG-REQ-0145"],
};

/// The secret value a run read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Secret {
    /// The origin of the gold, which the catalog documents hold.
    Origin,
    /// A value stage 6 writes nowhere.
    Unused(u64),
}

/// One publication and the secret its process read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    publication: Publication,
    secret: Secret,
}

/// INV-06 over publications by processes that read a secret.
pub struct SecretsNeverLeak;

/// A world and what its runs met.
pub struct Secretive {
    world: World,
    seed: u64,
    runs: u64,
    reached: Reached,
}

impl Scenario for SecretsNeverLeak {
    type Step = Step;
    type State = Secretive;

    fn generate(&self, random: &dyn Random) -> Vec<Step> {
        (0..1 + random.next_u64() % 4)
            .map(|index| Step {
                publication: Publication {
                    writes: draw_writes(random, index, TABLES),
                    fault: draw_fault(random),
                },
                secret: if random.next_u64().is_multiple_of(2) {
                    Secret::Origin
                } else {
                    Secret::Unused(random.next_u64())
                },
            })
            .collect()
    }

    fn start(&self, seed: u64) -> Secretive {
        let random = mergus_sim::SimRandom::new(seed);
        Secretive {
            world: World::new(&World::draw_levels(&random, TABLES)),
            seed,
            runs: 0,
            reached: Reached::default(),
        }
    }

    fn apply(&self, state: &mut Secretive, step: &Step) -> Result<(), Violation> {
        guarded(|| apply(state, step))
    }

    fn reached(&self, state: &Secretive) -> Reached {
        let mut reached = state.reached.clone();
        reached.simulated = state.world.simulated();
        reached
    }
}

/// A witness that read `value` as the secret `token`.
fn witness(value: &str) -> Witness {
    let witness = Witness::new();
    let variable = SecretRef::from_name("token").unwrap().variable();
    let environment = SimEnvironment::new([(variable.as_str(), value)], None);
    assert_eq!(
        witness.environment(&environment).var(&variable).as_deref(),
        Some(value)
    );
    witness
}

fn apply(state: &mut Secretive, step: &Step) -> Result<(), Violation> {
    state.runs += 1;
    let seed = state.seed.wrapping_mul(1_000).wrapping_add(state.runs);
    let value = match step.secret {
        Secret::Origin => "ducklake:prod".to_owned(),
        Secret::Unused(drawn) => format!("unused secret {drawn:016x}"),
    };
    state.world.witness = Some(witness(&value));
    let world = &state.world;
    world.end_left()?;
    let before = world.check_pointer()?;
    let fault = &step.publication.fault;
    let mut checks = checks_of(fault);
    let writes = first(&step.publication.writes, before.is_some());
    let files: &dyn FileSystem = &*world.files;
    let earlier = tree(files, Path::new("/"));
    let (result, _) = run(world, &mut state.reached, fault, seed, &writes, &mut checks);
    leaked(files, &earlier, &value)?;
    let Some(result) = result else {
        return Ok(());
    };
    match result {
        Err(error) => {
            let message = error.to_string();
            ensure(!message.contains(&value), || {
                format!("INV-06: an error shows the secret value: {message}")
            })?;
            let written = !matches!(step.secret, Secret::Unused(_));
            ensure(
                *fault != Fault::None || !written || error.code() == "MG-1304",
                || {
                    format!(
                        "INV-06: a publication that would write the secret ended with {message}"
                    )
                },
            )
        }
        Ok(_) => ensure(matches!(step.secret, Secret::Unused(_)), || {
            format!("INV-06: a publication wrote the secret {:?}", step.secret)
        }),
    }
}

/// Fails when a file the run wrote, one not in `earlier`, holds `value`: earlier runs, which
/// did not read the value as a secret, may have written it.
fn leaked(
    files: &dyn FileSystem,
    earlier: &[(std::path::PathBuf, Vec<u8>)],
    value: &str,
) -> Result<(), Violation> {
    let written = tree(files, Path::new("/"))
        .into_iter()
        .filter(|file| !earlier.contains(file));
    for (path, bytes) in written {
        let holds = bytes
            .windows(value.len())
            .any(|window| window == value.as_bytes());
        ensure(!holds, || {
            format!("INV-06: `{}` holds the secret value", path.display())
        })?;
    }
    Ok(())
}

#[test]
fn mg_req_0145_no_secret_in_any_output_under_the_simulator() {
    simulate(&CAMPAIGN, SecretsNeverLeak);
}
