//! MG-REQ-0711: the raw token of each kind of table a model reads: a file table without a key,
//! a source with `raw = false`, a seed and a table no load wrote; what `mergus plan` says of
//! them without extracting (MG-REQ-0711.2); and a model incremental by period, computed whole
//! (MG-REQ-0652.4). The tests skip as those of [`crate::new_rows_run`].

use std::path::Path;

use mergus_ports::ProcessCommand;
use mergus_ports::real::{RealFileSystem, RealProcess};
use mergus_ports::{FileSystem, Process};

use crate::new_rows_run::{
    actions, both, can_publish, gold_model, gold_rows, in_shop, orders_project, shop_source,
    succeeded,
};
use crate::support::write;

/// The standard output and error of `mergus plan` in `root`, which succeeded.
#[cfg(test)]
fn planned(root: &Path) -> String {
    let command = ProcessCommand {
        program: env!("CARGO_BIN_EXE_mergus").to_owned(),
        args: vec!["plan".to_owned()],
        current_dir: Some(root.to_path_buf()),
        env: Vec::new(),
        clear_env: false,
    };
    let output = RealProcess.run(&command).unwrap();
    let text = [output.stdout, output.stderr]
        .map(|bytes| String::from_utf8(bytes).unwrap())
        .concat();
    assert_eq!(output.code, Some(0), "{text}");
    text
}

#[test]
fn mg_req_0711_rows_of_a_changed_file_leave_gold() {
    if !can_publish() {
        return;
    }
    let root = orders_project("file-rows-leave");
    let source = "kind = \"files\"\nlocation = \"data\"\n\n[tables.orders]\n\
                  path = \"*.csv\"\nformat = \"csv\"\n";
    write(&root.join("sources").join("shop.toml"), source);
    let file = |name: &str| root.join("data").join(name);
    write(&file("a.csv"), "order_id,amount\n1,10\n");
    write(&file("b.csv"), "order_id,amount\n2,20\n");
    assert_eq!(actions(&succeeded(&root)), both("compute"));
    assert_eq!(actions(&succeeded(&root)), both("skip"));
    // The file has no row now: its earlier rows leave, and `__changes` gets none.
    write(&file("b.csv"), "order_id,amount\n");
    assert_eq!(actions(&succeeded(&root)), both("compute"));
    assert_eq!(gold_rows(&root), [(1, 10)]);
    assert_eq!(actions(&succeeded(&root)), both("skip"));
}

#[test]
fn mg_req_0711_source_without_raw_is_computed_on_every_run() {
    if !can_publish() {
        return;
    }
    let root = orders_project("raw-off-rows");
    let source = "kind = \"database\"\nengine = \"duckdb\"\nlocation = \"shop.duckdb\"\n\
                  raw = false\n\n[tables.orders]\nkey = \"order_id\"\ndeletes = \"none\"\n";
    write(&root.join("sources").join("shop.toml"), source);
    in_shop(
        &root,
        &[
            "CREATE TABLE orders (order_id BIGINT, amount BIGINT)",
            "INSERT INTO orders VALUES (1, 10)",
        ],
    );
    assert_eq!(actions(&succeeded(&root)), both("compute"));
    in_shop(&root, &["INSERT INTO orders VALUES (2, 20)"]);
    assert_eq!(actions(&succeeded(&root)), both("compute"));
    assert_eq!(gold_rows(&root), [(1, 10), (2, 20)]);
}

#[test]
fn mg_req_0711_changed_seed_reaches_gold() {
    if !can_publish() {
        return;
    }
    let root = orders_project("seed-rows");
    write(
        &root.join("models").join("stg_orders.sql"),
        "SELECT id AS order_id, id * 10 AS amount FROM raw.seed__codes",
    );
    assert_eq!(actions(&succeeded(&root)), both("compute"));
    assert_eq!(gold_rows(&root), [(7, 70), (8, 80)]);
    assert_eq!(actions(&succeeded(&root)), both("skip"));
    write(&root.join("seeds").join("codes.csv"), "id\n7\n9\n");
    assert_eq!(actions(&succeeded(&root)), both("compute"));
    assert_eq!(gold_rows(&root), [(7, 70), (9, 90)]);
}

#[test]
fn mg_req_0711_plan_extracts_nothing_and_says_a_run_may_compute() {
    if !can_publish() {
        return;
    }
    let root = orders_project("plan-tokens");
    shop_source(&root, "key = \"order_id\"\n");
    in_shop(
        &root,
        &[
            "CREATE TABLE orders (order_id BIGINT, amount BIGINT)",
            "INSERT INTO orders VALUES (1, 10)",
        ],
    );
    let first = planned(&root);
    assert!(first.contains("compute stg_orders (no_result)"), "{first}");
    let catalogs = root.parent().unwrap().join("catalogs");
    assert_eq!(
        RealFileSystem.list_dir(&catalogs).unwrap(),
        [] as [std::path::PathBuf; 0],
        "`mergus plan` creates no catalog"
    );

    succeeded(&root);
    // The first line names the plan by its hash.
    let id = |text: &str| text.lines().next().unwrap().to_owned();
    let loaded = id(&planned(&root));
    assert_ne!(loaded, id(&first), "the token of the load enters the plan");
    in_shop(&root, &["INSERT INTO orders VALUES (2, 20)"]);
    // The tokens are those of the last loads: the new row is not seen, and it is said.
    let text = planned(&root);
    assert_eq!(id(&text), loaded);
    for model in ["stg_orders", "orders"] {
        let said = format!("{model}: a run extracts its sources first and may compute it");
        assert!(text.contains(&said), "{text}");
    }
    assert_eq!(actions(&succeeded(&root)), both("compute"));
    assert_eq!(gold_rows(&root), [(1, 10), (2, 20)]);
}

#[test]
fn mg_req_0652_period_model_whose_input_changed_is_computed_whole() {
    if !can_publish() {
        return;
    }
    let root = orders_project("period-rows");
    shop_source(&root, "key = \"order_id\"\n");
    in_shop(
        &root,
        &[
            "CREATE TABLE orders (order_id BIGINT, amount BIGINT, sold_at TIMESTAMP)",
            "INSERT INTO orders VALUES (1, 10, '2026-01-01'), (2, 20, '2026-02-01')",
        ],
    );
    write(
        &root.join("models").join("stg_orders.sql"),
        "SELECT order_id, amount, sold_at FROM raw.shop__orders",
    );
    write(
        &gold_model(&root),
        "SELECT order_id, amount, sold_at FROM stg_orders",
    );
    let gold = gold_model(&root);
    write(
        &gold.with_file_name("mergus.toml"),
        "[orders]\nrefresh = \"incremental\"\npartition_by = \"sold_at:month\"\nlookback = 1\n",
    );
    assert_eq!(actions(&succeeded(&root)), both("compute"));
    in_shop(
        &root,
        &[
            "UPDATE orders SET amount = 11 WHERE order_id = 1",
            "INSERT INTO orders VALUES (3, 30, '2026-03-01')",
        ],
    );
    assert_eq!(actions(&succeeded(&root)), both("compute"));
    assert_eq!(gold_rows(&root), [(1, 11), (2, 20), (3, 30)]);
}
