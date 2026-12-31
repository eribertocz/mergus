//! A small project of three `.sql` models in the simulated file system, run on the real
//! DuckDB in memory: `stg_orders`, then `orders_big` and `orders_count`, which read it.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use arrow::datatypes::{DataType, Field, Schema, SchemaRef};
use mergus_cycle::{
    InPlace, ModelWork, SqlInput, SqlRead, SqlWork, StepContext, Work, plan_project,
};
use mergus_plan::{Plan, PlanRequest, StepFailure};
use mergus_ports::real::RealDatabase;
use mergus_ports::{FileSystem, PortError, SeekRead, SqlText};
use mergus_project::ReadProject;
use mergus_sim::SimFileSystem;

pub use super::small_project::{at, cleared, end, fingerprint, project, read, root, work};

pub const STG: &str = "SELECT 1 AS id UNION ALL SELECT 2 AS id UNION ALL SELECT 3 AS id";
pub const BIG: &str = "SELECT id FROM stg_orders WHERE id > 1";
pub const COUNT: &str = "SELECT count(*) AS n FROM stg_orders";

/// The source `erp`, a DuckDB file declaring `sales`, keyed and incremental.
pub const ERP: &str = "kind = \"database\"\n\
engine = \"duckdb\"\n\
location = \"erp.duckdb\"\n\
\n\
[tables.sales]\n\
key = \"sale_id\"\n\
incremental = \"updated_at\"\n\
deletes = \"none\"\n";

/// The three models, with `count` as the SQL of `orders_count`.
#[cfg(test)]
pub fn orders(count: &str) -> SimFileSystem {
    project(&[
        ("code/project.toml", "name = \"sales\"\n"),
        (
            "code/models/stg_orders.model.yaml",
            "pauta: 1\nname: intermediate.stg_orders\ncode: {duckdb: stg_orders.sql}\n\
             columns: {id: int32}\n",
        ),
        ("code/models/stg_orders.sql", STG),
        (
            "code/models/orders_big.model.yaml",
            "pauta: 1\nname: intermediate.orders_big\n\
             inputs: {stg_orders: intermediate.stg_orders}\ncode: {duckdb: orders_big.sql}\n\
             columns: {id: int32}\n",
        ),
        ("code/models/orders_big.sql", BIG),
        (
            "code/models/orders_count.model.yaml",
            "pauta: 1\nname: intermediate.orders_count\n\
             inputs: {stg_orders: intermediate.stg_orders}\ncode: {duckdb: orders_count.sql}\n\
             columns: {\"n\": int64}\n",
        ),
        ("code/models/orders_count.sql", count),
    ])
}

/// The plan of every model of `project`, at most `max_parallel` at once.
#[cfg(test)]
pub fn plan(project: &ReadProject, available: &BTreeSet<String>, max_parallel: u32) -> Plan {
    let names = project
        .models
        .iter()
        .map(|model| model.options.name.clone())
        .collect();
    plan_of(project, available, max_parallel, names)
}

/// The plan of the models `names` of `project`, as [`plan`] makes that of every model.
#[cfg(test)]
pub fn plan_of(
    project: &ReadProject,
    available: &BTreeSet<String>,
    max_parallel: u32,
    names: BTreeSet<String>,
) -> Plan {
    let mut request = PlanRequest::new("0.4.0", "dev", names);
    request.max_parallel = max_parallel.try_into().unwrap();
    // Its environment has no store of its own: the results are those of the work folder.
    request.stores = false;
    // Before the first load of each raw table (MG-REQ-0711.1).
    request.versions = project
        .models
        .iter()
        .flat_map(|model| &model.inputs)
        .filter(|input| input.starts_with("raw."))
        .map(|input| (input.clone(), None))
        .collect();
    plan_project(project, &request, available).unwrap()
}

#[cfg(test)]
fn schema(name: &str, data_type: DataType) -> SchemaRef {
    Arc::new(Schema::new(vec![Field::new(name, data_type, true)]))
}

/// What the works of a run did, shared by them.
#[cfg(test)]
#[derive(Clone, Default)]
pub struct Log {
    pub events: Arc<Mutex<Vec<String>>>,
    running: Arc<AtomicUsize>,
    pub most_at_once: Arc<AtomicUsize>,
}

#[cfg(test)]
impl Log {
    pub fn push(&self, event: String) {
        self.events.lock().unwrap().push(event);
    }

    pub fn events(&self) -> Vec<String> {
        self.events.lock().unwrap().clone()
    }
}

/// A work that logs its start and end, and cancels the run after it ran when `cancels`.
#[cfg(test)]
pub struct Logged<'a> {
    inner: SqlWork<'a>,
    log: Log,
    cancels: bool,
}

#[cfg(test)]
impl ModelWork for Logged<'_> {
    fn run(&self, context: &StepContext<'_>) -> Result<(), StepFailure> {
        let now = self.log.running.fetch_add(1, Ordering::SeqCst) + 1;
        self.log.most_at_once.fetch_max(now, Ordering::SeqCst);
        self.log.push(format!("start {}", context.model));
        let result = self.inner.run(context);
        self.log.push(format!("end {}", context.model));
        self.log.running.fetch_sub(1, Ordering::SeqCst);
        if self.cancels {
            context.cancel.cancel();
        }
        result
    }
}

