//! MG-REQ-0237: a run builds the summaries of the model, pins and checks them, with a Menura that
//! accepts a summary the `catalog_schema` does not list yet (MG-REQ-0237.7). The fixture is what
//! Menura 1.3.0 printed for `gold.sales.a` and its summary by day `gold.sales.a_daily`, from a
//! schema that listed both, as it refuses the model without the summary's relation.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use mergus_catalog::{CatalogStore, DocumentId, DocumentKind};
use mergus_contracts::generated::mergus_manifest_v1::{MergusManifest, Table};
use mergus_ports::real::{RealClock, RealDatabase};
use mergus_ports::{FileSystem, PortError, Process, ProcessCommand, ProcessOutput};
use mergus_runtime::CancelToken;
use mergus_sim::{SimEnvironment, SimFileSystem, SimKeychain, SimPythonInstaller, SimRandom};
use serde_json::{Value, json};

use super::publish::{FakeMenura, lake, published};
use super::{
    CACHE_DIR, NoInput, NoNetwork, OPS_DATABASE, Outcome, Ports, ROOT, SPAWNER, SQL_PARSER,
    project, run,
};

const CHECKS: &str = include_str!("summaries/integrity_checks.json");
const BASE: &str = "gold.sales.a";
const SUMMARY: &str = "gold.sales.a_daily";

/// The Menura of the tests, which prints `document` and keeps the names of the relations that
/// each schema it was given lists.
struct Summaries<'a> {
    files: &'a SimFileSystem,
    document: String,
    listed: Mutex<Vec<Vec<String>>>,
}

impl Process for Summaries<'_> {
    fn run(&self, command: &ProcessCommand) -> Result<ProcessOutput, PortError> {
        if command.args[0] != "integrity-checks" {
            return FakeMenura.run(command);
        }
        let at = command.args.iter().position(|it| it == "--catalog-schema");
        let path = Path::new(&command.args[at.unwrap() + 1]);
        let schema = serde_json::from_slice(&self.files.read(path)?).unwrap();
        self.listed.lock().unwrap().push(sources(&schema));
        Ok(ProcessOutput {
            code: Some(0),
            stdout: self.document.clone().into_bytes(),
            stderr: Vec::new(),
        })
    }
}

/// The `source` of each relation of `document`.
fn sources(document: &Value) -> Vec<String> {
    let relations = document["relations"].as_array().unwrap().iter();
    relations
        .map(|it| it["source"].as_str().unwrap().to_owned())
        .collect()
}

/// A project that publishes the model `a`, whose rows are `rows`, to the gold at `gold`.
fn with_model(gold: &Path, rows: &str) -> SimFileSystem {
    let location = gold.display().to_string().replace('\\', "/");
    let gold = ["\nlocation = \"", &location, "\"\n"].concat();
    let toml = ["name = \"shop\"\n[gold]\nprofile = \"local\"", &gold].concat();
    let partition = "[a]\npartition_by = \"date_trunc('day', at)\"\n";
    project(&[
        ("project.toml", &toml),
        ("ossie/latest", "shop.yaml\n"),
        ("ossie/shop.yaml", "model: shop\n"),
        ("models/gold/sales/mergus.toml", partition),
        ("models/gold/sales/a.sql", rows),
    ])
}

const ONE_DAY: &str = "SELECT 1 AS id, DATE '2026-01-01' AS at";
const TWO_DAYS: &str = "SELECT unnest([1, 2, 3]) AS id, \
                        unnest([DATE '2026-01-01', DATE '2026-01-03', DATE '2026-01-03']) AS at";

