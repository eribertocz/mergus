// size: one harness: every simulated port of the binary and the projects its tests share
//! Tests of the binary, run on the simulated ports of `mergus-sim`.

mod alerts;
mod budget;
mod care;
mod contract;
mod dev;
mod dev_raw;
mod diagnostics;
mod doctor;
mod encrypted_gold;
mod environment_config;
mod environments;
mod explain;
mod finalizer;
mod fmt;
mod formats;
mod guarantee;
mod human;
mod idempotency;
mod init;
mod json_stderr;
mod kept_results;
mod languages;
mod layout;
mod lease;
mod lost_metrics;
mod once;
mod ops;
mod ops_failures;
mod plan;
mod plan_reads;
mod preview;
mod project;
mod publish;
mod python;
mod quality_ops;
mod result;
mod retries;
mod run;
mod scaffold;
mod schedule;
mod schema;
mod schema_gate;
mod secret;
mod secret_arguments;
mod secret_tables;
mod selection;
mod settings;
mod sources;
mod stage6_errors;
mod storage;
mod typing;

use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use mergus_catalog::CatalogStore;
use mergus_ports::real::{RealDatabase, RealEnvironment, RealFileSystem};
use mergus_ports::{
    Database, Environment as _, FileSystem, Keychain, PythonInstaller, Random, Timestamp,
    quote_identifier, sql,
};
use mergus_sim::{
    ClockFaults, SeenDatabase, SimClock, SimEnvironment, SimFileSystem, SimKeychain, SimOperations,
    SimPythonInstaller, SimRandom, WrittenModel,
};
use serde_json::Value;

use mergus_runtime::{Call, Person, Ports};

use crate::run::run;
pub(crate) use typing::{NoInput, NoNetwork};

/// The root of the simulated project.
pub(crate) const ROOT: &str = "/work/sales";

/// The user cache directory of every simulated run.
pub(crate) const CACHE_DIR: &str = "/home/ana/.cache";

/// The place `part` has in the work folder of the project at [`ROOT`] (MG-REQ-0540.1).
pub(crate) fn work(part: &str) -> PathBuf {
    let cache = Path::new(CACHE_DIR).join("mergus");
    let folder = mergus_project::work_folder(&cache, Path::new(ROOT));
    let parts = part.split('/').filter(|part| !part.is_empty());
    parts.fold(folder, |path, part| path.join(part))
}

/// [`work`] as messages show it.
pub(crate) fn worked(part: &str) -> String {
    work(part).display().to_string()
}

/// The published documents of the project at [`ROOT`] (MG-REQ-0538.4).
pub(crate) fn store_of(files: &dyn FileSystem) -> CatalogStore<'_> {
    CatalogStore::local(files, &Path::new(ROOT).join("mergus/published"))
}

/// Checks that a command left nothing: neither in the project nor in its work folder.
pub(crate) fn nothing_kept(files: &dyn FileSystem) {
    for place in [work(""), Path::new(ROOT).join("mergus")] {
        assert!(!files.exists(&place).unwrap(), "{}", place.display());
    }
}

/// Checks that a run stopped before it executed: nothing is computed nor published.
pub(crate) fn nothing_executed(files: &dyn FileSystem) {
    let manifests = Path::new(ROOT).join("mergus/published/catalog/manifests");
    for place in [work("candidates"), work("runs"), manifests] {
        assert!(!files.exists(&place).unwrap(), "{}", place.display());
    }
}

/// The wall-clock time the simulated clock starts at: 2026-11-22T23:15:14.123456Z, rounded
/// down.
pub(crate) const START: i128 = 1_795_389_314_123_000_456;

/// The real SQL parser, shared by every test: `validate` checks `.sql` models with DuckDB's
/// parser itself (MG-REQ-0193).
static SQL_PARSER: LazyLock<once::Counting> = LazyLock::new(once::Counting::new);

/// The children of every simulated run: none is queued, and its process id is 4242.
static SPAWNER: LazyLock<mergus_sim::SimSpawner> = LazyLock::new(mergus_sim::SimSpawner::default);

/// The operations of every simulated run, forgotten when it ends.
static OPS_DATABASE: LazyLock<SimOperations> =
    LazyLock::new(|| SimOperations::in_memory(Box::new(extended())));

