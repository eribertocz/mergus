//! MG-REQ-0142, INV-03 under the simulator: publications that write some tables and keep
//! the others, each meeting the fault its seed draws. A run decides "changed" by what it
//! writes (MG-REQ-0142.1): after each publication, every table it did not write keeps its
//! data token, and every table it wrote gets a token the table never had, even when the rows
//! written are the rows it held; a failed publication changes no visible token
//! (MG-REQ-0142.2). A table read live, at level F, has no token. A table a run restores from
//! the pending record of a failed run counts as written (MG-REQ-0902.3), and a table at level
//! A it keeps reads, at its new pin, the rows of its previous pin: equal tokens mean equal
//! data, so the rows of a failed run never reach it (MG-REQ-0902.1).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use mergus_adapter::WriteMode;
use mergus_contracts::generated::mergus_manifest_v1::TableLevel;
use mergus_ports::Random;
use mergus_sim::{Scenario, SimCrash, Simulator, Violation};

use crate::invariants::files::RunFiles;
use crate::invariants::lake::SimGold;
use crate::invariants::pointer::{Fault, Publication, draw_fault, gold_faults};
use crate::invariants::world::{Checks, ENVIRONMENT, View, World, Write, catalog, first, pinned};
use crate::invariants::{ensure, guarded, simulate};

/// How many tables a world has.
const TABLES: usize = 4;

/// INV-03 over publications that write, keep, crash or fail.
pub struct TokensFollowChanges;

/// A world, the publications it ran, and every token each table has had.
pub struct Tokened {
    world: World,
    seed: u64,
    runs: u64,
    seen: BTreeMap<String, BTreeSet<String>>,
}

impl Scenario for TokensFollowChanges {
    type Step = Publication;
    type State = Tokened;

    fn generate(&self, random: &dyn Random) -> Vec<Publication> {
        let count = 1 + random.next_u64() % 6;
        (0..count)
            .map(|_| Publication {
                writes: draw_writes(random),
                fault: draw_fault(random),
            })
            .collect()
    }

    fn start(&self, seed: u64) -> Tokened {
        let random = mergus_sim::SimRandom::new(seed);
        Tokened {
            world: World::new(&World::draw_levels(&random, TABLES)),
            seed,
            runs: 0,
            seen: BTreeMap::new(),
        }
    }

    fn apply(&self, state: &mut Tokened, step: &Publication) -> Result<(), Violation> {
        guarded(|| apply(state, step))
    }
}

/// The writes of one publication: a table is kept one time in three, else written with up
/// to two rows from a small set, replacing or appended, so a write often leaves the rows a
/// table held, or appends none.
fn draw_writes(random: &dyn Random) -> Vec<Write> {
    (0..TABLES)
        .map(|_| {
            let draw = random.next_u64();
            let rows = (0..i64::try_from(draw / 3 % 3).unwrap())
                .map(|n| n + i64::try_from(draw / 9 % 2).unwrap())
                .collect();
            let mode = if (draw / 18).is_multiple_of(3) {
                WriteMode::Append
            } else {
                WriteMode::Replace
            };
            (!draw.is_multiple_of(3)).then_some((mode, rows))
        })
        .collect()
}

fn apply(state: &mut Tokened, step: &Publication) -> Result<(), Violation> {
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
    let restoring = restoring(world, before.as_ref());
    let seed = state.seed.wrapping_mul(1_000).wrapping_add(state.runs);
    let result = world.publish(&files, &mut gold, seed, &writes, &mut checks);
    let after = world.check_pointer()?;
    if let Err(error) = &result {
        return ensure(tokens(after.as_ref()) == tokens(before.as_ref()), || {
            format!("INV-03: a failed publication changed the visible tokens: {error}")
        });
    }
    let Some(after) = after else {
        return Err(Violation::new(
            "INV-03: nothing is visible after a publication",
        ));
    };
    let written: Vec<bool> = writes
        .iter()
        .zip(world.levels.keys())
        .map(|(write, name)| write.is_some() || restoring.contains(&format!("gold.{name}")))
        .collect();
    check_tokens(before.as_ref(), &after, &written, &mut state.seen)?;
    let kept: Vec<bool> = writes.iter().map(Option::is_none).collect();
    check_kept_rows(world, before.as_ref(), &after, &kept)
}

/// The tables the pending records of `world` list that `before` pins at a version, which
/// the next run restores (MG-REQ-0902.3).
fn restoring(world: &World, before: Option<&View>) -> BTreeSet<String> {
    let files: &dyn mergus_ports::FileSystem = &*world.files;
    let pinned: BTreeSet<&String> = before
        .map(|view| &view.manifest.tables)
        .into_iter()
        .flatten()
        .filter(|table| table.data_version.is_some())
        .map(|table| &table.physical)
        .collect();
    catalog(files)
        .pending(ENVIRONMENT)
        .unwrap()
        .into_iter()
        .flat_map(|record| record.tables)
        .filter(|table| pinned.contains(table))
        .collect()
}

/// Checks that every table at level A the publication of `after` kept, where `kept` says,
/// restored or not, reads at its new pin the rows it read at its pin in `before`
/// (MG-REQ-0902.1).
fn check_kept_rows(
    world: &World,
    before: Option<&View>,
    after: &View,
    kept: &[bool],
) -> Result<(), Violation> {
    let Some(before) = before else {
        return Ok(());
    };
    for (table, kept) in after.manifest.tables.iter().zip(kept) {
        if !*kept || table.level != TableLevel::A {
            continue;
        }
        let old = before.manifest.tables.iter().find(|t| t.name == table.name);
        let rows = |pinned: Option<mergus_adapter::VersionRef>| {
            pinned
                .and_then(|version| world.lake.at(version.as_str()))
                .and_then(|contents| contents.get(&table.physical).cloned())
        };
        let (was, is) = (rows(old.and_then(pinned)), rows(pinned(table)));
        ensure(was == is, || {
            format!(
                "INV-03: kept `{}` held {was:?} and now reads {is:?}",
                table.name
            )
        })?;
    }
    Ok(())
}

