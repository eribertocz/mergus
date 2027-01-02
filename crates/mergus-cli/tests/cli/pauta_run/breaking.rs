//! What breaks who reads a table waits for a person (MG-REQ-0668).

use std::path::Path;

use mergus_ports::{quote_identifier, sql};
use serde_json::{Value, json};

use super::{events, external, model, number, seen, shop, told};
use crate::new_rows_run::computed;
use crate::support::{mergus, store_of, write};
use crate::ui_run::browser::audited;

/// The diagnostics of `T213` of `mergus <args>` in `root`: the place, the message and the hint.
#[cfg(test)]
fn stopped(root: &Path, args: &[&str]) -> Vec<[String; 3]> {
    let events = events(root, args, 1);
    let started = |event: &Value| event["type"] == "step_started";
    assert!(!events.iter().any(started), "{args:?}");
    let own = events.iter().filter(|event| event["type"] == "diagnostic");
    own.map(|event| {
        assert_eq!(
            (&event["code"], &event["rule"]),
            (&json!("MG-0661"), &json!("T213"))
        );
        let text = |value: &Value| value.as_str().unwrap_or("-").to_owned();
        let place = &event["location"];
        [
            format!("{}:{}", text(&place["file"]), place["line"]),
            text(&event["message"]),
            text(&event["hint"]),
        ]
    })
    .collect()
}

/// The identifier of the run of `events`.
#[cfg(test)]
fn run_id(events: &[Value]) -> &str {
    events[0]["run_id"].as_str().unwrap()
}

/// A project with a loaded table, `gold.sales`, which `gold.by_day` and a metric read, and
/// `intermediate.live`, which is not stored and `gold.by_live` reads.
#[cfg(test)]
fn sales(name: &str) -> Option<std::path::PathBuf> {
    let statements = [
        "CREATE TABLE orders (id BIGINT, day DATE, amount INTEGER)",
        "INSERT INTO orders VALUES (1, '2026-01-01', 5), (2, '2026-01-02', 7)",
    ];
    let root = shop(name, "[tables.orders]\nkey = \"id\"\n", &statements)?;
    external(&root, "orders", "id: int64, day: date, amount: int32");
    write_sales(
        &root,
        "id: int64, day: date, amount: int32",
        "SELECT id, day, amount FROM o",
    );
    model(
        &root,
        "by_day",
        "name: gold.by_day\ninputs: {s: gold.sales}\ncolumns: {day: date}\n",
        "SELECT DISTINCT day FROM s",
    );
    write_live(
        &root,
        "id: int64, amount: int32",
        "SELECT id, amount FROM o",
    );
    model(
        &root,
        "by_live",
        "name: gold.by_live\ninputs: {l: intermediate.live}\ncolumns: {n: int64}\n",
        "SELECT count(*) AS n FROM l",
    );
    Some(root)
}

/// Writes `gold.sales` with `columns`, which the query `select` computes.
#[cfg(test)]
fn write_sales(root: &Path, columns: &str, select: &str) {
    let text = format!("name: gold.sales\ninputs: {{o: raw.orders}}\ncolumns: {{{columns}}}\n");
    model(root, "sales", &text, select);
}

/// Writes `intermediate.live` with `columns`, which the query `select` computes.
#[cfg(test)]
fn write_live(root: &Path, columns: &str, select: &str) {
    let text = format!(
        "name: intermediate.live\ninputs: {{o: raw.orders}}\nstored: false\ncolumns: {{{columns}}}\n"
    );
    model(root, "live", &text, select);
}

