// size: one harness: a whole project on a real store, and what its publications share
//! MG-REQ-0719: whole publications of a small project through [`publish_run`], from its files to
//! its manifest, in a real DuckLake. The tests return at once when the extension cannot be
//! downloaded, except in CI (`CI` set), where that fails them.

use mergus_contracts::Told;

#[cfg(test)]
mod current;
#[cfg(test)]
mod metrics;
#[cfg(test)]
mod prod;
#[cfg(test)]
mod results;
#[cfg(test)]
mod stored;
#[cfg(test)]
mod tables;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use arrow::array::AsArray as _;
use arrow::datatypes::{Int32Type, SchemaRef};
use mergus_contracts::generated::mergus_manifest_v1::{MergusManifest, Table};
use mergus_contracts::generated::mergus_plan_v1::Step;
use mergus_cycle::{
    CyclePorts, Executed, InPlace, ModelWork, ProjectView, Run, SqlWork, Work, judge_results,
    plan_project, reused, shares_prod_gold,
};
use mergus_plan::{Plan, PlanRequest};
use mergus_ports::real::{
    RealClock, RealDatabase, RealEnvironment, RealFileSystem, RealRandom, RealSqlParser,
};
use mergus_ports::{
    CancelToken, Database, DatabaseLocation, DuckLakeCatalog, Environment, FileSystem, PortError,
    Process, ProcessCommand, ProcessOutput, Random, SqlText,
};
use mergus_project::{Configuration, Effective, Origin, ReadProject, Setting};
use mergus_publish::{
    MonitorHistory, PublishError, PublishTarget, Published, QualityRecord, QualityRecorder,
    ResultPorts, RunPublication, StageTests, Stores, TestPlan, publication_target, publish_run,
    store_results,
};
use mergus_sim::{SimEnvironment, SimFileSystem, SimKeychain};
use serde_json::{Value, json};

use crate::small_project::{at, cleared, end, project, read, work};
use crate::stores::own_store;

const PROD: &str = "prod";
/// An environment whose store is its own.
const OWN: &str = "dev-own";
/// An environment that publishes in the store of `prod`.
const SHARED: &str = "staging";

/// The Menura of the tests: it prints these integrity checks, and finds these errors in a
/// schema.
struct Menura(Vec<Value>, Vec<Value>);

#[cfg(test)]
impl Process for Menura {
    fn run(&self, command: &ProcessCommand) -> Result<ProcessOutput, PortError> {
        // Each file it is given has a path.
        assert!(command.args.iter().all(|it| !it.is_empty()), "{command:?}");
        let document = if command.args[0] == "integrity-checks" {
            json!({
                "contract": "menura.integrity_checks", "contract_version": "1.5.0",
                "model_hash": "0".repeat(64), "dialect": "duckdb", "checks": self.0,
            })
        } else {
            json!({
                "contract": "menura.validation_report", "contract_version": "1.2.0",
                "errors": self.1, "warnings": [],
            })
        };
        Ok(ProcessOutput {
            code: Some(0),
            stdout: document.to_string().into_bytes(),
            stderr: Vec::new(),
        })
    }
}

/// Keeps the tests and the integrity checks that ended, and the samples of failing rows; and the
/// columns whose profile was taken.
#[derive(Default)]
struct Recorded(Mutex<Vec<String>>, Mutex<Vec<String>>);

#[cfg(test)]
impl QualityRecorder for Recorded {
    fn record(&self, record: QualityRecord<'_>) -> Result<(), mergus_contracts::Text> {
        let kept = match record {
            QualityRecord::Test(it) => format!("{} {} {}", it.model, it.test, it.failing_rows),
            QualityRecord::Integrity(it) => {
                format!("{} {} {}", it.check_id, it.status.name(), it.failing_rows)
            }
            QualityRecord::FailingRows { model, rows, .. } => {
                format!("{model}: {} rows sampled", rows.len())
            }
            QualityRecord::Profile(it) => {
                let profile = format!("{}.{}", it.model, it.column);
                self.1.lock().unwrap().push(profile);
                return Ok(());
            }
            QualityRecord::Monitor(_) => return Ok(()),
        };
        self.0.lock().unwrap().push(kept);
        Ok(())
    }

    fn history(&self, _: &str) -> MonitorHistory {
        MonitorHistory::default()
    }
}

/// A project, the folder of the store of `prod`, and what Menura generates.
struct Lake {
    gold: PathBuf,
    database: RealDatabase,
    files: SimFileSystem,
    menura: Menura,
    /// Each column whose profile the last run took.
    profiled: Mutex<Vec<String>>,
}

