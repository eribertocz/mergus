//! MG-REQ-1201, MG-REQ-1202 and MG-REQ-1203: physical tables per definition and reuse from
//! `prod`.

use std::path::{Path, PathBuf};

use mergus_contracts::generated::mergus_manifest_v1::{MergusManifest, Table};
use mergus_ports::FileSystem;
use mergus_ports::real::{RealDatabase, RealFileSystem};
use mergus_sim::SimFileSystem;

mod promotion;
mod uses;

use super::publish::{lake, publishing, run_on};
use super::{Outcome, ROOT, work};

/// The manifest the pointer of `environment` names.
fn manifest_of(files: &SimFileSystem, environment: &str) -> Option<MergusManifest> {
    let catalog = crate::tests::store_of(files);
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
    let path = Path::new(ROOT).join("code/project.toml");
    let mut toml = String::from_utf8(files.read(&path).unwrap()).unwrap();
    toml.push_str(&format!(
        "[environments.staging]\nwarehouse = {{ location = \"{}\" }}\n",
        staging_gold.display().to_string().replace('\\', "/")
    ));
    files.write(&path, toml.as_bytes()).unwrap();
    write(
        &files,
        "code/models/gold/sales/big_orders.sql",
        "SELECT id FROM orders WHERE id > 1",
    );
    write(
        &files,
        "code/models/gold/sales/daily.sql",
        "SELECT DATE '2026-01-02' AS sold_at, 1 AS n",
    );
    write(
        &files,
        "code/models/gold/sales/mergus.toml",
        "[daily]\npartition_by = \"date_trunc('day', sold_at)\"\n",
    );
    files
}

/// Writes `text` to the project file `path`.
fn write(files: &SimFileSystem, path: &str, text: &str) {
    let path = Path::new(ROOT).join(path);
    files.create_dir_all(path.parent().unwrap()).unwrap();
    files.write(&path, text.as_bytes()).unwrap();
}

/// `part` of the work folder of the project of `files`, in the cache its `code/project.toml` names.
fn work_in(files: &SimFileSystem, part: &str) -> PathBuf {
    let toml = files
        .read(&Path::new(ROOT).join("code/project.toml"))
        .unwrap();
    let toml = String::from_utf8(toml).unwrap();
    let Some((_, cache)) = toml.split_once("[cache]\nlocation = \"") else {
        return work(part);
    };
    let cache = Path::new(cache.split('"').next().unwrap());
    mergus_project::work_folder(cache, Path::new(ROOT)).join(part)
}

/// The directory of the candidates of the work zone.
fn candidates(files: &SimFileSystem) -> PathBuf {
    work_in(files, "candidates")
}

/// Deletes every candidate of the work zone, so that a skipped model has no result in work.
fn forget_candidates(files: &SimFileSystem) {
    for entry in files.list_dir(&candidates(files)).unwrap_or_default() {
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
    let manifest = manifest_of(&files, "prod").unwrap();
    manifest.tables.iter().for_each(check_physical);
    let orders = entry(&manifest, "gold.sales.orders").clone();
    let revenue = entry(&manifest, "gold.finance.revenue").clone();

    // The upstream model changes: both gold models get a new definition, hence a new table.
    write(
        &files,
        "code/models/stg_orders.sql",
        "SELECT 1 AS id UNION ALL SELECT 2 AS id UNION ALL SELECT 4 AS id",
    );
    ran(&files, &database, 8, &["run", "--json"]);
    let changed = manifest_of(&files, "prod").unwrap();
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
        "code/models/gold/finance/revenue.sql",
        "SELECT count(*) AS m FROM stg_orders",
    );
    ran(&files, &database, 9, &["run", "--json"]);
    let last = manifest_of(&files, "prod").unwrap();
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
    let published = manifest_of(&files, "prod").unwrap();

    // Nothing changed: staging computes no gold model and pins every one of prod's entries.
    ran(&files, &database, 8, &["run", "--env", "staging", "--json"]);
    let pinned = manifest_of(&files, "staging").expect("staging publishes");
    assert_eq!(pinned.environment, "staging");
    for table in &published.tables {
        let copy = entry(&pinned, &table.name);
        assert_eq!(copy.physical, table.physical);
        assert_eq!(copy.definition, table.definition);
        assert_eq!(copy.pin, table.pin);
        assert_eq!(copy.data_version, table.data_version);
    }
    assert_eq!(
        manifest_of(&files, "prod").unwrap().manifest_id,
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
    let published = manifest_of(&files, "prod").unwrap();
    forget_candidates(&files);

    // `big_orders` changes: it is computed and reads `orders` pinned from prod; `orders`
    // and `revenue` are skipped.
    write(
        &files,
        "code/models/gold/sales/big_orders.sql",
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
    assert!(manifest_of(&files, "staging").is_none());
    let current = manifest_of(&files, "prod").unwrap().manifest_id;
    assert_eq!(current, published.manifest_id);
    let kept = files.list_dir(&candidates(&files)).unwrap_or_default();
    assert!(!kept.is_empty());
    only_dev_computes_what_prod_has(&files, &database);
}

/// A model `prod` has with the same definition, computed into a gold of its own: only a `dev-*`
/// environment may (MG-REQ-1202.2).
fn only_dev_computes_what_prod_has(files: &SimFileSystem, database: &RealDatabase) {
    let path = Path::new(ROOT).join("code/project.toml");
    let toml = String::from_utf8(files.read(&path).unwrap()).unwrap();
    let own = "[environments.dev-ana]\n";
    write(files, "code/project.toml", &format!("{toml}{own}"));
    let backfill = |env| {
        let from = ["backfill", "daily", "--from", "2026-01-01"];
        let args = [&from[..], &["--env", env, "--json"]].concat();
        run_on(files, database, 9, &args)
    };
    only_diagnostic(&backfill("staging"), "MG-1202");
    let dev = backfill("dev-ana");
    assert_eq!(step_of(&dev, "daily").0, "compute");
    assert!(
        dev.of("diagnostic")
            .iter()
            .all(|found| found["code"] != "MG-1202"),
        "{dev:?}"
    );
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
    let files = with_staging(&gold, &gold);
    ran(&files, &database, 7, &["run", "--json"]);
    // The manifest the `prod` pointer names disappears from the store.
    let id = crate::tests::store_of(&files)
        .latest("prod")
        .unwrap()
        .unwrap();
    let removed = remove_named(&files, Path::new(ROOT), &format!("{}.json", id.as_str()));
    assert_eq!(removed, 1);
    let unreadable = run_on(&files, &database, 9, &["run", "--env", "staging", "--json"]);
    let diagnostics = unreadable.of("diagnostic");
    assert_eq!(diagnostics.len(), 1, "{unreadable:?}");
    assert_eq!(diagnostics[0]["code"], "MG-1203", "{unreadable:?}");
    assert_eq!(unreadable.exit, 3, "{unreadable:?}");
}

/// Removes every file named `name` under `dir` of `files`, and returns how many.
fn remove_named(files: &SimFileSystem, dir: &Path, name: &str) -> usize {
    let mut removed = 0;
    for entry in files.list_dir(dir).unwrap_or_default() {
        if entry.file_name().is_some_and(|file| file == name) {
            files.remove_file(&entry).unwrap();
            removed += 1;
        } else {
            removed += remove_named(files, &entry, name);
        }
    }
    removed
}
