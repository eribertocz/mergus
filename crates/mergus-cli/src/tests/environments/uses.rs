//! MG-REQ-1201.1 with MG-REQ-1203: an environment computes a model whose parameter has another
//! value there, or whose macro changed, and does not read the rows of `prod`.

use std::path::Path;

use mergus_ports::FileSystem;
use mergus_ports::real::{RealDatabase, RealFileSystem};
use mergus_sim::SimFileSystem;

use super::{forget_candidates, only_diagnostic, ran, step_of, with_staging, write};
use crate::tests::kept_results::{damage, result};
use crate::tests::publish::{lake, run_on};
use crate::tests::{Outcome, ROOT};

/// The project of [`with_staging`], published to `prod`, where `big_orders` reads the parameter
/// `min_id`, 1 but in `staging` 2, and `revenue` calls the macro `net`.
fn published(name: &str) -> Option<(SimFileSystem, RealDatabase)> {
    let (gold, database) = lake(name)?;
    let staging_gold = gold.join("staging");
    // DuckLake writes its data on the real file system.
    RealFileSystem
        .create_dir_all(&staging_gold.join("data"))
        .unwrap();
    let files = with_staging(&gold, &staging_gold);
    let path = Path::new(ROOT).join("code/project.toml");
    let mut toml = String::from_utf8(files.read(&path).unwrap()).unwrap();
    toml.push_str("[environments.staging.parameters]\nmin_id = 2\n[parameters]\nmin_id = 1\n");
    files.write(&path, toml.as_bytes()).unwrap();
    let models = "code/models/gold";
    write(
        &files,
        &format!("{models}/sales/big_orders.sql"),
        "SELECT id FROM orders WHERE id > $min_id",
    );
    write(
        &files,
        &format!("{models}/finance/revenue.sql"),
        "SELECT net(count(*)) AS m FROM stg_orders",
    );
    write(
        &files,
        "code/macros/net.sql",
        "CREATE MACRO net(n) AS n - 1;",
    );
    ran(&files, &database, 7, &["run", "--json"]);
    forget_candidates(&files);
    Some((files, database))
}

/// The action of the step of each of `models` in `outcome`.
fn actions<const N: usize>(outcome: &Outcome, models: [&str; N]) -> [String; N] {
    models.map(|model| step_of(outcome, model).0)
}

/// The rows the step of `model` gave in `outcome`.
fn rows(outcome: &Outcome, model: &str) -> i64 {
    let finished = outcome.of("step_finished");
    let step = finished.iter().find(|event| event["model"] == model);
    step.unwrap()["rows"].as_i64().unwrap()
}

#[test]
fn mg_req_1203_2_a_parameter_with_another_value_is_not_read_from_prod() {
    let Some((files, database)) = published("reuse-parameter") else {
        return;
    };
    let staging = ran(&files, &database, 8, &["run", "--env", "staging", "--json"]);
    let found = actions(&staging, ["orders", "big_orders", "revenue"]);
    assert_eq!(found, ["skip", "compute", "skip"]);
    // The ids are 1, 2 and 3: `prod` has the two above 1.
    assert_eq!(rows(&staging, "big_orders"), 1);

    // MG-REQ-0697: nor does a preview with another value.
    let args = [
        "preview",
        "big_orders",
        "--env",
        "staging",
        "--param",
        "min_id=0",
        "--json",
    ];
    let shown = ran(&files, &database, 9, &args);
    let preview = &shown.of("run_finished")[0]["result"]["preview"];
    assert_eq!(preview["row_count"], 3, "{shown:?}");
}

#[test]
fn mg_req_1203_2_a_model_whose_macro_changed_is_not_read_from_prod() {
    let Some((files, database)) = published("reuse-macro") else {
        return;
    };
    write(
        &files,
        "code/macros/net.sql",
        "CREATE MACRO net(n) AS n - 2;",
    );
    let staging = ran(&files, &database, 8, &["run", "--env", "staging", "--json"]);
    assert_eq!(
        actions(&staging, ["orders", "revenue"]),
        ["skip", "compute"]
    );
}

/// MG-REQ-0717.1: a published model left out of the selection is read from `prod` when its
/// definition is reused, and stops the run when it is not.
#[test]
fn mg_req_0717_a_left_out_model_is_read_from_the_gold_of_prod() {
    let Some((files, database)) = published("reuse-left-out") else {
        return;
    };
    let args = ["run", "big_orders", "--env", "staging", "--json"];
    let staging = ran(&files, &database, 8, &args);
    assert_eq!(actions(&staging, ["big_orders"]), ["compute"]);
    let ready = staging.of("plan_ready");
    assert_eq!(ready[0]["steps"].as_array().unwrap().len(), 1);
    assert_eq!(rows(&staging, "big_orders"), 1);

    let orders = "SELECT id FROM stg_orders WHERE id > 0";
    write(&files, "code/models/gold/sales/orders.sql", orders);
    forget_candidates(&files);
    let refused = run_on(&files, &database, 9, &args);
    assert_eq!(refused.exit, 1, "{refused:?}");
    let message = only_diagnostic(&refused, "MG-0720");
    assert!(message.contains("`+big_orders`"), "{message}");
    assert!(refused.of("step_started").is_empty(), "{refused:?}");
}

/// MG-REQ-0707.1: a run that both reuses and computes gold publishes nothing, and so reads no
/// result it keeps.
#[test]
fn mg_req_0707_a_withheld_publication_reads_no_kept_result() {
    let Some((files, database)) = published("reuse-withheld") else {
        return;
    };
    let args = ["run", "--env", "staging", "--json"];
    let staging = ran(&files, &database, 8, &args);
    let models = ["orders", "big_orders", "revenue"];
    assert_eq!(actions(&staging, models), ["skip", "compute", "skip"]);
    let result = result(&staging, "big_orders");
    let whole = damage(&files, &result);

    write(
        &files,
        "code/macros/net.sql",
        "CREATE MACRO net(n) AS n - 2;",
    );
    let staging = ran(&files, &database, 9, &args);
    assert_eq!(actions(&staging, models), ["skip", "skip", "compute"]);
    assert_ne!(files.read(&result).unwrap(), whole);
}
