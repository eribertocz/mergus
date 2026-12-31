//! A project with a stored intermediate on a real DuckLake catalog, and its runs.

use mergus_contracts::Text;
use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use arrow::array::{ArrayRef, AsArray, Int64Array, RecordBatch};
use arrow::datatypes::Int64Type;
use arrow::ipc::reader::FileReader;
use arrow::ipc::writer::FileWriter;
use mergus_adapter_ducklake::STORE;
use mergus_cycle::{
    Executed, IntermediatePorts, Intermediates, ModelWork, ReadPorts, Run, RunError, StepContext,
    Work, plan_project, read_project,
};
use mergus_load::CatalogSecrets;
use mergus_plan::{Plan, PlanRequest, StepFailure, StoredTable};
use mergus_ports::real::{RealDatabase, RealEnvironment, RealFileSystem, RealSqlParser};
use mergus_ports::{
    CancelToken, Database, DatabaseConnection, DatabaseLocation, DuckLakeAccess, DuckLakeCatalog,
    Environment, FileSystem, PortError, Timestamp, sql,
};
use mergus_project::ReadProject;
use mergus_sim::{ClockFaults, SimClock, SimEnvironment, SimKeychain};

use crate::run_cycle::fixture::{ERP, cleared};

/// A project with a store outside it, and what its runs read and write through.
pub struct Store {
    pub dir: PathBuf,
    pub database: RealDatabase,
    pub clock: SimClock,
    /// How many times the raw table `base` reads was loaded.
    pub loads: Cell<u32>,
}

/// The work of a model whose result is the column `id` with these values.
struct Rows(Vec<i64>);

impl ModelWork for Rows {
    fn run(&self, context: &StepContext<'_>) -> Result<(), StepFailure> {
        let failed = |message: String| StepFailure {
            rule: None,
            name: context.model.to_owned(),
            code: None,
            message: Text::verbatim(message),
        };
        let column: ArrayRef = Arc::new(Int64Array::from(self.0.clone()));
        let batch = RecordBatch::try_from_iter([("id", column)])
            .map_err(|error| failed(error.to_string()))?;
        let target = RealFileSystem
            .create(context.output)
            .map_err(|error| failed(error.to_string()))?;
        FileWriter::try_new(target, &batch.schema())
            .and_then(|mut writer| {
                if batch.num_rows() > 0 {
                    writer.write(&batch)?;
                }
                writer.finish()
            })
            .map_err(|error| failed(error.to_string()))
    }
}

/// The works of `values`, by model.
pub fn works(values: &[(&str, &[i64])]) -> BTreeMap<String, Box<dyn ModelWork>> {
    let works = values.iter().map(|(model, ids)| {
        let work: Box<dyn ModelWork> = Box::new(Rows(ids.to_vec()));
        ((*model).to_owned(), work)
    });
    works.collect()
}

#[cfg(test)]
impl Store {
    /// A project of `base`, the stored `codes` that reads it and `doubled` that reads `codes`,
    /// with `store` as its store; `None` when the `ducklake` extension is missing.
    pub fn new() -> Option<Self> {
        let in_ci = RealEnvironment.var("CI").is_some();
        let database = RealDatabase::new(&RealEnvironment.cache_dir()?);
        let dir = crate::scratch::new_in(env!("CARGO_TARGET_TMPDIR"), "mergus-intermediate");
        let store = Self {
            dir,
            database,
            clock: SimClock::new(1, Timestamp::from_unix_nanos(1_000), ClockFaults::default()),
            loads: Cell::new(0),
        };
        let own = store.dir.join("store").display().to_string();
        let toml = format!("name = \"sales\"\n[warehouse]\nlocation = '{own}'\n");
        store.write("code/project.toml", &toml);
        store.write(
            "code/sources/sales.model.yaml",
            "pauta: 1\nname: raw.sales\nexternal: true\ncolumns: {id: int64, sale_id: int64}\n",
        );
        store.write(
            "code/models/base.model.yaml",
            "pauta: 1\nname: intermediate.base\ninputs: {sales: raw.sales}\n\
             code: {duckdb: base.sql}\ncolumns: {id: int64}\n",
        );
        store.write("code/models/base.sql", "SELECT sale_id AS id FROM sales");
        store.write(
            "code/models/codes.model.yaml",
            "pauta: 1\nname: intermediate.codes\ninputs: {base: intermediate.base}\n\
             code: {duckdb: codes.sql}\ncolumns: {id: int64}\n",
        );
        store.write("code/models/codes.sql", "SELECT id FROM base");
        store.write(
            "code/models/doubled.model.yaml",
            "pauta: 1\nname: intermediate.doubled\ninputs: {codes: intermediate.codes}\n\
             code: {duckdb: doubled.sql}\ncolumns: {id: int64}\n",
        );
        store.write("code/models/doubled.sql", "SELECT id * 2 AS id FROM codes");
        store.write("code/sources/erp.toml", ERP);
        RealFileSystem
            .create_dir_all(&store.dir.join("try"))
            .unwrap();
        match store.attach(&store.dir.join("try"), false) {
            Ok(_) => Some(store),
            Err(error) => {
                let missing = matches!(error, PortError::ExtensionUnavailable { .. });
                assert!(missing && !in_ci, "{error}");
                None
            }
        }
    }

    pub fn root(&self) -> PathBuf {
        self.dir.join("project")
    }

    /// Writes `text` to the file `relative` of the project.
    pub fn write(&self, relative: &str, text: &str) {
        let path = relative
            .split('/')
            .fold(self.root(), |path, part| path.join(part));
        RealFileSystem
            .create_dir_all(path.parent().unwrap())
            .unwrap();
        RealFileSystem.write(&path, text.as_bytes()).unwrap();
    }

