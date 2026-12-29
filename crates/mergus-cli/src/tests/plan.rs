//! MG-REQ-0746 and MG-REQ-1306: `mergus plan`.

use std::path::Path;

use mergus_ports::FileSystem;
use mergus_sim::SimFileSystem;
use serde_json::Value;

use super::{ROOT, mergus, shop};

/// The paths of every file under `folder` of `files`, relative to [`ROOT`], sorted.
fn tree(files: &SimFileSystem, folder: &Path) -> Vec<String> {
    let mut found = Vec::new();
    for entry in files.list_dir(folder).unwrap() {
        if files.read(&entry).is_ok() {
            let relative = entry.strip_prefix(ROOT).unwrap();
            found.push(relative.to_string_lossy().replace('\\', "/"));
        } else {
            found.extend(tree(files, &entry));
        }
    }
    found.sort();
    found
}

#[test]
fn mg_req_0746_plan_command_writes_artifact() {
    let files = shop();
    let before = tree(&files, Path::new(ROOT));
    let outcome = mergus(&files, &["plan", "+fact_sales", "--json"]);
    assert_eq!(outcome.exit, 0, "{outcome:?}");

    // The plan is written to `.mergus/plans/<plan_id>.json`, and nothing else is written.
    let after = tree(&files, Path::new(ROOT));
    let added: Vec<&String> = after.iter().filter(|path| !before.contains(path)).collect();
    assert_eq!(added.len(), 1, "{added:?}");
    let path = Path::new(ROOT).join(added[0]);
    let bytes = files.read(&path).unwrap();
    let plan: Value = serde_json::from_slice(&bytes).unwrap();
    let plan_id = plan["plan_id"].as_str().unwrap();
    assert_eq!(*added[0], format!(".mergus/plans/{plan_id}.json"));
    assert_eq!(plan["contract"], "mergus_plan");
    assert_eq!(plan["environment"], "prod");
    assert_eq!(
        plan["selected"],
        serde_json::json!(["fact_sales", "stg_customers", "stg_orders"])
    );

    // `plan_ready` carries the steps; nothing is executed.
    let ready = outcome.of("plan_ready");
    assert_eq!(ready.len(), 1);
    let steps = ready[0]["steps"].as_array().unwrap();
    assert_eq!(steps.len(), 3);
    assert!(steps.iter().all(|step| step["action"] == "compute"));
    assert!(steps.iter().all(|step| step["reason"] == "no_result"));
    assert!(outcome.of("step_started").is_empty());
    assert_eq!(outcome.of("run_finished")[0]["exit_code"], 0);

    // An existing file with that name is left untouched.
    files.write(&path, b"kept").unwrap();
    let again = mergus(&files, &["plan", "+fact_sales"]);
    assert_eq!(again.exit, 0, "{again:?}");
    assert_eq!(files.read(&path).unwrap(), b"kept");
    assert!(
        again
            .stdout
            .starts_with(&format!("plan {plan_id}: .mergus/plans/{plan_id}.json\n"))
    );
    assert!(
        again.stdout.contains("compute stg_orders (no_result)\n"),
        "{}",
        again.stdout
    );
}

#[test]
fn mg_req_0746_plan_reports_stale_upstream() {
    // A stale published model left out is reported with the selector that includes it, and
    // the unpublished ones are planned, with who needs them (MG-REQ-0717).
    let files = shop();
    let path = Path::new(ROOT).join("models/top.sql");
    files.write(&path, b"select id from fact_sales\n").unwrap();
    let partial = mergus(&files, &["plan", "top"]);
    assert_eq!(partial.exit, 0, "{partial:?}");
    let printed = |outcome: &super::Outcome, text: &str| {
        assert!(outcome.stdout.contains(text), "{}", outcome.stdout);
    };
    printed(
        &partial,
        "stale upstream: fact_sales; include it with `+top`\n",
    );
    assert!(!partial.stdout.contains("compute stg_"), "{partial:?}");
    let warned = mergus(&files, &["plan", "top", "--json"]);
    let mut found = warned.of("diagnostic");
    found.retain(|diagnostic| diagnostic["code"] == "MG-0720");
    assert_eq!(found.len(), 1, "{warned:?}");
    assert_eq!(found[0]["severity"], "warning");
    let joined = mergus(&files, &["plan", "fact_sales"]);
    printed(
        &joined,
        "`stg_orders` is computed too: `fact_sales` needs it and it has no current result\n",
    );
    assert!(
        !joined.stdout.contains("stale upstream"),
        "{}",
        joined.stdout
    );
    // Nobody is told of a model that is selected.
    let both = mergus(&files, &["plan", "fact_sales", "stg_orders"]);
    printed(&both, "`stg_customers` is computed too");
    let told = both.stdout.contains("`stg_orders` is computed too");
    assert!(!told, "{}", both.stdout);
}