/// The real DuckDB with the extensions of the user cache, which operations in SQLite needs.
pub(crate) fn extended() -> RealDatabase {
    let cache = RealEnvironment.cache_dir();
    RealDatabase::new(&cache.unwrap_or_else(|| PathBuf::from("/nonexistent")))
}

/// A valid `code/project.toml`.
pub(crate) const PROJECT: &str = "name = \"sales\"\n";

/// What one run of the binary printed and returned.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Outcome {
    pub(crate) stdout: String,
    pub(crate) stderr: String,
    pub(crate) exit: u8,
}

impl Outcome {
    /// Every line of standard output, parsed as JSON.
    pub(crate) fn events(&self) -> Vec<Value> {
        self.stdout
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    /// The events of type `kind`.
    pub(crate) fn of(&self, kind: &str) -> Vec<Value> {
        self.events()
            .into_iter()
            .filter(|event| event["type"] == kind)
            .collect()
    }
}

/// Returns a simulated file system holding `entries`, given relative to [`ROOT`].
pub(crate) fn project(entries: &[(&str, &str)]) -> SimFileSystem {
    let files = SimFileSystem::new();
    files.create_dir_all(Path::new(ROOT)).unwrap();
    for (path, contents) in entries {
        let path = Path::new(ROOT).join(path);
        files.create_dir_all(path.parent().unwrap()).unwrap();
        files.write(&path, contents.as_bytes()).unwrap();
    }
    files
}

/// `files`, whose store is in a folder of the real file system, where DuckLake writes: a run keeps
/// the tables of `intermediate` there.
pub(crate) fn storing(files: SimFileSystem) -> SimFileSystem {
    let base = RealEnvironment.cache_dir().unwrap();
    let store = publish::scratch::new_in(base.join("mergus-tests"), "store");
    RealFileSystem.create_dir_all(&store.join("data")).unwrap();
    let path = Path::new(ROOT).join("code/project.toml");
    let mut toml = String::from_utf8(files.read(&path).unwrap()).unwrap();
    let store = store.display().to_string().replace('\\', "/");
    for part in ["[warehouse]\nlocation = \"", &store, "\"\n"] {
        toml.push_str(part);
    }
    files.write(&path, toml.as_bytes()).unwrap();
    files
}

/// How to run the binary.
pub(crate) struct Setup<'a> {
    pub(crate) files: &'a dyn FileSystem,
    pub(crate) cwd: &'a str,
    pub(crate) args: &'a [&'a str],
    pub(crate) vars: &'a [(&'a str, &'a str)],
    pub(crate) random: &'a dyn Random,
    pub(crate) seed: u64,
    /// Whether standard output is a terminal.
    pub(crate) terminal: bool,
    /// What the user types, when standard input is a terminal.
    pub(crate) input: Option<&'a str>,
}