    /// The catalog of a store in `directory`.
    pub fn catalog(directory: &Path) -> DuckLakeCatalog {
        DuckLakeCatalog {
            alias: STORE.to_owned(),
            metadata: format!("sqlite:{}", directory.join("catalog.sqlite").display()),
            data_path: format!("{}/", directory.join("data").display()),
            encrypted: false,
        }
    }

    /// A session on the catalog of the store in `directory`.
    pub fn attach(
        &self,
        directory: &Path,
        read_only: bool,
    ) -> Result<Box<dyn DatabaseConnection>, PortError> {
        let mut session = self.database.connect(&DatabaseLocation::InMemory)?;
        let access = DuckLakeAccess {
            read_only,
            snapshot: None,
        };
        session.attach_ducklake(&Self::catalog(directory), &access)?;
        Ok(session)
    }

    pub fn read(&self) -> ReadProject {
        let parser = RealSqlParser::new();
        let ports = ReadPorts {
            files: &RealFileSystem,
            parser: &parser,
            python: None,
            database: None,
        };
        read_project(&ports, &self.root()).unwrap()
    }

    /// The store of the project, seen from `environment`.
    pub fn open(&self, environment: &str) -> Intermediates<'_> {
        self.open_on(&self.database, environment)
    }

    /// [`Store::open`], through `database`.
    pub fn open_on<'a>(
        &'a self,
        database: &'a dyn Database,
        environment: &str,
    ) -> Intermediates<'a> {
        let (variables, keychain) = (
            SimEnvironment::new([] as [(&str, &str); 0], None),
            SimKeychain::new(),
        );
        let secrets = CatalogSecrets {
            environment: &variables,
            keychain: &keychain,
            clock: Arc::new(SimClock::new(
                1,
                Timestamp::from_unix_nanos(0),
                ClockFaults::default(),
            )),
            witness: None,
        };
        let ports = IntermediatePorts {
            database,
            files: &RealFileSystem,
            clock: &self.clock,
        };
        let project = self.read();
        let place = (project.root.as_path(), &project.configuration);
        Intermediates::open(ports, &secrets, place, environment).unwrap()
    }

    /// The tables the store holds, as `environment` sees them.
    pub fn stored(&self, environment: &str) -> BTreeMap<String, StoredTable> {
        self.open(environment).stored().unwrap()
    }

    /// The plan of every model in `environment`, made from the tables `stored`.
    pub fn plan(&self, environment: &str, stored: &BTreeMap<String, StoredTable>) -> Plan {
        let project = self.read();
        let names = project.models.iter().map(|m| m.options.name.clone());
        let mut request = PlanRequest::new("0.8.0", environment, names.collect());
        request.stored.clone_from(stored);
        let version = Some(self.loads.get().to_string());
        request.versions = BTreeMap::from([("raw.sales".to_owned(), version)]);
        plan_project(&project, &request, &BTreeSet::new()).unwrap()
    }

    /// Runs `plan` in `environment` with `works`.
    pub fn run(
        &self,
        environment: &str,
        plan: &Plan,
        works: BTreeMap<String, Box<dyn ModelWork>>,
    ) -> Result<Executed, RunError> {
        let work = self.dir.join("work");
        let run = Run::begin(&RealFileSystem, &work, "run1", CancelToken::new()).unwrap();
        let adopted = run.adopt(plan).unwrap();
        let mut work = Work {
            extractions: Vec::new(),
            raw_snapshot: None,
            models: self.open(environment).storing(plan, works),
            bytes_scanned: None,
        };
        let result = run.execute(&adopted, &cleared(), &mut work);
        drop(work);
        drop(run.finish(Ok(Executed::Cancelled)));
        result
    }

    /// The model, the environment and the time of writing, in microseconds, of each stored table.
    pub fn rows(&self) -> Vec<(String, String, i64)> {
        let mut session = self.attach(&self.dir.join("store"), true).unwrap();
        let query = sql!(
            "SELECT model, environment, epoch_us(written_at) \
                     FROM mergus_store.mergus.stored ORDER BY model"
        );
        let mut rows = Vec::new();
        for batch in session.query_arrow(&query, &[]).unwrap() {
            let (models, owners) = (batch.column(0), batch.column(1));
            for row in 0..batch.num_rows() {
                rows.push((
                    models.as_string::<i32>().value(row).to_owned(),
                    owners.as_string::<i32>().value(row).to_owned(),
                    batch.column(2).as_primitive::<Int64Type>().value(row),
                ));
            }
        }
        rows
    }

    /// The values `plan`, made from the tables `stored` of `store`, reads for the model `codes`.
    pub fn values(
        &self,
        store: &Intermediates<'_>,
        plan: &Plan,
        stored: &BTreeMap<String, StoredTable>,
    ) -> Vec<i64> {
        let wanted = BTreeSet::from(["intermediate.codes".to_owned()]);
        let files = store
            .stored_files(plan, stored, &wanted, &self.dir)
            .unwrap();
        assert_eq!(files.len(), 1, "{files:?}");
        let file = RealFileSystem.open(&files["intermediate.codes"]).unwrap();
        let reader = FileReader::try_new(file, None).unwrap();
        assert_eq!(reader.schema().field(0).name(), "id");
        let batches = reader.map(Result::unwrap);
        batches
            .flat_map(|batch| {
                batch
                    .column(0)
                    .as_primitive::<Int64Type>()
                    .values()
                    .to_vec()
            })
            .collect()
    }
}