/// Runs `mergus run --json` in [`ROOT`] of `files` on `database`, with `process` as the child
/// processes. The clock is the real one: the watcher of a check waits on it for its time limit,
/// which a simulated clock would reach at once.
fn run_real_time(
    files: &SimFileSystem,
    database: &RealDatabase,
    process: &dyn Process,
    seed: u64,
) -> Outcome {
    let environment = SimEnvironment::new([("PATH", "/usr/bin")], None)
        .with_args(["run", "--json"])
        .with_current_dir(ROOT)
        .with_cache_dir(CACHE_DIR);
    let ports = Ports {
        environment: &environment,
        files,
        clock: &RealClock::new(),
        random: &SimRandom::new(seed),
        sql_parser: &*SQL_PARSER,
        terminal: false,
        input: None,
        confirmations: None,
        stderr_terminal: false,
        secret_input: &NoInput,
        keychain: &SimKeychain::new(),
        database: Some(database),
        cancel: CancelToken::new(),
        cancel_again: CancelToken::new(),
        spawner: &*SPAWNER,
        python: &SimPythonInstaller::new(files),
        process,
        witness: None,
        ops_database: Some(&*OPS_DATABASE),
        network: &NoNetwork,
        env: mergus_project::PROD,
    };
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    let exit = run(&ports, &mut stdout, &mut stderr);
    Outcome {
        stdout: String::from_utf8(stdout).unwrap(),
        stderr: String::from_utf8(stderr).unwrap(),
        exit,
    }
}

/// A project and what is published from it.
struct World {
    gold: PathBuf,
    database: RealDatabase,
    files: SimFileSystem,
}

impl World {
    /// The project of `test`, whose model has the rows `rows`; `None` without DuckLake.
    fn new(test: &str, rows: &str) -> Option<Self> {
        let (gold, database) = lake(test)?;
        let files = with_model(&gold, rows);
        Some(Self {
            gold,
            database,
            files,
        })
    }

    /// Runs the project, which publishes, with a Menura that prints `document`; returns the
    /// relations of the schema Menura was given, with the outcome.
    fn run(&self, seed: u64, document: &str) -> (Vec<String>, Outcome) {
        let menura = Summaries {
            files: &self.files,
            document: document.to_owned(),
            listed: Mutex::default(),
        };
        let outcome = run_real_time(&self.files, &self.database, &menura, seed);
        assert_eq!(outcome.exit, 0, "{outcome:?}");
        assert_eq!(outcome.of("diagnostic"), Vec::<Value>::new());
        (menura.listed.into_inner().unwrap().remove(0), outcome)
    }

    fn manifest(&self) -> MergusManifest {
        published(&self.files, &self.gold).unwrap()
    }

    fn table(&self, name: &str) -> Table {
        let mut tables = self.manifest().tables.into_iter();
        tables.find(|table| table.name == name).unwrap()
    }

    /// The document of `kind` of the current manifest, and its identifier.
    fn document(&self, kind: DocumentKind) -> (DocumentId, Value) {
        let manifest = self.manifest();
        let (origin, snapshot) = match kind {
            DocumentKind::Schema => {
                let id = manifest.schema_document_id;
                (id.origin, id.snapshot)
            }
            DocumentKind::State => {
                let id = manifest.state_document_id;
                (id.origin, id.snapshot)
            }
        };
        let id = DocumentId { origin, snapshot };
        let catalog = CatalogStore::local(&self.files, &self.gold);
        let bytes = catalog.read_document(kind, &id).unwrap();
        (id, serde_json::from_slice(&bytes).unwrap())
    }

    /// The relation `name` of the current document of `kind`.
    fn relation(&self, kind: DocumentKind, name: &str) -> Value {
        let (_, document) = self.document(kind);
        let mut relations = document["relations"].as_array().unwrap().iter();
        let found = relations.find(|it| it["source"] == name);
        found.unwrap_or_else(|| panic!("{document}")).clone()
    }
}

/// [`CHECKS`], whose summary check finds one row.
fn broken() -> String {
    let mut document: Value = serde_json::from_str(CHECKS).unwrap();
    let broken = "SELECT $1::VARCHAR AS period_from, $2::VARCHAR AS period_to";
    document["checks"][0]["sql"] = broken.into();
    document.to_string()
}

