//! MG-REQ-1355.2: what a run reads and writes of the registries does not grow with its tables
//! nor with the runs before it.

#![cfg(test)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicUsize;
use std::sync::{Arc, Mutex};

use mergus_adapter::{
    AdapterError, BatchStream, Capabilities, PinRecipe, Retention, RowFilter, StorageAdapter,
    VersionRef, WriteMode,
};
use mergus_cycle::{ReadPorts, read_project};
use mergus_load::{InputPorts, InputStores, LOADS, RunInputs, table_loads};
use mergus_plan::StepFailure;
use mergus_ports::real::{RealFileSystem, RealRandom, RealSqlParser};
use mergus_ports::{CancelToken, Clock, FileSystem, Random, quote_qualified, sql};
use mergus_project::{ReadProject, Source};
use mergus_source::{DEFAULT_OVERLAP, SourceCare};

use crate::inputs::fixture::{self, row};
use crate::inputs::shared::Shared;
use crate::inputs::world::{self, ERP, World, texts};

/// The reads of each table of ops.
type Reads = Arc<Mutex<BTreeMap<String, usize>>>;

/// Ops in memory, which counts the reads of each of its tables.
struct Counted {
    inner: Shared,
    reads: Reads,
}

#[cfg(test)]
impl Counted {
    fn count(&self, table: &str) {
        let mut reads = self.reads.lock().unwrap();
        *reads.entry(table.to_owned()).or_default() += 1;
    }
}

#[cfg(test)]
impl StorageAdapter for Counted {
    fn capabilities(&self) -> Capabilities {
        self.inner.capabilities()
    }

    fn write(
        &mut self,
        table: &str,
        mode: WriteMode,
        data: BatchStream,
    ) -> Result<(), AdapterError> {
        self.inner.write(table, mode, data)
    }

    fn commit(&mut self) -> Result<VersionRef, AdapterError> {
        self.inner.commit()
    }

    fn pin_recipe(&self, table: &str, version: &VersionRef) -> Result<PinRecipe, AdapterError> {
        self.inner.pin_recipe(table, version)
    }

    fn read_at(&self, table: &str, version: &VersionRef) -> Result<BatchStream, AdapterError> {
        self.count(table);
        self.inner.read_at(table, version)
    }

    fn read_rows_at(
        &self,
        table: &str,
        version: &VersionRef,
        rows: &RowFilter,
    ) -> Result<BatchStream, AdapterError> {
        self.count(table);
        self.inner.read_rows_at(table, version, rows)
    }

    fn expire(&mut self, retention: &Retention) -> Result<(), AdapterError> {
        self.inner.expire(retention)
    }
}

/// A project on disk with `count` tables of each kind: of a keyed database source, of a source
/// with `raw = false` and of a files source.
struct Project {
    root: PathBuf,
    count: usize,
    world: World,
}

/// What one run did.
struct Done {
    result: Result<(), StepFailure>,
    /// The reads of each registry.
    reads: BTreeMap<String, usize>,
    /// The tables of its `load` journal lines.
    journal: Vec<String>,
    /// The columns the models read of the first table of the files source.
    columns: Vec<String>,
}

