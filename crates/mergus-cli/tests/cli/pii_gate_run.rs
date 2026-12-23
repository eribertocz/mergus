//! MG-REQ-1035.5 and MG-REQ-1036.1: with the real binary on the demo project, whose source
//! allows `orders.amount` with the label `pii`, `mergus plan` refuses a malformed or unknown
//! model `pii` entry (`MG-1011`, `MG-1012`), and `mergus run` refuses the gold model that
//! publishes the column in stage 4 (`MG-1010`, exit code 1) until the model allows it. The
//! test skips when the DuckDB extensions are not cached and cannot be downloaded, and `CI` is
//! unset; in CI it fails instead.

#![cfg(test)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use mergus_ports::real::{RealDatabase, RealEnvironment, RealFileSystem, RealProcess, RealRandom};
use mergus_ports::{
    Database, DatabaseLocation, Environment, Extension, FileSystem, PortError, Process,
    ProcessCommand, Random,
};
use serde_json::Value;

/// Whether the DuckDB extensions a run loads are cached or can be downloaded. `false` skips
/// the test, unless `CI` is set: then it fails.
fn ready() -> bool {
    let ci = RealEnvironment.var("CI").is_some();
    let Some(cache_dir) = RealEnvironment.cache_dir() else {
        assert!(!ci, "no user cache directory in CI");
        return false;
    };
    let database = RealDatabase::new(&cache_dir);
    let mut session = database.connect(&DatabaseLocation::InMemory).unwrap();
    match session.load_extension(Extension::DuckLake) {
        Ok(()) => true,
        Err(PortError::ExtensionUnavailable { .. }) if !ci => false,
        Err(error) => panic!("the DuckDB extension `ducklake`: {error}"),
    }
}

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

/// Writes the options of the gold model `orders` with `pii` as its `pii` option.
fn orders_pii(root: &Path, pii: &str) {
    let path = root
        .join("models")
        .join("gold")
        .join("sales")
        .join("mergus.toml");
    let text = format!("[orders]\npii = {pii}\n");
    RealFileSystem.write(&path, text.as_bytes()).unwrap();
}

/// [`demo_with_gold`] without its gold zone, so that stage 6 is skipped and the run needs no
/// Menura.
fn demo() -> PathBuf {
    let root = demo_with_gold();
    let project = RealFileSystem.read(&root.join("project.toml")).unwrap();
    let project = String::from_utf8(project)
        .unwrap()
        .replace("[gold]\nprofile = \"local\"\nlocation = \"gold\"\n", "");
    RealFileSystem
        .write(&root.join("project.toml"), project.as_bytes())
        .unwrap();
    root
}

/// A new demo project whose source allows `orders.amount`.
fn demo_with_gold() -> PathBuf {
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!(
            "mergus-cli-pii-{:016x}",
            RealRandom::new().next_u64()
        ))
        .join("demo");
    RealFileSystem.create_dir_all(&root).unwrap();
    let (code, _, stderr) = mergus(&root, &["init", "--demo", "--yes"]);
    assert_eq!(code, Some(0), "{stderr}");
    append(
        &root.join("sources").join("shop.toml"),
        "\n[pii]\n\"orders.amount\" = { allow = true, reason = \"a test of the gold gate\" }\n",
    );
    root
}

#[test]
fn mg_req_1036_1_run_refuses_gold_pii_in_stage4() {
    if !ready() {
        return;
    }
    let root = demo();
    let (code, stdout, stderr) = mergus(&root, &["run"]);
    assert_eq!(code, Some(1), "{stdout}\n{stderr}");
    assert!(stderr.contains("MG-1010"), "{stderr}");
    assert!(stderr.contains("model `orders`"), "{stderr}");
    assert!(
        stderr.contains("pii = { amount = { allow = true, reason = \"<why>\" } }"),
        "{stderr}"
    );

    orders_pii(&root, "{ amount = { allow = true, reason = \"\" } }");
    let (code, _, stderr) = mergus(&root, &["plan"]);
    assert_eq!(code, Some(1), "{stderr}");
    assert!(stderr.contains("MG-1011"), "{stderr}");

    orders_pii(&root, "{ amont = { none = true, reason = \"a typo\" } }");
    let (code, _, stderr) = mergus(&root, &["plan"]);
    assert_eq!(code, Some(1), "{stderr}");
    assert!(stderr.contains("MG-1012"), "{stderr}");
    assert!(stderr.contains("`amont`"), "{stderr}");

    orders_pii(
        &root,
        "{ amount = { allow = true, reason = \"revenue reports\" } }",
    );
    let (code, stdout, stderr) = mergus(&root, &["run"]);
    assert_eq!(code, Some(0), "{stdout}\n{stderr}");
}

