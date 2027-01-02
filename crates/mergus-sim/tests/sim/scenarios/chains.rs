//! MG-REQ-0148, INV-09 under the simulator: publications, each meeting the fault its seed
//! draws, each one followed by its line in the audit log, as a command ends. After every step
//! the two hash chains verify as `mergus audit verify` walks them: the manifest chain of the
//! environment ([`manifest_chain`]) and the chain of the audit log ([`verify_audit`]).
//! A crash can stop the process anywhere in stage 6, and then nothing appends the line.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use mergus_ops::tables::AUDIT_LOG;
use mergus_ops::{AuditEntry, OpsPlace, OpsSettings, OpsStore, append_audit, audit_log};
use mergus_ports::real::{RealDatabase, RealEnvironment, RealFileSystem};
use mergus_ports::{Clock, Environment, FileSystem, SqlValue, sql};
use mergus_project::{Configuration, read_configuration};
use mergus_publish::manifest_chain;
use mergus_security::verify_audit;
use mergus_sim::{FaultClass, Reached, Scenario, SimFileSystem, SimOperations, Violation};

use crate::differential::real::{Scratch, scratch};
use crate::scenarios::files::RunFiles;
use crate::scenarios::pointer::{
    Fault, Publication, crash_of, draw_fault, draw_writes, gold_faults,
};
use crate::scenarios::world::{Checks, ENVIRONMENT, GOLD, World, first};
use crate::scenarios::{Campaign, PUBLICATION, ensure, guarded, simulate};

/// The scenario of INV-09.
const CAMPAIGN: Campaign = Campaign {
    name: "chains",
    points: &PUBLICATION,
    invariants: &["MG-REQ-0148"],
};

/// How many tables a world has.
const TABLES: usize = 3;

/// The project whose published documents are the world's.
const ROOT: &str = "/project";

/// INV-09 over publications that crash, fail or pin a version gold did not commit.
pub struct ChainsVerify;

/// A world, the project that reads it, and the number of publications it ran.
pub struct Chained {
    world: World,
    configuration: Configuration,
    operations: SimOperations,
    _dir: Scratch,
    seed: u64,
    runs: u64,
    reached: Reached,
}

impl Chained {
    fn new(world: World, seed: u64) -> Self {
        let root = Path::new(ROOT);
        world.files.create_dir_all(&root.join("code")).unwrap();
        world
            .save(&root.join("code/project.toml"), b"name = \"sales\"\n")
            .unwrap();
        let configuration = read_configuration(&*world.files, root).unwrap();
        // The operations are SQLite, so they are in a real file.
        let dir = scratch("operations");
        let cache = RealEnvironment
            .cache_dir()
            .unwrap_or_else(|| PathBuf::from("/nonexistent"));
        let engine = Box::new(RealDatabase::new(&cache));
        Self {
            operations: SimOperations::in_file(engine, &dir.join("operations.sqlite")),
            _dir: dir,
            world,
            configuration,
            seed,
            runs: 0,
            reached: Reached::default(),
        }
    }

    /// The audit log of the project.
    fn audit(&self) -> Result<String, Violation> {
        // It is there once its first line was appended.
        let there = |file: &Path| RealFileSystem.exists(file).unwrap_or(true);
        if !self.operations.file().is_some_and(there) {
            return Ok(String::new());
        }
        let settings = settings();
        let files = SimFileSystem::new();
        let file = settings.place.file().unwrap();
        files.create_dir_all(file.parent().unwrap()).unwrap();
        files.write(file, b"").unwrap();
        audit_log(&self.operations, &files, &settings)
            .map_err(|error| Violation::new(format!("INV-09: {error}")))
    }

    /// Walks both chains as `mergus audit verify` does, failing on the first break.
    fn verify(&self) -> Result<(), Violation> {
        let files: &dyn FileSystem = &*self.world.files;
        let broken = |what: String| Violation::new(format!("INV-09: {what}"));
        let chain = manifest_chain(files, Path::new(ROOT), &self.configuration, ENVIRONMENT)
            .map_err(|error| broken(error.to_string()))?;
        ensure(chain.broken.is_empty(), || {
            format!("INV-09: the manifest chain breaks: {:?}", chain.broken)
        })?;
        let log = self.audit()?;
        let check = verify_audit(&log);
        ensure(check.findings.is_empty(), || {
            format!("INV-09: the audit log breaks: {:?}", check.findings)
        })
    }
}

/// The operations of the project.
fn settings() -> OpsSettings {
    let root = Path::new(ROOT);
    OpsSettings::new(OpsPlace::in_project(root), PathBuf::from("/work"), None)
}

impl Scenario for ChainsVerify {
    type Step = Publication;
    type State = Chained;

    fn generate(&self, random: &dyn mergus_ports::Random) -> Vec<Publication> {
        let count = 1 + random.next_u64() % 6;
        (0..count)
            .map(|index| Publication {
                writes: draw_writes(random, index, TABLES),
                fault: draw_fault(random),
            })
            .collect()
    }

    fn start(&self, seed: u64) -> Chained {
        let random = mergus_sim::SimRandom::new(seed);
        Chained::new(World::new(&World::draw_levels(&random, TABLES)), seed)
    }

