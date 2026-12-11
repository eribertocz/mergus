//! MG-REQ-1201, MG-REQ-1202, MG-REQ-1203 and MG-REQ-1206: environments, physical tables per
//! definition and reuse from `prod`.

use std::path::Path;

use mergus_catalog::CatalogStore;
use mergus_contracts::generated::mergus_manifest_v1::{MergusManifest, Table};
use mergus_ports::FileSystem;
use mergus_ports::real::{RealDatabase, RealFileSystem};
use mergus_sim::{SimFileSystem, SimRandom};
use serde_json::Value;

use super::publish::{lake, publishing, run_on};
use super::{Outcome, ROOT, Setup, project};

/// The manifest the pointer of `environment` names in the gold at `gold`.
fn manifest_of(files: &SimFileSystem, gold: &Path, environment: &str) -> Option<MergusManifest> {
    let catalog = CatalogStore::local(files, gold);
    let id = catalog.latest(environment).unwrap()?;
    Some(serde_json::from_slice(&catalog.read_manifest(&id).unwrap()).unwrap())
}

/// The entry of the table `name` of `manifest`.
fn entry<'m>(manifest: &'m MergusManifest, name: &str) -> &'m Table {
    manifest
        .tables
        .iter()
        .find(|table| table.name == name)
        .unwrap_or_else(|| panic!("no table `{name}` in {manifest:?}"))
}

/// The project of [`publishing`] with the environment `staging`, whose gold is `staging_gold`,
/// the gold model `gold.sales.big_orders`, which reads the gold model `orders`, and the gold
/// model `gold.sales.daily`, partitioned by day so that it can be backfilled.
fn with_staging(gold: &Path, staging_gold: &Path) -> SimFileSystem {
    let files = publishing(gold);
    let path = Path::new(ROOT).join("project.toml");
    let mut toml = String::from_utf8(files.read(&path).unwrap()).unwrap();
    toml.push_str(&format!(
        "[environments.staging]\ngold = {{ profile = \"local\", location = \"{}\" }}\n",
        staging_gold.display().to_string().replace('\\', "/")
    ));
    files.write(&path, toml.as_bytes()).unwrap();
    write(
        &files,
        "models/gold/sales/big_orders.sql",
        "SELECT id FROM orders WHERE id > 1",
    );
    write(
        &files,
        "models/gold/sales/daily.sql",
        "SELECT DATE '2026-01-02' AS sold_at, 1 AS n",
    );
    write(
        &files,
        "models/gold/sales/mergus.toml",
        "[daily]\npartition_by = \"sold_at:day\"\n",
    );
    files
}

/// Writes `text` to the project file `path`.
fn write(files: &SimFileSystem, path: &str, text: &str) {
    let path = Path::new(ROOT).join(path);
    files.create_dir_all(path.parent().unwrap()).unwrap();
    files.write(&path, text.as_bytes()).unwrap();
}

/// Deletes every candidate of the work zone, so that a skipped model has no result in work.
fn forget_candidates(files: &SimFileSystem) {
    let candidates = Path::new(ROOT).join(".mergus/work/candidates");
    for entry in files.list_dir(&candidates).unwrap() {
        files.remove_dir_all(&entry).unwrap();
    }
}

/// The action and reason of the step of `model` in the `plan_ready` event of `outcome`.
fn step_of(outcome: &Outcome, model: &str) -> (String, String) {
    let ready = outcome.of("plan_ready");
    let steps = ready[0]["steps"].as_array().unwrap();
    let step = steps
        .iter()
        .find(|step| step["model"] == model)
        .unwrap_or_else(|| panic!("no step `{model}` in {outcome:?}"));
    let text = |key: &str| step[key].as_str().unwrap().to_owned();
    (text("action"), text("reason"))
}

/// Runs `mergus <args>` on `files` and `database`, which must succeed.
fn ran(files: &SimFileSystem, database: &RealDatabase, seed: u64, args: &[&str]) -> Outcome {
    let outcome = run_on(files, database, seed, args);
    assert_eq!(outcome.exit, 0, "{outcome:?}");
    outcome
}

