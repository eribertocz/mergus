//! MG-REQ-0719: `mergus run` publishes its gold models through stage 6; MG-REQ-0103: only
//! gold models reach the catalog.

#[path = "../../../mergus-ports/tests/scratch/mod.rs"]
pub(super) mod scratch;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use mergus_catalog::{DocumentId, DocumentKind};
use mergus_contracts::generated::mergus_manifest_v1::MergusManifest;
use mergus_contracts::names::MENURA_VERSION;
use mergus_ports::real::{RealDatabase, RealEnvironment, RealFileSystem};
use mergus_ports::{
    Database, DatabaseLocation, DuckLakeCatalog, Environment, FileSystem, Operation, Place,
    PortError, PortName, Process, ProcessCommand, ProcessOutput,
};
use mergus_sim::{SimFileSystem, SimKeychain, SimRandom, WrittenModel};
use serde_json::{Value, json};

use super::{NoInput, Outcome, ROOT, Setup, declare, project};

/// The `model_hash` the fake Menura prints.
pub(crate) const MODEL_HASH: &str =
    "0000000000000000000000000000000000000000000000000000000000000000";

/// The file `MERGUS_MENURA` names in every simulated run: an absolute path on each system.
pub(crate) const MENURA: &str = if cfg!(windows) {
    "C:\\bin\\menura.exe"
} else {
    "/usr/bin/menura"
};

/// A Menura of the pinned version that prints `integrity_checks` with no check for any model, and a
/// validation report chosen by the name of the Ossie model (see [`validation`]).
pub(crate) struct FakeMenura;

impl Process for FakeMenura {
    fn run(&self, command: &ProcessCommand) -> Result<ProcessOutput, PortError> {
        // Every command but those of `git` goes to the program found (MG-REQ-0221.1).
        assert!([MENURA, "git"].contains(&command.program.as_str()));
        let document = match command.args.first().map(String::as_str) {
            Some("integrity-checks") => json!({
                "contract": "menura.integrity_checks",
                "contract_version": "1.5.0",
                "model_hash": MODEL_HASH,
                "dialect": "duckdb",
                "checks": [],
            }),
            Some("validate") => validation(&command.args),
            Some("migrate") => json!({
                "contract": "menura.migration_report",
                "contract_version": "1.0.0",
                "producer": {
                    "compiler_version": MENURA_VERSION,
                    "ossie_normative": "0.1",
                    "ossie_tracked_commit": "abcdef0",
                    "tzdata_version": "2026a",
                },
                "changes": [],
                "model": {},
            }),
            _ => {
                let place = Place::new(PortName::Process, Operation::Run, &command.program);
                return Err(PortError::NotFound(place));
            }
        };
        let errors = document["errors"].as_array().map_or(0, Vec::len);
        Ok(ProcessOutput {
            code: Some(i32::from(errors > 0)),
            stdout: document.to_string().into_bytes(),
            stderr: Vec::new(),
        })
    }
}

/// One entry of a validation report.
fn finding(code: &str, pointer: &str) -> Value {
    json!({
        "code": code,
        "message": format!("{code} found"),
        "location": {"document": "catalog_schema", "pointer": pointer},
    })
}

/// The validation report of `validate <args>`: clean for the model `sales.yaml`; the warning
/// `W0A-01` for `warns.yaml`; for `breaks.yaml`, `W0A-01` on the published schema, and on the
/// candidate the error `E0B-01`, `W0A-01` and the new warning `W0A-02`.
fn validation(args: &[String]) -> Value {
    let flag = |name: &str| {
        args.iter()
            .position(|arg| arg == name)
            .and_then(|at| args.get(at + 1))
            .map_or("", String::as_str)
    };
    let model = flag("--model");
    let published = flag("--catalog-schema").contains("published");
    let breaks = model.ends_with("breaks.yaml");
    let (errors, warnings) = if model.ends_with("warns.yaml") || (breaks && published) {
        (vec![], vec![finding("W0A-01", "/relations/0")])
    } else if breaks {
        (
            vec![finding("E0B-01", "/relations/1")],
            vec![
                finding("W0A-01", "/relations/0"),
                finding("W0A-02", "/relations/0/columns/0"),
            ],
        )
    } else {
        (vec![], vec![])
    };
    json!({
        "contract": "menura.validation_report",
        "contract_version": "1.2.0",
        "errors": errors,
        "warnings": warnings,
    })
}

