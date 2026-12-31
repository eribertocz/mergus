//! MG-REQ-0157: the item of a table written from a check reads as that check.

#![cfg(test)]

use mergus_ports::real::RealSqlParser;
use mergus_ports::{SqlValue, quote_literal};
use mergus_quality::{Action, Check, CheckContext, Test, parse_check, read_checks};
use proptest::prelude::*;
use serde_json::{Value, json};

use crate::common::{expect, model, models, parse};

const COLUMN: &str = "[A-Za-z_][A-Za-z0-9_]{0,12}";

fn literals() -> impl Strategy<Value = SqlValue> {
    prop_oneof![
        any::<bool>().prop_map(SqlValue::Boolean),
        any::<i64>().prop_map(SqlValue::Integer),
        proptest::num::f64::NORMAL.prop_map(SqlValue::Double),
        any::<String>().prop_map(SqlValue::Text),
    ]
}

fn tests() -> impl Strategy<Value = Test> {
    prop_oneof![
        "[A-Za-z_*][A-Za-z0-9_*]{0,12}".prop_map(|pattern| Test::NotNull { pattern }),
        proptest::collection::vec(COLUMN, 1..5).prop_map(|columns| Test::Unique { columns }),
        (COLUMN, proptest::collection::vec(literals(), 1..5))
            .prop_map(|(column, values)| Test::AcceptedValues { column, values }),
        (COLUMN, "customers|orders", COLUMN).prop_map(|(column, model, model_column)| {
            Test::Relationship {
                column,
                model,
                model_column,
            }
        }),
        (0.0..1e12_f64).prop_map(|max_percent| Test::RowCountChange { max_percent }),
        (COLUMN, 1..=i64::from(i32::MAX)).prop_map(|(column, max_minutes)| Test::Freshness {
            column,
            max_minutes
        }),
        Just(Test::OneRow),
    ]
}

/// `value` as a table writes it.
fn literal(value: &SqlValue) -> Value {
    match value {
        SqlValue::Boolean(value) => json!(value),
        SqlValue::Integer(value) => json!(value),
        SqlValue::Double(value) => json!(value),
        SqlValue::Text(text) => json!(text),
        other => panic!("{other:?} is not a literal"),
    }
}

/// `test` as an item of a table.
fn written(test: &Test) -> Value {
    match test {
        Test::NotNull { pattern } => json!({ "not_null": pattern }),
        Test::OneRow => json!({ "one_row": true }),
        Test::Unique { columns } => json!({ "unique": columns }),
        Test::AcceptedValues { column, values } => {
            let values: Vec<Value> = values.iter().map(literal).collect();
            json!({ "accepted_values": { column: values } })
        }
        Test::Relationship {
            column,
            model,
            model_column,
        } => json!({ "relationship": { column: format!("{model}.{model_column}") } }),
        Test::Expr { sql, .. } => expect(sql),
        Test::RowCountChange { max_percent } => json!({ "row_count_change": max_percent }),
        Test::Freshness {
            column,
            max_minutes,
        } => json!({ "freshness": { column: format!("{max_minutes} minutes") } }),
    }
}

proptest! {
    #[test]
    fn mg_req_0157_checks_round_trip(test in tests(), warn in any::<bool>()) {
        let action = if warn { Action::Warn } else { Action::Block };
        let item = written(&test);
        let (parser, models) = (RealSqlParser::new(), models());
        let context = CheckContext { parser: &parser, models: &models };
        let read = parse_check(&item, action, &context).unwrap();
        prop_assert_eq!(read, Ok(Check { action, test: test.clone() }), "{}", item);
        let items = [item];
        let model = if warn { model(&[], &items) } else { model(&items, &[]) };
        let entries = read_checks(&model, &context).unwrap();
        prop_assert_eq!(entries.len(), 1);
        prop_assert_eq!(&entries[0].check, &Check { action, test });
    }

    /// The SQL of an `expect` is kept as it is written.
    #[test]
    fn mg_req_0157_conditions_round_trip(
        column in "c[a-z0-9_]{0,8}",
        text in "[^\u{0}]{0,12}",
        number in any::<i32>(),
    ) {
        let sql = format!("{column} <> {} OR {column} > {number}", quote_literal(&text));
        let test = Test::Expr { sql, parameters: Vec::new() };
        let item = written(&test);
        prop_assert_eq!(parse(&item), Ok(Check { action: Action::Block, test }), "{}", item);
    }
}
