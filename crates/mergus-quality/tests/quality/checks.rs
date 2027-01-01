//! MG-REQ-0808: the checks of a declaration, each one of Pauta, and what a `mergus.toml` watches,
//! against a real DuckDB.

use std::collections::BTreeMap;

use mergus_project::{Declaration, ProjectError};
use mergus_quality::{Action, CheckEntry, Relation, compile, model_tests, read_checks};
use serde_json::{Value, json};

use crate::common::{self, orders, watching};

const COLUMNS: [&str; 6] = [
    "id: int64",
    "customer: int64",
    "status: {type: string, required: true}",
    "amount: 'decimal(10,2)'",
    "at: timestamp",
    "before: int64",
];

/// Seven orders: two with the number 2 and one without any, one of a customer that is not there.
const SETUP: &str = "
CREATE TABLE customers (id BIGINT, country VARCHAR);
INSERT INTO customers VALUES (10, 'PE'), (11, 'CL'), (11, 'CL');
CREATE TABLE orders (id BIGINT, customer BIGINT, status VARCHAR, amount DECIMAL(10,2),
    \"at\" TIMESTAMP, before BIGINT);
INSERT INTO orders VALUES
    (1, 10, 'open', 5, TIMESTAMP '2026-11-28 12:00:00', NULL),
    (2, 11, 'paid', 0, NULL, 1),
    (2, NULL, 'paid', 100, NULL, 2),
    (NULL, 99, 'weird', NULL, NULL, 77),
    (5, 10, NULL, 100.01, NULL, NULL),
    (6, 10, 'open', -0.01, NULL, 6),
    (7, 10, '', 7, NULL, 1);
";

/// The checks of `declaration`.
#[cfg(test)]
fn entries(declaration: &Declaration) -> Vec<CheckEntry> {
    read_checks(declaration, &watching(&[])).unwrap()
}

/// Each check of `declaration` with its text and the bad rows that it finds in [`SETUP`].
#[cfg(test)]
fn found(declaration: &Declaration) -> Vec<(String, i64)> {
    let entries = entries(declaration);
    let tests: Vec<_> = entries.iter().map(|it| it.check.test.clone()).collect();
    let name = ["orders".to_owned()];
    let columns: Vec<String> = declaration
        .columns
        .iter()
        .map(|it| it.name.clone())
        .collect();
    let references = BTreeMap::from([
        ("raw.customers".to_owned(), vec!["customers".to_owned()]),
        ("gold.orders".to_owned(), vec!["orders".to_owned()]),
    ]);
    let relation = Relation {
        name: &name,
        columns: &columns,
        references: &references,
    };
    let query = compile(&relation, &tests).unwrap().unwrap();
    let counts = common::counts(&mut common::connection(SETUP), &query, &query.bind(0, None));
    assert_eq!(counts.last(), Some(&7), "the rows of the table");
    let texts = entries.into_iter().map(|entry| entry.text);
    texts.zip(counts).collect()
}

#[test]
fn mg_req_0808_checks_of_the_declaration() {
    the_key_and_the_columns_never_empty();
    each_kind_finds_its_bad_rows();
    each_kind_passes();
    the_number_of_rows();
    a_check_blocks_or_warns();
}

/// `key` and `required`: a row without a part of the key is empty, and not a repeated one.
#[cfg(test)]
fn the_key_and_the_columns_never_empty() {
    let declaration = orders(&COLUMNS, "key: [id, 'customer']\n", &[]);
    let expected = [
        ("key: [id, customer]", 0),
        ("id: {required: true}", 1),
        ("customer: {required: true}", 1),
        ("status: {required: true}", 1),
    ];
    assert_eq!(
        found(&declaration),
        expected.map(|(it, n)| (it.to_owned(), n))
    );
    let key = |key: &str| found(&orders(&COLUMNS, key, &[]))[0].clone();
    assert_eq!(key("key: [id]\n"), ("key: [id]".to_owned(), 2));
    assert_eq!(key("key: []\n"), ("key: []".to_owned(), 1));
    let rules = entries(&declaration).into_iter();
    let rules: Vec<_> = rules.map(|entry| entry.check.test.rule()).collect();
    assert_eq!(
        rules,
        [Some("T207"), Some("T206"), Some("T206"), Some("T206")]
    );
}

/// The bad rows of each check, reported by its text on one line; an empty value is never one.
#[cfg(test)]
fn each_kind_finds_its_bad_rows() {
    let more = "checks:\n\
        \x20 - {type: allowed, column: status, values: [open, 'paid']}\n\
        \x20 - type: range\n\
        \x20   column: amount\n\
        \x20   min: 0\n\
        \x20   max: 100.00\n\
        \x20 - {type: range, column: amount, min: '0.01'}\n\
        \x20 - {type: range, column: at, max: \"2026-11-28T11:59:59\"}\n\
        \x20 - {type: reference, columns: [customer], to: {table: raw.customers, columns: [id]}}\n\
        \x20 - {type: reference, columns: [before], to: {table: gold.orders, columns: [id]}}\n\
        \x20 - type: reference\n\
        \x20   columns: [customer, status]\n\
        \x20   to: {table: raw.customers, columns: [id, country]}\n\
        \x20 - {type: query, name: none is late, code: {duckdb: late.sql}}\n";
    let late = "-- Bad rows.\nSELECT id, id FROM Result WHERE amount > 50; -- two\n";
    let found = found(&orders(&COLUMNS, more, &[("late.sql", late)]));
    let expected = [
        ("status: {required: true}", 1),
        ("{type: allowed, column: status, values: [open, paid]}", 2),
        ("{type: range, column: amount, min: 0, max: 100.00}", 2),
        ("{type: range, column: amount, min: \"0.01\"}", 2),
        ("{type: range, column: at, max: \"2026-11-28T11:59:59\"}", 1),
        (
            "{type: reference, columns: [customer], to: {table: raw.customers, columns: [id]}}",
            1,
        ),
        (
            "{type: reference, columns: [before], to: {table: gold.orders, columns: [id]}}",
            1,
        ),
        (
            "{type: reference, columns: [customer, status], to: {table: raw.customers, \
             columns: [id, country]}}",
            5,
        ),
        (
            "{type: query, name: \"none is late\", code: {duckdb: late.sql}}",
            2,
        ),
    ];
    assert_eq!(found, expected.map(|(it, n)| (it.to_owned(), n)));
}

#[cfg(test)]
fn each_kind_passes() {
    let more = "checks:\n\
        \x20 - {type: allowed, column: status, values: [open, paid, weird, '']}\n\
        \x20 - {type: range, column: amount, min: -0.01, max: 100.01}\n\
        \x20 - {type: reference, columns: [id], to: {table: gold.orders, columns: [id]}}\n\
        \x20 - {type: query, name: none, code: {duckdb: none.sql}}\n";
    let none = "WITH result AS (SELECT * FROM result) SELECT * FROM result WHERE false";
    let declaration = orders(&COLUMNS, more, &[("none.sql", none)]);
    let found = found(&declaration).into_iter().map(|(_, rows)| rows);
    assert_eq!(found.collect::<Vec<_>>(), [1, 0, 0, 0, 0]);
    let rules = entries(&declaration).into_iter().skip(1);
    assert!(
        rules
            .map(|it| it.check.test.rule())
            .all(|it| it == Some("T209"))
    );
}

/// `rows`: each edge is in it, and a number that no integer holds is one too.
#[cfg(test)]
fn the_number_of_rows() {
    for (check, bad) in [
        ("min: 7", 0),
        ("min: 8", 1),
        ("max: 7", 0),
        ("max: 6", 1),
        ("min: 1, max: 1e30", 0),
        ("min: 1e30", 1),
    ] {
        let more = format!("checks: [{{type: rows, {check}}}]\n");
        let found = found(&orders(&COLUMNS, &more, &[]));
        assert_eq!(found[1], (format!("{{type: rows, {check}}}"), bad));
    }
}

/// `severity` says what a check does, and what a `mergus.toml` watches only warns.
#[cfg(test)]
fn a_check_blocks_or_warns() {
    let more = "checks:\n\
        \x20 - {type: rows, min: 1}\n\
        \x20 - {type: rows, min: 1, severity: error}\n\
        \x20 - {type: rows, min: 1, severity: warn}\n";
    let declaration = orders(&COLUMNS, more, &[]);
    let warnings = [
        json!({ "row_count_change": 20.5 }),
        json!({ "freshness": { "at": "1 day 12 hours" } }),
    ];
    let entries = read_checks(&declaration, &watching(&warnings)).unwrap();
    let found = entries.iter().map(|it| (it.text.as_str(), it.check.action));
    assert_eq!(
        found.collect::<Vec<_>>(),
        [
            ("status: {required: true}", Action::Block),
            ("{type: rows, min: 1}", Action::Block),
            ("{type: rows, min: 1, severity: error}", Action::Block),
            ("{type: rows, min: 1, severity: warn}", Action::Warn),
            ("row_count_change = 20.5", Action::Warn),
            ("freshness.at = \"1 day 12 hours\"", Action::Warn),
        ]
    );
    let health: Vec<bool> = entries.iter().map(|it| it.check.test.is_health()).collect();
    assert_eq!(health, [false, false, false, false, true, true]);
    assert!(entries[4..].iter().all(|it| it.check.test.rule().is_none()));
}

/// What a `mergus.toml` watches wrong, each once by file and line though two models inherit it.
#[test]
fn mg_req_0808_3_what_is_watched_wrong_is_located() {
    let declaration = orders(&COLUMNS, "", &[]);
    let watched: [(Value, &str); 5] = [
        (
            json!({ "freshness": { "status": "1 day" } }),
            "`status` is not a column",
        ),
        (
            json!({ "freshness": { "none": "1 day" } }),
            "`none` is not a column",
        ),
        (
            json!({ "freshness": { "at": "6 seconds" } }),
            "not a duration",
        ),
        (json!({ "freshness": { "at": 6 } }), "not a duration"),
        (json!({ "freshness": {} }), "neither"),
    ];
    let warnings = watched.each_ref().map(|(value, _)| value.clone());
    let options = watching(&warnings);
    let models = [(&declaration, &options), (&declaration, &options)];
    let problems = model_tests(models).unwrap_err();
    assert_eq!(problems.len(), watched.len(), "{problems:?}");
    for (line, (problem, (_, said))) in problems.iter().zip(&watched).enumerate() {
        assert!(matches!(problem, ProjectError::InvalidTest { .. }));
        assert_eq!(
            (problem.code(), problem.line()),
            ("MG-0802", Some(line + 1))
        );
        let message = problem.to_string();
        assert!(message.contains(said), "{message}");
    }
    let message = problems[0].to_string();
    assert!(
        message.contains("`freshness.status = \"1 day\"`"),
        "{message}"
    );
}

/// MG-REQ-0391.3: the texts that the fingerprint takes, with the code of a query however its lines
/// end, and without what says whether a table is late or its rows change a lot.
#[test]
fn mg_req_0391_3_the_checks_of_a_fingerprint() {
    let more = "key: [id]\nchecks:\n\
        \x20 - {type: query, name: bad, code: {duckdb: bad.sql}}\n\
        \x20 - {type: rows, min: 1}\n\
        \x20 - {type: rows, min: 1}\n";
    let texts = |sql: &str| {
        let declaration = orders(&COLUMNS, more, &[("bad.sql", sql)]);
        let watched = watching(&[json!({ "row_count_change": 20 })]);
        model_tests([(&declaration, &watched)]).unwrap().remove(0)
    };
    let expected = [
        "id: {required: true}",
        "key: [id]",
        "status: {required: true}",
        "{type: query, name: bad, code: {duckdb: bad.sql}}\nSELECT 1\nFROM result",
        "{type: rows, min: 1}",
    ];
    assert_eq!(texts("SELECT 1\nFROM result"), expected);
    assert_eq!(texts("SELECT 1\r\nFROM result"), expected);
    assert_ne!(texts("SELECT 2\nFROM result"), expected);
}