impl Setup<'_> {
    /// Runs the binary on simulated ports.
    pub(crate) fn run(&self) -> Outcome {
        self.run_with_config_dir(None)
    }

    /// Runs the binary on simulated ports whose user configuration directory is
    /// `config_dir`.
    pub(crate) fn run_with_config_dir(&self, config_dir: Option<&str>) -> Outcome {
        self.run_all(config_dir, &SimKeychain::new(), &NoInput, None)
    }

    /// Runs the binary on simulated ports, `secret set` reading `stdin` and writing into
    /// `keychain`.
    pub(crate) fn run_on(&self, keychain: &dyn Keychain, stdin: &dyn Person) -> Outcome {
        self.run_all(None, keychain, stdin, None)
    }

    /// Runs the binary on simulated ports, attaching database sources to `database`.
    pub(crate) fn run_with_database(&self, database: &dyn Database) -> Outcome {
        self.run_all(None, &SimKeychain::new(), &NoInput, Some(database))
    }

    /// Runs the binary on simulated ports and `database`, its cancel token set before it
    /// starts, as if Ctrl-C came at once.
    pub(crate) fn run_cancelled(&self, database: &dyn Database) -> Outcome {
        let cancel = mergus_ports::CancelToken::new();
        cancel.cancel();
        self.run_with(None, &SimKeychain::new(), &NoInput, Some(database), cancel)
    }

    /// Runs the binary on simulated ports and `database`, with `process` as the child
    /// processes and `cancel` as the run's token.
    pub(crate) fn run_with_process(
        &self,
        database: &dyn Database,
        process: &dyn mergus_ports::Process,
        cancel: mergus_ports::CancelToken,
    ) -> Outcome {
        let keychain = SimKeychain::new();
        self.run_ports(None, &keychain, &NoInput, Some(database), cancel, process)
    }

    fn run_all(
        &self,
        config_dir: Option<&str>,
        keychain: &dyn Keychain,
        stdin: &dyn Person,
        database: Option<&dyn Database>,
    ) -> Outcome {
        let cancel = mergus_ports::CancelToken::new();
        self.run_with(config_dir, keychain, stdin, database, cancel)
    }

    fn run_with(
        &self,
        config_dir: Option<&str>,
        keychain: &dyn Keychain,
        stdin: &dyn Person,
        database: Option<&dyn Database>,
        cancel: mergus_ports::CancelToken,
    ) -> Outcome {
        let process = publish::FakeMenura;
        self.run_ports(config_dir, keychain, stdin, database, cancel, &process)
    }

    /// Runs the binary on simulated ports and `database`, whose operations is `ops`.
    pub(crate) fn run_with_ops_and_database(
        &self,
        ops: &dyn Database,
        database: &dyn Database,
    ) -> Outcome {
        let cancel = mergus_ports::CancelToken::new();
        let process = publish::FakeMenura;
        let keychain = SimKeychain::new();
        let database = Some(database);
        let python = SimPythonInstaller::new(self.files);
        let children = (
            &process as &dyn mergus_ports::Process,
            &python as &dyn PythonInstaller,
        );
        self.run_all_ports(None, (&keychain, &NoInput), database, cancel, children, ops)
    }

    fn run_ports(
        &self,
        config_dir: Option<&str>,
        keychain: &dyn Keychain,
        stdin: &dyn Person,
        database: Option<&dyn Database>,
        cancel: mergus_ports::CancelToken,
        process: &dyn mergus_ports::Process,
    ) -> Outcome {
        let (keys, ops) = (keychain, &*OPS_DATABASE);
        let python = SimPythonInstaller::new(self.files);
        let children = (process, &python as &dyn PythonInstaller);
        self.run_all_ports(config_dir, (keys, stdin), database, cancel, children, ops)
    }

    // size: every port of a simulated run is set here, one per line
    fn run_all_ports(
        &self,
        config_dir: Option<&str>,
        (keychain, stdin): (&dyn Keychain, &dyn Person),
        database: Option<&dyn Database>,
        cancel: mergus_ports::CancelToken,
        (process, python): (&dyn mergus_ports::Process, &dyn PythonInstaller),
        ops: &dyn Database,
    ) -> Outcome {
        // MG-REQ-0221.1: the Menura of `process`, which runs no file; a test may name another.
        let menura = std::iter::once(("MERGUS_MENURA", publish::MENURA));
        let vars = self.vars.iter().copied();
        let environment = SimEnvironment::new(menura.chain(vars), config_dir.map(Into::into))
            .with_args(self.args.iter().copied())
            .with_current_dir(self.cwd)
            .with_cache_dir(CACHE_DIR);
        let clock = SimClock::new(
            self.seed,
            Timestamp::from_unix_nanos(START),
            ClockFaults::default(),
        );
        let ops = SeenDatabase::new(ops, self.files);
        let database = database.map(|database| SeenDatabase::new(database, self.files));
        let person = typing::Console::new(self.input, self.terminal, stdin);
        let ports = Ports {
            environment: &environment,
            files: self.files,
            clock: &clock,
            random: self.random,
            sql_parser: &*SQL_PARSER,
            keychain,
            database: database.as_ref().map(|database| database as &dyn Database),
            spawner: &*SPAWNER,
            python,
            process,
            witness: None,
            ops_database: Some(&ops),
            network: &NoNetwork,
        };
        let call = Call {
            cancel,
            person: Some(&person),
            ..Call::default()
        };
        let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
        let exit = run(&ports, &call, self.terminal, (&mut stdout, &mut stderr));
        Outcome {
            stdout: String::from_utf8(stdout).unwrap(),
            stderr: String::from_utf8(stderr).unwrap(),
            exit,
        }
    }
}

