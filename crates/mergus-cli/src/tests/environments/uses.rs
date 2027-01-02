//! MG-REQ-1201.1 with MG-REQ-1203: an environment computes a model that changed since `prod`
//! published it, and reads the rows of `prod` of the ones that did not.

use mergus_ports::FileSystem;
use mergus_ports::real::{RealDatabase, RealFileSystem};
use mergus_sim::SimFileSystem;

use super::{forget_candidates, only_diagnostic, ran, step_of, with_staging, write};
use crate::tests::Outcome;
use crate::tests::kept_results::{damage, result};
use crate::tests::publish::{lake, run_on};

/// The project of [`with_staging`], published to `prod`, and changed since: `big_orders` leaves
/// out one row more.
fn published(name: &str) -> Option<(SimFileSystem, RealDatabase)> {
    let (gold, database) = lake(name)?;
    let staging_gold = gold.join("staging");
    // DuckLake writes its data on the real file system.
    RealFileSystem
        .create_dir_all(&staging_gold.join("data"))
        .unwrap();
    let files = with_staging(&gold, &staging_gold);
    ran(&files, &database, 7, &["run", "--json"]);
    forget_candidates(&files);
    write(
        &files,
        "code/models/gold/sales/big_orders.sql",
        "SELECT id FROM orders WHERE id > 2",
    );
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

/// MG-REQ-0717.1: a published model left out of the selection is read from `prod` when its
/// definition is reused, and stops the run when it is not.
#[test]
fn mg_req_0717_a_left_out_model_is_read_from_the_gold_of_prod() {
    let Some((files, database)) = published("reuse-left-out") else {
        return;
    };
    let args = ["run", "gold.sales.big_orders", "--env", "staging", "--json"];
    let staging = ran(&files, &database, 8, &args);
    assert_eq!(actions(&staging, ["gold.sales.big_orders"]), ["compute"]);
    let ready = staging.of("plan_ready");
    assert_eq!(ready[0]["steps"].as_array().unwrap().len(), 1);
    assert_eq!(rows(&staging, "gold.sales.big_orders"), 1);

    let orders = "SELECT id FROM stg_orders WHERE id > 0";
    write(&files, "code/models/gold/sales/orders.sql", orders);
    forget_candidates(&files);
    let refused = run_on(&files, &database, 9, &args);
    assert_eq!(refused.exit, 1, "{refused:?}");
    let message = only_diagnostic(&refused, "MG-0720");
    assert!(message.contains("`+gold.sales.big_orders`"), "{message}");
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
    let models = [
        "gold.sales.orders",
        "gold.sales.big_orders",
        "gold.finance.revenue",
    ];
    assert_eq!(actions(&staging, models), ["skip", "compute", "skip"]);
    let result = result(&staging, "gold.sales.big_orders");
    let whole = damage(&files, &result);

    write(
        &files,
        "code/models/gold/finance/revenue.sql",
        "SELECT count(*) - 2 AS n FROM stg_orders",
    );
    let staging = ran(&files, &database, 9, &args);
    assert_eq!(actions(&staging, models), ["skip", "skip", "compute"]);
    assert_ne!(files.read(&result).unwrap(), whole);
}
