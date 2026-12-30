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
use mergus_ports::real::{RealFileSystem, RealSqlParser};
use mergus_ports::{CancelToken, Clock, FileSystem};
use mergus_project::{ReadProject, Source};
use mergus_sim::WrittenModel;
use mergus_source::{DEFAULT_OVERLAP, SourceCare};

use crate::inputs::fixture::{self, row};
use crate::inputs::shared::Shared;
use crate::inputs::world::{self, ERP, World, texts};

/// The reads of each table of the registries.
type Reads = Arc<Mutex<BTreeMap<String, usize>>>;

/// The store in memory, which counts the reads of each of the tables of the registries.
struct Counted {
    inner: Shared,
    reads: Reads,
}

#[cfg(test)]
impl Counted {
    fn count(&self, table: &str) {
        if !table.starts_with("mergus.") {
            return;
        }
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

    fn discard(&mut self) -> Result<(), AdapterError> {
        self.inner.discard()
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
        let root = crate::scratch::new_in(env!("CARGO_TARGET_TMPDIR"), "mergus-bounded");
        let project = Self {
            root,
            count,
            world: World::new(&[]),
        };
        project.write("code/project.toml", "name = \"sales\"\n");
        let mut files = "kind = \"files\"\nlocation = \"data\"\n".to_owned();
        for at in 0..count {
            let named = |connection: &str| format!("{ERP}name = \"{connection}{at}_sales\"\n");
            let off = named("off").replace("engine", "raw = false\nengine");
            project.write(&format!("code/sources/db{at}.toml"), &named("db"));
            project.write(&format!("code/sources/off{at}.toml"), &off);
            files.push_str(&format!(
                "\n[tables.f{at}]\npath = \"f{at}.csv\"\nformat = \"csv\"\nkey = \"id\"\n"
            ));
            project.write(&format!("data/f{at}.csv"), "id,amount\n1,10\n");
            for table in [
                format!("db{at}_sales"),
                format!("off{at}_sales"),
                format!("f{at}"),
            ] {
                let raw = format!("raw.{table}");
                let (columns, code) = (["amount: int64"], "SELECT amount FROM loaded");
                let model = WrittenModel::sql(
                    &format!("intermediate.{table}"),
                    &[&format!("loaded: {raw}")],
                    &columns,
                    code,
                );
                for written in [WrittenModel::external(&raw, &columns), model] {
                    for (path, text) in written.files() {
                        project.write(&path, &text);
                    }
                }
            }
        }
        project.write("code/sources/exports.toml", &files);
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
        let store = Counted {
            inner: world.store.clone(),
            reads: Arc::clone(&reads),
        };
        let left = match stop {
            Stop::Crash(left) => Some(Arc::new(AtomicUsize::new(left))),
            Stop::Never | Stop::After(_) => None,
        };
        world.store.0.lock().unwrap().crash = left;
        let stores = InputStores {
            store: Box::new(store),
            version: world.store.version(),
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
            columns: world::column_names(&inputs.columns()["raw.f0"]),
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
    /// At the commit after this many, as a process that dies does.
    Crash(usize),
}

/// The reads of the registries and the commits of a run of `count` unchanged
/// tables of each kind, after `earlier` runs.
#[cfg(test)]
fn unchanged(count: usize, earlier: usize) -> (BTreeMap<String, usize>, usize) {
    let project = Project::new(count);
    let read = project.read();
    for _ in 0..earlier {
        project.run(&read, Stop::Never).result.unwrap();
        project
            .world
            .clock
            .advance(std::time::Duration::from_secs(60));
    }
    let before = project.world.commits();
    let now = project.world.clock.now();
    let done = project.run(&read, Stop::Never);
    done.result.unwrap();
    let after = project.world.commits();
    // Every table has its row of this run in the journal, and each one kept in the store its mark
    // too, with the time it was checked at (MG-REQ-0514, MG-REQ-1102.2).
    let version = project.world.store.version().unwrap();
    let tables = project.tables().into_iter();
    for (source, table) in tables.filter(|(source, _)| !source.starts_with("off")) {
        let loads = table_loads(&project.world.store, &version, &source, &table).unwrap();
        assert_eq!(loads.ok.len(), earlier + 1, "{source}.{table}");
        let at = loads.ok_order.last().unwrap().0;
        assert!(
            i128::from(at) >= now.unix_nanos() / 1_000,
            "{source}.{table}"
        );
    }
    assert_eq!(done.journal.len(), 3 * count);
    (done.reads, after - before)
}

#[test]
fn mg_req_1355_work_grows_with_the_change_in_the_registries() {
    let (reads, commits) = unchanged(2, 10);
    assert_eq!(commits, 1);
    assert!(reads.values().all(|reads| *reads == 1), "{reads:?}");
    assert_eq!(unchanged(8, 10), (reads.clone(), commits));
    assert_eq!(unchanged(2, 100), (reads, commits));
}

/// A run stopped before its last table still records those it checked (MG-REQ-1102.2).
#[test]
fn mg_req_1355_a_stopped_run_records_the_tables_it_checked() {
    let project = Project::new(1);
    let read = project.read();
    project.run(&read, Stop::Never).result.unwrap();
    let before = project.world.commits();
    let done = project.run(&read, Stop::After(2));
    done.result.unwrap();
    assert_eq!(project.world.commits(), before + 1);
    assert_eq!(done.journal.len(), 2);
    let version = project.world.store.version().unwrap();
    let recorded = project.tables().into_iter().filter(|(source, table)| {
        let loads = table_loads(&project.world.store, &version, source, table).unwrap();
        loads.ok.len() == 2
    });
    let recorded: Vec<String> = recorded
        .map(|(source, table)| source + "__" + &table)
        .collect();
    assert_eq!(recorded, done.journal);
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
        let version = project.world.store.version().unwrap();
        for (source, table) in project.tables() {
            if source.starts_with("off") {
                continue;
            }
            let table_name = |connection: &str| format!("raw.{connection}_{table}");
            let name = match source.as_str() {
                "exports" => format!("raw.{table}"),
                connection => table_name(connection),
            };
            let rows = if source == "exports" { 1 } else { 2 };
            assert_eq!(project.world.store.latest(&name).num_rows(), rows, "{name}");
            let changes = project.world.store.latest(&format!("{name}__changes"));
            assert_eq!(changes.num_rows(), rows, "{name} after {crash} commits");
            let loads = table_loads(&project.world.store, &version, &source, &table).unwrap();
            let ids: BTreeSet<String> = texts(&changes, "_load_id").into_iter().collect();
            assert!(ids.is_subset(&loads.ok), "{name} after {crash} commits");
        }
        let recorded = texts(&project.world.store.latest(LOADS), "load_id");
        let distinct: BTreeSet<&String> = recorded.iter().collect();
        assert_eq!(recorded.len(), distinct.len(), "after {crash} commits");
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
    let commits = project.world.commits();
    assert!(commits >= 6, "{commits} commits");
    assert_eq!(
        done.columns[..4],
        [
            "id BIGINT",
            "amount BIGINT",
            "_source_file VARCHAR",
            "_source_row BIGINT"
        ]
    );
}
