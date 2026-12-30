//! MG-REQ-0643, MG-REQ-0644: the macros of a project in the models that call them, with the real
//! binary on real DuckDB: described, computed and published, and computed again when a macro
//! they use changes.

use std::collections::BTreeMap;
use std::path::Path;

use mergus_ports::real::RealFileSystem;
use mergus_ports::{FileSystem, SqlText, sql};
use serde_json::Value;

use crate::new_rows_run::{actions, both, can_publish, gold_rows, orders_project, succeeded};
use crate::parameters_run::computed;
use crate::support::{has_extensions, mergus, new_project, write};

/// Two scalar macros, the second of which calls the first, which takes a tenth of an amount.
const AMOUNTS: &str = "\
CREATE MACRO fee(amount) AS amount // 10;
CREATE MACRO net(amount) AS amount - fee(amount);
";

/// Two table macros, the second of which calls the first.
const ROWS: &str = "\
CREATE MACRO ids(n) AS TABLE SELECT range + 1 AS id FROM range(n);
CREATE MACRO sold(n) AS TABLE SELECT id AS order_id, id * 100 AS amount FROM ids(n);
";

/// The fingerprint of each model of `root` in the plan `mergus plan` writes, by model.
#[cfg(test)]
pub(crate) fn planned(root: &Path) -> BTreeMap<String, String> {
    let (events, code, stderr) = mergus(root, &["plan", "--json"]);
    assert_eq!(code, Some(0), "{events:?}\n{stderr}");
    let file = &events.last().unwrap()["result"]["plan"]["file"];
    let bytes = RealFileSystem.read(&root.join(file.as_str().unwrap()));
    let plan: Value = serde_json::from_slice(&bytes.unwrap()).unwrap();
    let text = |step: &Value, key: &str| step[key].as_str().unwrap().to_owned();
    let steps = plan["steps"].as_array().unwrap().iter();
    steps
        .map(|step| (text(step, "model"), text(step, "fingerprint")))
        .collect()
}

/// The models whose fingerprint is not the same in `before` and `after`, sorted.
#[cfg(test)]
pub(crate) fn differ(
    before: &BTreeMap<String, String>,
    after: &BTreeMap<String, String>,
) -> Vec<String> {
    let changed = after
        .iter()
        .filter(|(model, print)| before.get(*model) != Some(print));
    changed.map(|(model, _)| model.clone()).collect()
}

#[test]
fn mg_req_0643_macros_loaded_in_each_session() {
    if !can_publish() {
        return;
    }
    let root = orders_project("macros-published");
    write(&root.join("code/macros").join("rows.sql"), ROWS);
    write(&root.join("code/macros").join("amounts.sql"), AMOUNTS);
    // One model calls the table macro, the other the scalar one.
    let models = root.join("code/models");
    let called = "SELECT order_id, amount FROM sold(2)";
    write(&models.join("stg_orders.sql"), called);
    let gold = "SELECT order_id, NET(amount) AS amount FROM stg_orders";
    write(&models.join("gold").join("sales").join("orders.sql"), gold);
    assert_eq!(actions(&succeeded(&root)), both("compute"));
    assert_eq!(gold_rows(&root), [(1, 90), (2, 180)]);
    assert_eq!(actions(&succeeded(&root)), both("skip"));
}

#[test]
fn mg_req_0644_a_changed_macro_recomputes_the_models_that_use_it_and_no_other() {
    if !has_extensions() {
        return;
    }
    let root = new_project("macros-changed");
    write(&root.join("code/macros").join("rows.sql"), ROWS);
    write(&root.join("code/macros").join("amounts.sql"), AMOUNTS);
    let model = |name: &str, sql: &str| {
        write(&root.join("code/models").join(format!("{name}.sql")), sql);
    };
    model("direct", "SELECT fee(100) AS amount");
    model("through", "SELECT Net(100) AS amount");
    model(
        "sums",
        "SELECT CAST(sum(amount) AS BIGINT) AS amount FROM through",
    );
    model("table_macro", "SELECT order_id FROM sold(3)");
    model("neither", "SELECT 1 AS id");
    let every = ["direct", "neither", "sums", "table_macro", "through"];
    assert_eq!(computed(&succeeded(&root)), every);
    // MG-REQ-0643: the values are those of the macros.
    let (events, code, stderr) = mergus(&root, &["preview", "sums", "--json"]);
    assert_eq!(code, Some(0), "{events:?}\n{stderr}");
    let rows = &events.last().unwrap()["result"]["preview"]["untrusted_rows"];
    assert_eq!(rows[0][0]["text"], "90");
    assert!(computed(&succeeded(&root)).is_empty());

    // A plan gives the same models another fingerprint.
    let change = |file: &str, text: &str, readers: &[&str]| {
        let before = planned(&root);
        write(&root.join("code/macros").join(file), text);
        assert_eq!(differ(&before, &planned(&root)), readers);
        assert_eq!(computed(&succeeded(&root)), readers);
        assert!(computed(&succeeded(&root)).is_empty());
    };
    let amounts = AMOUNTS.replace("// 10", "// 20");
    change("amounts.sql", &amounts, &["direct", "sums", "through"]);
    let rows = ROWS.replace("range + 1", "range + 2");
    change("rows.sql", &rows, &["table_macro"]);
}