/// The message of the one diagnostic of `outcome`, whose code is `code`.
fn only_diagnostic(outcome: &Outcome, code: &str) -> String {
    let diagnostics = outcome.of("diagnostic");
    assert_eq!(diagnostics.len(), 1, "{outcome:?}");
    assert_eq!(diagnostics[0]["code"], code, "{outcome:?}");
    diagnostics[0]["message"].as_str().unwrap().to_owned()
}

/// Checks that `table` has a definition hash and is stored as `<name>__<h>` (MG-REQ-1201.2).
fn check_physical(table: &Table) {
    let definition = table.definition.as_deref().expect("a definition");
    assert_eq!(definition.len(), 64, "{table:?}");
    let lower_hex = |b: u8| b.is_ascii_hexdigit() && !b.is_ascii_uppercase();
    assert!(definition.bytes().all(lower_hex), "{table:?}");
    let expected = format!("{}__{}", table.name, &definition[..8]);
    assert_eq!(table.physical, expected);
}

#[test]
fn mg_req_1201_physical_table_per_definition() {
    let Some((gold, database)) = lake("physical") else {
        return;
    };
    let files = publishing(&gold);
    ran(&files, &database, 7, &["run", "--json"]);
    let manifest = manifest_of(&files, &gold, "prod").unwrap();
    manifest.tables.iter().for_each(check_physical);
    let orders = entry(&manifest, "gold.sales.orders").clone();
    let revenue = entry(&manifest, "gold.finance.revenue").clone();

    // The upstream model changes: both gold models get a new definition, hence a new table.
    write(
        &files,
        "models/stg_orders.sql",
        "SELECT 1 AS id UNION ALL SELECT 2 AS id UNION ALL SELECT 4 AS id",
    );
    ran(&files, &database, 8, &["run", "--json"]);
    let changed = manifest_of(&files, &gold, "prod").unwrap();
    assert_ne!(
        entry(&changed, "gold.sales.orders").physical,
        orders.physical
    );
    assert_ne!(
        entry(&changed, "gold.finance.revenue").definition,
        revenue.definition
    );

    // Only `revenue` changes: `orders` keeps its definition and its physical table.
    write(
        &files,
        "models/gold/finance/revenue.sql",
        "SELECT count(*) AS m FROM stg_orders",
    );
    ran(&files, &database, 9, &["run", "--json"]);
    let last = manifest_of(&files, &gold, "prod").unwrap();
    assert_eq!(
        entry(&last, "gold.sales.orders").physical,
        entry(&changed, "gold.sales.orders").physical
    );
    assert_ne!(
        entry(&last, "gold.finance.revenue").physical,
        entry(&changed, "gold.finance.revenue").physical
    );
}

#[test]
fn mg_req_1202_only_prod_writes_shared_tables() {
    let Some((gold, database)) = lake("shared") else {
        return;
    };
    // `staging` writes into the prod store, as staging does.
    let files = with_staging(&gold, &gold);
    ran(&files, &database, 7, &["run", "--json"]);
    let published = manifest_of(&files, &gold, "prod").unwrap();

    // Nothing changed: staging computes no gold model and pins every one of prod's entries.
    ran(&files, &database, 8, &["run", "--env", "staging", "--json"]);
    let pinned = manifest_of(&files, &gold, "staging").expect("staging publishes");
    assert_eq!(pinned.environment, "staging");
    for table in &published.tables {
        let copy = entry(&pinned, &table.name);
        assert_eq!(copy.physical, table.physical);
        assert_eq!(copy.definition, table.definition);
        assert_eq!(copy.pin, table.pin);
        assert_eq!(copy.data_version, table.data_version);
    }
    assert_eq!(
        manifest_of(&files, &gold, "prod").unwrap().manifest_id,
        published.manifest_id
    );

    // A backfill recomputes `daily` whatever its definition: it would write prod's table.
    let backfill = run_on(
        &files,
        &database,
        9,
        &[
            "backfill",
            "daily",
            "--from",
            "2026-01-01",
            "--env",
            "staging",
            "--json",
        ],
    );
    let message = only_diagnostic(&backfill, "MG-1202");
    assert!(message.contains("`daily`"), "{message}");
    assert!(
        message.contains(&entry(&published, "gold.sales.daily").physical),
        "{message}"
    );
    assert_eq!(backfill.exit, 1, "{backfill:?}");
    assert!(backfill.of("step_started").is_empty(), "{backfill:?}");
}