/// The `(table, data_token)` of every table `view` shows.
fn tokens(view: Option<&View>) -> Vec<(String, Option<String>)> {
    view.map(|view| {
        view.manifest
            .tables
            .iter()
            .map(|table| (table.name.clone(), table.data_token.clone()))
            .collect()
    })
    .unwrap_or_default()
}

/// Checks INV-03 between the manifest `before` and the published `after`, whose tables,
/// in order, the publication wrote where `written` says; `seen` holds every token each
/// table has had.
fn check_tokens(
    before: Option<&View>,
    after: &View,
    written: &[bool],
    seen: &mut BTreeMap<String, BTreeSet<String>>,
) -> Result<(), Violation> {
    let old: BTreeMap<String, Option<String>> = tokens(before).into_iter().collect();
    for (table, written) in after.manifest.tables.iter().zip(written) {
        let name = &table.name;
        let token = table.data_token.as_ref();
        if table.level == TableLevel::F {
            ensure(token.is_none(), || {
                format!("INV-03: live `{name}` has a token")
            })?;
            continue;
        }
        let token =
            token.ok_or_else(|| Violation::new(format!("INV-03: `{name}` has no token")))?;
        let had = seen.entry(name.clone()).or_default();
        if *written {
            ensure(!had.contains(token), || {
                format!("INV-03: `{name}` was written but got the old token {token}")
            })?;
        } else {
            ensure(old.get(name) == Some(&Some(token.clone())), || {
                format!("INV-03: `{name}` was not written but its token became {token}")
            })?;
        }
        had.insert(token.clone());
    }
    Ok(())
}

#[test]
fn mg_req_0142_tokens_change_only_with_data() {
    simulate("INV-03", TokensFollowChanges);
}

#[test]
fn mg_req_0142_seeds_keep_write_and_rewrite_tables_at_every_level() {
    // Seeds draw kept tables, written tables, rewrites of the rows a table held, appends of
    // no row, publications that succeed and fail, and tables at every level.
    let simulator = Simulator::new(TokensFollowChanges);
    let steps: Vec<Publication> = (0..100).flat_map(|seed| simulator.steps(seed)).collect();
    let writes = || steps.iter().flat_map(|step| &step.writes);
    assert!(writes().any(Option::is_none));
    assert!(
        writes().any(|write| matches!(write, Some((WriteMode::Append, rows)) if rows.is_empty()))
    );
    assert!(
        writes().any(|write| matches!(write, Some((WriteMode::Replace, rows)) if rows.len() == 2))
    );
    assert!(steps.iter().any(|step| step.fault == Fault::None));
    assert!(steps.iter().any(|step| step.fault != Fault::None));
    let levels: Vec<TableLevel> = (0..100)
        .flat_map(|seed| TokensFollowChanges.start(seed).world.levels.into_values())
        .collect();
    for level in crate::invariants::world::LEVELS {
        assert!(levels.contains(&level), "{level:?}");
    }
}

#[test]
fn mg_req_0142_identical_rows_written_get_a_new_token() {
    // The second publication writes every table again with the rows it held: each gets a new
    // token (MG-REQ-0142.1). A manifest that kept one is refused.
    let mut state = Tokened {
        world: World::new(&[
            TableLevel::C,
            TableLevel::A,
            TableLevel::B,
            TableLevel::CPlus,
        ]),
        seed: 5,
        runs: 0,
        seen: BTreeMap::new(),
    };
    let same = Publication {
        writes: vec![Some((WriteMode::Replace, vec![1, 2])); TABLES],
        fault: Fault::None,
    };
    apply(&mut state, &same).unwrap();
    let before = state.world.check_pointer().unwrap();
    apply(&mut state, &same).unwrap();
    let mut after = state.world.check_pointer().unwrap().unwrap();
    let old = tokens(before.as_ref());
    assert!(
        tokens(Some(&after))
            .iter()
            .zip(&old)
            .all(|(new, old)| new != old)
    );
    after.manifest.tables[0].data_token = old[0].1.clone();
    let mut seen = state.seen.clone();
    let violation = check_tokens(before.as_ref(), &after, &[true; TABLES], &mut seen).unwrap_err();
    assert!(violation.message().contains("was written"), "{violation:?}");
}

#[test]
fn mg_req_0142_a_new_token_for_a_kept_table_is_a_violation() {
    let mut state = Tokened {
        world: World::new(&[
            TableLevel::C,
            TableLevel::A,
            TableLevel::B,
            TableLevel::CPlus,
        ]),
        seed: 5,
        runs: 0,
        seen: BTreeMap::new(),
    };
    let publish = |writes: Vec<Write>| Publication {
        writes,
        fault: Fault::None,
    };
    apply(
        &mut state,
        &publish(vec![Some((WriteMode::Replace, vec![1])); TABLES]),
    )
    .unwrap();
    let before = state.world.check_pointer().unwrap();
    let kept = vec![None, None, None, Some((WriteMode::Append, vec![3]))];
    apply(&mut state, &publish(kept)).unwrap();
    let mut after = state.world.check_pointer().unwrap().unwrap();
    assert_eq!(tokens(Some(&after))[..3], tokens(before.as_ref())[..3]);
    after.manifest.tables[0].data_token = Some("other".to_owned());
    let written = [false, false, false, true];
    let violation = check_tokens(before.as_ref(), &after, &written, &mut state.seen).unwrap_err();
    assert!(
        violation.message().contains("was not written"),
        "{violation:?}"
    );
}
