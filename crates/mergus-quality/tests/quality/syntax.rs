//! MG-REQ-0801: each `checks` entry parses as `[block|warn] <test>(<arguments>)`; an unknown
//! test or a malformed entry is a validation error with the closest test.

use crate::common;

use std::collections::BTreeMap;

use common::{parse, test};
use mergus_ports::SqlValue;
use mergus_ports::real::RealSqlParser;
use mergus_project::{Effective, ModelOptions, Origin, Publication, Setting};
use mergus_quality::{Action, CheckContext, CheckError, ReadError, Test, read_checks};

#[test]
fn mg_req_0801_check_syntax() {
    column_tests_parse();
    value_tests_parse();
    literals_follow_the_grammar();
    prefixes_set_the_action();
    unknown_test_names_the_closest();
    malformed_entries_name_the_closest();
    entries_are_read_with_their_origin();
}

#[cfg(test)]
fn names(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

#[cfg(test)]
fn column_tests_parse() {
    let not_null = test("not_null(order_id, *_ID, Status)");
    assert_eq!(
        not_null,
        Test::NotNull {
            columns: names(&["order_id", "*_ID", "Status"])
        }
    );
    let unique = test("unique(order_id, _Line2)");
    assert_eq!(
        unique,
        Test::Unique {
            columns: names(&["order_id", "_Line2"])
        }
    );
    assert_eq!(
        test("relationship(Customer_ID, customers.ID)"),
        Test::Relationship {
            column: "Customer_ID".to_owned(),
            model: "customers".to_owned(),
            model_column: "ID".to_owned(),
        }
    );
    assert!(
        matches!(test("expr('amount >= 0')"), Test::Expr { sql, parameters } if sql == "amount >= 0" && parameters.is_empty())
    );
    assert_eq!(
        test("freshness(loaded_at, max=6h)"),
        Test::Freshness {
            column: "loaded_at".to_owned(),
            max_minutes: 360
        }
    );
    assert_eq!(
        test("freshness(day, max=2d)"),
        Test::Freshness {
            column: "day".to_owned(),
            max_minutes: 2_880
        }
    );
}

#[cfg(test)]
fn value_tests_parse() {
    let text = |value: &str| SqlValue::Text(value.to_owned());
    assert_eq!(
        test("accepted_values(status, ['open', 'it''s', 3, TRUE, False])"),
        Test::AcceptedValues {
            column: "status".to_owned(),
            values: vec![
                text("open"),
                text("it's"),
                SqlValue::Integer(3),
                SqlValue::Boolean(true),
                SqlValue::Boolean(false),
            ],
        }
    );
    let range = |min, max| Test::Range {
        column: "amount".to_owned(),
        min,
        max,
    };
    assert_eq!(
        test("range(amount, min=0, max=10.5)"),
        range(Some(SqlValue::Integer(0)), Some(SqlValue::Double(10.5)))
    );
    assert_eq!(
        test("range(amount, max=-1)"),
        range(None, Some(SqlValue::Integer(-1)))
    );
    assert_eq!(
        test("range(amount, min=3, max=3)"),
        range(Some(SqlValue::Integer(3)), Some(SqlValue::Integer(3)))
    );
    let percent = |max_percent| Test::RowCountChange { max_percent };
    assert_eq!(test("row_count_change(max=20%)"), percent(20.0));
    assert_eq!(test("row_count_change(max = 5)"), percent(5.0));
    assert_eq!(test("row_count_change(max=0)"), percent(0.0));
}

/// MG-REQ-0801.3: numbers with an exponent, and `true` / `false` without case.
#[cfg(test)]
fn literals_follow_the_grammar() {
    let values = |entry: &str| match test(entry) {
        Test::AcceptedValues { values, .. } => values,
        other => panic!("{other:?}"),
    };
    assert_eq!(
        values("accepted_values(x, [1.5e-3, 2E3, -4e+2, -7, tRuE])"),
        [
            SqlValue::Double(0.0015),
            SqlValue::Double(2000.0),
            SqlValue::Double(-400.0),
            SqlValue::Integer(-7),
            SqlValue::Boolean(true),
        ]
    );
    assert_eq!(
        test("range(x, min=1e2)"),
        Test::Range {
            column: "x".to_owned(),
            min: Some(SqlValue::Double(100.0)),
            max: None
        }
    );
    for entry in [
        "accepted_values(x, [1.])",
        "accepted_values(x, [.5])",
        "accepted_values(x, [1e])",
        "accepted_values(x, [1e+])",
        "accepted_values(x, [0x10])",
        "accepted_values(x, [yes])",
        "accepted_values(x, [\"open\"])",
    ] {
        assert_eq!(parse(entry).unwrap_err().code(), "MG-0802", "{entry}");
    }
}

#[cfg(test)]
fn prefixes_set_the_action() {
    for (entry, action) in [
        ("not_null(id)", Action::Block),
        ("block not_null(id)", Action::Block),
        ("warn not_null(id)", Action::Warn),
        ("  warn   unique( id )  ", Action::Warn),
    ] {
        assert_eq!(parse(entry).unwrap().action, action, "{entry}");
    }
}

#[cfg(test)]
fn unknown_test_names_the_closest() {
    let error = parse("warn not_nul(id)").unwrap_err();
    assert_eq!(error.code(), "MG-0801");
    assert_eq!(error.closest(), Some("not_null"));
    assert!(error.to_string().contains("`not_null`"), "{error}");
    let error = parse("zzzzzzzz(id)").unwrap_err();
    assert_eq!(error.code(), "MG-0801");
    assert_eq!(error.closest(), None);
}

/// MG-REQ-0801.6: entries that do not follow the grammar, with their closest test and a
/// part of what the error says is wrong.
const MALFORMED: [(&str, Option<&str>, &str); 34] = [
    ("not_null()", Some("not_null"), "missing argument"),
    ("not_null(id", Some("not_null"), "arguments"),
    ("not_null(id) extra", Some("not_null"), "arguments"),
    ("not_null(1id)", Some("not_null"), "`1id`"),
    (
        "not_null(a.b)",
        Some("not_null"),
        "`a.b` is not a column or pattern",
    ),
    (
        "accepted_values(status)",
        Some("accepted_values"),
        "missing argument",
    ),
    ("unique(1id)", Some("unique"), "`1id` is not a column"),
    (
        "not_null(id, max=1)",
        Some("not_null"),
        "unknown argument `max`",
    ),
    ("unique(*_id)", Some("unique"), "wildcard"),
    ("unique(id, 'x')", Some("unique"), "bare name"),
    (
        "accepted_values(status, [])",
        Some("accepted_values"),
        "list",
    ),
    (
        "accepted_values(status, 'open')",
        Some("accepted_values"),
        "list",
    ),
    ("range(amount)", Some("range"), "`min` or `max`"),
    (
        "range(amount, low=0)",
        Some("range"),
        "unknown argument `low`",
    ),
    (
        "range(amount, min=0, min=1)",
        Some("range"),
        "repeated argument `min`",
    ),
    (
        "range(amount, min=5, max=1)",
        Some("range"),
        "`min` exceeds `max`",
    ),
    (
        "range(amount, min=9007199254740993, max=9007199254740992)",
        Some("range"),
        "`min` exceeds `max`",
    ),
    ("range(amount, min='a')", Some("range"), "not a number"),
    ("range(amount, a, min=1)", Some("range"), "extra argument"),
    (
        "relationship(customer_id, customers)",
        Some("relationship"),
        "<model>.<column>",
    ),
    (
        "relationship(customer_id, clients.id)",
        Some("relationship"),
        "model `clients` does not exist",
    ),
    (
        "relationship(customer_id, customers.*)",
        Some("relationship"),
        "wildcard",
    ),
    ("expr(amount >= 0)", Some("expr"), "string"),
    ("expr('amount >= 0)", Some("expr"), "unterminated"),
    (
        "row_count_change(20)",
        Some("row_count_change"),
        "extra argument",
    ),
    (
        "row_count_change(max=-5)",
        Some("row_count_change"),
        "from 0",
    ),
    (
        "freshness(loaded_at, max=6s)",
        Some("freshness"),
        "duration",
    ),
    (
        "freshness(loaded_at, max=06h)",
        Some("freshness"),
        "duration",
    ),
    (
        "freshness(loaded_at, max='6h')",
        Some("freshness"),
        "duration",
    ),
    (
        "freshness(max=6h, loaded_at)",
        Some("freshness"),
        "positional argument after",
    ),
    ("not_nul", Some("not_null"), "not followed by `(`"),
    (
        "quarantine not_null(id)",
        None,
        "`quarantine` is not a prefix",
    ),
    ("", None, "no test name"),
    ("(id)", None, "no test name"),
];

#[cfg(test)]
fn malformed_entries_name_the_closest() {
    for (entry, closest, wrong) in MALFORMED {
        let error = parse(entry).unwrap_err();
        assert!(
            matches!(error, CheckError::Malformed { .. }),
            "{entry}: {error:?}"
        );
        assert_eq!(error.code(), "MG-0802", "{entry}");
        assert_eq!(error.closest(), closest, "{entry}");
        assert!(error.to_string().contains(wrong), "{entry}: {error}");
    }
    let error = parse("range(amount)").unwrap_err();
    assert!(
        error
            .to_string()
            .contains("range(<column>, min=<number>, max=<number>)"),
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
    let (parser, models) = (RealSqlParser::new(), common::models());
    let context = CheckContext {
        parser: &parser,
        models: &models,
    };
    let checks = |model: &mut ModelOptions, settings| {
        model
            .options
            .insert("checks".to_owned(), Effective::List(settings));
    };
    checks(
        &mut model,
        vec![setting("not_null(id)", 3), setting("warn unique(id)", 4)],
    );
    let entries = read_checks(&model, &context).unwrap();
    assert_eq!(entries.len(), 2);
    assert_eq!(
        (entries[1].check.action, &entries[1].origin),
        (Action::Warn, &origin(4))
    );
    assert_eq!(entries[1].text, "warn unique(id)");
    invalid_entries_keep_their_origin(&mut model, &context);
    model.options.clear();
    assert_eq!(read_checks(&model, &context).unwrap(), Vec::new());
}

#[cfg(test)]
fn invalid_entries_keep_their_origin(model: &mut ModelOptions, context: &CheckContext<'_>) {
    let origin = |line| Origin::File {
        path: "models/silver/mergus.toml".to_owned(),
        line,
    };
    let setting = |entry: &str, line| Setting {
        value: serde_json::Value::from(entry),
        origin: origin(line),
    };
    let settings = vec![setting("not_null(id)", 3), setting("uniqe(id)", 5)];
    model
        .options
        .insert("checks".to_owned(), Effective::List(settings));
    let Err(ReadError::Invalid(errors)) = read_checks(model, context) else {
        panic!("the misspelled test is accepted");
    };
    assert_eq!(errors.len(), 1);
    assert_eq!(
        (&errors[0].origin, errors[0].error.code()),
        (&origin(5), "MG-0801")
    );
    let shown = errors[0].to_string();
    assert!(
        shown.starts_with("models/silver/mergus.toml:5: MG-0801"),
        "{shown}"
    );
}
