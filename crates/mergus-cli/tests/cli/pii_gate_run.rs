//! MG-REQ-1035.5 and MG-REQ-1036.1: with the real binary on the demo project, whose source
//! allows `orders.amount` with the label `pii`, `mergus run` refuses the gold model that
//! publishes the column in stage 4 (`MG-1010`, exit code 1) until the model allows it. The
//! test skips when the DuckDB extensions are not cached and cannot be downloaded, and `CI` is
//! unset; in CI it fails instead.

#![cfg(test)]

use crate::new_rows_run::can_publish;
use crate::support::{declare, published_in};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use mergus_catalog::CatalogStore;
use mergus_ports::real::{RealEnvironment, RealFileSystem, RealProcess};
use mergus_ports::{
    Environment, FileSystem, PortError, Process, ProcessCommand, quote_integer, sql,
};
use mergus_sim::WrittenModel;
use serde_json::Value;

/// Runs the real binary with `args` in `root`: its exit code, standard output and error.
fn mergus(root: &Path, args: &[&str]) -> (Option<i32>, String, String) {
    let command = ProcessCommand {
        program: env!("CARGO_BIN_EXE_mergus").to_owned(),
        args: args.iter().map(|arg| (*arg).to_owned()).collect(),
        current_dir: Some(root.to_path_buf()),
        env: Vec::new(),
        clear_env: false,
    };
    let output = RealProcess.run(&command).unwrap();
    (
        output.code,
        String::from_utf8(output.stdout).unwrap(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

/// Appends `text` to the file `path`.
fn append(path: &Path, text: &str) {
    let mut contents = RealFileSystem.read(path).unwrap_or_default();
    contents.extend_from_slice(text.as_bytes());
    RealFileSystem.write(path, &contents).unwrap();
}

/// The columns of the demo that hold no personal data, with their types.
const PLAIN: [(&str, &str); 2] = [("id", "int64"), ("ordered_on", "date")];

/// Writes the gold model `orders`, which reads `raw.orders` with `sql` and whose `columns` have
/// each a type and, when it says so, whether it is `personal_data`.
fn orders(root: &Path, sql: &str, columns: &[(&str, &str, Option<bool>)]) {
    let columns = columns.iter().map(|(name, data_type, personal)| {
        let personal = personal.map(|it| format!(", personal_data: {it}"));
        format!(
            "{name}: {{type: {data_type}{}}}",
            personal.unwrap_or_default()
        )
    });
    let columns: Vec<String> = columns.collect();
    let columns: Vec<&str> = columns.iter().map(String::as_str).collect();
    let model = WrittenModel::sql("gold.sales.orders", &["raw.orders"], &columns, sql);
    declare(root, &[model.at("code/models/gold/sales")]);
}

/// Writes the gold model `orders` of the demo, whose column `amount` says `personal`.
fn amount_says(root: &Path, personal: Option<bool>) {
    let [id, day] = PLAIN.map(|(name, data_type)| (name, data_type, None));
    let amount = ("amount", "'decimal(18,2)'", personal);
    let sql = "SELECT id, ordered_on, amount FROM orders\n";
    orders(root, sql, &[id, day, amount]);
}

/// A new demo project whose source allows `orders.amount`.
fn demo() -> PathBuf {
    let root = crate::scratch::new_in(env!("CARGO_TARGET_TMPDIR"), "mergus-cli-pii").join("demo");
    RealFileSystem.create_dir_all(&root).unwrap();
    let (code, _, stderr) = mergus(&root, &["init", "--demo", "--yes"]);
    assert_eq!(code, Some(0), "{stderr}");
    append(
        &root.join("code/sources").join("shop.toml"),
        "\n[pii]\n\"orders.amount\" = { allow = true, reason = \"a test of the gold gate\" }\n",
    );
    root
}

#[test]
fn mg_req_1036_1_run_refuses_gold_pii_in_stage4() {
    if !can_publish() {
        return;
    }
    let root = demo();
    let (code, stdout, stderr) = mergus(&root, &["run"]);
    assert_eq!(code, Some(1), "{stdout}\n{stderr}");
    assert!(stderr.contains("MG-1010"), "{stderr}");
    assert!(stderr.contains("model `gold.sales.orders`"), "{stderr}");
    let fix = "write `personal_data: true` in the column `amount` of the declaration";
    assert!(stderr.contains(fix), "{stderr}");

    amount_says(&root, Some(true));
    let (code, stdout, stderr) = mergus(&root, &["run"]);
    assert_eq!(code, Some(0), "{stdout}\n{stderr}");
}

/// A query, one of its columns, and all of them with their types.
type Unfollowed = (
    &'static str,
    &'static str,
    &'static [(&'static str, &'static str)],
);

/// Queries of the raw table `orders`, each with the column that is not followed or holds
/// `amount`, and the columns it gives.
const PERSONAL: [Unfollowed; 7] = [
    (
        "SELECT * RENAME (amount AS total) FROM orders",
        "total",
        &[PLAIN[0], PLAIN[1], ("total", MONEY)],
    ),
    (
        "SELECT o.* RENAME (o.amount AS total) FROM orders AS o",
        "total",
        &[PLAIN[0], PLAIN[1], ("total", MONEY)],
    ),
    (
        "SELECT * FROM (SELECT 1::DECIMAL(18,2) AS amount) FULL JOIN \
             (SELECT amount FROM orders) USING (amount)",
        "amount",
        &[("amount", MONEY)],
    ),
    (
        "SELECT #3 AS id, id AS other FROM orders",
        "id",
        &[("id", MONEY), ("other", "int64")],
    ),
    (
        "SELECT CAST(o AS VARCHAR) AS whole FROM orders AS o",
        "whole",
        &[("whole", "string")],
    ),
    (
        "SELECT list(o.amount ORDER BY o.id) AS paid FROM orders AS o",
        "paid",
        &[("paid", "{list: 'decimal(18,2)'}")],
    ),
    (
        "SELECT id, amount AS paid FROM orders UNION BY NAME \
             SELECT NULL AS paid, id FROM orders",
        "paid",
        &[("id", "int64"), ("paid", MONEY)],
    ),
];

/// The type of `amount`.
const MONEY: &str = "'decimal(18,2)'";

/// The gold model `orders`, whose code is each one of [`PERSONAL`], publishes the column
/// `amount` of the raw table under the name beside it. No run publishes it: the gate of stage 4,
/// or the one of stage 6 for a code that is not followed, asks for its declaration.
#[test]
fn mg_req_1036_1_a_gold_column_keeps_the_labels_of_what_it_reads() {
    if !can_publish() {
        return;
    }
    let root = demo();
    for (code, published, columns) in PERSONAL {
        let columns = columns.iter().map(|(name, kind)| (*name, *kind, None));
        orders(&root, code, &columns.collect::<Vec<_>>());
        let (status, stdout, stderr) = mergus(&root, &["run"]);
        assert_eq!(status, Some(1), "{code}: {stdout}\n{stderr}");
        assert!(stderr.contains("MG-1010"), "{code}: {stderr}");
        let entry = format!("write `personal_data: true` in the column `{published}`");
        assert!(stderr.contains(&entry), "{code}: {stderr}");
    }
}

/// Whether Menura, which stage 6 asks about the gold schema, is found. `false` skips the test,
/// unless `CI` is set: then it fails.
fn has_menura() -> bool {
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
        "Menura is missing in CI"
    );
    found
}

/// The columns that `stderr` says to write `personal_data: <decision>` in.
fn entries(stderr: &str, decision: bool) -> BTreeSet<String> {
    let start = format!("write `personal_data: {decision}` in the column `");
    let texts = stderr.split(&start).skip(1);
    texts
        .filter_map(|text| Some(text.split_once('`')?.0.to_owned()))
        .collect()
}

/// The columns of a query that no parse follows, with `personal` as what `amount` says and the
/// contrary what the others say.
fn unfollowed(personal: Option<bool>) -> [(&'static str, &'static str, Option<bool>); 4] {
    let other = personal.map(|it| !it);
    let [id, day] = PLAIN.map(|(name, data_type)| (name, data_type, other));
    [
        id,
        day,
        ("amount", MONEY, personal),
        ("total", "int64", other),
    ]
}

/// Following the lines of the error publishes: `true` for the personal column, `false` for the
/// others.
#[test]
fn mg_req_1036_2_the_lines_of_the_error_publish_the_model() {
    if !can_publish() || !has_menura() {
        return;
    }
    let root = demo();
    let code = "SELECT id, ordered_on, amount, (SELECT count(*) FROM orders) AS total \
                FROM orders\n";
    orders(&root, code, &unfollowed(None));
    let (status, stdout, stderr) = mergus(&root, &["run"]);
    assert_eq!(status, Some(1), "{stdout}\n{stderr}");
    assert!(
        stderr.contains("does not follow a subquery in the select list"),
        "{stderr}"
    );
    let columns: BTreeSet<String> = ["amount", "id", "ordered_on", "total"]
        .map(str::to_owned)
        .into();
    assert_eq!(entries(&stderr, true), columns, "{stderr}");
    assert_eq!(entries(&stderr, false), columns, "{stderr}");

    orders(&root, code, &unfollowed(Some(true)));
    let (status, stdout, stderr) = mergus(&root, &["run"]);
    assert_eq!(status, Some(0), "{stdout}\n{stderr}");
}

/// A gold `*` over a model whose code is not followed is refused before anything is published.
#[test]
fn mg_req_1036_2_a_star_over_a_model_that_is_not_followed_is_refused() {
    if !can_publish() {
        return;
    }
    let root = demo();
    let columns = unfollowed(None).map(|(name, data_type, _)| format!("{name}: {data_type}"));
    let columns = columns.each_ref().map(String::as_str);
    let code = "SELECT id, ordered_on, amount, (SELECT 1::BIGINT) AS total FROM orders\n";
    let stg = ["stg: intermediate.stg_orders"];
    let gold = WrittenModel::sql("gold.sales.orders", &stg, &columns, "SELECT * FROM stg\n");
    declare(
        &root,
        &[
            WrittenModel::sql("intermediate.stg_orders", &["raw.orders"], &columns, code),
            gold.at("code/models/gold/sales"),
        ],
    );
    // The second run computes nothing: both results are there.
    for _ in 0..2 {
        let (status, stdout, stderr) = mergus(&root, &["run"]);
        assert_eq!(status, Some(1), "{stdout}\n{stderr}");
        assert!(
            stderr.contains("does not follow a `*` over `intermediate.stg_orders`"),
            "{stderr}"
        );
        assert!(stderr.contains("the gold column `amount`"), "{stderr}");
    }
}

/// The physical table of each table of the published manifest, by name.
fn published(root: &Path) -> BTreeMap<String, String> {
    let catalog = CatalogStore::local(&RealFileSystem, &published_in(root));
    let id = catalog.latest("prod").unwrap().unwrap();
    let manifest: Value = serde_json::from_slice(&catalog.read_manifest(&id).unwrap()).unwrap();
    let text = |value: &Value| value.as_str().unwrap().to_owned();
    let tables = manifest["tables"].as_array().unwrap().iter();
    tables
        .map(|table| (text(&table["name"]), text(&table["physical"])))
        .collect()
}

/// The result of a refused run stays in the store. No later run publishes it: neither one that
/// computes nothing, nor one of a model below it alone; and a result that is published is
/// checked again.
#[test]
fn mg_req_1036_2_a_refused_result_is_not_published_later() {
    if !can_publish() || !has_menura() {
        return;
    }
    let root = demo();
    let runs = |args: &[&str], expected: i32| {
        let (status, stdout, stderr) = mergus(&root, args);
        assert_eq!(status, Some(expected), "{args:?}: {stdout}\n{stderr}");
        let refused = stderr.contains("the gold column `amount`");
        assert_eq!(refused, expected == 1, "{stderr}");
    };
    let code = |total: usize| {
        let total = quote_integer(total);
        sql!(
            "SELECT id, ordered_on, amount, (SELECT {total}::BIGINT) AS total FROM orders",
            total
        )
        .to_string()
    };
    orders(&root, &code(1), &unfollowed(Some(true)));
    let below = "SELECT count(*) AS total FROM orders";
    let inputs = ["gold.sales.orders"];
    let below = WrittenModel::sql("gold.sales.below", &inputs, &["total: int64"], below);
    declare(&root, &[below]);
    runs(&["run"], 0);
    let before = published(&root);

    // It is published, and what its columns say is gone.
    orders(&root, &code(1), &unfollowed(None));
    runs(&["run"], 1);

    orders(&root, &code(2), &unfollowed(None));
    for args in [["run"].as_slice(), &["run"], &["run", "gold.sales.orders"]] {
        runs(args, 1);
        assert_eq!(published(&root), before, "{args:?}");
    }
    runs(&["run", "gold.sales.below"], 0);
    assert_eq!(
        published(&root)["gold.sales.orders"],
        before["gold.sales.orders"]
    );
}
