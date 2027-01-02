//! How far the lineage of each table can be trusted, and who says it (MG-REQ-1129).

use std::collections::BTreeMap;
use std::path::Path;

use mergus_ports::FileSystem;
use mergus_ports::real::RealFileSystem;
use serde_json::Value;

use super::{events, external, model, shop};
use crate::support::{published_in, said, write};

/// The state and the cause of each of `tables`, by its name.
#[cfg(test)]
fn states(tables: &Value) -> BTreeMap<String, (String, String)> {
    let text = |value: &Value| value.as_str().unwrap_or("-").to_owned();
    let tables = tables.as_array().unwrap().iter();
    tables
        .map(|table| {
            let name = table.get("name").or_else(|| table.get("model")).unwrap();
            let state = (text(&table["lineage"]), text(&table["lineage_cause"]));
            (text(name), state)
        })
        .collect()
}

/// The one document that `mergus <args> --json` prints in `root`.
#[cfg(test)]
fn document(root: &Path, args: &[&str]) -> Value {
    let (out, code, stderr) = said(root, &[args, &["--json"]].concat());
    assert_eq!(code, Some(0), "{args:?}: {out}\n{stderr}");
    serde_json::from_str(&out).unwrap()
}

/// The current manifest of `prod` in `root`.
#[cfg(test)]
fn manifest(root: &Path) -> Value {
    let published = published_in(root).join("catalog");
    let read = |path: &Path| -> Value {
        serde_json::from_slice(&RealFileSystem.read(path).unwrap()).unwrap()
    };
    let latest = read(&published.join("envs/prod/latest"));
    let id = latest["manifest_id"].as_str().unwrap().to_owned();
    read(&published.join(format!("manifests/{id}.json")))
}

/// Writes the model `name` of gold in Python, which reads `inputs`.
#[cfg(test)]
fn python(root: &Path, name: &str, inputs: &[&str]) {
    let named: Vec<String> = (0..inputs.len()).map(|at| format!("i{at}")).collect();
    let given: Vec<String> = named
        .iter()
        .zip(inputs)
        .map(|(local, table)| format!("{local}: {table}"))
        .collect();
    let code = match named.first() {
        Some(first) => format!("def model({}):\n    return {first}\n", named.join(", ")),
        None => "import polars as pl\n\n\ndef model():\n    return pl.LazyFrame({\"id\": [1]})\n"
            .to_owned(),
    };
    write(&root.join(format!("code/models/{name}.py")), &code);
    let text = format!(
        "pauta: 1\nname: gold.{name}\ninputs: {{{}}}\ncode: {{python: {name}.py}}\n\
         columns: {{id: int64}}\n",
        given.join(", ")
    );
    write(&root.join(format!("code/models/{name}.model.yaml")), &text);
}