#[test]
fn mg_req_0644_2_what_changes_a_macro() {
    let root = new_project("macros-statement");
    let model = |name: &str, sql: &str| {
        write(&root.join("code/models").join(format!("{name}.sql")), sql);
    };
    model("defaults", "SELECT less(9) AS amount");
    model("other", "SELECT more(9) AS amount");
    let first = "CREATE MACRO one() AS 1;\n\
                 CREATE MACRO less(a, b := one(), c := 2) AS a - b - c;\n\
                 CREATE MACRO more(a, sign := ';') AS a || sign;\n";
    let file = root.join("code/macros").join("amounts.sql");
    write(&file, first);
    let before = planned(&root);
    let changed = |from: &str, to: &str| {
        assert!(first.contains(from), "{from}");
        write(&file, &first.replace(from, to));
        differ(&before, &planned(&root))
    };
    for (from, to) in [
        ("c := 2", "c := 3"),
        ("a, b := one(), c", "b, a := one(), c"),
        ("less(a,", "less(a INTEGER,"),
        // Only a default value calls it.
        ("one() AS 1", "one() AS 4"),
    ] {
        assert_eq!(changed(from, to), ["defaults"], "{to}");
    }
    assert_eq!(changed("';'", "'; '"), ["other"]);
    for (from, to) in [
        ("AS a - b", "AS -- What it takes; and why\n  a - b"),
        ("CREATE MACRO less", "/* more */\n\nCREATE   MACRO less"),
        (
            "CREATE MACRO one",
            "CREATE MACRO new() AS 0; CREATE MACRO one",
        ),
    ] {
        assert!(changed(from, to).is_empty(), "{to}");
    }
}

#[test]
fn mg_req_0374_a_macro_reads_only_what_a_model_may() {
    let root = new_project("macros-read-files");
    write(&root.join("private.csv"), "id\n1\n");
    let model = root.join("code/models").join("rows.sql");
    write(&model, "FROM private('private.csv')");
    let file = root.join("code/macros").join("private.sql");
    // DuckDB itself refuses the first ones: its session has no access to files, and a default
    // value is a constant. It cannot tell the others, whose file only the model gives.
    for (rest, code) in [
        ("name) AS TABLE FROM read_csv('private.csv')", "MG-0611"),
        ("name, a := getenv('HOME')) AS a", "MG-0611"),
        ("name, a := setseed(0.5)) AS a", "MG-0611"),
        ("name, a := (SELECT 1)) AS a", "MG-0611"),
        ("name) AS TABLE FROM read_csv(name)", "MG-0314"),
        ("name) AS TABLE FROM query('FROM ' || name)", "MG-0314"),
        ("name) AS setseed(length(name))", "MG-0314"),
    ] {
        let text = SqlText::external(rest);
        write(&file, sql!("CREATE MACRO private({text};\n", text).as_str());
        for command in ["validate", "plan", "run", "ls"] {
            let (events, exit, stderr) = mergus(&root, &[command, "--json"]);
            assert_eq!(exit, Some(1), "{rest} {command}: {events:?}\n{stderr}");
            let errors = events.iter().filter(|event| event["type"] == "diagnostic");
            let errors: Vec<&Value> = errors.collect();
            // The macro alone is wrong, not also the model that calls it.
            assert_eq!(errors.len(), 1, "{rest} {command}: {events:?}");
            assert_eq!(errors[0]["code"], code, "{rest} {command}");
            let message = errors[0]["message"].as_str().unwrap();
            assert!(message.contains("code/macros/private.sql"), "{message}");
        }
    }
}