/// Queries of the raw table `orders`, each with the output column that holds `amount`.
const PERSONAL: [(&str, &str); 8] = [
    (
        "SELECT * RENAME (amount AS total) FROM raw.shop__orders",
        "total",
    ),
    (
        "SELECT o.* RENAME (o.amount AS total) FROM raw.shop__orders AS o",
        "total",
    ),
    (
        "SELECT * FROM (SELECT 1 AS amount) FULL JOIN \
             (SELECT amount FROM raw.shop__orders) USING (amount)",
        "amount",
    ),
    ("SELECT #3 AS id, id AS n FROM raw.shop__orders", "id"),
    (
        "SELECT CAST(o AS VARCHAR) AS whole FROM raw.shop__orders AS o",
        "whole",
    ),
    (
        "SELECT list(o.amount ORDER BY o.id) AS paid FROM raw.shop__orders AS o",
        "paid",
    ),
    (
        "SELECT id, amount AS paid FROM raw.shop__orders UNION BY NAME \
             SELECT NULL AS paid, id FROM raw.shop__orders",
        "paid",
    ),
    (
        "SELECT (SELECT max(amount)) AS most FROM raw.shop__orders GROUP BY id",
        "most",
    ),
];

/// The gold model `orders`, whose code is each one of [`PERSONAL`], publishes the column
/// `amount` of the raw table under the name beside it. No run publishes it: the gate of stage 4, or the one of
/// stage 6 for a code that is not followed, asks for its entry.
#[test]
fn mg_req_1036_1_a_gold_column_keeps_the_labels_of_what_it_reads() {
    if !ready() {
        return;
    }
    let root = demo_with_gold();
    let gold = root.join("models").join("gold").join("sales");
    for (code, published) in PERSONAL {
        RealFileSystem
            .write(&gold.join("orders.sql"), format!("{code}\n").as_bytes())
            .unwrap();
        RealFileSystem
            .write(&gold.join("mergus.toml"), b"[orders]\n")
            .unwrap();
        let (status, stdout, stderr) = mergus(&root, &["run"]);
        assert_eq!(status, Some(1), "{code}: {stdout}\n{stderr}");
        assert!(stderr.contains("MG-1010"), "{code}: {stderr}");
        let entry = format!("pii = {{ {published} = {{ allow = true, reason = \"<why>\" }} }}");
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

/// The entries `pii = { <column> = { <decision> = true, ... } }` of `stderr`, one per column.
fn entries(stderr: &str, decision: &str) -> BTreeSet<String> {
    let end = format!(" = {{ {decision} = true, reason = \"<why>\" }} }}");
    let texts = stderr.split("pii = { ").skip(1);
    texts
        .filter_map(|text| Some(text.split_once(&end)?.0))
        .filter(|column| !column.contains(' '))
        .map(str::to_owned)
        .collect()
}

/// Following the lines of the error publishes: `allow` for the personal column, `none` for the
/// others.
#[test]
fn mg_req_1036_2_the_lines_of_the_error_publish_the_model() {
    if !ready() || !has_menura() {
        return;
    }
    let root = demo_with_gold();
    let model = root.join("models").join("gold").join("sales");
    let code = "SELECT id, ordered_on, amount, (SELECT count(*) FROM raw.shop__orders) AS n \
                FROM raw.shop__orders\n";
    RealFileSystem
        .write(&model.join("orders.sql"), code.as_bytes())
        .unwrap();
    let (status, stdout, stderr) = mergus(&root, &["run"]);
    assert_eq!(status, Some(1), "{stdout}\n{stderr}");
    assert!(
        stderr.contains("does not follow a subquery in the select list"),
        "{stderr}"
    );
    let columns: BTreeSet<String> = ["amount", "id", "n", "ordered_on"]
        .map(str::to_owned)
        .into();
    assert_eq!(entries(&stderr, "allow"), columns, "{stderr}");
    assert_eq!(entries(&stderr, "none"), columns, "{stderr}");

    let decided = |column: &String| {
        let decision = if column == "amount" { "allow" } else { "none" };
        format!("{column} = {{ {decision} = true, reason = \"a test\" }}")
    };
    let entries: Vec<String> = columns.iter().map(decided).collect();
    orders_pii(&root, &format!("{{ {} }}", entries.join(", ")));
    let (status, stdout, stderr) = mergus(&root, &["run"]);
    assert_eq!(status, Some(0), "{stdout}\n{stderr}");
}

/// A gold `*` over a model whose code is not followed is refused before anything is published.
#[test]
fn mg_req_1036_2_a_star_over_a_model_that_is_not_followed_is_refused() {
    if !ready() {
        return;
    }
    let root = demo_with_gold();
    let models = root.join("models");
    for (path, code) in [
        (
            models.join("stg_orders.sql"),
            "SELECT id, ordered_on, amount, (SELECT 1) AS n FROM raw.shop__orders\n",
        ),
        (
            models.join("gold").join("sales").join("orders.sql"),
            "SELECT * FROM stg_orders\n",
        ),
    ] {
        RealFileSystem.write(&path, code.as_bytes()).unwrap();
    }
    // The second run computes nothing: both results are there.
    for _ in 0..2 {
        let (status, stdout, stderr) = mergus(&root, &["run"]);
        assert_eq!(status, Some(1), "{stdout}\n{stderr}");
        assert!(
            stderr.contains("does not follow a `*` over `stg_orders`"),
            "{stderr}"
        );
        assert!(stderr.contains("the gold column `amount`"), "{stderr}");
    }
}

/// The physical table of each table of the published manifest, by name.
fn published(root: &Path) -> BTreeMap<String, String> {
    let catalog = root.join("gold").join("catalog");
    let latest = RealFileSystem
        .read(&catalog.join("envs").join("prod").join("latest"))
        .unwrap();
    let latest: Value = serde_json::from_slice(&latest).unwrap();
    let id = latest["manifest_id"].as_str().unwrap();
    let manifest = catalog.join("manifests").join(format!("{id}.json"));
    let manifest: Value = serde_json::from_slice(&RealFileSystem.read(&manifest).unwrap()).unwrap();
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
    if !ready() || !has_menura() {
        return;
    }
    let root = demo_with_gold();
    let gold = root.join("models").join("gold").join("sales");
    let write = |name: &str, code: &str| {
        RealFileSystem
            .write(&gold.join(name), format!("{code}\n").as_bytes())
            .unwrap();
    };
    let runs = |args: &[&str], expected: i32| {
        let (status, stdout, stderr) = mergus(&root, args);
        assert_eq!(status, Some(expected), "{args:?}: {stdout}\n{stderr}");
        let refused = stderr.contains("the gold column `amount`");
        assert_eq!(refused, expected == 1, "{stderr}");
    };
    let none = "none = true, reason = \"a test\"";
    let entries = format!(
        "{{ amount = {{ allow = true, reason = \"a test\" }}, id = {{ {none} }}, \
         ordered_on = {{ {none} }}, n = {{ {none} }} }}"
    );
    write(
        "orders.sql",
        "SELECT id, ordered_on, amount, (SELECT 1) AS n FROM raw.shop__orders",
    );
    write("below.sql", "SELECT count(*) AS total FROM orders");
    orders_pii(&root, &entries);
    runs(&["run"], 0);
    let before = published(&root);

    // It is published, and its entries are gone.
    write("mergus.toml", "[orders]");
    runs(&["run"], 1);

    write(
        "orders.sql",
        "SELECT id, ordered_on, amount, (SELECT 2) AS n FROM raw.shop__orders",
    );
    for args in [["run"].as_slice(), &["run"], &["run", "orders"]] {
        runs(args, 1);
        assert_eq!(published(&root), before, "{args:?}");
    }
    runs(&["run", "below"], 0);
    assert_eq!(
        published(&root)["gold.sales.orders"],
        before["gold.sales.orders"]
    );
}
