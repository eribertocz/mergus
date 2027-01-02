//! The examples of a model, tried with its own code and without data (MG-REQ-0660).

use std::path::Path;

use serde_json::{Value, json};

use super::{events, external, model, number, shop, told};
use crate::new_rows_run::computed;
use crate::support::{said, write};

/// What `mergus test <args>` says of each example in `root`, which ends with `exit`: the model, the
/// name, the line, the rows that did not come and those that were not expected.
#[cfg(test)]
fn tried(root: &Path, args: &[&str], exit: i32) -> Vec<Value> {
    let events = events(root, &[&["test"], args].concat(), exit);
    let result = &events.last().unwrap()["result"]["examples"];
    let of = result.as_array().unwrap().iter();
    of.map(|it| {
        json!([
            it["model"],
            it["name"],
            it["location"]["line"],
            it["met"],
            it["missing"],
            it["extra"]
        ])
    })
    .collect()
}

/// The declaration of `gold.total` and its examples; the second expects `total`.
#[cfg(test)]
fn total(root: &Path, total: &str, sql: &str) {
    let text = format!(
        "name: gold.total\ninputs: {{o: raw.orders}}\ncolumns: {{day: date, total: int64}}\nexamples:\n  \
         - name: nothing\n    given: {{o: []}}\n    expect: []\n  \
         - name: two of a day\n    given:\n      o:\n        - {{id: 1, day: 2026-01-01, amount: 2}}\n        \
         - {{id: 2, day: 2026-01-01, amount: 3}}\n    expect:\n      - {{day: 2026-01-01, total: {total}}}\n"
    );
    model(root, "total", &text, sql);
}

/// The sum of each day.
const SUM: &str = "SELECT day, sum(amount)::BIGINT AS total FROM o GROUP BY day";

// size: one project whose examples are tried alone and by a run, in SQL and in Python
#[test]
fn mg_req_0660_examples_tried_without_data() {
    let statements = [
        "CREATE TABLE orders (id BIGINT, day DATE, amount INTEGER)",
        "INSERT INTO orders VALUES (1, '2026-02-01', 9)",
    ];
    let Some(root) = shop(
        "pauta-examples",
        "[tables.orders]\nkey = \"id\"\n",
        &statements,
    ) else {
        return;
    };
    external(&root, "orders", "id: int64, day: date, amount: int32");
    total(&root, "5", SUM);
    write(
        &root.join("code/models/twice.py"),
        "import polars as pl\n\n\ndef model(o):\n    return o.select(\"id\", twice=pl.col(\"id\") * 2)\n",
    );
    let twice = |expected: &str| {
        let text = format!(
            "pauta: 1\nname: intermediate.twice\ninputs: {{o: raw.orders}}\ncode: {{python: twice.py}}\n\
             columns: {{id: int64, twice: int64}}\nexamples:\n  \
             - {{name: one, given: {{o: [{{id: 4}}]}}, expect: [{{id: 4, twice: {expected}}}]}}\n"
        );
        write(&root.join("code/models/twice.model.yaml"), &text);
    };
    twice("8");

    // Nothing was loaded: no table of the store is read.
    let met = |model: &str, name: &str, line: i64| json!([model, name, line, true, [], []]);
    assert_eq!(
        tried(&root, &[], 0),
        [
            met("gold.total", "nothing", 6),
            met("gold.total", "two of a day", 9),
            met("intermediate.twice", "one", 7),
        ]
    );
    assert_eq!(tried(&root, &["gold.total"], 0).len(), 2);
    let (text, code, _) = said(&root, &["test"]);
    assert_eq!(code, Some(0), "{text}");

    // The rows that did not come and those that were not expected, with the rule of Pauta.
    total(&root, "6", SUM);
    let failed = json!([
        "gold.total",
        "two of a day",
        9,
        false,
        ["{day: \"2026-01-01\", total: 6}"],
        ["{day: \"2026-01-01\", total: 5}"]
    ]);
    assert_eq!(tried(&root, &["gold.total"], 2)[1], failed);
    let all = told(&root, &["test", "gold.total"], 2);
    let [[code, rule, place, message]] = &all[..] else {
        panic!("{all:?}");
    };
    assert_eq!((code.as_str(), rule.as_str()), ("MG-0660", "T210"));
    assert_eq!(place, "code/models/total.model.yaml:9");
    assert!(
        message.contains("`two of a day`")
            && message.contains("total: 6")
            && message.contains("total: 5"),
        "{message}"
    );
    twice("9");
    let all = told(&root, &["test", "intermediate.twice"], 2);
    assert_eq!(all[0][1], "T210", "{all:?}");

    // In a run a model whose example fails is not computed.
    let run = events(&root, &["run"], 2);
    let started = run.iter().filter(|event| event["type"] == "step_finished");
    let ends: Vec<_> = started
        .map(|event| (&event["model"], &event["status"]))
        .collect();
    assert!(run.iter().any(|event| event["rule"] == "T210"), "{ends:?}");
    total(&root, "5", SUM);
    twice("8");
    events(&root, &["run"], 0);

    // A change of the code tries them again, whatever passed before.
    total(&root, "5", &format!("{SUM} HAVING sum(amount) > 5"));
    let all = told(&root, &["run"], 2);
    assert_eq!(all[0][1], "T210", "{all:?}");
    total(&root, "5", SUM);
    assert!(computed(&events(&root, &["run"], 0)).is_empty());
}

/// An example can change while the result of its model stays: the run tries it, computes nothing and
/// does not publish when it is not met.
#[test]
fn mg_req_0660_2_examples_of_a_model_that_is_not_computed_again() {
    let statements = [
        "CREATE TABLE orders (id BIGINT, day DATE, amount INTEGER)",
        "INSERT INTO orders VALUES (1, '2026-02-01', 9)",
    ];
    let tables = "[tables.orders]\nkey = \"id\"\n";
    let Some(root) = shop("pauta-examples-kept", tables, &statements) else {
        return;
    };
    external(&root, "orders", "id: int64, day: date, amount: int32");
    let other = "name: gold.other\ncolumns: {id: int64}\n";
    model(&root, "other", other, "SELECT 1::BIGINT AS id");
    total(&root, "5", SUM);
    events(&root, &["run"], 0);

    total(&root, "6", SUM);
    model(&root, "other", other, "SELECT 2::BIGINT AS id");
    let run = events(&root, &["run"], 2);
    assert!(run.iter().any(|event| event["rule"] == "T210"), "{run:?}");
    assert!(run.iter().all(|event| event["type"] != "step_finished"));
    assert_eq!(number(&root, "SELECT id FROM gold.other"), 1);
    // It is tried until it is met, by the runs that select its model.
    events(&root, &["run"], 2);
    events(&root, &["run", "gold.other"], 0);
    assert_eq!(number(&root, "SELECT id FROM gold.other"), 2);
    total(&root, "5", SUM);
    events(&root, &["run"], 0);
}