/// A run whose stage 5 ended.
struct Computed<'l> {
    run: Run<'l>,
    /// The configuration of every environment.
    every: Configuration,
    read: ReadProject,
    /// The manifest of `prod`, for another environment.
    prod: Option<MergusManifest>,
    plan: Plan,
    target: PublishTarget,
}

#[cfg(test)]
impl Lake {
    /// The project of `test` with `files`; `None` without DuckLake.
    fn new(test: &str, files: &[(&str, &str)]) -> Option<Self> {
        let in_ci = RealEnvironment.var("CI").is_some();
        let Some(cache) = RealEnvironment.cache_dir() else {
            assert!(!in_ci, "no user cache directory in CI");
            return None;
        };
        let dir = crate::scratch::new_in(env!("CARGO_TARGET_TMPDIR"), &["lake-", test].concat());
        let (gold, own) = (dir.join("gold"), dir.join("own"));
        RealFileSystem.create_dir_all(&own.join("data")).unwrap();
        RealFileSystem.create_dir_all(&gold.join("data")).unwrap();
        let database = RealDatabase::new(&cache);
        let mut connection = database.connect(&DatabaseLocation::InMemory).unwrap();
        let probe = DuckLakeCatalog {
            alias: "probe".to_owned(),
            metadata: format!("sqlite:{}", dir.join("probe.sqlite").display()),
            data_path: format!("{}/", dir.display()),
            encrypted: false,
            writer: None,
        };
        match connection.attach_ducklake(&probe, &mergus_ports::DuckLakeAccess::default()) {
            Ok(()) => {}
            Err(error @ PortError::ExtensionUnavailable { .. }) => {
                assert!(!in_ci, "an extension is unavailable in CI: {error}");
                return None;
            }
            Err(error) => panic!("{error}"),
        }
        let place = |path: &Path| path.display().to_string().replace('\\', "/");
        let toml = format!(
            "name = \"shop\"\n[warehouse]\nlocation = \"{0}\"\n\
             [environments.{OWN}]\nwarehouse = {{ location = \"{1}\" }}\n\
             [environments.{SHARED}]\nwarehouse = {{ location = \"{0}\" }}\n",
            place(&gold),
            place(&own)
        );
        let system = project(files);
        let lake = Self {
            gold,
            database,
            files: system,
            menura: Menura(Vec::new(), Vec::new()),
            profiled: Mutex::default(),
        };
        lake.write("code/project.toml", &toml);
        lake.write("code/ossie/latest", "shop.yaml");
        lake.write("code/ossie/shop.yaml", "model: shop\n");
        Some(lake)
    }

    /// The ids that a reader finds in the store of `prod` by the name of `model`.
    fn named(&self, model: &str) -> Vec<i32> {
        self.named_by(PROD, model).unwrap()
    }

    /// As [`Lake::named`], in the store of `environment`; `None` when nothing has the name there.
    fn named_by(&self, environment: &str, model: &str) -> Option<Vec<i32>> {
        let mut session = self.database.connect(&DatabaseLocation::InMemory).unwrap();
        let store = self.stores(&self.read(environment)).own.catalog;
        let access = mergus_ports::DuckLakeAccess::default();
        session.attach_ducklake(&store, &access).unwrap();
        // `gold.sales.a` is the table `sales.a` of the schema `gold`.
        let (schema, name) = model.split_once('.').unwrap();
        let table = mergus_ports::quote_qualified(&[&store.alias, schema, name]);
        let query = mergus_ports::sql!("SELECT id FROM {table}", table);
        let rows = session.query_arrow(&query, &[]).ok()?;
        let ids = rows
            .iter()
            .map(|batch| batch.column(0).as_primitive::<Int32Type>().values());
        Some(ids.flat_map(|ids| ids.iter().copied()).collect())
    }

    /// Whose result of `model` the store of `prod` has, which from now on is of other data;
    /// with whether it was so already.
    fn stored_by(&self, model: &str) -> Vec<(String, bool)> {
        let mut session = self.database.connect(&DatabaseLocation::InMemory).unwrap();
        let store = own_store(&self.read(PROD)).own.catalog;
        let access = mergus_ports::DuckLakeAccess::default();
        session.attach_ducklake(&store, &access).unwrap();
        let table = mergus_ports::quote_qualified(&[&store.alias, "mergus", "stored"]);
        let query = mergus_ports::sql!(
            "SELECT environment, fingerprint FROM {table} WHERE model = ?",
            table
        );
        let model = [mergus_ports::SqlValue::Text(model.to_owned())];
        let rows = session.query_arrow(&query, &model).unwrap();
        let change = mergus_ports::sql!(
            "UPDATE {table} SET fingerprint = 'other' WHERE model = ?",
            table
        );
        session.execute(&change, &model).unwrap();
        let mut found = Vec::new();
        for batch in &rows {
            let [owners, prints] = [0, 1].map(|index| batch.column(index).as_string::<i32>());
            let each = owners.iter().zip(prints).map(|(owner, print)| {
                let owner = owner.unwrap().to_owned();
                (owner, print == Some("other"))
            });
            found.extend(each);
        }
        found
    }

