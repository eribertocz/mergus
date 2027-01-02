//! MG-REQ-0711: a new row in a source reaches gold on the next `mergus run`, the real binary
//! on real DuckDB files: from a database, and from a CSV file.
//! With nothing changed in the source, nothing is computed again (MG-REQ-0712), also after a
//! run that stopped once its extraction was done (MG-REQ-0707). The tests skip when the DuckDB
//! extensions are not cached and cannot be downloaded, or when Menura is not on `PATH`, and
//! `CI` is unset; in CI they fail instead.

use std::path::{Path, PathBuf};

use arrow::array::AsArray;
use arrow::compute::cast;
use arrow::datatypes::{DataType, Int64Type};
use mergus_ports::real::{RealDatabase, RealEnvironment, RealProcess};
use mergus_ports::{
    Database, DatabaseLocation, Environment, PortError, Process, ProcessCommand, SqlText, SqlValue,
    quote_qualified, sql,
};
use mergus_sim::WrittenModel;
use serde_json::{Value, json};

use crate::support::{declare, has_extensions, new_project, run, store_of, write};

/// The Ossie model of `gold.sales.orders`.
const OSSIE: &str = r#"version: "0.1.1"
semantic_model:
  - name: shop
    description: The orders of the shop.
    custom_extensions:
      - vendor_name: COMMON
        data: '{"namespace": "menura", "version": 1, "security_context": {"roles": ["analyst"], "attributes": []}}'
    datasets:
      - name: orders
        source: gold.sales.orders
        primary_key: [order_id]
        fields:
          - name: order_id
            expression: {dialects: [{dialect: ANSI_SQL, expression: order_id}]}
          - name: amount
            expression: {dialects: [{dialect: ANSI_SQL, expression: amount}]}
        custom_extensions:
          - vendor_name: COMMON
            data: '{"namespace": "menura", "version": 1, "access": {"mode": "roles", "roles": ["analyst"]}}'
    metrics:
      - name: total_amount
        expression: {dialects: [{dialect: ANSI_SQL, expression: SUM(orders.amount)}]}
"#;

/// Whether a run can publish: the DuckDB extensions are available and Menura is on `PATH`.
/// `false` skips the test, unless `CI` is set: then it fails.
#[cfg(test)]
pub fn can_publish() -> bool {
    if !has_extensions() {
        return false;
    }
    let menura = ProcessCommand {
        program: "menura".to_owned(),
        args: Vec::new(),
        current_dir: None,
        env: Vec::new(),
        clear_env: false,
    };
    let found = !matches!(RealProcess.run(&menura), Err(PortError::NotFound(_)));
    assert!(
        found || RealEnvironment.var("CI").is_none(),
        "Menura is not on PATH in CI"
    );
    found
}

/// A new project for the test `name` that publishes `gold.sales.orders`, the rows of
/// `stg_orders`, which reads `raw.orders`.
#[cfg(test)]
pub fn orders_project(name: &str) -> PathBuf {
    let root = new_project(name);
    write(&root.join("code/ossie").join("shop.yaml"), OSSIE);
    write(&root.join("code/ossie").join("latest"), "shop.yaml\n");
    declare(
        &root,
        &[
            WrittenModel::external("raw.orders", &COLUMNS),
            stg_orders("SELECT order_id, amount FROM orders"),
            gold_orders("SELECT order_id, amount FROM stg_orders"),
        ],
    );
    root
}

/// The columns of `raw.orders` and of both models of [`orders_project`].
pub const COLUMNS: [&str; 2] = ["order_id: int64", "amount: int64"];

/// The model `intermediate.stg_orders` as `sql`, which reads `orders`, the loaded table.
#[cfg(test)]
pub fn stg_orders(sql: &str) -> WrittenModel {
    WrittenModel::sql("intermediate.stg_orders", &["raw.orders"], &COLUMNS, sql)
}

/// The model `gold.sales.orders` as `sql`, which reads `stg_orders`.
#[cfg(test)]
pub fn gold_orders(sql: &str) -> WrittenModel {
    let inputs = ["intermediate.stg_orders"];
    WrittenModel::sql("gold.sales.orders", &inputs, &COLUMNS, sql)
}

/// Runs `statements` on the DuckDB file `shop.duckdb` of `root`, the source `shop`.
#[cfg(test)]
pub fn in_shop<S: Clone + Into<String>>(root: &Path, statements: &[S]) {
    let database = RealDatabase::new(&root.join("cache"));
    let file = DatabaseLocation::File(root.join("shop.duckdb"));
    let mut connection = database.connect(&file).unwrap();
    for statement in statements {
        connection
            .execute(&SqlText::external(statement.clone()), &[])
            .unwrap();
    }
}

