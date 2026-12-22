//! MG-REQ-0806: the tests of a model as TOML tables, checked against a real DuckDB and its
//! real parser.

use std::collections::BTreeMap;

use arrow::array::BooleanArray;
use mergus_ports::real::RealSqlParser;
use mergus_ports::{DatabaseConnection, SqlValue};
use mergus_project::{Effective, LayoutError, ModelOptions, Origin, Publication, Setting};
use mergus_quality::{
    Action, CheckContext, CheckEntry, ReadError, Relation, Rewritten, Scope, Test, TestTables,
    compile, matches_column, model_tests, read_checks, rewrite_checks,
};
use proptest::prelude::*;
use serde_json::{Value, json};

use crate::common;

/// The model `orders` with these items of `checks` and `warnings`, each on a line of its own.
#[cfg(test)]
fn model(checks: &[Value], warnings: &[Value]) -> ModelOptions {
    let list = |items: &[Value]| {
        let settings = items.iter().enumerate().map(|(line, value)| Setting {
            value: value.clone(),
            origin: Origin::File {
                path: "models/mergus.toml".to_owned(),
                line: line + 1,
            },
        });
        Effective::List(settings.collect())
    };
    ModelOptions {
        name: "orders".to_owned(),
        path: "models/orders.sql".to_owned(),
        publication: Publication::Intermediate,
        options: BTreeMap::from([
            ("checks".to_owned(), list(checks)),
            ("warnings".to_owned(), list(warnings)),
        ]),
    }
}

/// Reads the tests of `model`.
#[cfg(test)]
fn read(model: &ModelOptions) -> Result<Vec<CheckEntry>, ReadError> {
    let parser = RealSqlParser::new();
    let models = common::models();
    read_checks(
        model,
        &CheckContext {
            parser: &parser,
            models: &models,
        },
    )
}

/// The texts the fingerprint of a model with `checks` and `warnings` takes.
#[cfg(test)]
fn texts(checks: &[Value], warnings: &[Value]) -> Vec<String> {
    let mut customers = model(&[], &[]);
    customers.name = "customers".to_owned();
    let models = [model(checks, warnings), customers];
    model_tests(&models, &RealSqlParser::new())
        .unwrap()
        .remove(0)
}

#[test]
fn mg_req_0806_checks_as_tables() {
    each_item_is_one_test();
    wrong_items_are_refused();
    both_forms_have_one_text();
    errors_of_the_project_are_located();
}

/// Every key gives the test of the same name, with the action of its table, reported as the
/// TOML of the item alone (MG-REQ-0806.5).
#[cfg(test)]
fn each_item_is_one_test() {
    let items = [
        json!({ "not_null": "*_id" }),
        json!({ "unique": "id" }),
        json!({ "unique": ["country", "day"] }),
        json!({ "accepted_values": { "status": ["it's", 3, 0.5, true] } }),
        json!({ "relationship": { "customer_id": "customers.id" } }),
        json!({ "freshness": { "sale_date": "1 day 12 hours" } }),
        json!({ "row_count_change": 20 }),
    ];
    let warnings = [json!({ "expect": "amount >= 0 AND note <> 'a \"b\"'" })];
    let entries = read(&model(&items, &warnings)).unwrap();
    let found: Vec<(&str, Action)> = entries
        .iter()
        .map(|entry| (entry.text.as_str(), entry.check.action))
        .collect();
    assert_eq!(
        found,
        [
            ("not_null = \"*_id\"", Action::Block),
            ("unique = \"id\"", Action::Block),
            ("unique = [\"country\", \"day\"]", Action::Block),
            (
                "accepted_values.status = [\"it's\", 3, 0.5, true]",
                Action::Block
            ),
            ("relationship.customer_id = \"customers.id\"", Action::Block),
            ("freshness.sale_date = \"1 day 12 hours\"", Action::Block),
            ("row_count_change = 20", Action::Block),
            (
                "expect = \"amount >= 0 AND note <> 'a \\\"b\\\"'\"",
                Action::Warn
            ),
        ]
    );
    // The same tests as the entries of the list form.
    let list = [
        "not_null(*_id)",
        "unique(id)",
        "unique(country, day)",
        "accepted_values(status, ['it''s', 3, 0.5, true])",
        "relationship(customer_id, customers.id)",
        "freshness(sale_date, max=36h)",
        "row_count_change(max=20%)",
        "expr('amount >= 0 AND note <> ''a \"b\"''')",
    ];
    for (entry, list) in entries.iter().zip(list) {
        assert_eq!(entry.check.test, common::test(list), "{list}");
    }
}