// size: one project, a file a line
/// The DuckDB work of each model of the fixture, logged; the model `cancelling` cancels the
/// run once it ran.
#[cfg(test)]
pub fn models<'a>(
    files: &'a dyn FileSystem,
    database: &'a RealDatabase,
    project: &ReadProject,
    log: &Log,
    cancelling: Option<&str>,
) -> Work<'a> {
    let stg = SqlInput {
        name: "intermediate.stg_orders".to_owned(),
        schema: schema("id", DataType::Int32),
        boundary: None,
    };
    let mut models: BTreeMap<String, Box<dyn ModelWork + 'a>> = BTreeMap::new();
    for model in &project.models {
        let name = model.options.name.as_str();
        let (inputs, output) = match name {
            "intermediate.stg_orders" => (Vec::new(), schema("id", DataType::Int32)),
            "intermediate.orders_big" | "intermediate.orders_same" => {
                (vec![stg.clone()], schema("id", DataType::Int32))
            }
            _ => (vec![stg.clone()], schema("n", DataType::Int64)),
        };
        let reads = inputs.iter().map(|input: &SqlInput| SqlRead {
            name: "stg_orders".to_owned(),
            table: input.name.clone(),
            columns: input.schema.clone(),
        });
        let reads = reads.collect();
        let inner = SqlWork {
            database,
            files,
            sql: SqlText::external(&model.code),
            shaped: None,
            path: None,
            personal: false,
            reads,
            catalogs: Vec::new(),
            in_place: InPlace::default(),
            inputs,
            output,
        };
        let logged = Logged {
            inner,
            log: log.clone(),
            cancels: cancelling == Some(name),
        };
        models.insert(name.to_owned(), Box::new(logged));
    }
    Work {
        extractions: Vec::new(),
        raw_snapshot: None,
        models,
        bytes_scanned: None,
    }
}

/// A real database for in-memory sessions; its extension cache is never used.
#[cfg(test)]
pub fn database() -> RealDatabase {
    RealDatabase::new(&PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("mergus-cycle-cache"))
}

/// Every path under `dir`, files and directories, sorted.
#[cfg(test)]
pub fn tree(files: &dyn FileSystem, dir: &Path) -> Vec<String> {
    let mut found = Vec::new();
    let mut pending = vec![dir.to_path_buf()];
    while let Some(next) = pending.pop() {
        let Ok(entries) = files.list_dir(&next) else {
            continue;
        };
        for entry in entries {
            let relative = entry.strip_prefix(root()).unwrap();
            let parts: Vec<String> = relative
                .components()
                .map(|part| part.as_os_str().to_string_lossy().into_owned())
                .collect();
            let shown = parts.join("/");
            found.push(shown);
            pending.push(entry);
        }
    }
    found.sort();
    found
}

/// The simulated file system, crashing once right after it renames a file named `file`.
#[cfg(test)]
pub struct CrashAfter<'a> {
    pub inner: &'a SimFileSystem,
    pub file: &'static str,
    pub armed: std::sync::atomic::AtomicBool,
}

#[cfg(test)]
impl FileSystem for CrashAfter<'_> {
    fn read(&self, path: &Path) -> Result<Vec<u8>, PortError> {
        self.inner.read(path)
    }

    fn open(&self, path: &Path) -> Result<Box<dyn SeekRead>, PortError> {
        self.inner.open(path)
    }

    fn create(&self, path: &Path) -> Result<Box<dyn std::io::Write + Send>, PortError> {
        self.inner.create(path)
    }

    fn write(&self, path: &Path, contents: &[u8]) -> Result<(), PortError> {
        self.inner.write(path, contents)
    }

    fn remove_file(&self, path: &Path) -> Result<(), PortError> {
        self.inner.remove_file(path)
    }

    fn remove_dir_all(&self, path: &Path) -> Result<(), PortError> {
        self.inner.remove_dir_all(path)
    }

    fn rename(&self, from: &Path, to: &Path) -> Result<(), PortError> {
        let named = to.file_name().is_some_and(|name| name == self.file);
        if named && self.armed.swap(false, Ordering::SeqCst) {
            self.inner.crash_after_next_rename();
        }
        self.inner.rename(from, to)
    }

    /// Crashes after the move of a candidate among the others when `file` is `candidates`.
    fn rename_dir(&self, from: &Path, to: &Path) -> Result<(), PortError> {
        let among = to
            .parent()
            .and_then(Path::file_name)
            .is_some_and(|name| name == self.file);
        if among && self.armed.swap(false, Ordering::SeqCst) {
            self.inner.crash_after_next_rename();
        }
        self.inner.rename_dir(from, to)
    }

    fn create_dir_all(&self, path: &Path) -> Result<(), PortError> {
        self.inner.create_dir_all(path)
    }

    fn list_dir(&self, path: &Path) -> Result<Vec<PathBuf>, PortError> {
        self.inner.list_dir(path)
    }

    fn exists(&self, path: &Path) -> Result<bool, PortError> {
        self.inner.exists(path)
    }
}
