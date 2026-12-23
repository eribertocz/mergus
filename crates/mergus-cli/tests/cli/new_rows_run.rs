//! MG-REQ-0711: a new row in a source reaches gold on the next `mergus run`, the real binary
//! on real DuckDB files: from a database, from a CSV file, and through a stored intermediate.
//! With nothing changed in the source, nothing is computed again (MG-REQ-0712), also after a
//! run that stopped once its extraction was done (MG-REQ-0707). The tests skip when the DuckDB
//! extensions are not cached and cannot be downloaded, or when Menura is not on `PATH`, and
//! `CI` is unset; in CI they fail instead.

use std::path::{Path, PathBuf};

use arrow::array::AsArray;
use arrow::compute::cast;
use arrow::datatypes::{DataType, Int64Type};
use mergus_ports::real::{RealDatabase, RealEnvironment, RealFileSystem, RealProcess};
use mergus_ports::{
    Database, DatabaseLocation, DuckLakeCatalog, Environment, FileSystem, PortError, Process,
    ProcessCommand, SqlText, quote_identifier, sql,
};
use serde_json::{Value, json};

use crate::support::{has_extensions, new_project, run, write};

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
/// `stg_orders`, which reads `raw.shop__orders`.
#[cfg(test)]
pub fn orders_project(name: &str) -> PathBuf {
    let root = new_project(name);
    let toml = root.join("project.toml");
    let mut text = String::from_utf8(RealFileSystem.read(&toml).unwrap()).unwrap();
    text.push_str("\n[gold]\nprofile = \"local\"\nlocation = \"gold\"\n");
    write(&toml, &text);
    write(&root.join("ossie").join("shop.yaml"), OSSIE);
    write(&root.join("ossie").join("latest"), "shop.yaml\n");
    write(
        &root.join("models").join("stg_orders.sql"),
        "SELECT order_id, amount FROM raw.shop__orders",
    );
    write(
        &gold_model(&root),
        "SELECT order_id, amount FROM stg_orders",
    );
    root
}

/// The file of the gold model `orders` of `root`.
#[cfg(test)]
pub fn gold_model(root: &Path) -> PathBuf {
    ["models", "gold", "sales", "orders.sql"]
        .iter()
        .fold(root.to_path_buf(), |path, part| path.join(part))
}

/// Runs `statements` on the DuckDB file `shop.duckdb` of `root`, the source `shop`.
#[cfg(test)]
pub fn in_shop(root: &Path, statements: &[&str]) {
    let database = RealDatabase::new(&root.join("cache"));
    let file = DatabaseLocation::File(root.join("shop.duckdb"));
    let mut connection = database.connect(&file).unwrap();
    for statement in statements {
        connection
            .execute(&SqlText::external(*statement), &[])
            .unwrap();
    }
}

/// `sources/shop.toml`: the database `shop.duckdb`, its table `orders` with `options`.
#[cfg(test)]
pub fn shop_source(root: &Path, options: &str) {
    let source = format!(
        "kind = \"database\"\nengine = \"duckdb\"\nlocation = \"shop.duckdb\"\n\
         \n[tables.orders]\n{options}"
    );
    write(&root.join("sources").join("shop.toml"), &source);
}

/// The rows `(order_id, amount)` of the published `gold.sales.orders` of `root`, by id.
#[cfg(test)]
pub fn gold_rows(root: &Path) -> Vec<(i64, i64)> {
    let database = RealDatabase::new(&RealEnvironment.cache_dir().unwrap());
    let mut session = database.connect(&DatabaseLocation::InMemory).unwrap();
    let gold = root.join("gold");
    let catalog = DuckLakeCatalog {
        alias: "lake".to_owned(),
        metadata: gold.join("catalog.ducklake").display().to_string(),
        data_path: format!("{}/", gold.join("data").display()),
    };
    session.attach_ducklake(&catalog).unwrap();
    let tables = session
        .query_arrow(
            &sql!(
                "SELECT table_name FROM duckdb_tables() WHERE database_name = 'lake' \
             AND table_name LIKE 'gold.sales.orders%'"
            ),
            &[],
        )
        .unwrap();
    let table = tables[0].column(0).as_string::<i32>().value(0).to_owned();
    let sql = sql!(
        "SELECT order_id, amount FROM lake.{table} ORDER BY order_id",
        table = quote_identifier(&table)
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

/// Both models of [`orders_project`] with `action`.
#[cfg(test)]
pub fn both(action: &str) -> Vec<(String, String)> {
    ["stg_orders", "orders"]
        .map(|model| (model.to_owned(), action.to_owned()))
        .to_vec()
}

const CREATE: &str = "CREATE TABLE orders (order_id BIGINT, amount BIGINT)";

#[test]
fn mg_req_0711_new_source_rows_reach_gold() {
    if !can_publish() {
        return;
    }
    for stored in [false, true] {
        let root = orders_project(&format!("new-rows-{stored}"));
        shop_source(&root, "key = \"order_id\"\n");
        if stored {
            let options = "[stg_orders]\nmaterialize = true\n";
            write(&root.join("models").join("mergus.toml"), options);
        }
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
}

#[test]
fn mg_req_0711_new_file_rows_reach_gold() {
    if !can_publish() {
        return;
    }
    let root = orders_project("new-file-rows");
    let source = "kind = \"files\"\nlocation = \"data\"\n\n[tables.orders]\n\
                  path = \"orders.csv\"\nformat = \"csv\"\nkey = \"order_id\"\n";
    write(&root.join("sources").join("shop.toml"), source);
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
    write(
        &root.join("models").join("stg_orders.sql"),
        "SELECT order_id, \
         CAST(epoch(CAST(coalesce(paid_at, updated_at) AS TIMESTAMP)) AS BIGINT) AS amount \
         FROM raw.shop__orders",
    );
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