#[cfg(test)]
fn wrong_items_are_refused() {
    let refused = [
        (json!({ "unique": "Order Id" }), "MG-0802"),
        (json!({ "unique": [] }), "MG-0802"),
        (json!({ "unique": "*_id" }), "MG-0802"),
        (json!({ "accepted_values": { "status": [] } }), "MG-0802"),
        (json!({ "accepted_values": { "a b": ["x"] } }), "MG-0802"),
        (
            json!({ "relationship": { "customer_id": "people.id" } }),
            "MG-0802",
        ),
        (
            json!({ "relationship": { "customer_id": "customers" } }),
            "MG-0802",
        ),
        (json!({ "freshness": { "day": "6 seconds" } }), "MG-0802"),
        (json!({ "expect": "amount >=" }), "MG-0802"),
        (json!({ "expect": "amount > $limit" }), "MG-0802"),
        (json!({ "expect": "day <= current_date" }), "MG-0803"),
        (json!({ "expect": "id IN (SELECT 1)" }), "MG-0806"),
    ];
    for (item, code) in refused {
        let Err(ReadError::Invalid(errors)) = read(&model(std::slice::from_ref(&item), &[])) else {
            panic!("{item} is valid");
        };
        assert_eq!(errors.len(), 1, "{item}");
        assert_eq!(errors[0].error.code(), code, "{item}: {}", errors[0]);
        let key = item.as_object().unwrap().keys().next().unwrap();
        assert!(
            errors[0].to_string().contains(&format!("`{key}")),
            "{}",
            errors[0]
        );
    }
}

/// MG-REQ-0806.8: a sorted text per item with its action, the same for both forms.
#[cfg(test)]
fn both_forms_have_one_text() {
    let list = [
        json!("warn not_null(b, a)"),
        json!("block unique( id )"),
        json!("range(amount, min=0, max=10)"),
        json!("range(rate, max=0.5)"),
        json!("freshness(day, max=36h)"),
        json!("row_count_change(max=20%)"),
        json!("accepted_values(status, ['paid', 1])"),
        json!("unique(id)"),
    ];
    let checks = [
        json!({ "accepted_values": { "status": ["paid", 1] } }),
        json!({ "row_count_change": 20.0 }),
        json!({ "freshness": { "day": "1 day 12 hours" } }),
        json!({ "expect": "rate IS NULL OR rate <= 0.5e0" }),
        json!({ "expect": "amount IS NULL OR amount BETWEEN 0 AND 10" }),
        json!({ "unique": ["id"] }),
    ];
    let warnings = [json!({ "not_null": "a" }), json!({ "not_null": "b" })];
    let expected = [
        "block accepted_values.status = [\"paid\", 1]",
        "block expect = \"amount IS NULL OR amount BETWEEN 0 AND 10\"",
        "block expect = \"rate IS NULL OR rate <= 0.5e0\"",
        "block freshness.day = \"36 hours\"",
        "block row_count_change = 20",
        "block unique = \"id\"",
        "warn not_null = \"a\"",
        "warn not_null = \"b\"",
    ];
    assert_eq!(texts(&list, &[]), expected);
    assert_eq!(texts(&checks, &warnings), expected);
    assert_eq!(texts(&[], &[]), Vec::<String>::new());
}