// size: one project with a model for each state, from the plan to the published catalog
#[test]
fn mg_req_1129_lineage_state_and_cause() {
    let tables = "[tables.orders]\nkey = \"id\"\n\n[tables.shops]\nkey = \"id\"\n";
    let statements = [
        "CREATE TABLE orders (id BIGINT, shop BIGINT)",
        "INSERT INTO orders VALUES (1, 1)",
        "CREATE TABLE shops (id BIGINT)",
        "INSERT INTO shops VALUES (1)",
    ];
    let Some(root) = shop("pauta-trust", tables, &statements) else {
        return;
    };
    external(&root, "orders", "id: int64, shop: int64");
    external(&root, "shops", "id: int64");
    let id = "columns: {id: int64}\n";
    let sql = |name: &str, inputs: &str, code: &str| {
        let file = name.rsplit('.').next().unwrap();
        model(
            &root,
            file,
            &format!("name: {name}\ninputs: {{{inputs}}}\n{id}"),
            code,
        );
    };
    // `orders` is a table of raw and one of intermediate: each input says which.
    sql(
        "intermediate.orders",
        "orders: raw.orders",
        "SELECT id FROM orders",
    );
    sql(
        "gold.all",
        "orders: intermediate.orders, s: raw.shops",
        "SELECT * FROM orders JOIN s USING (id)",
    );
    sql("gold.made", "", "SELECT i::BIGINT AS id FROM range(2) t(i)");
    sql("gold.of_made", "m: gold.made", "SELECT * FROM m");
    sql(
        "gold.mixed",
        "m: gold.made, s: raw.shops",
        "SELECT id FROM m JOIN s USING (id)",
    );
    sql(
        "gold.valued",
        "s: raw.shops",
        "SELECT id\nFROM s\nUNION ALL\nFROM (VALUES (9::BIGINT)) v(id)",
    );
    python(&root, "forecast", &["raw.orders", "raw.shops"]);
    write(
        &root.join("code/models/forecast.py"),
        "def model(i0, i1):\n    return i0.select(\"id\").join(i1, on=\"id\")\n",
    );
    python(&root, "alone", &[]);
    sql("gold.of_forecast", "f: gold.forecast", "SELECT id FROM f");

    let python_cause = "`code/models/forecast.model.yaml` line 4: `gold.forecast` passes through Python: \
                        Mergus knows the tables it was given, and not what else it read";
    let none = |file: &str| {
        format!(
            "`code/models/{file}.model.yaml` line 2: `gold.{file}` uses no table of raw: its \
             lineage is not guaranteed"
        )
    };
    let made = "`code/models/valued.sql` line 4: `gold.valued` has rows that come from no table: \
                Mergus knows the tables it reads, and not where these come from";
    let expected: BTreeMap<String, (String, String)> = [
        ("gold.all", "complete", "-".to_owned()),
        ("gold.alone", "none", none("alone")),
        ("gold.forecast", "partial", python_cause.to_owned()),
        ("gold.made", "none", none("made")),
        ("gold.mixed", "partial", none("made")),
        ("gold.of_forecast", "partial", python_cause.to_owned()),
        ("gold.of_made", "none", none("of_made")),
        ("gold.valued", "partial", made.to_owned()),
    ]
    .map(|(name, state, cause)| (name.to_owned(), (state.to_owned(), cause)))
    .into();

    let plan = events(&root, &["plan"], 0);
    let ready = plan.iter().find(|it| it["type"] == "plan_ready").unwrap();
    let mut planned = states(&ready["steps"]);
    let intermediate = planned.remove("intermediate.orders").unwrap();
    assert_eq!(intermediate.0, "complete");
    assert_eq!(planned, expected);
    // A person reads it too.
    let (text, ..) = said(&root, &["plan"]);
    assert!(
        text.contains(&format!("partial lineage: {python_cause}")),
        "{text}"
    );
    assert!(
        text.contains(&format!("no lineage: {}", none("made"))),
        "{text}"
    );

    // It stops nothing.
    events(&root, &["run"], 0);
    assert_eq!(states(&manifest(&root)["tables"]), expected);
    assert_eq!(states(&document(&root, &["status"])["tables"]), expected);
    let lineage = document(&root, &["lineage", "gold.of_forecast", "--upstream"]);
    let nodes = states(&lineage["nodes"]);
    assert_eq!(nodes["gold.forecast"], expected["gold.forecast"]);
    assert_eq!(nodes["gold.of_forecast"], expected["gold.of_forecast"]);
    assert_eq!(nodes["raw.orders"], ("-".to_owned(), "-".to_owned()));
    let lineage = document(&root, &["lineage", "gold.all", "--upstream"]);
    let nodes = states(&lineage["nodes"]);
    assert_eq!(nodes["intermediate.orders"].0, "complete");
    let lineage = document(&root, &["lineage", "gold.forecast.id", "--upstream"]);
    let root_node = &lineage["nodes"].as_array().unwrap()[0];
    assert_eq!(
        root_node["note"],
        "column lineage not available for Python models"
    );
    let (text, ..) = said(&root, &["lineage", "gold.forecast", "--upstream"]);
    assert!(text.contains("partial lineage: "), "{text}");
    let (text, ..) = said(&root, &["status"]);
    assert!(text.contains("no lineage: "), "{text}");
}
