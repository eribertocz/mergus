//! MG-REQ-0157: what Mergus writes of a declaration is what it reads back.

#![cfg(test)]

use mergus_project::yaml::{Node, read};
use mergus_project::{Row, Shape, difference, read_declaration};
use proptest::prelude::*;
use serde_json::{Map, Value, json};

/// Any value that a declaration can hold.
fn values() -> impl Strategy<Value = Value> {
    let leaves = prop_oneof![
        Just(Value::Null),
        any::<bool>().prop_map(Value::from),
        any::<i64>().prop_map(Value::from),
        proptest::num::f64::NORMAL.prop_map(Value::from),
        "[ -~\u{e1}\u{4e2d}\n\t]{0,12}".prop_map(Value::from),
    ];
    leaves.prop_recursive(3, 24, 4, |value| {
        prop_oneof![
            proptest::collection::vec(value.clone(), 0..4).prop_map(Value::from),
            proptest::collection::btree_map("[ -~]{1,8}", value, 0..4)
                .prop_map(|map| Value::Object(map.into_iter().collect::<Map<_, _>>())),
        ]
    })
}

/// The names and types of up to five columns.
fn columns() -> impl Strategy<Value = Vec<(String, String, bool)>> {
    let types = proptest::sample::select(vec![
        "string",
        "int64",
        "\"decimal(10,2)\"",
        "timestamptz",
        "{list: string}",
        "{map: {key: string, value: int64}}",
        "{struct: {a: int32, b: {list: date}}}",
    ]);
    let column = (types, any::<bool>());
    proptest::collection::vec(column, 1..6).prop_map(|columns| {
        let named = columns.into_iter().enumerate();
        let named =
            named.map(|(at, (data_type, required))| (format!("c{at}"), data_type, required));
        named
            .map(|(name, data_type, required)| (name, data_type.to_owned(), required))
            .collect()
    })
}

/// The declaration of a table with `columns`, as a person writes it.
fn written(columns: &[(String, String, bool)], with_key: bool) -> String {
    let lines = columns.iter().map(|(name, data_type, required)| {
        format!("  {name}: {{type: {data_type}, required: {required}}}\n")
    });
    let key = if with_key { "key: [c0]\n" } else { "" };
    let lines: String = lines.collect();
    format!("pauta: 1\nname: raw.t\nexternal: true\n{key}columns:\n{lines}")
}

proptest! {
    #[test]
    fn mg_req_0157_declaration_values_round_trip(value in values()) {
        let node = read(value.to_string().as_bytes()).unwrap();
        prop_assert_eq!(Node::to_json(&node), value.clone());
        let again = read(node.on_one_line().as_bytes()).unwrap();
        prop_assert_eq!(Node::to_json(&again), value);
    }

    #[test]
    fn mg_req_0157_declarations_round_trip(columns in columns(), with_key in any::<bool>()) {
        let text = written(&columns, with_key);
        let declaration = read_declaration("code/sources/t.model.yaml", &text).unwrap();
        prop_assert_eq!(&declaration.name, "raw.t");
        let read: Vec<_> = declaration
            .columns
            .iter()
            .map(|it| (it.name.clone(), it.data_type.to_string(), it.required))
            .collect();
        let said = columns
            .iter()
            .map(|(name, it, required)| (name.clone(), it.trim_matches('"').to_owned(), *required));
        prop_assert_eq!(read, said.collect::<Vec<_>>());
        prop_assert_eq!(declaration.key.is_some(), with_key);
    }

    #[test]
    fn mg_req_0157_shapes_round_trip(columns in columns(), with_key in any::<bool>()) {
        let text = written(&columns, with_key);
        let shape = read_declaration("code/sources/t.model.yaml", &text).unwrap().shape();
        prop_assert_eq!(Shape::parse(&shape.to_text()), Some(shape));
    }

    #[test]
    fn mg_req_0157_result_rows_round_trip(values in proptest::collection::vec("[ -~]{1,9}", 1..12)) {
        let declared: Vec<_> = (0..values.len())
            .map(|at| (format!("c{at}"), "string".to_owned(), false))
            .collect();
        let text = written(&declared, false);
        let table = read_declaration("code/sources/t.model.yaml", &text).unwrap();
        let pairs = values.iter().enumerate();
        let given: Map<_, _> = pairs.map(|(at, it)| (at.to_string(), json!(it))).collect();
        let row = Row::read(&Value::Object(given).to_string()).unwrap();
        let said = difference(table.columns.iter(), &[row], &[]).missing;
        let said = read(said[0].as_bytes()).unwrap().to_json();
        let expected: Map<_, _> = values
            .iter()
            .enumerate()
            .map(|(at, it)| (format!("c{at}"), json!(it)))
            .collect();
        prop_assert_eq!(said, Value::Object(expected));
    }
}