#[test]
fn mg_req_0746_plan_without_selection_plans_every_model() {
    let files = shop();
    let outcome = mergus(&files, &["plan", "--json"]);
    assert_eq!(outcome.exit, 0, "{outcome:?}");
    assert_eq!(
        outcome.of("plan_ready")[0]["steps"]
            .as_array()
            .unwrap()
            .len(),
        4
    );
    // The same project gives the same plan file (MG-REQ-0715).
    let again = shop();
    mergus(&again, &["plan"]);
    let plans = |files: &SimFileSystem| {
        files
            .list_dir(&Path::new(ROOT).join(".mergus/plans"))
            .unwrap()
    };
    assert_eq!(plans(&files), plans(&again));
}

#[test]
fn mg_req_0746_invalid_project_writes_no_plan() {
    let files = super::broken();
    let outcome = mergus(&files, &["plan", "--json"]);
    assert_eq!(outcome.exit, 1);
    assert!(outcome.of("plan_ready").is_empty());
    assert!(!files.exists(&Path::new(ROOT).join(".mergus")).unwrap());
}

#[test]
fn mg_req_0517_plan_shows_raw_off_sources() {
    let files = shop();
    let crm = Path::new(ROOT).join("sources/crm.toml");
    files
        .write(
            &crm,
            b"kind = \"database\"\nengine = \"postgresql\"\nconnection = { secret = \"crm\" }\nraw = false\nretention = \"90 days\"\n[tables.customers]\n",
        )
        .unwrap();
    let outcome = mergus(&files, &["plan"]);
    assert_eq!(outcome.exit, 0, "{outcome:?}");
    // MG-REQ-0517.2: only the sources with `raw = false`, one line each.
    assert!(
        outcome.stdout.contains("source crm: raw = false\n"),
        "{}",
        outcome.stdout
    );
    assert!(
        !outcome.stdout.contains("source erp:"),
        "{}",
        outcome.stdout
    );
    // MG-REQ-0516.2: the retention in effect, of the sources kept in raw only.
    assert!(
        outcome.stdout.contains("raw retention: 30d\n"),
        "{}",
        outcome.stdout
    );
    // The JSON output does not change.
    let json = mergus(&files, &["plan", "--json"]);
    assert!(!json.stdout.contains("raw = false"), "{}", json.stdout);
}

#[test]
fn mg_req_0654_0661_plan_reports_refresh_errors() {
    let files = super::project(&[
        ("project.toml", super::PROJECT),
        ("models/orders.sql", "select 1 as id\n"),
        ("models/customers.sql", "select 1 as id\n"),
        (
            "models/mergus.toml",
            "[orders]\nrefresh = \"incremental\"\n[customers]\nrefresh = \"history\"\nkey = \"id\"\n",
        ),
    ]);
    let outcome = mergus(&files, &["plan", "--json"]);
    assert_eq!(outcome.exit, 1, "{outcome:?}");
    assert!(outcome.of("plan_ready").is_empty());
    assert!(!files.exists(&Path::new(ROOT).join(".mergus")).unwrap());
    let diagnostics = outcome.of("diagnostic");
    let codes: Vec<&str> = diagnostics
        .iter()
        .map(|diagnostic| diagnostic["code"].as_str().unwrap())
        .collect();
    assert_eq!(codes, ["MG-0605", "MG-0604"], "{outcome:?}");
    assert_eq!(diagnostics[0]["severity"], "error");
    assert!(
        diagnostics[0]["message"]
            .as_str()
            .unwrap()
            .contains("does not declare `by`"),
        "{}",
        diagnostics[0]
    );
    assert!(
        diagnostics[1]["message"]
            .as_str()
            .unwrap()
            .contains("neither `partition_by` nor `key`"),
        "{}",
        diagnostics[1]
    );
    assert_eq!(outcome.of("run_finished")[0]["exit_code"], 1);
    // The human output names the file of each model.
    let human = mergus(&files, &["plan"]);
    assert_eq!(human.exit, 1);
    for (code, file) in [
        ("MG-0605", "models/customers.sql"),
        ("MG-0604", "models/orders.sql"),
    ] {
        assert!(human.stderr.contains(code), "{}", human.stderr);
        assert!(human.stderr.contains(file), "{}", human.stderr);
    }
}

#[test]
fn mg_req_0652_plan_names_no_period_until_they_are_known() {
    let files = super::project(&[
        ("project.toml", super::PROJECT),
        (
            "models/orders.sql",
            "select 1 as id, timestamp '2026-01-01' as sold_at\n",
        ),
        (
            "models/mergus.toml",
            "[orders]\nrefresh = \"incremental\"\npartition_by = \"date_trunc('day', sold_at)\"\nlookback = 2\n",
        ),
    ]);
    let outcome = mergus(&files, &["plan", "--json"]);
    assert_eq!(outcome.exit, 0, "{outcome:?}");
    let plans = files
        .list_dir(&Path::new(ROOT).join(".mergus/plans"))
        .unwrap();
    let path = &plans[0];
    let plan: Value = serde_json::from_slice(&files.read(path).unwrap()).unwrap();
    // A run gives no affected periods, so the model is computed whole, `lookback` or not
    // (MG-REQ-0652.4).
    let step = &plan["steps"][0];
    assert_eq!(step["action"], "compute");
    assert!(step.get("incremental").is_none(), "{step}");
    assert!(step.get("periods").is_none(), "{step}");
}