#[test]
fn mg_req_1203_unchanged_models_read_from_prod() {
    let Some((gold, database)) = lake("reuse") else {
        return;
    };
    let staging_gold = gold.join("staging");
    // DuckLake writes its data on the real file system.
    RealFileSystem
        .create_dir_all(&staging_gold.join("data"))
        .unwrap();
    let files = with_staging(&gold, &staging_gold);

    ran(&files, &database, 7, &["run", "--json"]);
    let published = manifest_of(&files, &gold, "prod").unwrap();
    forget_candidates(&files);

    // `big_orders` changes: it is computed and reads `orders` pinned from prod; `orders`
    // and `revenue` are skipped.
    write(
        &files,
        "models/gold/sales/big_orders.sql",
        "SELECT id FROM orders WHERE id > 2",
    );
    let staging = ran(&files, &database, 8, &["run", "--env", "staging", "--json"]);
    let skipped = ("skip".to_owned(), "result_available".to_owned());
    for model in ["orders", "revenue"] {
        assert_eq!(step_of(&staging, model), skipped, "{model}");
    }
    assert_eq!(step_of(&staging, "big_orders").0, "compute");
    // `big_orders` read the one row of the pinned `orders` above 2.
    let finished = staging.of("step_finished");
    let big = finished.iter().find(|event| event["model"] == "big_orders");
    assert_eq!(big.unwrap()["rows"], 1, "{staging:?}");
    assert_eq!(staging.of("run_started")[0]["environment"], "staging");

    // MG-REQ-1203.5: a run that reuses and computes publishes nothing in this phase, warns
    // `MG-1205` naming both, keeps its candidates and exits with 0.
    let message = only_diagnostic(&staging, "MG-1205");
    assert_eq!(staging.of("diagnostic")[0]["severity"], "warning");
    for model in ["`orders`", "`revenue`", "`big_orders`"] {
        assert!(message.contains(model), "{message}");
    }
    assert!(manifest_of(&files, &staging_gold, "staging").is_none());
    assert!(manifest_of(&files, &gold, "staging").is_none());
    assert_eq!(
        manifest_of(&files, &gold, "prod").unwrap().manifest_id,
        published.manifest_id
    );
    let candidates = Path::new(ROOT).join(".mergus/work/candidates");
    assert!(!files.list_dir(&candidates).unwrap().is_empty());
}

/// MG-REQ-1203.3: while `prod` has never published, an environment computes every model.
#[test]
fn mg_req_1203_without_prod_every_model_is_computed() {
    let Some((gold, database)) = lake("fresh") else {
        return;
    };
    let files = with_staging(&gold, &gold.join("staging"));
    // `prod` has never published: staging computes every model.
    let fresh = run_on(
        &files,
        &database,
        6,
        &["plan", "--env", "staging", "--json"],
    );
    assert_eq!(fresh.exit, 0, "{fresh:?}");
    for model in ["orders", "revenue", "big_orders"] {
        assert_eq!(step_of(&fresh, model).0, "compute", "{fresh:?}");
    }
}

/// MG-REQ-1203.3: a `prod` gold that cannot be read stops the run with `MG-1203`.
#[test]
fn mg_req_1203_unreadable_prod_stops_the_run() {
    let Some((gold, database)) = lake("unreadable") else {
        return;
    };
    let staging_gold = gold.join("staging");
    let other = with_staging(&staging_gold.join("prod"), &staging_gold);
    let pointer = ["prod", "catalog", "envs", "prod", "latest"]
        .iter()
        .fold(staging_gold.clone(), |path, part| path.join(part));
    other.create_dir_all(pointer.parent().unwrap()).unwrap();
    let missing = r#"{"manifest_id":"mfs_00000000000000000000000000","hash":"sha256:00"}"#;
    other.write(&pointer, missing.as_bytes()).unwrap();
    let unreadable = run_on(&other, &database, 9, &["run", "--env", "staging", "--json"]);
    let diagnostics = unreadable.of("diagnostic");
    assert_eq!(diagnostics.len(), 1, "{unreadable:?}");
    assert_eq!(diagnostics[0]["code"], "MG-1203", "{unreadable:?}");
    assert_eq!(unreadable.exit, 3, "{unreadable:?}");
}

