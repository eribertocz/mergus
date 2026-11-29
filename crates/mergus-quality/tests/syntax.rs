//! MG-REQ-0801: each `checks` entry parses as `[block|warn] <test>(<arguments>)`; an unknown
//! test or a malformed entry is a validation error with the closest test.

use std::collections::BTreeMap;

use mergus_ports::SqlValue;
use mergus_project::{Effective, ModelOptions, Origin, Publication, Setting};
use mergus_quality::{Action, CheckError, Test, parse_check, read_checks};

#[cfg(test)]
fn test(entry: &str) -> Test {
    parse_check(entry).unwrap().test
}

#[test]
fn mg_req_0801_check_syntax() {
    column_tests_parse();
    value_tests_parse();
    prefixes_set_the_action();
    unknown_test_names_the_closest();
    malformed_entries_name_the_closest();
    entries_are_read_with_their_origin();
}

#[cfg(test)]
fn column_tests_parse() {
    assert_eq!(
        test("not_null(order_id, *_id)"),
        Test::NotNull {
            columns: vec!["order_id".to_owned(), "*_id".to_owned()]
        }
    );
    assert_eq!(
        test("unique(order_id, line)"),
        Test::Unique {
            columns: vec!["order_id".to_owned(), "line".to_owned()]
        }
    );
    assert_eq!(
        test("relationship(customer_id, customers.id)"),
        Test::Relationship {
            column: "customer_id".to_owned(),
            model: "customers".to_owned(),
            model_column: "id".to_owned(),
        }
    );
    assert_eq!(
        test("expr('amount >= 0')"),
        Test::Expr {
            sql: "amount >= 0".to_owned()
        }
    );
    assert_eq!(
        test("freshness(day, max=2d)"),
        Test::Freshness {
            column: "day".to_owned(),
            max_minutes: 2_880,
        }
    );
}

#[cfg(test)]
fn value_tests_parse() {
    let text = |value: &str| SqlValue::Text(value.to_owned());
    assert_eq!(
        test("accepted_values(status, ['open', 'it''s', 3, true])"),
        Test::AcceptedValues {
            column: "status".to_owned(),
            values: vec![
                text("open"),
                text("it's"),
                SqlValue::Integer(3),
                SqlValue::Boolean(true)
            ],
        }
    );
    assert_eq!(
        test("range(amount, min=0, max=10.5)"),
        Test::Range {
            column: "amount".to_owned(),
            min: Some(SqlValue::Integer(0)),
            max: Some(SqlValue::Double(10.5)),
        }
    );
    assert_eq!(
        test("range(amount, max=-1)"),
        Test::Range {
            column: "amount".to_owned(),
            min: None,
            max: Some(SqlValue::Integer(-1)),
        }
    );
    assert_eq!(
        test("row_count_change(max=20%)"),
        Test::RowCountChange { max_percent: 20.0 }
    );
    assert_eq!(
        test("row_count_change(max=5)"),
        Test::RowCountChange { max_percent: 5.0 }
    );
    assert_eq!(
        test("freshness(loaded_at, max=6h)"),
        Test::Freshness {
            column: "loaded_at".to_owned(),
            max_minutes: 360,
        }
    );
}

#[cfg(test)]
fn prefixes_set_the_action() {
    for (entry, action) in [
        ("not_null(id)", Action::Block),
        ("block not_null(id)", Action::Block),
        ("warn not_null(id)", Action::Warn),
        ("  warn   unique( id )  ", Action::Warn),
    ] {
        assert_eq!(parse_check(entry).unwrap().action, action, "{entry}");
    }
}

#[cfg(test)]
fn unknown_test_names_the_closest() {
    let error = parse_check("warn not_nul(id)").unwrap_err();
    assert_eq!(error.code(), "MG-0801");
    assert_eq!(error.closest(), Some("not_null"));
    assert!(error.to_string().contains("`not_null`"), "{error}");
    let error = parse_check("zzzzzzzz(id)").unwrap_err();
    assert_eq!(error.code(), "MG-0801");
    assert_eq!(error.closest(), None);
}

#[cfg(test)]
fn malformed_entries_name_the_closest() {
    for (entry, closest) in [
        ("not_null()", Some("not_null")),
        ("not_null(id", Some("not_null")),
        ("not_null(id) extra", Some("not_null")),
        ("unique(*_id)", Some("unique")),
        ("unique(Id)", Some("unique")),
        ("accepted_values(status, [])", Some("accepted_values")),
        ("accepted_values(status, 'open')", Some("accepted_values")),
        ("range(amount)", Some("range")),
        ("range(amount, low=0)", Some("range")),
        ("range(amount, min=0, min=1)", Some("range")),
        ("relationship(customer_id, customers)", Some("relationship")),
        ("expr(amount >= 0)", Some("expr")),
        ("expr('amount >= 0)", Some("expr")),
        ("row_count_change(20)", Some("row_count_change")),
        ("row_count_change(max=-5)", Some("row_count_change")),
        ("freshness(loaded_at, max=6s)", Some("freshness")),
        ("freshness(loaded_at, max=06h)", Some("freshness")),
        ("freshness(max=6h, loaded_at)", Some("freshness")),
        ("not_nul", Some("not_null")),
        ("quarantine not_null(id)", None),
        ("", None),
        ("(id)", None),
    ] {
        let error = parse_check(entry).unwrap_err();
        assert!(
            matches!(error, CheckError::Malformed { .. }),
            "{entry}: {error:?}"
        );
        assert_eq!(error.code(), "MG-0802", "{entry}");
        assert_eq!(error.closest(), closest, "{entry}");
    }
    let error = parse_check("range(amount)").unwrap_err();
    assert!(
        error
            .to_string()
            .contains("range(<column>, min=<value>, max=<value>)"),
        "{error}"
    );
}

#[cfg(test)]
fn entries_are_read_with_their_origin() {
    let origin = |line| Origin::File {
        path: "models/silver/mergus.toml".to_owned(),
        line,
    };
    let setting = |entry: &str, line| Setting {
        value: serde_json::Value::from(entry),
        origin: origin(line),
    };
    let mut model = ModelOptions {
        name: "orders".to_owned(),
        path: "models/silver/orders.sql".to_owned(),
        publication: Publication::Intermediate,
        options: BTreeMap::new(),
    };
    model.options.insert(
        "checks".to_owned(),
        Effective::List(vec![
            setting("not_null(id)", 3),
            setting("warn unique(id)", 4),
        ]),
    );
    let entries = read_checks(&model).unwrap();
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[1].check.action, Action::Warn);
    assert_eq!(entries[1].origin, origin(4));
    model.options.insert(
        "checks".to_owned(),
        Effective::List(vec![setting("not_null(id)", 3), setting("uniqe(id)", 5)]),
    );
    let errors = read_checks(&model).unwrap_err();
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].origin, origin(5));
    assert_eq!(errors[0].error.code(), "MG-0801");
    assert!(
        errors[0]
            .to_string()
            .starts_with("models/silver/mergus.toml:5: MG-0801"),
        "{}",
        errors[0]
    );
    model.options.clear();
    assert_eq!(read_checks(&model).unwrap(), Vec::new());
}