    /// What the store of `prod` says that each result of `model` promises to who reads it.
    fn shapes(&self, model: &str) -> Vec<String> {
        let mut session = self.database.connect(&DatabaseLocation::InMemory).unwrap();
        let store = own_store(&self.read(PROD)).own.catalog;
        let access = mergus_ports::DuckLakeAccess::default();
        session.attach_ducklake(&store, &access).unwrap();
        let table = mergus_ports::quote_qualified(&[&store.alias, "mergus", "stored"]);
        let query = mergus_ports::sql!("SELECT shape FROM {table} WHERE model = ?", table);
        let model = [mergus_ports::SqlValue::Text(model.to_owned())];
        let rows = session.query_arrow(&query, &model).unwrap();
        let shapes = rows.iter().flat_map(|it| it.column(0).as_string::<i32>());
        shapes.map(|it| it.unwrap().to_owned()).collect()
    }

    /// Loads the one row of `raw.o` in the store of `prod`, with the id 7.
    fn load(&self) {
        let mut session = self.database.connect(&DatabaseLocation::InMemory).unwrap();
        let store = own_store(&self.read(PROD)).own.catalog;
        let access = mergus_ports::DuckLakeAccess::default();
        session.attach_ducklake(&store, &access).unwrap();
        let schema = mergus_ports::quote_qualified(&[&store.alias, "raw"]);
        for statement in [
            mergus_ports::sql!("CREATE SCHEMA IF NOT EXISTS {schema}", schema = &schema),
            mergus_ports::sql!(
                "CREATE TABLE {schema}.o AS SELECT 7::INTEGER AS id, 'x' AS other",
                schema = &schema
            ),
        ] {
            session.execute(&statement, &[]).unwrap();
        }
    }

    fn write(&self, path: &str, text: &str) {
        let path = at(path);
        self.files.create_dir_all(path.parent().unwrap()).unwrap();
        self.files.write(&path, text.as_bytes()).unwrap();
    }

    fn remove(&self, path: &str) {
        self.files.remove_file(&at(path)).unwrap();
    }

    /// The project as `environment` sees it.
    fn read(&self, environment: &str) -> ReadProject {
        let mut project = read(&self.files);
        // The day of each row of `a` is its period, which a declaration says with `parts`.
        let models = project.models.iter_mut();
        for model in models.filter(|model| model.options.name == "gold.sales.a") {
            let by = Effective::Single(Setting {
                value: "date_trunc('day', at)".into(),
                origin: Origin::Default,
            });
            model.options.options.insert("partition_by".to_owned(), by);
        }
        project.configuration = project.configuration.for_environment(environment).unwrap();
        project
    }

    /// The stores of a run of `read`: its own and, when it is another, that of `prod`.
    fn stores(&self, read: &ReadProject) -> Stores {
        let mut stores = own_store(read);
        let prod = own_store(&self.read(PROD));
        stores.prod = (stores.own != prod.own).then_some(prod.own);
        stores.prod_warehouse = prod.prod_warehouse;
        stores
    }

    /// The manifest of `prod` that a run in `environment` reuses.
    fn prod(&self, environment: &str) -> Option<MergusManifest> {
        let ports = CyclePorts {
            files: &self.files,
            environment: &SimEnvironment::new([("PATH", "/usr/bin")], None),
            keychain: &SimKeychain::new(),
            clock: &RealClock::new(),
            adapter_clock: Arc::new(RealClock::new()),
            random: &RealRandom::new(),
            sql_parser: &RealSqlParser::new(),
            database: Some(&self.database),
            witness: None,
            env: environment,
            writer: None,
        };
        let view = ProjectView::of(&ports, read(&self.files)).unwrap();
        let reuse = reused(&ports, &view).unwrap()?;
        Some(reuse.prod().clone())
    }