/// `code/sources/shop.toml`: the database `shop.duckdb`, its table `orders` with `options`.
#[cfg(test)]
pub fn shop_source(root: &Path, options: &str) {
    let source = format!(
        "kind = \"database\"\nengine = \"duckdb\"\nlocation = \"shop.duckdb\"\n\
         \n[tables.orders]\n{options}"
    );
    write(&root.join("code/sources").join("shop.toml"), &source);
}

/// The rows `(order_id, amount)` of the published `gold.sales.orders` of `root`, by id.
#[cfg(test)]
pub fn gold_rows(root: &Path) -> Vec<(i64, i64)> {
    let (mut session, store) = store_of(root);
    let tables = session
        .query_arrow(
            &sql!(
                "SELECT table_name FROM duckdb_tables() WHERE database_name = ? \
                 AND schema_name = 'gold' AND table_name LIKE 'sales.orders%'"
            ),
            &[SqlValue::Text(store.clone())],
        )
        .unwrap();
    let table = tables[0].column(0).as_string::<i32>().value(0).to_owned();
    let sql = sql!(
        "SELECT order_id, amount FROM {table} ORDER BY order_id",
        table = quote_qualified(&[&store, "gold", &table])
    );
    let batches = session.query_arrow(&sql, &[]).unwrap();
    let mut rows = Vec::new();
    for batch in &batches {
        let column = |index: usize| cast(batch.column(index), &DataType::Int64).unwrap();
        let (ids, amounts) = (column(0), column(1));
        let ids = ids.as_primitive::<Int64Type>().values().to_vec();
        let amounts = amounts.as_primitive::<Int64Type>().values().to_vec();
        rows.extend(ids.into_iter().zip(amounts));
    }
    rows
}

/// The events of a run of `root` that succeeded.
#[cfg(test)]
pub fn succeeded(root: &Path) -> Vec<Value> {
    let (events, code, stderr) = run(root, &[]);
    assert_eq!(code, Some(0), "{events:?}\n{stderr}");
    events
}

/// The one `plan_ready` of `events`: each model with its action.
#[cfg(test)]
pub fn actions(events: &[Value]) -> Vec<(String, String)> {
    let ready: Vec<&Value> = events
        .iter()
        .filter(|event| event["type"] == "plan_ready")
        .collect();
    assert_eq!(ready.len(), 1, "{events:?}");
    ready[0]["steps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|step| {
            let text = |key: &str| step[key].as_str().unwrap().to_owned();
            (text("model"), text("action"))
        })
        .collect()
}

/// The models `events` computes, sorted.
#[cfg(test)]
pub fn computed(events: &[Value]) -> Vec<String> {
    let steps = actions(events).into_iter();
    let mut found: Vec<String> = steps
        .filter(|(_, action)| action == "compute")
        .map(|(model, _)| model)
        .collect();
    found.sort();
    found
}

/// Both models of [`orders_project`] with `action`.
#[cfg(test)]
pub fn both(action: &str) -> Vec<(String, String)> {
    ["intermediate.stg_orders", "gold.sales.orders"]
        .map(|model| (model.to_owned(), action.to_owned()))
        .to_vec()
}

const CREATE: &str = "CREATE TABLE orders (order_id BIGINT, amount BIGINT)";

#[test]
fn mg_req_0711_new_source_rows_reach_gold() {
    if !can_publish() {
        return;
    }
    let root = orders_project("new-rows");
    shop_source(&root, "key = \"order_id\"\n");
    in_shop(
        &root,
        &[CREATE, "INSERT INTO orders VALUES (1, 10), (2, 20)"],
    );
    let change = || {
        in_shop(
            &root,
            &[
                "UPDATE orders SET amount = 99 WHERE order_id = 2",
                "INSERT INTO orders VALUES (3, 30)",
            ],
        );
    };
    new_rows_reach_gold(&root, &change);
}

#[test]
fn mg_req_0711_new_file_rows_reach_gold() {
    if !can_publish() {
        return;
    }
    let root = orders_project("new-file-rows");
    let source = "kind = \"files\"\nlocation = \"data\"\n\n[tables.orders]\n\
                  path = \"orders.csv\"\nformat = \"csv\"\nkey = \"order_id\"\n";
    write(&root.join("code/sources").join("shop.toml"), source);
    let file = root.join("data").join("orders.csv");
    write(&file, "order_id,amount\n1,10\n2,20\n");
    new_rows_reach_gold(&root, &|| {
        write(&file, "order_id,amount\n1,10\n2,99\n3,30\n");
    });
}

