//! MG-REQ-0746 and MG-REQ-1306: `mergus plan`.

use std::path::Path;

use mergus_ports::FileSystem;
use mergus_sim::{SimFileSystem, WrittenModel};
use serde_json::Value;

use super::{ROOT, declare, mergus, nothing_kept, shop, work, worked};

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

// size: one plan and each of its members
#[test]
fn mg_req_0746_plan_command_writes_artifact() {
    let files = shop();
    let before = tree(&files, Path::new(ROOT));
    let outcome = mergus(&files, &["plan", "+gold.sales.fact_sales", "--json"]);
    assert_eq!(outcome.exit, 0, "{outcome:?}");

    // The plan is written to `plans/<plan_id>.json` of the work folder, and nothing else is written.
    let after = tree(&files, Path::new(ROOT));
    assert_eq!(after, before);
    let plans = files.list_dir(&work("plans")).unwrap();
    assert_eq!(plans.len(), 1, "{plans:?}");
    let path = plans[0].clone();
    let bytes = files.read(&path).unwrap();
    let plan: Value = serde_json::from_slice(&bytes).unwrap();
    let plan_id = plan["plan_id"].as_str().unwrap();
    assert_eq!(path, work(&format!("plans/{plan_id}.json")));
    assert_eq!(plan["contract"], "mergus_plan");
    assert_eq!(plan["environment"], "prod");
    assert_eq!(
        plan["selected"],
        serde_json::json!([
            "gold.sales.fact_sales",
            "intermediate.stg_customers",
            "intermediate.stg_orders"
        ])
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
    let again = mergus(&files, &["plan", "+gold.sales.fact_sales"]);
    assert_eq!(again.exit, 0, "{again:?}");
    assert_eq!(files.read(&plans[0]).unwrap(), b"kept");
    let told = format!(
        "plan {plan_id}: {}\n",
        worked(&format!("plans/{plan_id}.json"))
    );
    assert!(again.stdout.contains(&told), "{told}\n{again:?}");
    assert!(
        again
            .stdout
            .contains("compute intermediate.stg_orders (no_result)\n"),
        "{}",
        again.stdout
    );
}

#[test]
fn mg_req_0746_plan_reports_stale_upstream() {
    // A stale published model left out is reported with the selector that includes it, and
    // the unpublished ones are planned, with who needs them (MG-REQ-0717).
    let files = shop();
    let sales = ["gold.sales.fact_sales"];
    let sql = "select id from fact_sales\n";
    let top = WrittenModel::sql("intermediate.top", &sales, &["id: int64"], sql);
    declare(&files, &[top]);
    let partial = mergus(&files, &["plan", "intermediate.top"]);
    assert_eq!(partial.exit, 0, "{partial:?}");
    let printed = |outcome: &super::Outcome, text: &str| {
        assert!(outcome.stdout.contains(text), "{}", outcome.stdout);
    };
    printed(
        &partial,
        "stale upstream: gold.sales.fact_sales; include it with `+intermediate.top`\n",
    );
    assert!(
        !partial.stdout.contains("compute intermediate.stg_"),
        "{partial:?}"
    );
    let warned = mergus(&files, &["plan", "intermediate.top", "--json"]);
    let mut found = warned.of("diagnostic");
    found.retain(|diagnostic| diagnostic["code"] == "MG-0720");
    assert_eq!(found.len(), 1, "{warned:?}");
    assert_eq!(found[0]["severity"], "warning");
    let joined = mergus(&files, &["plan", "gold.sales.fact_sales"]);
    printed(
        &joined,
        "`intermediate.stg_orders` is computed too: `gold.sales.fact_sales` needs it and it has no current result\n",
    );
    assert!(
        !joined.stdout.contains("stale upstream"),
        "{}",
        joined.stdout
    );
    // Nobody is told of a model that is selected.
    let both = mergus(
        &files,
        &["plan", "gold.sales.fact_sales", "intermediate.stg_orders"],
    );
    printed(&both, "`intermediate.stg_customers` is computed too");
    let told = both
        .stdout
        .contains("`intermediate.stg_orders` is computed too");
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
    let plans = |files: &SimFileSystem| files.list_dir(&work("plans")).unwrap();
    assert_eq!(plans(&files), plans(&again));
}

#[test]
fn mg_req_0746_invalid_project_writes_no_plan() {
    let files = super::broken();
    let outcome = mergus(&files, &["plan", "--json"]);
    assert_eq!(outcome.exit, 1);
    assert!(outcome.of("plan_ready").is_empty());
    nothing_kept(&files);
}

#[test]
fn mg_req_0517_plan_shows_raw_off_sources() {
    let files = shop();
    let crm = Path::new(ROOT).join("code/sources/crm.toml");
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