#[cfg(test)]
impl Project {
    fn new(count: usize) -> Self {
        let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!(
            "mergus-bounded-{:016x}",
            RealRandom::new().next_u64()
        ));
        let project = Self {
            root,
            count,
            world: World::new(&[]),
        };
        project.write("project.toml", "name = \"sales\"\n");
        let mut files = "kind = \"files\"\nlocation = \"data\"\n".to_owned();
        for at in 0..count {
            let off = ERP.replace("engine", "raw = false\nengine");
            project.write(&format!("sources/db{at}.toml"), ERP);
            project.write(&format!("sources/off{at}.toml"), &off);
            files.push_str(&format!(
                "\n[tables.f{at}]\npath = \"f{at}.csv\"\nformat = \"csv\"\nkey = \"id\"\n"
            ));
            project.write(&format!("data/f{at}.csv"), "id,amount\n1,10\n");
            for table in [
                format!("db{at}__sales"),
                format!("off{at}__sales"),
                format!("exports__f{at}"),
            ] {
                let raw = quote_qualified(&["raw", &table]);
                let query = sql!("SELECT * FROM {raw}", raw);
                project.write(&format!("models/m_{table}.sql"), query.as_str());
            }
        }
        project.write("sources/exports.toml", &files);
        project
    }

    fn write(&self, relative: &str, text: &str) {
        let path = self.root.join(relative);
        RealFileSystem
            .create_dir_all(path.parent().unwrap())
            .unwrap();
        RealFileSystem.write(&path, text.as_bytes()).unwrap();
    }

    fn read(&self) -> ReadProject {
        let parser = RealSqlParser::new();
        let ports = ReadPorts {
            files: &RealFileSystem,
            parser: &parser,
            python: None,
            database: None,
        };
        read_project(&ports, Path::new(&self.root)).unwrap()
    }

    // size: one run: its ports, its stores, its sources and its extractions, in order
    /// Runs the extractions of `project`, the database source `failing` cannot be read, and the
    /// run stops as `stop` says.
    fn run(&self, project: &ReadProject, stop: Stop) -> Done {
        let world = &self.world;
        let ports = InputPorts {
            database: &world.database,
            files: &RealFileSystem,
            clock: &world.clock,
            random: &world.random,
            environment: "dev",
        };
        let reads = Reads::default();
        let ops = Counted {
            inner: world.ops.clone(),
            reads: Arc::clone(&reads),
        };
        let left = match stop {
            Stop::Crash(left) => Some(Arc::new(AtomicUsize::new(left))),
            Stop::Never | Stop::After(_) => None,
        };
        world.raw.0.lock().unwrap().crash.clone_from(&left);
        world.ops.0.lock().unwrap().crash = left;
        let stores = InputStores {
            raw: Box::new(world.raw.clone()),
            ops: Box::new(ops),
            raw_version: world.raw.version(),
            ops_version: world.ops.version(),
            pii_key: None,
            witness: None,
        };
        let rows = [row(1, 10, Some(1)), row(2, 20, Some(2))];
        let mut attach = |_: &Source, care: &SourceCare| {
            let chunk = care.budget().chunk_rows.get();
            let describe = ["sale_id", "amount", "updated_at", "removed"];
            Ok(fixture::attach(
                &rows,
                Some(chunk),
                DEFAULT_OVERLAP,
                &describe,
            ))
        };
        let plan = world::plan(project, &BTreeSet::new());
        let inputs = RunInputs::with_stores(&ports, project, &plan, stores, &mut attach).unwrap();
        let extractions = inputs.extractions();
        assert_eq!(extractions.len(), 3 * self.count);
        let some = match stop {
            Stop::After(some) => some,
            Stop::Never | Stop::Crash(_) => extractions.len(),
        };
        let result = extractions
            .into_iter()
            .take(some)
            .try_for_each(|mut extraction| extraction(&CancelToken::new()));
        let name = |key: &str, row: &serde_json::Map<String, serde_json::Value>| {
            row[key].as_str().unwrap().to_owned()
        };
        Done {
            columns: world::column_names(&inputs.columns()["raw.exports__f0"]),
            result,
            reads: reads.lock().unwrap().clone(),
            journal: inputs
                .committed_loads()
                .iter()
                .map(|row| format!("{}__{}", name("source", row), name("table_name", row)))
                .collect(),
        }
    }

    /// Every table of the project, as `<source>__<table>`.
    fn tables(&self) -> Vec<(String, String)> {
        (0..self.count)
            .flat_map(|at| {
                [
                    (format!("db{at}"), "sales".to_owned()),
                    (format!("off{at}"), "sales".to_owned()),
                    ("exports".to_owned(), format!("f{at}")),
                ]
            })
            .collect()
    }
}

/// When a run stops.
#[derive(Clone, Copy)]
enum Stop {
    /// Once every table is loaded.
    Never,
    /// After this many tables, as a cancelled run does.
    After(usize),
    /// At the commit after this many of raw and ops, as a process that dies does.
    Crash(usize),
}

/// The reads of the registries and the commits of raw and ops of a run of `count` unchanged
/// tables of each kind, after `earlier` runs.
#[cfg(test)]
fn unchanged(count: usize, earlier: usize) -> (BTreeMap<String, usize>, usize, usize) {
    let project = Project::new(count);
    let read = project.read();
    for _ in 0..earlier {
        project.run(&read, Stop::Never).result.unwrap();
        project
            .world
            .clock
            .advance(std::time::Duration::from_secs(60));
    }
    let (raw, ops) = project.world.commits();
    let now = project.world.clock.now();
    let done = project.run(&read, Stop::Never);
    done.result.unwrap();
    let after = project.world.commits();
    // Every table has the row of this run, with the time it was checked at, in the registry
    // and in the journal (MG-REQ-0514, MG-REQ-1102.2).
    let version = project.world.ops.version().unwrap();
    for (source, table) in project.tables() {
        let loads = table_loads(&project.world.ops, &version, &source, &table).unwrap();
        assert_eq!(loads.ok.len(), earlier + 1, "{source}.{table}");
        let at = loads.ok_order.last().unwrap().0;
        assert!(
            i128::from(at) >= now.unix_nanos() / 1_000,
            "{source}.{table}"
        );
    }
    assert_eq!(done.journal.len(), 3 * count);
    RealFileSystem.remove_dir_all(&project.root).unwrap();
    (done.reads, after.0 - raw, after.1 - ops)
}

