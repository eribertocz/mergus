//! MG-REQ-0157: a `checks` entry written from a check parses as that check.

#![cfg(test)]

use std::collections::BTreeMap;

use mergus_ports::SqlValue;
use mergus_ports::real::RealSqlParser;
use mergus_project::{Effective, ModelOptions, Origin, Publication, Setting};
use mergus_quality::{Action, Check, CheckContext, Test, parse_check, read_checks};
use proptest::prelude::*;

use crate::common::{models, parse};

const COLUMN: &str = "[A-Za-z_][A-Za-z0-9_]{0,12}";

fn literals() -> impl Strategy<Value = SqlValue> {
    prop_oneof![
        any::<bool>().prop_map(SqlValue::Boolean),
        any::<i64>().prop_map(SqlValue::Integer),
        proptest::num::f64::NORMAL.prop_map(SqlValue::Double),
        any::<String>().prop_map(SqlValue::Text),
    ]
}

/// The bounds of a `range`, of which at least one is given.
fn bounds() -> impl Strategy<Value = (Option<SqlValue>, Option<SqlValue>)> {
    let integers = (any::<i64>(), any::<i64>())
        .prop_map(|(a, b)| (SqlValue::Integer(a.min(b)), SqlValue::Integer(a.max(b))));
    let number = proptest::num::f64::NORMAL;
    let doubles = (number, number)
        .prop_map(|(a, b)| (SqlValue::Double(a.min(b)), SqlValue::Double(a.max(b))));
    (prop_oneof![integers, doubles], 0..3).prop_map(|((min, max), given)| match given {
        0 => (Some(min), None),
        1 => (None, Some(max)),
        _ => (Some(min), Some(max)),
    })
}

fn tests() -> impl Strategy<Value = Test> {
    let columns = |pattern| proptest::collection::vec(pattern, 1..5);
    prop_oneof![
        columns("[A-Za-z_*][A-Za-z0-9_*]{0,12}").prop_map(|columns| Test::NotNull { columns }),
        columns(COLUMN).prop_map(|columns| Test::Unique { columns }),
        (COLUMN, proptest::collection::vec(literals(), 1..5))
            .prop_map(|(column, values)| Test::AcceptedValues { column, values }),
        (COLUMN, bounds()).prop_map(|(column, (min, max))| Test::Range { column, min, max }),
        (COLUMN, "customers|orders", COLUMN).prop_map(|(column, model, model_column)| {
            Test::Relationship {
                column,
                model,
                model_column,
            }
        }),
        (0.0..1e12_f64).prop_map(|max_percent| Test::RowCountChange { max_percent }),
        (COLUMN, 1..=i64::MAX / 1_440).prop_map(|(column, max_minutes)| Test::Freshness {
            column,
            max_minutes
        }),
    ]
}

/// `value` as an entry writes it.
fn literal(value: &SqlValue) -> String {
    match value {
        SqlValue::Boolean(value) => value.to_string(),
        SqlValue::Integer(value) => value.to_string(),
        SqlValue::Double(value) => format!("{value:?}"),
        SqlValue::Text(text) => format!("'{}'", text.replace('\'', "''")),
        other => panic!("{other:?} is not a literal"),
    }
}

/// `test` as an entry writes it.
fn written(test: &Test) -> String {
    match test {
        Test::NotNull { columns } => format!("not_null({})", columns.join(", ")),
        Test::Unique { columns } => format!("unique({})", columns.join(", ")),
        Test::AcceptedValues { column, values } => {
            let values: Vec<String> = values.iter().map(literal).collect();
            format!("accepted_values({column}, [{}])", values.join(", "))
        }
        Test::Range { column, min, max } => {
            let bound = |name: &str, value: &Option<SqlValue>| {
                let value = value.as_ref().map(literal);
                value.map_or(String::new(), |value| format!(", {name}={value}"))
            };
            format!("range({column}{}{})", bound("min", min), bound("max", max))
        }
        Test::Relationship {
            column,
            model,
            model_column,
        } => format!("relationship({column}, {model}.{model_column})"),
        Test::Expr { sql, .. } => format!("expr('{}')", sql.replace('\'', "''")),
        Test::RowCountChange { max_percent } => format!("row_count_change(max={max_percent}%)"),
        Test::Freshness {
            column,
            max_minutes,
        } => match (max_minutes % 1_440, max_minutes % 60) {
            (0, _) => format!("freshness({column}, max={}d)", max_minutes / 1_440),
            (_, 0) => format!("freshness({column}, max={}h)", max_minutes / 60),
            _ => format!("freshness({column}, max={max_minutes}m)"),
        },
    }
}

/// A model whose only check is `entry`.
fn model(entry: &str) -> ModelOptions {
    let setting = Setting {
        value: serde_json::Value::from(entry),
        origin: Origin::Convention,
    };
    let checks = ("checks".to_owned(), Effective::List(vec![setting]));
    ModelOptions {
        name: "orders".to_owned(),
        path: "models/silver/orders.sql".to_owned(),
        publication: Publication::Intermediate,
        options: BTreeMap::from([checks]),
    }
}

proptest! {
    #[test]
    fn mg_req_0157_checks_round_trip(test in tests(), warn in any::<bool>()) {
        let (prefix, action) = match warn {
            true => ("warn ", Action::Warn),
            false => ("block ", Action::Block),
        };
        let entry = format!("{prefix}{}", written(&test));
        let check = Check { action, test };
        let (parser, models) = (RealSqlParser::new(), models());
        let context = CheckContext { parser: &parser, models: &models };
        prop_assert_eq!(parse_check(&entry, &context).unwrap(), Ok(check.clone()), "{}", entry);
        let entries = read_checks(&model(&entry), &context).unwrap();
        prop_assert_eq!(entries.len(), 1);
        prop_assert_eq!((&entries[0].text, &entries[0].check), (&entry, &check));
    }

    /// The SQL of an `expr` is kept as it is written.
    #[test]
    fn mg_req_0157_conditions_round_trip(
        column in "c[a-z0-9_]{0,8}",
        text in "[^\u{0}]{0,12}",
        number in any::<i32>(),
    ) {
        let sql = format!("{column} <> '{}' OR {column} > {number}", text.replace('\'', "''"));
        let test = Test::Expr { sql, parameters: Vec::new() };
        let entry = written(&test);
        prop_assert_eq!(parse(&entry), Ok(Check { action: Action::Block, test }), "{}", entry);
    }
}
