//! A project in the simulated file system, its store in memory, and the
//! source `erp` answered by the simulated `Database` port.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use arrow::array::{AsArray, RecordBatch};
use arrow::datatypes::{DataType, Field, Schema};
use mergus_cycle::{
    Executed, InPlace, ModelWork, ReadError, ReadPorts, Run, SqlWork, StepContext, plan_project,
    read_project,
};
use mergus_load::{Attach, InputPorts, InputStores, Loadable, RawLoads, RunInputs, Wanted};
use mergus_plan::{Cleared, Gate, GateCheck, GateInput, Plan, PlanRequest, StepFailure, evaluate};
use mergus_ports::real::{RealDatabase, RealSqlParser};
use mergus_ports::{FileSystem, ResultColumn, Timestamp, sql};
use mergus_project::{ReadProject, Source};
use mergus_security::PiiKey;
use mergus_sim::{ClockFaults, SimClock, SimFileSystem, SimRandom};
use mergus_source::{DEFAULT_OVERLAP, SourceCare};

use crate::inputs::fixture::{self, DAY_ONE, HOUR, row};
use crate::inputs::shared::Shared;

pub const ROOT: &str = "/p";

/// The source `erp`, a DuckDB file declaring `sales`, keyed and incremental.
pub const ERP: &str = "kind = \"database\"\n\
engine = \"duckdb\"\n\
location = \"erp.duckdb\"\n\
\n\
[tables.sales]\n\
key = \"sale_id\"\n\
incremental = \"updated_at\"\n\
deletes = \"none\"\n";

/// Every column of `erp.sales`.
pub const ALL: [&str; 4] = ["sale_id", "amount", "updated_at", "removed"];

/// What each probe saw: its model and the raw tables that existed when it started.
pub type Seen = Arc<Mutex<Vec<(String, Vec<String>)>>>;

/// The raw tables a probe looks for.
const LOOKED_FOR: [&str; 2] = ["raw.sales", "raw.seed__countries"];

#[cfg(test)]
pub fn root() -> &'static Path {
    Path::new(ROOT)
}

/// `relative`, separated by `/`, under the root.
#[cfg(test)]
pub fn at(relative: &str) -> PathBuf {
    relative
        .split('/')
        .fold(root().to_path_buf(), |path, part| path.join(part))
}

/// The project, its store and its ports.
#[cfg(test)]
pub struct World {
    pub files: SimFileSystem,
    pub database: RealDatabase,
    pub clock: SimClock,
    pub random: SimRandom,
    pub store: Shared,
}

#[cfg(test)]
impl World {
    /// A project of `files`, each relative to the root, with an empty store.
    pub fn new(files: &[(&str, &str)]) -> Self {
        let system = SimFileSystem::new();
        system.create_dir_all(root()).unwrap();
        for (path, text) in files {
            let path = at(path);
            system.create_dir_all(path.parent().unwrap()).unwrap();
            system.write(&path, text.as_bytes()).unwrap();
        }
        let cache = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("mergus-cycle-cache");
        Self {
            files: system,
            database: RealDatabase::new(&cache),
            clock: SimClock::new(
                1,
                Timestamp::from_unix_nanos(i128::from(DAY_ONE + 12 * HOUR) * 1_000),
                ClockFaults::default(),
            ),
            random: SimRandom::new(7),
            store: Shared::default(),
        }
    }

    /// Stage 1.
    pub fn read(&self) -> ReadProject {
        self.try_read().unwrap()
    }

    /// Stage 1, which may fail.
    pub fn try_read(&self) -> Result<ReadProject, ReadError> {
        let parser = RealSqlParser::new();
        let ports = ReadPorts {
            files: &self.files,
            parser: &parser,
            python: None,
            database: None,
        };
        read_project(&ports, root())
    }