/// The summary is built at the first publication, before any schema lists it, then checked;
/// kept while its base does not change; and built again with it.
#[test]
fn mg_req_0237_a_run_builds_and_checks_the_summaries() {
    let Some(world) = World::new("summary", ONE_DAY) else {
        return;
    };
    let (listed, _) = world.run(1, CHECKS);
    assert_eq!(listed, [BASE]);
    let first = world.table(SUMMARY);
    assert_eq!(first.row_count, Some(1));
    assert_eq!(first.pin.snapshot_id, world.table(BASE).pin.snapshot_id);
    let (_, schema) = world.document(DocumentKind::Schema);
    assert_eq!(sources(&schema), [BASE, SUMMARY]);
    let columns = &world.relation(DocumentKind::Schema, SUMMARY)["columns"];
    assert_eq!(columns[0]["name"], "at");
    assert_eq!(columns[1]["name"], "total");
    assert_eq!(columns[1]["physical_type"], "BIGINT");
    let build = |world: &World| {
        let state = world.relation(DocumentKind::State, SUMMARY);
        state["aggregate_build"].clone()
    };
    let one = json!({"from": "2026-01-01", "to": "2026-01-01"});
    assert_eq!(build(&world)["coverage"], one);
    assert_eq!(build(&world)["integrity_check"]["status"], "passed");

    let kept = build(&world);
    let (listed, _) = world.run(2, CHECKS);
    assert_eq!(listed, [BASE, SUMMARY]);
    assert_eq!(world.table(SUMMARY).data_token, first.data_token);
    assert_eq!(build(&world), kept);

    let model = Path::new(ROOT).join("models/gold/sales/a.sql");
    world.files.write(&model, TWO_DAYS.as_bytes()).unwrap();
    world.run(3, CHECKS);
    let second = world.table(SUMMARY);
    assert_eq!(second.row_count, Some(2));
    assert_ne!(second.data_token, first.data_token);
    let (_, schema) = world.document(DocumentKind::Schema);
    assert_eq!(sources(&schema), [BASE, SUMMARY]);
    let both = json!({"from": "2026-01-01", "to": "2026-01-03"});
    assert_eq!(build(&world)["coverage"], both);
    assert_eq!(build(&world)["integrity_check"]["status"], "passed");
}

/// A summary whose check returns rows is published, and its state says that it failed
/// (MG-REQ-0237.8).
#[test]
fn mg_req_0237_8_a_summary_that_differs_from_its_base_is_told() {
    let Some(world) = World::new("summary-broken", ONE_DAY) else {
        return;
    };
    world.run(1, &broken());
    let state = world.relation(DocumentKind::State, SUMMARY);
    let check = &state["aggregate_build"]["integrity_check"];
    assert_eq!(check["status"], "failed", "{state}");
}

/// A period of a table that is not written keeps the token it has in the current state, which can
/// be older than the one of the table (MG-REQ-0213).
#[test]
fn mg_req_0213_a_period_keeps_the_token_it_has() {
    let Some(world) = World::new("period-token", TWO_DAYS) else {
        return;
    };
    world.run(1, CHECKS);
    let (id, mut state) = world.document(DocumentKind::State);
    let relations = state["relations"].as_array_mut().unwrap();
    let base = relations.iter_mut().find(|it| it["source"] == BASE);
    let period = &mut base.unwrap()["partitions"]["versions"][0];
    assert_eq!(period["period"], "2026-01-01");
    assert_ne!(period["version"]["snapshot"], "0");
    period["version"]["snapshot"] = "0".into();
    let path = ["catalog", "ducklake%3Aprod", "state"]
        .iter()
        .collect::<PathBuf>();
    let path = world
        .gold
        .join(path)
        .join([id.snapshot.as_str(), ".json"].concat());
    assert!(world.files.exists(&path).unwrap());
    world
        .files
        .write(&path, state.to_string().as_bytes())
        .unwrap();

    world.run(2, CHECKS);
    let versions = &world.relation(DocumentKind::State, BASE)["partitions"]["versions"];
    let token = world.table(BASE).data_token;
    assert_eq!(versions[0]["version"]["snapshot"], "0", "{versions}");
    assert_eq!(
        versions[1]["version"]["snapshot"].as_str(),
        token.as_deref(),
        "{versions}"
    );
}