    fn apply(&self, state: &mut Chained, step: &Publication) -> Result<(), Violation> {
        guarded(|| apply(state, step))
    }

    fn reached(&self, state: &Chained) -> Reached {
        let mut reached = state.reached.clone();
        reached.simulated = state.world.simulated();
        reached
    }
}

/// Runs the publication of `step`, then appends its audit line through the same process,
/// which a crash in stage 6 already stopped; then checks both chains.
fn apply(state: &mut Chained, step: &Publication) -> Result<(), Violation> {
    state.runs += 1;
    let world = &state.world;
    world.end_left()?;
    let before = world.check_pointer()?;
    let crash = Arc::new(crash_of(&step.fault));
    let files = RunFiles::new(&world.files, &crash, None);
    let mut checks = Checks {
        fail: match step.fault {
            Fault::Check(failing) => Some(failing),
            _ => None,
        },
    };
    let writes = first(&step.writes, before.is_some());
    let seed = state.seed.wrapping_mul(1_000).wrapping_add(state.runs);
    let opened = world
        .lake
        .open(&crash, None, gold_faults(&step.fault), seed);
    let (result, catalog_error) = match opened {
        Ok(mut gold) => {
            let result = world.publish(&files, &mut gold, seed, &writes, &mut checks);
            (result.is_err(), gold.catalog_error())
        }
        Err(_) => (true, true),
    };
    let run_id = format!("{seed:032x}");
    let entry = AuditEntry {
        accepted: &std::collections::BTreeMap::new(),
        time: world.clock.now(),
        action: "run",
        run_id: &run_id,
        environment: ENVIRONMENT,
        actor: None,
        host: None,
        exit_code: u8::from(result),
        without: None,
    };
    let ports: (_, &dyn FileSystem, _) = (&state.operations as _, &files, &*world.clock as _);
    let appended = append_audit(ports, &settings(), &entry, None);
    let met =
        (catalog_error && step.fault == Fault::Gold).then_some(FaultClass::DuckLakeCatalogError);
    state.reached.step(crash.reached(), met);
    world.restart(&crash, seed);
    ensure(appended.is_ok() || crash.crashed(), || {
        format!("the audit line was not appended: {appended:?}")
    })?;
    state.verify()
}

#[test]
fn mg_req_0148_hash_chains_verify() {
    simulate(&CAMPAIGN, ChainsVerify);
}

// size: one world for each chain: its edit, and the violation it gives
#[test]
fn mg_req_0148_an_edited_chain_is_a_violation() {
    // The check of the scenario sees a break in either chain.
    let clean = Publication {
        writes: vec![Some((mergus_adapter::WriteMode::Replace, vec![1, 2])); TABLES],
        fault: Fault::None,
    };
    let fresh = || {
        let random = mergus_sim::SimRandom::new(7);
        let mut state = Chained::new(World::new(&World::draw_levels(&random, TABLES)), 7);
        apply(&mut state, &clean).unwrap();
        apply(&mut state, &clean).unwrap();
        state
    };

    let state = fresh();
    let log = state.audit().unwrap();
    let edited = log.replacen("\"exit_code\":0", "\"exit_code\":1", 1);
    assert_ne!(edited, log);
    let mut store = OpsStore::open(
        &state.operations,
        &SimFileSystem::new(),
        &settings(),
        &*state.world.clock,
    )
    .unwrap();
    let edit = sql!(
        "UPDATE {log} SET line = ? WHERE line_number = 1",
        log = store.table(&AUDIT_LOG)
    );
    let line = SqlValue::Text(edited.lines().next().unwrap().to_owned());
    assert_eq!(store.execute(&edit, &[line]).unwrap(), 1);
    drop(store);
    let violation = state.verify().unwrap_err().to_string();
    assert!(violation.contains("the audit log breaks"), "{violation}");

    let state = fresh();
    let files: &dyn FileSystem = &*state.world.files;
    let catalog = crate::scenarios::world::catalog(files);
    let head = catalog.latest(ENVIRONMENT).unwrap().unwrap();
    let bytes = catalog.read_manifest(&head).unwrap();
    let previous =
        serde_json::from_slice::<serde_json::Value>(&bytes).unwrap()["previous_manifest_id"]
            .as_str()
            .unwrap()
            .to_owned();
    let path = manifest_path(files, &previous);
    let text = String::from_utf8(files.read(&path).unwrap()).unwrap();
    files
        .write(
            &path,
            text.replacen("\"run_id\":\"", "\"run_id\":\"x", 1)
                .as_bytes(),
        )
        .unwrap();
    let violation = state.verify().unwrap_err().to_string();
    assert!(
        violation.contains("the manifest chain breaks"),
        "{violation}"
    );
}

/// The file of the manifest `id` under the catalog of the world.
fn manifest_path(files: &dyn FileSystem, id: &str) -> PathBuf {
    let mut pending = vec![PathBuf::from(GOLD)];
    while let Some(dir) = pending.pop() {
        for path in files.list_dir(&dir).unwrap() {
            if path.file_name().is_some_and(|name| {
                name.to_string_lossy().starts_with(id) && name.to_string_lossy().ends_with(".json")
            }) {
                return path;
            }
            if files.list_dir(&path).is_ok() {
                pending.push(path);
            }
        }
    }
    panic!("no file for the manifest {id}");
}