    fn ports(&self) -> InputPorts<'_> {
        InputPorts {
            database: &self.database,
            files: &self.files,
            clock: &self.clock,
            random: &self.random,
            environment: "dev",
            work: root(),
        }
    }

    /// The loads of every table and seed of `project`, the source `erp` holding two rows.
    pub fn loads<'a>(&'a self, project: &'a ReadProject) -> RawLoads<'a> {
        let rows = [row(1, 10, Some(1)), row(2, 20, Some(2))];
        let attach = move |source: &Source, care: &SourceCare| {
            assert_eq!(source.name, "erp");
            let chunk = care.budget().chunk_rows.get();
            Ok(fixture::attach(&rows, Some(chunk), DEFAULT_OVERLAP, &ALL))
        };
        self.loads_with(project, Box::new(attach))
    }

    /// The loads of every table and seed of `project`, each source attached by `attach`.
    pub fn loads_with<'a>(
        &'a self,
        project: &'a ReadProject,
        attach: Box<Attach<'a>>,
    ) -> RawLoads<'a> {
        self.loads_keyed(project, None, attach)
    }

    /// [`World::loads_with`], whose decisions pseudonymize with `pii_key`.
    pub fn loads_keyed<'a>(
        &'a self,
        project: &'a ReadProject,
        pii_key: Option<PiiKey>,
        attach: Box<Attach<'a>>,
    ) -> RawLoads<'a> {
        let stores = InputStores {
            pii_key,
            ..self.stores()
        };
        self.loads_of(project, None, stores, attach)
    }

    /// The store of the loads, with nothing stopped.
    pub fn stores(&self) -> InputStores<'_> {
        InputStores {
            store: Box::new(self.store.clone()),
            version: self.store.version(),
            pii_key: None,
            witness: None,
            stopped: BTreeMap::new(),
        }
    }

    /// The loads that go on with those of a run that began at `since`, through `stores`.
    pub fn loads_of<'a>(
        &'a self,
        project: &'a ReadProject,
        since: Option<Timestamp>,
        stores: InputStores<'a>,
        attach: Box<Attach<'a>>,
    ) -> RawLoads<'a> {
        let every = Wanted {
            since,
            ..Wanted::default()
        };
        RawLoads::with_stores(&self.ports(), loadable(project), every, stores, attach).unwrap()
    }

    /// The inputs of `plan`, whose store was never written.
    pub fn inputs<'a>(&'a self, project: &'a ReadProject, plan: &Plan) -> RunInputs<'a> {
        let mut attach = |source: &Source, _: &SourceCare| panic!("{} is attached", source.name);
        self.inputs_with(project, plan, &mut attach)
    }

    /// The inputs of `plan`, whose store was never written, each source read in place attached by
    /// `attach`.
    pub fn inputs_with<'a>(
        &'a self,
        project: &'a ReadProject,
        plan: &Plan,
        attach: &mut Attach<'_>,
    ) -> RunInputs<'a> {
        RunInputs::as_loaded(&self.ports(), project, plan, None, attach).unwrap()
    }

    /// Reads the project and loads every table and seed of it.
    pub fn extract(&self) {
        self.try_extract().unwrap();
    }

    /// [`World::extract`], returning the first failure.
    pub fn try_extract(&self) -> Result<(), StepFailure> {
        let project = self.read();
        run_all(&self.loads(&project))
    }

    /// Writes `bytes` to the file `relative` of the project.
    pub fn write(&self, relative: &str, bytes: &[u8]) {
        let path = at(relative);
        self.files.create_dir_all(path.parent().unwrap()).unwrap();
        self.files.write(&path, bytes).unwrap();
    }

    /// The commits of the store.
    pub fn commits(&self) -> usize {
        self.store.commits()
    }

    /// A [`Probe`] for each model of `project`, recording into `seen`.
    pub fn probes<'a>(
        &'a self,
        project: &ReadProject,
        seen: &Seen,
    ) -> BTreeMap<String, Box<dyn ModelWork + 'a>> {
        project
            .models
            .iter()
            .map(|model| {
                let probe = Probe {
                    store: self.store.clone(),
                    seen: Arc::clone(seen),
                    inner: SqlWork {
                        database: &self.database,
                        files: &self.files,
                        sql: sql!("SELECT 1 AS id"),
                        shaped: None,
                        path: None,
                        personal: false,
                        reads: Vec::new(),
                        inputs: Vec::new(),
                        catalogs: Vec::new(),
                        in_place: InPlace::default(),
                        output: Arc::new(Schema::new(vec![Field::new(
                            "id",
                            DataType::Int32,
                            true,
                        )])),
                    },
                };
                let work: Box<dyn ModelWork + 'a> = Box::new(probe);
                (model.options.name.clone(), work)
            })
            .collect()
    }
}