/// MG-REQ-0806.7: every error of the project once, by file and line, though two models
/// inherit it.
#[cfg(test)]
fn errors_of_the_project_are_located() {
    let items = [json!("not_nul(id)"), json!({ "expect": "now() > day" })];
    let mut other = model(&items, &[]);
    other.name = "customers".to_owned();
    let models = [model(&items, &[]), other];
    let Err(LayoutError::Invalid(found)) = model_tests(&models, &RealSqlParser::new()) else {
        panic!("the project is valid");
    };
    let found: Vec<(&str, Option<usize>, String)> = found
        .iter()
        .map(|problem| (problem.code(), problem.line(), problem.to_string()))
        .collect();
    assert_eq!(found.len(), 2, "{found:?}");
    assert_eq!((found[0].0, found[0].1), ("MG-0801", Some(1)));
    assert_eq!((found[1].0, found[1].1), ("MG-0803", Some(2)));
    assert!(
        found[0].2.starts_with("`models/mergus.toml` line 1: "),
        "{}",
        found[0].2
    );
    assert!(!found[0].2.contains("MG-0801"), "{}", found[0].2);
}

/// What `entries` become, with the models of the tests.
#[cfg(test)]
fn rewrite(entries: &[&str]) -> Rewritten {
    let parser = RealSqlParser::new();
    let models = common::models();
    let context = CheckContext {
        parser: &parser,
        models: &models,
    };
    rewrite_checks(entries, &context).unwrap()
}

#[test]
fn mg_req_0806_6_list_becomes_tables() {
    let entries = [
        "unique(country, day)",
        "not_null(id, *_id)",
        "unique(id)",
        "not_null(id)",
        "relationship(a, customers.id)",
        "relationship(a, orders.id)",
        "relationship(b, orders.id)",
        "freshness(day, max=1d)",
        "warn freshness(day, max=6h)",
        "range(amount, min=0)",
        "warn row_count_change(max=5%)",
    ];
    let lines = |lines: &[&str]| lines.iter().map(|line| (*line).to_owned()).collect();
    assert_eq!(
        rewrite(&entries),
        Rewritten::Tables(TestTables {
            checks: lines(&[
                "not_null = [\"id\", \"*_id\"]",
                "unique = [[\"country\", \"day\"], \"id\"]",
                "relationship = { a = [\"customers.id\", \"orders.id\"], b = \"orders.id\" }",
                "freshness = { day = \"1 day\" }",
                "expect = [\"amount IS NULL OR amount >= 0\"]",
            ]),
            warnings: lines(&["freshness = { day = \"6 hours\" }", "row_count_change = 5"]),
        })
    );
    assert_eq!(rewrite(&[]), Rewritten::Tables(TestTables::default()));
}

#[test]
fn mg_req_0806_6_lists_that_a_table_cannot_hold() {
    // MG-REQ-0806.6: two tests on one column that a table cannot hold, but not the same twice.
    let clash = [
        "unique(id)",
        "freshness(day, max=1d)",
        "freshness(day, max=2d)",
    ];
    let refused = clash[1..].iter().map(|entry| (*entry).to_owned()).collect();
    assert_eq!(rewrite(&clash), Rewritten::Refused(refused));
    for entries in [
        ["accepted_values(a, [1])", "accepted_values(a, [2])"],
        ["row_count_change(max=1)", "row_count_change(max=2)"],
    ] {
        assert!(matches!(rewrite(&entries), Rewritten::Refused(found) if found == entries));
    }
    let same = ["freshness(day, max=1d)", "freshness(day, max=24h)"];
    assert!(matches!(rewrite(&same), Rewritten::Tables(_)));
    assert_eq!(rewrite(&["unique(id)", "unique()"]), Rewritten::Invalid);
    // A long list has one item per line.
    let long: Vec<String> = (0..12)
        .map(|n| format!("unique(a_long_column_{n})"))
        .collect();
    let long: Vec<&str> = long.iter().map(String::as_str).collect();
    let Rewritten::Tables(tables) = rewrite(&long) else {
        panic!("a long list is refused");
    };
    assert_eq!(tables.checks.len(), 14);
    assert_eq!(tables.checks[1], "  \"a_long_column_0\",");
}

/// The rows of `t` that fail `test`.
#[cfg(test)]
fn failing(connection: &mut Box<dyn DatabaseConnection>, test: Test) -> i64 {
    let name = ["main".to_owned(), "t".to_owned()];
    let columns = ["a", "b", "c", "select"].map(str::to_owned);
    let references = BTreeMap::new();
    let relation = Relation {
        name: &name,
        columns: &columns,
        references: &references,
    };
    let query = compile(&relation, &[test], &Scope::Full).unwrap().unwrap();
    let values: Vec<SqlValue> = query.bind(0, None);
    common::counts(connection, &query, &values)[0]
}

