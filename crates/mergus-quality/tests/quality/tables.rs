//! MG-REQ-0806: the tests of a model as TOML tables, checked against a real DuckDB and its
//! real parser.

use mergus_ports::SqlValue;
use mergus_ports::real::RealSqlParser;
use mergus_project::{LayoutError, ModelOptions};
use mergus_quality::{
    Action, CheckContext, CheckEntry, ReadError, Test, model_tests, named_models, read_checks,
};
use serde_json::{Value, json};

use crate::common::{self, model};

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
    each_test_has_one_text();
    values_keep_their_types();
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
        json!({ "one_row": true }),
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
            ("one_row = true", Action::Block),
            (
                "expect = \"amount >= 0 AND note <> 'a \\\"b\\\"'\"",
                Action::Warn
            ),
        ]
    );
}

/// Items that do not fit their key.
#[cfg(test)]
fn malformed() -> Vec<Value> {
    vec![
        json!({ "unique": "Order Id" }),
        json!({ "unique": [] }),
        json!({ "unique": ["id", 1] }),
        json!({ "unique": "a.b" }),
        json!({ "unique": "" }),
        json!({ "accepted_values": { "status": [["x"]] } }),
        json!({ "relationship": { "customer_id": "customers.*" } }),
        json!({ "freshness": { "day": "6h" } }),
        json!({ "unique": "*_id" }),
        json!({ "accepted_values": { "status": [] } }),
        json!({ "accepted_values": { "a b": ["x"] } }),
        json!({ "relationship": { "customer_id": "people.id" } }),
        json!({ "relationship": { "customer_id": "customers" } }),
        json!({ "freshness": { "day": "6 seconds" } }),
        json!({ "not_null": "" }),
        json!({ "row_count_change": -1 }),
        json!({ "expect": "amount >=" }),
        json!({ "expect": "amount > $limit" }),
        json!({ "one_row": false }),
    ]
}

#[cfg(test)]
fn wrong_items_are_refused() {
    let others = [
        (json!({ "expect": "day <= current_date" }), "MG-0803"),
        (json!({ "expect": "id IN (SELECT 1)" }), "MG-0806"),
    ];
    let malformed = malformed().into_iter().map(|item| (item, "MG-0802"));
    for (item, code) in malformed.chain(others) {
        let Err(ReadError::Invalid(errors)) = read(&model(std::slice::from_ref(&item), &[])) else {
            panic!("{item} is valid");
        };
        assert_eq!(errors.len(), 1, "{item}");
        assert_eq!(errors[0].error.code(), code, "{item}: {}", errors[0]);
        let key = item.as_object().unwrap().keys().next().unwrap();
        let message = errors[0].to_string();
        assert!(message.contains(&format!("`{key}")), "{message}");
        // A malformed test shows the form of its own key.
        let form = format!("expected `{key} = ");
        assert!(code != "MG-0802" || message.contains(&form), "{message}");
    }
    let quoted = json!({ "accepted_values": { "a b": ["x"] } });
    let Err(ReadError::Invalid(errors)) = read(&model(&[quoted], &[])) else {
        panic!("a column in quotes is valid");
    };
    let message = errors[0].to_string();
    assert!(
        message.contains("`accepted_values.\"a b\" = [\"x\"]`"),
        "{message}"
    );
}

/// MG-REQ-0600.4: an empty column and a repeated key break a rule of Pauta, and nothing else does.
#[test]
fn mg_req_0600_4_a_test_says_the_rule_of_pauta_it_is_of() {
    for (item, rule) in [
        (json!({ "not_null": "id" }), Some("T206")),
        (json!({ "unique": "id" }), Some("T207")),
        (json!({ "one_row": true }), Some("T207")),
        (json!({ "row_count_change": 20 }), None),
    ] {
        assert_eq!(common::test(&item).rule(), rule, "{item}");
    }
}

