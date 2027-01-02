//! A project with stored results on a real DuckLake catalog.

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use arrow::array::{ArrayRef, AsArray, Int64Array, RecordBatch, RecordBatchIterator};
use arrow::datatypes::Int64Type;
use arrow::ipc::reader::FileReader;
use mergus_adapter::{StorageAdapter, WriteMode};
use mergus_adapter_ducklake::{Beside, DuckLakeAdapter, STORE, StoredRow};
use mergus_cycle::{ReadPorts, StoredResults, plan_project, read_project};
use mergus_load::CatalogSecrets;
use mergus_plan::{Plan, PlanRequest};
use mergus_ports::real::{RealDatabase, RealEnvironment, RealFileSystem, RealSqlParser};
use mergus_ports::{
    Clock, Database, DatabaseConnection, DatabaseLocation, DuckLakeAccess, DuckLakeCatalog,
    Environment, FileSystem, PortError, Timestamp,
};
use mergus_project::ReadProject;
use mergus_sim::{ClockFaults, SimClock, SimEnvironment, SimKeychain};

use crate::run_cycle::fixture::ERP;

/// A project with a store outside it, and what its runs read and write through.
pub struct Store {
    pub dir: PathBuf,
    pub database: RealDatabase,
    pub clock: SimClock,
    /// How many times the raw table `base` reads was loaded.
    pub loads: Cell<u32>,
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
            writer: None,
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

    /// The store of the project.
    pub fn open(&self) -> StoredResults<'_> {
        self.open_on(&self.database)
    }

    /// [`Store::open`], through `database`.
    pub fn open_on<'a>(&'a self, database: &'a dyn Database) -> StoredResults<'a> {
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
            writer: None,
        };
        let project = self.read();
        let place = (project.root.as_path(), &project.configuration);
        StoredResults::open((database, &RealFileSystem), &secrets, place).unwrap()
    }

    /// The fingerprint of each table that the store holds.
    pub fn stored(&self) -> BTreeMap<String, String> {
        self.open().stored().unwrap().fingerprints()
    }

    /// The plan of every model in `environment`, made from the tables `stored`.
    pub fn plan(&self, environment: &str, stored: &BTreeMap<String, String>) -> Plan {
        let project = self.read();
        let names = project.models.iter().map(|m| m.options.name.clone());
        let mut request = PlanRequest::new("0.8.0", environment, names.collect());
        request.stored.clone_from(stored);
        let version = Some(self.loads.get().to_string());
        request.versions = BTreeMap::from([("raw.sales".to_owned(), version)]);
        plan_project(&project, &request, &BTreeSet::new()).unwrap()
    }

    /// Stores the results `values` of `plan`, by model, as a publication of `environment` does.
    pub fn keep(&self, environment: &str, plan: &Plan, values: &[(&str, &[i64])]) {
        let place = self.dir.join("store");
        RealFileSystem.create_dir_all(&place).unwrap();
        let clock = Arc::new(SimClock::new(1, self.clock.now(), ClockFaults::default()));
        let mut store =
            DuckLakeAdapter::open(&self.database, &Self::catalog(&place), clock).unwrap();
        let mut beside = Beside::default();
        for (model, ids) in values {
            let steps = &plan.document().steps;
            let step = steps.iter().find(|step| step.model == *model).unwrap();
            let row = StoredRow {
                shape: String::new(),
                physical: plan.table(model).unwrap(),
                model: (*model).to_owned(),
                fingerprint: step.fingerprint.clone(),
                environment: environment.to_owned(),
                written_at: self.clock.now(),
            };
            let column: ArrayRef = Arc::new(Int64Array::from(ids.to_vec()));
            let batch = RecordBatch::try_from_iter([("id", column)]).unwrap();
            let schema = batch.schema();
            let batches = Box::new(RecordBatchIterator::new([Ok(batch)], schema));
            store
                .write(&row.table(), WriteMode::Replace, batches)
                .unwrap();
            beside.stored.push(row);
        }
        store.beside(beside);
        store.commit().unwrap();
    }

    /// The values `plan`, made from the tables `stored` of `store`, reads for the model `codes`.
    pub fn values(
        &self,
        store: &StoredResults<'_>,
        plan: &Plan,
        stored: &BTreeMap<String, String>,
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