    /// The plan of the models `selected` of `read` in `environment`, which reuses the tables of
    /// `prod` when there are some; every model when `selected` is empty.
    fn plan(
        &self,
        read: &ReadProject,
        available: &BTreeSet<String>,
        (environment, selected): (&str, &[&str]),
        prod: Option<&MergusManifest>,
    ) -> Plan {
        let all = read.models.iter().map(|model| model.options.name.as_str());
        let names = all.filter(|name| selected.is_empty() || selected.contains(name));
        let names = names.map(str::to_owned).collect();
        let mut request = PlanRequest::new("0.4.0", environment, names);
        let loaded = ("raw.o".to_owned(), Some("loaded".to_owned()));
        request.versions.extend([loaded]);
        if let Some(prod) = prod {
            request.reuse = definitions(prod);
        }
        plan_project(read, &request, available).unwrap()
    }

    /// The columns of the rows of `sql`.
    fn columns(&self, sql: &SqlText) -> SchemaRef {
        let mut connection = self.database.connect(&DatabaseLocation::InMemory).unwrap();
        connection.query_arrow(sql, &[]).unwrap()[0].schema()
    }

    /// The work of each model of `read`, which gives one row with the id 1 for each table it reads.
    fn work(&self, read: &ReadProject) -> Work<'_> {
        let mut models: BTreeMap<String, Box<dyn ModelWork + '_>> = BTreeMap::new();
        for model in &read.models {
            // What a model in Python gives: nothing here runs its code.
            let sql = model.declaration.code_of("duckdb").map(|_| &*model.code);
            let mut sql = SqlText::external(sql.unwrap_or("SELECT 1 AS id"));
            let inputs = model.declaration.inputs.iter();
            let given = inputs.map(|input| {
                let name = mergus_ports::quote_identifier(&input.local);
                mergus_ports::sql!("{name} AS (SELECT 1::INTEGER AS id)", name)
            });
            let given: Vec<SqlText> = given.collect();
            if !given.is_empty() {
                let given = SqlText::join(given, &mergus_ports::sql!(", "));
                sql = mergus_ports::sql!("WITH {given} {sql}", given, sql);
            }
            let work = SqlWork {
                database: &self.database,
                files: &self.files,
                shaped: None,
                path: None,
                personal: false,
                reads: Vec::new(),
                catalogs: Vec::new(),
                in_place: InPlace::default(),
                inputs: Vec::new(),
                output: self.columns(&sql),
                sql,
            };
            models.insert(model.options.name.clone(), Box::new(work));
        }
        Work {
            raw_snapshot: None,
            models,
            bytes_scanned: None,
        }
    }

    /// Runs the models `selected` in `environment` up to stage 5, as the run `id`.
    fn compute(&self, id: &str, environment: &str, selected: &[&str]) -> Computed<'_> {
        let every = read(&self.files).configuration;
        let read = self.read(environment);
        let prod = self.prod(environment);
        let run = Run::begin(&self.files, work(), id, CancelToken::new()).unwrap();
        let of = (environment, selected);
        let plan = self.plan(&read, run.available(), of, prod.as_ref());
        let target = publication_target(&self.files, &read, self.stores(&read))
            .unwrap()
            .unwrap();
        let tests = TestPlan::read(&self.files, &read, Some(&target), environment).unwrap();
        let tests = StageTests::new(self.ports(), &read, &plan, &tests).unwrap();
        let adopted = run.adopt(&plan).unwrap().with_tests(&tests);
        let ended = run.execute(&adopted, &cleared(), &mut self.work(&read));
        assert!(matches!(ended, Ok(Executed::Finished { .. })), "{ended:?}");
        Computed {
            run,
            every,
            read,
            prod,
            plan,
            target,
        }
    }

    /// Runs and publishes the models `selected` in `environment`, as the run `id`; returns what
    /// was recorded too.
    fn try_publish(
        &self,
        id: &str,
        environment: &str,
        selected: &[&str],
    ) -> (Result<Option<Published>, PublishError>, Vec<String>) {
        let publishes = |publication: &RunPublication<'_>, of: &Computed<'_>| {
            publish_run(publication, &of.read, &of.plan, &of.target)
        };
        self.after((id, environment), selected, &CancelToken::new(), publishes)
    }

    /// Runs `model` alone in `environment`, as the run `id`, and stores its result without a
    /// publication, `cancelled` or not.
    fn store(&self, id: &str, environment: &str, model: &str, cancelled: bool) {
        let cancel = CancelToken::new();
        if cancelled {
            cancel.cancel();
        }
        let stores = |publication: &RunPublication<'_>, of: &Computed<'_>| {
            let store = &of.target.stores.own.catalog;
            store_results(publication, (&of.read, &of.plan), ("the store", store))
        };
        let (stored, _) = self.after((id, environment), &[model], &cancel, stores);
        stored.unwrap();
    }

    /// What `ends` gives for the run `id` of the models `selected` in `environment`, after its
    /// stage 5, and what was recorded.
    fn after<T>(
        &self,
        (id, environment): (&str, &str),
        selected: &[&str],
        cancel: &CancelToken,
        ends: impl FnOnce(&RunPublication<'_>, &Computed<'_>) -> T,
    ) -> (T, Vec<String>) {
        let of = self.compute(id, environment, selected);
        let (recorded, random) = (Recorded::default(), RealRandom::new());
        let publication = RunPublication {
            files: &self.files,
            database: &self.database,
            parser: &RealSqlParser::new(),
            process: &self.menura,
            environment_variables: &SimEnvironment::new([("PATH", "/usr/bin")], None),
            clock: &RealClock::new(),
            adapter_clock: Arc::new(RealClock::new()),
            random: &random,
            cancel,
            run_id: &format!("{:032x}", random.next_u64() | 1),
            environment,
            prod: of.prod.as_ref(),
            shares_prod: shares_prod_gold(&of.every, environment),
            source_commit: None,
            mergus_version: "0.4.0",
            work: work(),
            scratch: of.run.scratch(),
            witness: None,
            quality: &recorded,
            pii_key: None,
            force_schema: None,
            lease: None,
            breaches: &BTreeMap::new(),
            older: &BTreeMap::new(),
            accepted: &std::collections::BTreeSet::new(),
            extracted: &BTreeMap::new(),
            named: &results(&of.run, &of.plan),
            judge: &|judged| {
                judge_results(&self.files, work(), (id, of.run.scratch()), judged)
                    .map_err(|error| error.text())
            },
        };
        let ended = ends(&publication, &of);
        end(of.run);
        *self.profiled.lock().unwrap() = recorded.1.into_inner().unwrap();
        (ended, recorded.0.into_inner().unwrap())
    }

    /// As [`Self::try_publish`], for a publication that must not fail nor omit a check.
    fn publish(&self, id: &str, environment: &str, selected: &[&str]) -> Vec<String> {
        let (published, recorded) = self.try_publish(id, environment, selected);
        let published = published.unwrap().unwrap();
        assert!(published.omitted.is_empty(), "{:?}", published.omitted);
        recorded
    }

    /// What the tests of the results of stage 5 run through.
    fn ports(&self) -> ResultPorts<'_> {
        static CLOCK: std::sync::LazyLock<RealClock> = std::sync::LazyLock::new(RealClock::new);
        static PARSER: std::sync::LazyLock<RealSqlParser> =
            std::sync::LazyLock::new(RealSqlParser::new);
        ResultPorts {
            files: &self.files,
            database: &self.database,
            parser: &*PARSER,
            clock: &*CLOCK,
            pii_key: None,
        }
    }
}

