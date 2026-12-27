//! MG-REQ-0157: what the serializers of the contracts write, their readers read back equal.
//! Each document is drawn from the schema of its contract, so every optional member, every
//! choice and every nested definition is reached.

#![cfg(test)]

use mergus_contracts::generated::{
    mergus_alert_v1::MergusAlert, mergus_audit_at_v1::MergusAuditAt, mergus_cli_v1::MergusCli,
    mergus_diff_v1::MergusDiff, mergus_events_v1::MergusEvents, mergus_lineage_v1::MergusLineage,
    mergus_manifest_v1::MergusManifest,
    mergus_manifest_v2::MergusManifest as ManifestWithoutMetrics, mergus_plan_v1::MergusPlan,
    mergus_rollback_v1::MergusRollback, mergus_run_report_v1::MergusRunReport,
    mergus_run_status_v1::MergusRunStatus, mergus_schedule_v1::MergusSchedule,
    mergus_status_v1::MergusStatus, mergus_ui_v1::MergusUi, mergus_why_v1::MergusWhy,
};
use mergus_contracts::time::{Grain, days_of_date, parse_rfc3339, rfc3339};
use mergus_contracts::{
    Contract, Schema, TraceId, canonical_json, generated::CONTRACTS, read, validate,
};
use proptest::prelude::*;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};

/// The deepest a document nests, so that a definition that names itself ends.
const DEPTH: u32 = 12;

/// The documents the schema node `node` of `root` accepts.
fn documents(root: &Value, node: &Value, depth: u32) -> BoxedStrategy<Value> {
    if let Some(constant) = node.get("const") {
        return Just(constant.clone()).boxed();
    }
    if let Some(choices) = node.get("enum").and_then(Value::as_array) {
        return proptest::sample::select(choices.clone()).boxed();
    }
    if let Some(name) = node.get("$ref").and_then(Value::as_str) {
        let definition = root.pointer(name.trim_start_matches('#')).unwrap();
        return documents(root, definition, depth.saturating_sub(1));
    }
    match node.get("type").and_then(Value::as_str) {
        Some("null") => Just(Value::Null).boxed(),
        Some("boolean") => any::<bool>().prop_map(Value::from).boxed(),
        Some("integer") => any::<i64>().prop_map(Value::from).boxed(),
        Some("number") => finite().prop_map(Value::from).boxed(),
        Some("string") => any::<String>().prop_map(Value::from).boxed(),
        Some("array") => {
            let most = if depth == 0 { 0 } else { 2 };
            let item = node.get("items").cloned().unwrap_or_else(|| json!({}));
            proptest::collection::vec(documents(root, &item, depth.saturating_sub(1)), 0..=most)
                .prop_map(Value::from)
                .boxed()
        }
        Some("object") => objects(root, node, depth),
        _ => json_values(),
    }
}

/// The objects of the schema node `node`: every required member, and any optional ones.
fn objects(root: &Value, node: &Value, depth: u32) -> BoxedStrategy<Value> {
    let required: Vec<&str> = node
        .get("required")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    let mut members = Just(Map::new()).boxed();
    for (name, child) in node
        .get("properties")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
    {
        let name = name.clone();
        let needed = required.contains(&name.as_str());
        if !needed && depth == 0 {
            continue;
        }
        let child = documents(root, child, depth);
        let value = if needed {
            child.prop_map(Some).boxed()
        } else {
            proptest::option::of(child).boxed()
        };
        members = (members, value)
            .prop_map(move |(mut members, value)| {
                if let Some(value) = value {
                    members.insert(name.clone(), value);
                }
                members
            })
            .boxed();
    }
    members.prop_map(Value::from).boxed()
}

/// Every finite double.
fn finite() -> impl Strategy<Value = f64> {
    any::<f64>().prop_filter("JSON has no such number", |number| number.is_finite())
}

/// Any JSON value.
fn json_values() -> BoxedStrategy<Value> {
    let leaf = prop_oneof![
        Just(Value::Null),
        any::<bool>().prop_map(Value::from),
        any::<i64>().prop_map(Value::from),
        finite().prop_map(Value::from),
        any::<String>().prop_map(Value::from),
    ];
    leaf.prop_recursive(4, 32, 4, |inner| {
        prop_oneof![
            proptest::collection::vec(inner.clone(), 0..4).prop_map(Value::from),
            proptest::collection::btree_map(any::<String>(), inner, 0..4)
                .prop_map(|members| members.into_iter().collect::<Map<_, _>>().into()),
        ]
    })
    .boxed()
}

/// `value` with every number as the double canonical JSON writes (RFC 8785).
fn doubles(value: &Value) -> Value {
    match value {
        Value::Number(number) => {
            let double = number.as_f64().unwrap();
            // Canonical JSON writes both zeros as `0`.
            Value::from(if double == 0.0 { 0.0 } else { double })
        }
        Value::Array(items) => items.iter().map(doubles).collect(),
        Value::Object(members) => members
            .iter()
            .map(|(name, member)| (name.clone(), doubles(member)))
            .collect::<Map<_, _>>()
            .into(),
        other => other.clone(),
    }
}

/// Reads `document` as one of the contract `T`, and gives what it writes back.
fn rewritten<T: Contract + DeserializeOwned>(document: &Value) -> Result<Value, String> {
    let typed: T = read(document).map_err(|error| error.to_string())?;
    let written = validate(&typed).map_err(|error| error.to_string())?;
    Ok(written.value().clone())
}

/// Reads a document as one of a contract, and gives what it writes back.
type Rewrite = fn(&Value) -> Result<Value, String>;