#[test]
fn mg_req_1355_work_grows_with_the_change_in_the_registries() {
    let (reads, raw, ops) = unchanged(2, 10);
    assert_eq!((raw, ops), (0, 1));
    assert!(reads.values().all(|reads| *reads == 1), "{reads:?}");
    assert_eq!(unchanged(8, 10), (reads.clone(), raw, ops));
    assert_eq!(unchanged(2, 100), (reads, raw, ops));
}

/// A run stopped before its last table still records those it checked (MG-REQ-1102.2).
#[test]
fn mg_req_1355_a_stopped_run_records_the_tables_it_checked() {
    let project = Project::new(1);
    let read = project.read();
    project.run(&read, Stop::Never).result.unwrap();
    let (raw, ops) = project.world.commits();
    let done = project.run(&read, Stop::After(2));
    done.result.unwrap();
    assert_eq!(project.world.commits(), (raw, ops + 1));
    assert_eq!(done.journal.len(), 2);
    let version = project.world.ops.version().unwrap();
    let recorded = project.tables().into_iter().filter(|(source, table)| {
        let loads = table_loads(&project.world.ops, &version, source, table).unwrap();
        loads.ok.len() == 2
    });
    let recorded: Vec<String> = recorded
        .map(|(source, table)| source + "__" + &table)
        .collect();
    assert_eq!(recorded, done.journal);
    RealFileSystem.remove_dir_all(&project.root).unwrap();
}

/// A run that dies at any commit of its loads leaves nothing to the next one but what it had
/// not loaded: no row is lost and no load is made twice.
#[test]
fn mg_req_1355_a_crash_before_the_last_commit_repeats_no_load() {
    let mut crashes = 0;
    for crash in 0..100 {
        let project = Project::new(2);
        let read = project.read();
        let ended = project.run(&read, Stop::Crash(crash)).result.is_ok();
        project.run(&read, Stop::Never).result.unwrap();
        let version = project.world.ops.version().unwrap();
        for (source, table) in project.tables() {
            if source.starts_with("off") {
                continue;
            }
            let name = format!("{source}__{table}");
            let rows = if source == "exports" { 1 } else { 2 };
            assert_eq!(project.world.raw.latest(&name).num_rows(), rows, "{name}");
            let changes = project.world.raw.latest(&format!("{name}__changes"));
            assert_eq!(changes.num_rows(), rows, "{name} after {crash} commits");
            let loads = table_loads(&project.world.ops, &version, &source, &table).unwrap();
            let ids: BTreeSet<String> = texts(&changes, "_load_id").into_iter().collect();
            assert!(ids.is_subset(&loads.ok), "{name} after {crash} commits");
        }
        let recorded = texts(&project.world.ops.latest(LOADS), "load_id");
        let distinct: BTreeSet<&String> = recorded.iter().collect();
        assert_eq!(recorded.len(), distinct.len(), "after {crash} commits");
        RealFileSystem.remove_dir_all(&project.root).unwrap();
        if ended {
            assert!(crashes > 4, "{crashes}");
            return;
        }
        crashes += 1;
    }
    panic!("no run ended");
}

/// The registry row of a load that changed raw is committed before the next table loads, so
/// that a run that dies leaves one load unfinished at most.
#[test]
fn mg_req_1355_a_load_that_changed_raw_is_recorded_at_once() {
    let project = Project::new(3);
    let read = project.read();
    let done = project.run(&read, Stop::Never);
    done.result.unwrap();
    // Those of the database sources and of the files; a source with `raw = false` changes none.
    let (_, ops) = project.world.commits();
    assert!(ops >= 6, "{ops} commits");
    assert_eq!(
        done.columns[..4],
        [
            "id BIGINT",
            "amount BIGINT",
            "_source_file VARCHAR",
            "_source_row BIGINT"
        ]
    );
    RealFileSystem.remove_dir_all(&project.root).unwrap();
}