/// The definition of each model that `prod` published, by the name of the model.
#[cfg(test)]
fn definitions(prod: &MergusManifest) -> BTreeMap<String, String> {
    let tables = prod.tables.iter();
    let definition = |table: &Table| Some((table.name.clone(), table.definition.clone()?));
    tables.filter_map(definition).collect()
}

/// The result file of each model of `plan` that `run` has in work.
#[cfg(test)]
fn results(run: &Run<'_>, plan: &Plan) -> BTreeMap<String, PathBuf> {
    let steps = plan.document().steps.iter();
    let result = |step: &Step| {
        Some((
            step.model.clone(),
            run.candidate(&step.fingerprint).unwrap()?,
        ))
    };
    steps.filter_map(result).collect()
}

/// The name of `model`, or of a summary of `gold.sales`.
#[cfg(test)]
fn published(model: &str) -> String {
    if model.contains('.') {
        return model.to_owned();
    }
    ["gold.sales.", model].concat()
}

/// The check that each `a_id` of `b` is the `id` of a row of `a`.
#[cfg(test)]
fn orphans() -> Value {
    json!({
        "check_id": "orphans", "kind": "orphan_keys", "target": "B",
        "definition_hash": "1".repeat(64), "parameters": [],
        "sources": ["gold.sales.a", "gold.sales.b"],
        "sql": "SELECT b.id FROM gold.sales.b AS b \
                LEFT JOIN gold.sales.a AS a ON b.a_id = a.id WHERE a.id IS NULL",
    })
}