/// MG-REQ-0806.8: a sorted text per item with its action, however its value is written. What says
/// whether a table is late or its rows change a lot is in no fingerprint (MG-REQ-0391.3).
#[cfg(test)]
fn each_test_has_one_text() {
    let checks = [
        json!({ "accepted_values": { "status": ["paid", 1, 0.5, true] } }),
        json!({ "row_count_change": 20.0 }),
        json!({ "freshness": { "day": "1 day 12 hours" } }),
        json!({ "expect": "rate IS NULL OR rate <= 0.5e0" }),
        json!({ "expect": "amount IS NULL OR amount BETWEEN 0 AND 10" }),
        json!({ "unique": ["id"] }),
        json!({ "unique": "id" }),
    ];
    let warnings = [json!({ "not_null": "a" }), json!({ "not_null": "b" })];
    let expected = [
        "block accepted_values.status = [\"paid\", 1, 0.5, true]",
        "block expect = \"amount IS NULL OR amount BETWEEN 0 AND 10\"",
        "block expect = \"rate IS NULL OR rate <= 0.5e0\"",
        "block unique = \"id\"",
        "warn not_null = \"a\"",
        "warn not_null = \"b\"",
    ];
    assert_eq!(texts(&checks, &warnings), expected);
    assert_eq!(texts(&[], &[]), Vec::<String>::new());
}

/// A number is an integer when it is one that fits, and a duration is its minutes.
#[cfg(test)]
fn values_keep_their_types() {
    let values = json!([3, -7, 0.5, 1e2, 9_223_372_036_854_775_808_u64, true, "true"]);
    assert_eq!(
        common::test(&json!({ "accepted_values": { "status": values } })),
        Test::AcceptedValues {
            column: "status".to_owned(),
            values: vec![
                SqlValue::Integer(3),
                SqlValue::Integer(-7),
                SqlValue::Double(0.5),
                SqlValue::Double(100.0),
                SqlValue::Double(9_223_372_036_854_775_808.0),
                SqlValue::Boolean(true),
                SqlValue::Text("true".to_owned()),
            ],
        }
    );
    assert_eq!(
        common::test(&json!({ "freshness": { "_Loaded": "1 day 12 hours" } })),
        Test::Freshness {
            column: "_Loaded".to_owned(),
            max_minutes: 2_160,
        }
    );
    assert_eq!(
        common::test(&json!({ "row_count_change": 2.5 })),
        Test::RowCountChange { max_percent: 2.5 }
    );
}

/// MG-REQ-0806.7: every error of the project once, by file and line, though two models
/// inherit it.
#[cfg(test)]
fn errors_of_the_project_are_located() {
    let items = [json!("not_null(id)"), json!({ "expect": "now() > day" })];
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
    assert_eq!((found[0].0, found[0].1), ("MG-0802", Some(1)));
    assert_eq!((found[1].0, found[1].1), ("MG-0803", Some(2)));
    assert!(
        found[0].2.starts_with("`code/models/mergus.toml` line 1: "),
        "{}",
        found[0].2
    );
    assert!(!found[0].2.contains("MG-0802"), "{}", found[0].2);
}

/// MG-REQ-0803.4: a test names the model of its `relationship`, among
/// the models of the project; the model itself, one the project lacks and a test that is not
/// valid name none.
#[test]
fn mg_req_0803_4_the_models_the_tests_of_a_model_name() {
    let models = common::models();
    let named = |checks: &[Value], warnings: &[Value]| {
        let found = named_models(&model(checks, warnings), &models);
        found.into_iter().collect::<Vec<_>>()
    };
    let table = |other: &str| json!({ "relationship": { "customer": format!("{other}.id") } });
    assert_eq!(named(&[table("customers")], &[]), ["customers"]);
    assert_eq!(named(&[], &[table("customers")]), ["customers"]);
    assert!(named(&[table("orders")], &[]).is_empty());
    assert!(named(&[table("nothing")], &[]).is_empty());
    let others = [json!("relationship(customer, customers.id)"), json!(1)];
    assert!(named(&others, &[json!({ "not_null": "customer" })]).is_empty());
}