/// Runs `mergus <args>` on `files`, with no database.
fn command(files: &SimFileSystem, args: &[&str]) -> Outcome {
    let random = SimRandom::new(5);
    Setup {
        files,
        cwd: ROOT,
        args,
        vars: &[],
        random: &random,
        seed: 5,
        terminal: false,
        input: None,
    }
    .run()
}

/// The codes of the diagnostics of `outcome`.
fn codes(outcome: &Outcome) -> Vec<Value> {
    outcome
        .of("diagnostic")
        .iter()
        .map(|diagnostic| diagnostic["code"].clone())
        .collect()
}

#[test]
fn mg_req_1206_environment_overrides() {
    let toml = "name = \"sales\"\n[gold]\nprofile = \"local\"\nlocation = \"/srv/gold\"\n\
                [environments.staging]\ngold = { profile = \"local\", location = \"/srv/st\" }\n\
                [environments.dev-ana.gold]\nprofile = \"shared\"\nlocation = \"/srv/dev\"\n";
    let files = project(&[("project.toml", toml)]);

    // `--env` selects a declared environment, `prod` by default; every event names it.
    let staging = command(&files, &["validate", "--env", "staging", "--json"]);
    assert_eq!(staging.exit, 0, "{staging:?}");
    assert_eq!(staging.of("run_started")[0]["environment"], "staging");
    let default = command(&files, &["validate", "--json"]);
    assert_eq!(default.exit, 0, "{default:?}");
    assert_eq!(default.of("run_started")[0]["environment"], "prod");
    let prod = command(&files, &["ls", "--env", "prod", "--json"]);
    assert_eq!(prod.exit, 0, "{prod:?}");
    for name in [
        "validate", "ls", "plan", "run", "backfill", "doctor", "explain",
    ] {
        let schema = command(&files, &["schema", name]);
        assert!(schema.stdout.contains("\"--env\""), "{name}: {schema:?}");
    }

    // An undeclared name stops the command, naming the closest declared one.
    let typo = command(&files, &["validate", "--env", "stagin", "--json"]);
    assert_eq!(codes(&typo), ["MG-1201"], "{typo:?}");
    let message = typo.of("diagnostic")[0]["message"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(message.contains("`staging`"), "{message}");
    assert_eq!(typo.exit, 1, "{typo:?}");
    assert_eq!(
        codes(&command(&files, &["ls", "--env", "qa", "--json"])),
        ["MG-1201"]
    );
}

/// MG-REQ-1206.1: an environment holds only `gold`, with the keys of `[gold]`, and its name
/// is checked, as any key of MG-REQ-0316 is.
#[test]
fn mg_req_1206_environment_keys_are_checked() {
    let unknown_key = "name = \"sales\"\nunknown = 1\n";
    let expected = codes(&command(
        &project(&[("project.toml", unknown_key)]),
        &["validate", "--json"],
    ));
    for bad in [
        "name = \"sales\"\n[environments.staging]\nraw = { profile = \"local\", location = \"/r\" }\n",
        "name = \"sales\"\n[environments.staging.gold]\nprofile = \"local\"\nlocation = \"/g\"\nencrypted = true\n",
        "name = \"sales\"\n[environments.Staging.gold]\nprofile = \"local\"\nlocation = \"/g\"\n",
    ] {
        let outcome = command(&project(&[("project.toml", bad)]), &["validate", "--json"]);
        assert_eq!(outcome.exit, 1, "{bad}: {outcome:?}");
        assert!(!codes(&outcome).is_empty(), "{bad}: {outcome:?}");
        assert!(
            codes(&outcome).iter().all(|code| expected.contains(code)),
            "{bad}: {outcome:?}"
        );
    }
}