/// A source (raw), intermediate models and gold models; the source is not read, so the run
/// extracts nothing.
const MODELS: [(&str, &str); 10] = [
    (
        "code/sources/shop.toml",
        "kind = \"database\"\nengine = \"postgresql\"\nconnection = { secret = \"shop\" }\n[tables.orders]\n",
    ),
    (
        "code/models/stg_orders.model.yaml",
        "pauta: 1\nname: intermediate.stg_orders\ncode: {duckdb: stg_orders.sql}\n\
         columns: {id: int32}\n",
    ),
    (
        "code/models/stg_orders.sql",
        "SELECT 1 AS id UNION ALL SELECT 2 AS id UNION ALL SELECT 3 AS id",
    ),
    (
        "code/models/marts/gold/not_gold.model.yaml",
        "pauta: 1\nname: intermediate.not_gold\ninputs: {stg_orders: intermediate.stg_orders}\n\
         code: {duckdb: not_gold.sql}\ncolumns: {id: int32}\n",
    ),
    (
        "code/models/marts/gold/not_gold.sql",
        "SELECT id FROM stg_orders",
    ),
    (
        "code/models/gold/sales/orders.model.yaml",
        "pauta: 1\nname: gold.sales.orders\ninputs: {stg_orders: intermediate.stg_orders}\n\
         code: {duckdb: orders.sql}\ncolumns: {id: int32}\n",
    ),
    (
        "code/models/gold/sales/orders.sql",
        "SELECT id FROM stg_orders",
    ),
    (
        "code/models/gold/finance/revenue.model.yaml",
        "pauta: 1\nname: gold.finance.revenue\ninputs: {stg_orders: intermediate.stg_orders}\n\
         code: {duckdb: revenue.sql}\ncolumns: {\"n\": int64}\n",
    ),
    (
        "code/models/gold/finance/revenue.sql",
        "SELECT count(*) AS n FROM stg_orders",
    ),
    ("code/ossie/latest", "sales.yaml\n"),
];

/// The project of [`MODELS`] with its Ossie model, publishing to a `local` gold at `gold`.
pub(super) fn publishing(gold: &Path) -> SimFileSystem {
    let toml = format!(
        "name = \"sales\"\n[warehouse]\nlocation = \"{}\"\n",
        gold.display().to_string().replace('\\', "/")
    );
    let files = project(&MODELS);
    files
        .write(&Path::new(ROOT).join("code/project.toml"), toml.as_bytes())
        .unwrap();
    files
        .write(
            &Path::new(ROOT).join("code/ossie/sales.yaml"),
            b"model: sales\n",
        )
        .unwrap();
    files
}

/// A fresh directory of the real file system for the gold of the test `test`, and a DuckDB
/// whose `ducklake` extension is cached; `None` outside CI when it cannot be downloaded.
pub(super) fn lake(test: &str) -> Option<(PathBuf, RealDatabase)> {
    let in_ci = RealEnvironment.var("CI").is_some();
    let Some(cache_dir) = RealEnvironment.cache_dir() else {
        assert!(!in_ci, "no user cache directory in CI");
        return None;
    };
    let base = cache_dir.join("mergus-tests");
    let gold = scratch::new_in(base, &format!("publish-{test}"));
    RealFileSystem.create_dir_all(&gold.join("data")).unwrap();
    let database = RealDatabase::new(&cache_dir);
    let mut connection = database.connect(&DatabaseLocation::InMemory).unwrap();
    let probe = DuckLakeCatalog {
        alias: "probe".to_owned(),
        metadata: format!("sqlite:{}", gold.join("probe.sqlite").display()),
        data_path: format!("{}/", gold.join("data").display()),
        encrypted: false,
    };
    match connection.attach_ducklake(&probe, &mergus_ports::DuckLakeAccess::default()) {
        Ok(()) => Some((gold, database)),
        Err(error @ PortError::ExtensionUnavailable { .. }) => {
            assert!(!in_ci, "an extension is unavailable in CI: {error}");
            None
        }
        Err(error) => panic!("{error}"),
    }
}