/// Runs `root` before and after `change`, which sets the amount of order 2 to 99 and adds
/// order 3: gold follows, and a run with nothing changed computes nothing.
#[cfg(test)]
fn new_rows_reach_gold(root: &Path, change: &dyn Fn()) {
    assert_eq!(actions(&succeeded(root)), both("compute"));
    assert_eq!(gold_rows(root), [(1, 10), (2, 20)]);
    assert_eq!(actions(&succeeded(root)), both("skip"));
    change();
    assert_eq!(actions(&succeeded(root)), both("compute"));
    assert_eq!(gold_rows(root), [(1, 10), (2, 99), (3, 30)]);
    assert_eq!(actions(&succeeded(root)), both("skip"));
}

#[test]
fn mg_req_0711_deleted_source_rows_leave_gold() {
    if !can_publish() {
        return;
    }
    let root = orders_project("deleted-rows");
    // Without a key, no load can tell what changed: each one gives a new token.
    shop_source(&root, "");
    in_shop(
        &root,
        &[CREATE, "INSERT INTO orders VALUES (1, 10), (2, 20)"],
    );
    assert_eq!(actions(&succeeded(&root)), both("compute"));
    in_shop(&root, &["DELETE FROM orders WHERE order_id = 1"]);
    assert_eq!(actions(&succeeded(&root)), both("compute"));
    assert_eq!(gold_rows(&root), [(2, 20)]);
    assert_eq!(actions(&succeeded(&root)), both("compute"));
}

#[test]
fn mg_req_0707_run_stopped_after_extraction_resumes_without_computing_twice() {
    if !can_publish() {
        return;
    }
    let root = orders_project("stopped-run");
    shop_source(&root, "key = \"order_id\"\nincremental = \"updated_at\"\n");
    in_shop(
        &root,
        &[
            "CREATE TABLE orders (order_id BIGINT, amount BIGINT, updated_at TIMESTAMP)",
            "INSERT INTO orders SELECT range, range, TIMESTAMP '2026-01-01' FROM range(1000)",
        ],
    );
    // The limit is checked once the extraction is done, before any step.
    let (events, code, stderr) = run(&root, &["--max-bytes-scanned", "1"]);
    assert_eq!(code, Some(1), "{events:?}\n{stderr}");
    let codes: Vec<&Value> = events
        .iter()
        .filter(|event| event["type"] == "diagnostic")
        .map(|event| &event["code"])
        .collect();
    assert_eq!(codes, [&json!("MG-0705")]);
    // The source did not change: the rows the stopped run read are computed once.
    assert_eq!(actions(&succeeded(&root)), both("compute"));
    assert_eq!(gold_rows(&root).len(), 1_000);
    assert_eq!(actions(&succeeded(&root)), both("skip"));
    in_shop(
        &root,
        &["INSERT INTO orders VALUES (1000, 7, TIMESTAMP '2026-01-02')"],
    );
    assert_eq!(actions(&succeeded(&root)), both("compute"));
    assert_eq!(gold_rows(&root).last(), Some(&(1_000, 7)));
}

#[test]
fn mg_req_0512_timestamptz_source_column_is_loaded() {
    if !can_publish() {
        return;
    }
    let root = orders_project("timestamptz");
    shop_source(&root, "key = \"order_id\"\nincremental = \"updated_at\"\n");
    in_shop(
        &root,
        &[
            "CREATE TABLE orders (order_id BIGINT, amount BIGINT, paid_at TIMESTAMPTZ, \
             updated_at TIMESTAMPTZ)",
            "INSERT INTO orders VALUES \
             (1, 10, '2026-01-01 05:00:00-05', '2026-01-01 05:00:00-05'), \
             (2, 20, NULL, '2026-01-01 12:00:00+00')",
        ],
    );
    let columns = [
        "order_id: int64",
        "amount: int64",
        "paid_at: timestamptz",
        "updated_at: timestamptz",
    ];
    let seconds = "SELECT order_id, \
         CAST(epoch(CAST(coalesce(paid_at, updated_at) AS TIMESTAMP)) AS BIGINT) AS amount \
         FROM orders";
    let loaded = WrittenModel::external("raw.orders", &columns);
    declare(&root, &[loaded, stg_orders(seconds)]);
    succeeded(&root);
    let (ten, noon) = (1_767_261_600, 1_767_268_800);
    assert_eq!(gold_rows(&root), [(1, ten), (2, noon)]);
    in_shop(
        &root,
        &["INSERT INTO orders VALUES (3, 30, NULL, '2026-01-02 00:00:00+00')"],
    );
    succeeded(&root);
    assert_eq!(gold_rows(&root), [(1, ten), (2, noon), (3, 1_767_312_000)]);
}