/// MG-REQ-0806.4: the `expect` of a `range` fails the same rows, whatever the types of the
/// column and of the bounds, and of a column that is a SQL keyword.
#[test]
fn mg_req_0806_4_range_and_expect_fail_the_same_rows() {
    let mut connection = common::connection(
        "CREATE TABLE t (a INTEGER, b DOUBLE, c DECIMAL(20, 4), \"select\" FLOAT);
         INSERT INTO t VALUES (0, 0.1, 0.1, 0.1), (1, 0.5, 0.5, 0.5), (10, 0.3, 0.3, 0.3),
             (NULL, NULL, NULL, NULL), (-1, -0.1, -0.0001, 1e10), (3, 0.30000000000000004, 9, 7)",
    );
    for column in ["a", "b", "c", "select"] {
        for bounds in [
            "min=0",
            "max=10",
            "min=0.1, max=0.3",
            "min=0.3",
            "max=0.5",
            "min=-1, max=1e1",
            "max=1e300",
            "min=0.1e-5",
        ] {
            let entry = format!("range({column}, {bounds})");
            let range = common::test(&entry);
            let Rewritten::Tables(tables) = rewrite(&[&entry]) else {
                panic!("{entry} is refused");
            };
            let line = tables.checks[0].strip_prefix("expect = [\"").unwrap();
            let sql = line.strip_suffix("\"]").unwrap().replace("\\\"", "\"");
            let expect = read(&model(&[json!({ "expect": sql })], &[])).unwrap();
            let expect = expect[0].check.test.clone();
            assert_eq!(
                failing(&mut connection, range),
                failing(&mut connection, expect),
                "{entry} and {sql}"
            );
        }
    }
}

/// Whether DuckDB's `GLOB` matches `name`, without case; `None` when it refuses the pattern.
#[cfg(test)]
fn duckdb(connection: &mut Box<dyn DatabaseConnection>, pattern: &str, name: &str) -> Option<bool> {
    let sql = "SELECT CAST(? AS VARCHAR) GLOB CAST(? AS VARCHAR) AS found";
    let lower = |text: &str| SqlValue::Text(text.to_ascii_lowercase());
    let batches = connection
        .query_arrow(sql, &[lower(name), lower(pattern)])
        .ok()?;
    let found = batches[0].column(0).as_any().downcast_ref::<BooleanArray>();
    found.map(|found| found.value(0))
}

#[test]
fn mg_req_0806_2_patterns_match_as_duckdb() {
    let mut connection = common::connection("");
    let names = [
        "id", "ID", "order_id", "a-b", "a]b", "a", "", "[x", "año", "a*b", "a\\b",
    ];
    let patterns = [
        "*", "*_id", "ID", "?", "??", "[a-c]", "[!a-c]*", "[]]", "a[]]b", "a[a-]b", "a\\*b", "[a",
        "[", "a[!]", "**", "", "a?o", "a??o", "[!]", "[!!]", "\\", "a[-x]b", "[z-a]", "[a-",
        "*[0-9]",
    ];
    for pattern in patterns {
        for name in names {
            let found = matches_column(pattern, name);
            let expected = duckdb(&mut connection, pattern, name).unwrap_or(false);
            assert_eq!(found, expected, "{pattern:?} on {name:?}");
        }
    }
    let connection = std::cell::RefCell::new(connection);
    let mut runner = proptest::test_runner::TestRunner::deterministic();
    let cases = (r"[\[\]a-c!*?\\-]{0,6}", r"[\[\]a-c!*\\-]{0,5}");
    runner
        .run(&cases, |(pattern, name)| {
            let expected = duckdb(&mut connection.borrow_mut(), &pattern, &name).unwrap_or(false);
            prop_assert_eq!(matches_column(&pattern, &name), expected);
            Ok(())
        })
        .unwrap();
}