/// Runs `mergus <args>` in [`ROOT`] of `files` on `database`, drawing identifiers from
/// `seed`.
pub(super) fn run_on(
    files: &dyn FileSystem,
    database: &dyn Database,
    seed: u64,
    args: &[&str],
) -> Outcome {
    let random = SimRandom::new(seed);
    Setup {
        files,
        cwd: ROOT,
        args,
        vars: &[("PATH", "/usr/bin")],
        random: &random,
        seed,
        terminal: false,
        input: None,
    }
    .run_all(None, &SimKeychain::new(), &NoInput, Some(database))
}

/// The manifest the pointer of `prod` names.
pub(super) fn published(files: &SimFileSystem) -> Option<MergusManifest> {
    let catalog = crate::tests::store_of(files);
    let id = catalog.latest("prod").unwrap()?;
    Some(serde_json::from_slice(&catalog.read_manifest(&id).unwrap()).unwrap())
}

/// The `source` of every relation of the `catalog_schema` `manifest` names.
fn schema_sources(files: &SimFileSystem, manifest: &MergusManifest) -> BTreeSet<String> {
    let id = DocumentId {
        origin: manifest.schema_document_id.origin.clone(),
        snapshot: manifest.schema_document_id.snapshot.clone(),
    };
    let catalog = crate::tests::store_of(files);
    let bytes = catalog.read_document(DocumentKind::Schema, &id).unwrap();
    let document: Value = serde_json::from_slice(&bytes).unwrap();
    document["relations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|relation| relation["source"].as_str().unwrap().to_owned())
        .collect()
}

/// The published names of the gold models of [`MODELS`].
fn gold_names() -> BTreeSet<String> {
    ["gold.finance.revenue", "gold.sales.orders"]
        .into_iter()
        .map(str::to_owned)
        .collect()
}

#[test]
fn mg_req_0719_run_publishes_gold() {
    let Some((gold, database)) = lake("publishes") else {
        return;
    };
    let files = publishing(&gold);
    let outcome = run_on(&files, &database, 7, &["run", "--json"]);
    assert_eq!(outcome.exit, 0, "{outcome:?}");
    let manifest = published(&files).expect("a manifest is published");
    assert_eq!(
        outcome.of("published")[0]["manifest_id"],
        manifest.manifest_id.as_str(),
        "{outcome:?}"
    );
    let tables: BTreeSet<String> = manifest.tables.iter().map(|t| t.name.clone()).collect();
    assert_eq!(tables, gold_names());
    assert_eq!(manifest.model_hash.as_deref(), Some(MODEL_HASH));
    let orders = manifest
        .tables
        .iter()
        .find(|t| t.name == "gold.sales.orders");
    assert_eq!(orders.and_then(|t| t.row_count), Some(3));

    // A second run computes nothing and publishes again, keeping every gold table.
    let again = run_on(&files, &database, 8, &["run", "--json"]);
    assert_eq!(again.exit, 0, "{again:?}");
    assert!(again.of("step_started").is_empty(), "{again:?}");
    let second = published(&files).unwrap();
    assert_ne!(second.manifest_id, manifest.manifest_id);
    let kept: BTreeSet<String> = second.tables.iter().map(|t| t.name.clone()).collect();
    assert_eq!(kept, gold_names());
}

#[test]
fn mg_req_0103_only_gold_in_catalog() {
    let Some((gold, database)) = lake("only-gold") else {
        return;
    };
    let files = publishing(&gold);
    let outcome = run_on(&files, &database, 7, &["run", "--json"]);
    assert_eq!(outcome.exit, 0, "{outcome:?}");
    let manifest = published(&files).unwrap();
    assert_eq!(schema_sources(&files, &manifest), gold_names());
}

#[test]
fn mg_req_0719_failed_stage6_publishes_nothing() {
    let Some((gold, database)) = lake("blocked") else {
        return;
    };
    let files = publishing(&gold);
    // Each `id` comes twice.
    let sql = "SELECT id FROM stg_orders UNION ALL SELECT id FROM stg_orders";
    let stg = ["intermediate.stg_orders"];
    let orders = WrittenModel::sql("gold.sales.orders", &stg, &["id: int32"], sql);
    let orders = orders.with("key: [id]").at("code/models/gold/sales");
    declare(&files, &[orders]);
    let outcome = run_on(&files, &database, 7, &["run", "--json"]);
    assert_ne!(outcome.exit, 0, "{outcome:?}");
    let diagnostics = outcome.of("diagnostic");
    assert_eq!(diagnostics.len(), 1, "{outcome:?}");
    assert_eq!(diagnostics[0]["code"], "MG-0660", "{outcome:?}");
    assert_eq!(outcome.exit, 2, "{outcome:?}");
    let finished = outcome.of("run_finished");
    assert_eq!(finished[0]["exit_code"], outcome.exit);
    assert_eq!(finished[0]["status"], "failed", "{outcome:?}");
    assert!(published(&files).is_none());
}

/// MG-REQ-0719.4, .6: a run that would publish without an Ossie model, or whose data is in an
/// object store, executes nothing. No DuckLake is needed: the run stops before stage 5.
#[test]
fn mg_req_0719_run_that_cannot_publish_executes_nothing() {
    let gold = Path::new("/srv/gold");
    let missing = publishing(gold);
    missing
        .remove_file(&Path::new(ROOT).join("code/ossie/latest"))
        .unwrap();
    let cloud = publishing(gold);
    let toml = "name = \"sales\"\n[warehouse]\ndata = \"s3://lake/gold\"\n";
    cloud
        .write(&Path::new(ROOT).join("code/project.toml"), toml.as_bytes())
        .unwrap();
    let dangling = publishing(gold);
    dangling
        .write(&Path::new(ROOT).join("code/ossie/latest"), b"gone.yaml\n")
        .unwrap();
    let database = RealDatabase::new(Path::new("/nonexistent"));
    let cases = [
        (&missing, "MG-0710", "`code/ossie/latest` does not exist"),
        (
            &dangling,
            "MG-0710",
            "names `code/ossie/gone.yaml`, which does not exist",
        ),
        (&cloud, "MG-0711", "not available yet"),
    ];
    for (files, code, said) in cases {
        let outcome = run_on(files, &database, 7, &["run", "--json"]);
        assert_eq!(outcome.exit, 1, "{code}: {outcome:?}");
        let diagnostics = outcome.of("diagnostic");
        assert_eq!(diagnostics.len(), 1, "{code}: {outcome:?}");
        assert_eq!(diagnostics[0]["code"], code, "{outcome:?}");
        let message = diagnostics[0]["message"].as_str().unwrap();
        assert!(message.contains(said), "{code}: {message}");
        assert!(outcome.of("plan_ready").is_empty(), "{outcome:?}");
        super::nothing_executed(files);
    }
}

/// MG-REQ-0719.4: `code/ossie/latest` is trimmed text; whitespace around the file name is ignored.
#[test]
fn mg_req_0719_ossie_latest_is_trimmed() {
    let Some((gold, database)) = lake("trimmed") else {
        return;
    };
    let files = publishing(&gold);
    files
        .write(
            &Path::new(ROOT).join("code/ossie/latest"),
            b"  sales.yaml \n\n",
        )
        .unwrap();
    let outcome = run_on(&files, &database, 7, &["run", "--json"]);
    assert_eq!(outcome.exit, 0, "{outcome:?}");
    assert!(published(&files).is_some(), "{outcome:?}");
}