/// Declares the list of the contracts: the name, the schema and the reader of each.
macro_rules! contracts {
    ($($contract:ty),+ $(,)?) => {
        const TESTED: &[(&str, &str, Rewrite)] = &[$((
            <$contract as Contract>::NAME,
            <$contract as Contract>::SCHEMA,
            rewritten::<$contract>,
        )),+];
    };
}

contracts!(
    MergusAlert,
    MergusAuditAt,
    MergusCli,
    MergusDiff,
    MergusEvents,
    MergusLineage,
    MergusManifest,
    ManifestWithoutMetrics,
    MergusPlan,
    MergusRollback,
    MergusRunReport,
    MergusRunStatus,
    MergusSchedule,
    MergusStatus,
    MergusUi,
    MergusWhy,
);

/// One document of each contract, in the order of [`TESTED`].
fn one_of_each() -> Vec<BoxedStrategy<Value>> {
    let schemas = TESTED.iter().map(|(_, schema, _)| schema);
    schemas
        .map(|schema| {
            let schema: Value = serde_json::from_str(schema).unwrap();
            documents(&schema, &schema, DEPTH)
        })
        .collect()
}

/// Schemas of the supported keywords.
fn schemas() -> impl Strategy<Value = Value> {
    let kinds = ["null", "boolean", "number", "integer", "string"];
    let leaf = prop_oneof![
        proptest::sample::select(kinds.to_vec()).prop_map(|kind| json!({ "type": kind })),
        json_values().prop_map(|constant| json!({ "const": constant })),
        proptest::collection::vec(json_values(), 1..3).prop_map(|all| json!({ "enum": all })),
        Just(json!({ "$ref": "#/$defs/shared" })),
    ];
    let node = leaf.prop_recursive(3, 16, 3, |inner| {
        prop_oneof![
            inner
                .clone()
                .prop_map(|item| json!({ "type": "array", "items": item })),
            proptest::collection::btree_map(any::<String>(), inner, 0..3).prop_map(|members| {
                let names: Vec<&String> = members.keys().collect();
                json!({
                    "type": "object",
                    "required": names,
                    "properties": members,
                    "additionalProperties": false,
                })
            }),
        ]
    });
    (node, any::<String>()).prop_map(|(mut root, title)| {
        root["title"] = Value::from(title);
        root["$defs"] = json!({ "shared": { "type": "string" } });
        root
    })
}

#[test]
fn mg_req_0157_every_contract_is_tested() {
    let tested: Vec<&str> = TESTED.iter().map(|(name, ..)| *name).collect();
    let all: Vec<&str> = CONTRACTS.iter().map(|contract| contract.name).collect();
    assert_eq!(tested, all, "a contract has no round-trip test");
}

/// The days of the years 0001 to 9998, whose every period has a year of four digits.
fn days() -> impl Strategy<Value = i64> {
    days_of_date(1, 1, 1).unwrap()..days_of_date(9999, 1, 1).unwrap()
}

/// Every grain of a period.
fn grains() -> impl Strategy<Value = Grain> {
    proptest::sample::select(vec![
        Grain::Day,
        Grain::Week,
        Grain::Month,
        Grain::Quarter,
        Grain::Year,
    ])
}

proptest! {
    #[test]
    fn mg_req_0157_civil_times_round_trip(day in days(), milli in 0..86_400_000_i64) {
        let nanos = i128::from(day * 86_400_000 + milli) * 1_000_000;
        prop_assert_eq!(parse_rfc3339(&rfc3339(nanos)), Some(nanos));
    }

    #[test]
    fn mg_req_0157_periods_round_trip(grain in grains(), day in days()) {
        let first = grain.bounds(day).0;
        prop_assert_eq!(grain.parse(&grain.format(day)), Some(first));
        prop_assert_eq!(grain.format(first), grain.format(day));
    }

    #[test]
    fn mg_req_0157_every_contract_document_round_trips(documents in one_of_each()) {
        for ((name, _, read_and_write), document) in TESTED.iter().zip(documents) {
            prop_assert_eq!(read_and_write(&document), Ok(document), "{}", name);
        }
    }

    #[test]
    fn mg_req_0157_canonical_json_round_trips(value in json_values()) {
        let written = canonical_json(&value);
        let back: Value = serde_json::from_str(&written).unwrap();
        prop_assert_eq!(doubles(&back), doubles(&value));
        prop_assert_eq!(canonical_json(&back), written);
    }

    /// A schema written as canonical JSON is read as the same schema.
    #[test]
    fn mg_req_0157_schemas_round_trip(schema in schemas()) {
        let given = Schema::parse(&schema.to_string()).unwrap();
        // The canonical form writes numbers as doubles, so the constants are compared so.
        let written = canonical_json(&schema);
        let back = Schema::parse(&written).unwrap();
        let again: Value = serde_json::from_str(&written).unwrap();
        let known = Schema::parse(&again.to_string()).unwrap();
        prop_assert_eq!(format!("{back:?}"), format!("{known:?}"));
        prop_assert_eq!(given.validate(&schema["const"]).len(), back.validate(&again["const"]).len());
    }
}

proptest! {
    /// The trace a program is given is that of who started it (MG-REQ-1458.1).
    #[test]
    fn mg_req_0157_traces_round_trip(trace in 1_u128.., parent in 1_u64.., span in any::<u64>()) {
        let header = format!("00-{trace:032x}-{parent:016x}-01");
        let read = TraceId::parse(&header).unwrap();
        prop_assert_eq!(read.as_str(), format!("{trace:032x}"));
        prop_assert_eq!(TraceId::parse(&read.traceparent(span)), Some(read));
    }
}