/// Runs `mergus <args>` in [`ROOT`] of `files`, with seed 7.
pub(crate) fn mergus(files: &dyn FileSystem, args: &[&str]) -> Outcome {
    let random = SimRandom::new(7);
    Setup {
        files,
        cwd: ROOT,
        args,
        vars: &[],
        random: &random,
        seed: 7,
        input: None,
        terminal: false,
    }
    .run()
}

/// Runs `mergus <args>` in `cwd` of `files`, with seed 7, standard input a terminal where the
/// user types `input` when it is given.
pub(crate) fn mergus_in(
    files: &dyn FileSystem,
    cwd: &str,
    args: &[&str],
    input: Option<&str>,
) -> Outcome {
    let random = SimRandom::new(7);
    Setup {
        files,
        cwd,
        args,
        vars: &[],
        random: &random,
        seed: 7,
        terminal: input.is_some(),
        input,
    }
    .run()
}

/// Writes the files of each of `models` in the project of `files`.
pub(crate) fn declare(files: &SimFileSystem, models: &[WrittenModel]) {
    for (path, text) in models.iter().flat_map(WrittenModel::files) {
        let path = Path::new(ROOT).join(path);
        files.create_dir_all(path.parent().unwrap()).unwrap();
        files.write(&path, text.as_bytes()).unwrap();
    }
}

/// The text of the file at `path`, relative to [`ROOT`], or `None` when it does not exist.
pub(crate) fn text(files: &dyn FileSystem, path: &str) -> Option<String> {
    files
        .read(&Path::new(ROOT).join(path))
        .ok()
        .map(|bytes| String::from_utf8(bytes).unwrap())
}

/// Whether `path`, relative to [`ROOT`], exists.
pub(crate) fn exists(files: &dyn FileSystem, path: &str) -> bool {
    files.exists(&Path::new(ROOT).join(path)).unwrap()
}

/// A project with an invalid model name and an unknown key of `code/project.toml`.
pub(crate) fn broken() -> SimFileSystem {
    project(&[
        ("code/project.toml", "name = \"sales\"\nnmae = \"x\"\n"),
        ("code/models/Orders.sql", "select 1"),
    ])
}

/// A valid project of four models in SQL reading two sources:
/// `intermediate.stg_orders` and `intermediate.stg_customers` (tag `staging`) read `erp` and
/// `crm`; `gold.sales.fact_sales` (tag `finance`) reads both; `gold.sales.dim_customer` reads
/// `stg_customers`.
pub(crate) fn shop() -> SimFileSystem {
    let files = project(&[
        ("code/project.toml", PROJECT),
        (
            "code/sources/erp.toml",
            "kind = \"database\"\nengine = \"postgresql\"\nconnection = { secret = \"erp\" }\n[tables.orders]\n",
        ),
        (
            "code/sources/crm.toml",
            "kind = \"database\"\nengine = \"postgresql\"\nconnection = { secret = \"crm\" }\n[tables.customers]\n",
        ),
    ]);
    let id = ["id: int64"];
    let stg = |name: &str, table: &str| {
        let sql = sql!("select id from {table}\n", table = quote_identifier(table));
        WrittenModel::sql(name, &[&format!("raw.{table}")], &id, sql.as_str())
            .with("tags: [staging]")
            .at("code/models/staging")
    };
    let both = ["intermediate.stg_orders", "intermediate.stg_customers"];
    let fact = "select o.id from stg_orders o join stg_customers c on o.id = c.id\n";
    let dim = "select id from stg_customers\n";
    let sales = "code/models/gold/sales";
    declare(
        &files,
        &[
            WrittenModel::external("raw.orders", &id),
            WrittenModel::external("raw.customers", &id),
            stg("intermediate.stg_orders", "orders"),
            stg("intermediate.stg_customers", "customers"),
            WrittenModel::sql("gold.sales.fact_sales", &both, &id, fact)
                .with("tags: [finance]")
                .at(sales),
            WrittenModel::sql("gold.sales.dim_customer", &both[1..], &id, dim).at(sales),
        ],
    );
    files
}