/// What the loads read of `project`.
#[cfg(test)]
pub fn loadable(project: &ReadProject) -> Loadable<'_> {
    Loadable {
        root: &project.root,
        configuration: &project.configuration,
        seeds: &project.seeds.seeds,
    }
}

/// Runs every extraction of `loads` and ends them; the first failure.
#[cfg(test)]
pub fn run_all(loads: &RawLoads<'_>) -> Result<(), StepFailure> {
    let mut extractions = loads.extractions().into_iter();
    let ended = extractions.try_for_each(|mut it| it.run(&mergus_ports::CancelToken::new()));
    loads.end(None).unwrap();
    ended
}

/// A work that records which raw tables exist when it starts, then runs `inner`.
#[cfg(test)]
pub struct Probe<'a> {
    store: Shared,
    seen: Seen,
    inner: SqlWork<'a>,
}

#[cfg(test)]
impl Probe<'_> {
    /// What the probe of `model` records when it sees `tables`.
    pub fn saw(model: &str, tables: &[&str]) -> (String, Vec<String>) {
        let tables = tables.iter().map(|table| (*table).to_owned()).collect();
        (model.to_owned(), tables)
    }
}

#[cfg(test)]
impl ModelWork for Probe<'_> {
    fn run(&self, context: &StepContext<'_>) -> Result<(), StepFailure> {
        let found = LOOKED_FOR
            .iter()
            .filter(|table| self.store.has(table))
            .map(|table| (*table).to_owned())
            .collect();
        self.seen
            .lock()
            .unwrap()
            .push((context.model.to_owned(), found));
        self.inner.run(context)
    }
}

/// The plan of every model of `project`.
#[cfg(test)]
pub fn plan(project: &ReadProject, available: &BTreeSet<String>) -> Plan {
    plan_with(project, available, None)
}

/// The plan of every model of `project`, `token` being the raw token of each raw table
/// (MG-REQ-0711.1): `None` before the first load.
#[cfg(test)]
pub fn plan_with(project: &ReadProject, available: &BTreeSet<String>, token: Option<&str>) -> Plan {
    let names = project
        .models
        .iter()
        .map(|model| model.options.name.clone())
        .collect();
    let mut request = PlanRequest::new("0.4.0", "dev", names);
    request.versions = project
        .models
        .iter()
        .flat_map(|model| &model.inputs)
        .filter(|input| input.starts_with("raw."))
        .map(|input| (input.clone(), token.map(str::to_owned)))
        .collect();
    // A result in work is enough: no store holds one here.
    plan_project(project, &request, available).unwrap()
}

/// Stage 4 with every gate but credentials waiting for a later phase.
#[cfg(test)]
pub fn cleared() -> Cleared {
    let checks = Gate::ALL
        .into_iter()
        .filter(|gate| *gate != Gate::Credentials)
        .map(|gate| {
            let phase = "9.0".to_owned();
            (gate, GateCheck::NotApplicable { phase })
        })
        .collect();
    let input = GateInput {
        checks,
        required: Vec::new(),
        existence: BTreeMap::new(),
    };
    evaluate(&input).unwrap().clear().unwrap()
}

/// Finalizes `run`, checking that the finalizer did not fail.
#[cfg(test)]
pub fn end(run: Run<'_>) {
    let report = run.finish(Ok(Executed::Cancelled));
    assert!(report.warnings.is_empty(), "{:?}", report.warnings);
}

/// Each column as `name TYPE`.
#[cfg(test)]
pub fn column_names(columns: &[ResultColumn]) -> Vec<String> {
    columns
        .iter()
        .map(|column| format!("{} {}", column.name, column.data_type))
        .collect()
}

/// The values of the text column `name` of `batch`.
#[cfg(test)]
pub fn texts(batch: &RecordBatch, name: &str) -> Vec<String> {
    let column =
        arrow::compute::cast(batch.column_by_name(name).unwrap(), &DataType::Utf8).unwrap();
    column
        .as_string::<i32>()
        .iter()
        .map(|value| value.unwrap().to_owned())
        .collect()
}