// size: one project, each change that breaks a table of Pauta and the one acceptance of each
#[test]
fn mg_req_0668_breaking_change_waits_for_a_person() {
    let Some(root) = sales("pauta-breaking") else {
        return;
    };
    events(&root, &["run"], 0);
    let days = || number(&root, "SELECT count(day) FROM gold.sales");
    assert_eq!(days(), 2);

    // A column that leaves names who reads it, and the command that accepts it.
    write_sales(
        &root,
        "id: int64, amount: int32",
        "SELECT id, amount FROM o",
    );
    model(
        &root,
        "by_day",
        "name: gold.by_day\ninputs: {s: gold.sales}\ncolumns: {day: date}\n",
        "SELECT DISTINCT DATE '2026-01-01' + s.id::INTEGER AS day FROM s",
    );
    let all = stopped(&root, &["run"]);
    let [[place, message, hint]] = &all[..] else {
        panic!("{all:?}");
    };
    assert_eq!(place, "code/models/sales.model.yaml:2");
    assert!(
        message.contains("the change breaks who reads `gold.sales`: it loses the column `day` ("),
        "{message}"
    );
    assert!(hint.contains("`mergus run --accept gold.sales`"), "{hint}");
    assert_eq!(days(), 2);
    // A run that the schedule starts, with the words of `mg_req_0748` of its crate, accepts nothing.
    let scheduled = ["run", "--env", "prod", "--retries-left", "3"];
    assert_eq!(stopped(&root, &scheduled).len(), 1);

    // `by_live` is another table: its acceptance is not that of this one, and it accepts nothing.
    assert_eq!(
        stopped(&root, &["run", "--accept", "gold.by_live"]).len(),
        1
    );
    let (_, code, _) = mergus(&root, &["run", "--accept", "gold.none", "--json"]);
    assert_eq!(code, Some(1));

    let accepted = events(&root, &["run", "--accept", "gold.SALES"], 0);
    assert_eq!(seen(&root, "gold.sales"), [["1", "5"], ["2", "7"]]);
    // The audit log says who, when and what.
    let entry = audited(&root, run_id(&accepted));
    let changes = json!({"gold.sales": [
        "the change breaks who reads `gold.sales`: it loses the column `day`"
    ]});
    assert_eq!(entry["accepted"], changes, "{entry}");
    assert!(
        entry["time"].is_string() && !entry["actor"].is_null(),
        "{entry}"
    );
    // It was for that change alone: the same one again is no change, and another waits.
    let again = events(&root, &["run", "--accept", "gold.sales"], 0);
    assert!(audited(&root, run_id(&again)).get("accepted").is_none());

    // Each of the others, one after another, in a stored table and in one that is not.
    let steps = [
        (
            "id: int64, total: int32",
            "SELECT id, amount AS total FROM o",
            "it loses the column `amount`",
        ),
        (
            "id: int64, total: int16",
            "SELECT id, amount::SMALLINT AS total FROM o",
            "`total` was `int32` and is `int16`",
        ),
        (
            "id: int64, total: string",
            "SELECT id, amount::VARCHAR AS total FROM o",
            "`total` was `int16` and is `string`",
        ),
        (
            "id: int64, total: string}\nkey: [id",
            "SELECT id, amount::VARCHAR AS total FROM o",
            "its `key` was none and is `[id]`",
        ),
    ];
    for (columns, select, says) in steps {
        // A key is written after the columns.
        let close = |text: &str| match text.split_once("}\n") {
            Some((columns, key)) => (columns.to_owned(), format!("{key}]\n")),
            None => (text.to_owned(), String::new()),
        };
        let (columns, key) = close(columns);
        for (file, name, more) in [
            ("sales", "gold.sales", ""),
            ("live", "intermediate.live", "stored: false\n"),
        ] {
            let text = format!(
                "name: {name}\ninputs: {{o: raw.orders}}\n{more}columns: {{{columns}}}\n{key}"
            );
            model(&root, file, &text, select);
        }
        let all = stopped(&root, &["run"]);
        assert_eq!(all.len(), 2, "{all:?}");
        for (said, name) in all.iter().zip(["gold.sales", "intermediate.live"]) {
            assert!(said[1].contains(&format!("`{name}`: {says}")), "{said:?}");
        }
        let accept = [
            "run",
            "--accept",
            "gold.sales",
            "--accept",
            "intermediate.live",
        ];
        events(&root, &accept, 0);
        assert!(computed(&events(&root, &["run"], 0)).is_empty());
    }
    // What does not break goes on.
    let wider = "id: {type: int64, required: true}, total: string, day: date}\nkey: [id]\n#{";
    write_sales(
        &root,
        wider,
        "SELECT id, amount::VARCHAR AS total, day FROM o",
    );
    events(&root, &["run"], 0);
    // To stop being `required` does, and the models that read the column are named.
    write_sales(
        &root,
        "id: int64, total: string, day: date}\nkey: [id]\n#{",
        "SELECT id, amount::VARCHAR AS total, day FROM o",
    );
    let all = stopped(&root, &["run"]);
    assert!(
        all[0][1]
            .contains("`id` is not `required` any more. What changes is read by `gold.by_day` ("),
        "{all:?}"
    );
}

#[test]
fn mg_req_0668_a_table_that_mergus_did_not_make_is_not_replaced() {
    let Some(root) = sales("pauta-breaking-own") else {
        return;
    };
    events(&root, &["load"], 0);
    let (mut session, alias) = store_of(&root);
    let alias = quote_identifier(&alias);
    for statement in [
        sql!("CREATE SCHEMA IF NOT EXISTS {alias}.gold", alias = &alias),
        sql!(
            "CREATE TABLE {alias}.gold.sales AS SELECT 99 AS mine",
            alias = &alias
        ),
    ] {
        session.execute(&statement, &[]).unwrap();
    }
    drop(session);
    let all = stopped(&root, &["run"]);
    let [[place, message, hint]] = &all[..] else {
        panic!("{all:?}");
    };
    assert_eq!(place, "code/models/sales.model.yaml:2");
    assert!(
        message.contains("`gold.sales` that Mergus did not make"),
        "{message}"
    );
    assert!(hint.contains("`mergus run --accept gold.sales`"), "{hint}");
    events(&root, &["run", "--accept", "gold.sales"], 0);
    assert_eq!(seen(&root, "gold.sales").len(), 2);
    assert!(told(&root, &["run"], 0).is_empty());
}

#[test]
fn mg_req_0668_2_a_python_table_that_is_not_stored_waits_too() {
    let Some(root) = sales("pauta-breaking-python") else {
        return;
    };
    let write_model = |columns: &str, code: &str| {
        write(
            &root.join("code/models/made.py"),
            &format!("def model(o):\n    return {code}\n"),
        );
        let text = format!(
            "pauta: 1\nname: intermediate.made\ninputs: {{o: raw.orders}}\nstored: false\n\
             columns: {{{columns}}}\ncode: {{python: made.py}}\n"
        );
        write(&root.join("code/models/made.model.yaml"), &text);
    };
    write_model("id: int64, amount: int32", "o.select(\"id\", \"amount\")");
    model(
        &root,
        "of_made",
        "name: gold.of_made\ninputs: {m: intermediate.made}\ncolumns: {id: int64}\n",
        "SELECT id FROM m",
    );
    events(&root, &["run"], 0);
    assert!(computed(&events(&root, &["run"], 0)).is_empty());
    write_model("id: int64", "o.select(\"id\")");
    let all = stopped(&root, &["run"]);
    assert!(
        all[0][1].contains("`intermediate.made`: it loses the column `amount`"),
        "{all:?}"
    );
    events(&root, &["run", "--accept", "intermediate.made"], 0);
    events(&root, &["run"], 0);
}
