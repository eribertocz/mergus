//! MG-REQ-0212: Menura's producer guarantees CAT-7.1.1 to CAT-7.1.9 hold across a sequence of
//! publications.

#![cfg(test)]

use crate::common;

use std::collections::BTreeMap;

use mergus_catalog::{
    CheckState, DocumentError, DocumentId, EngineVersion, Grain, Partitioning, PeriodRows,
    PeriodVersion, SchemaColumn, SchemaRelation, add_checks, catalog_schema, catalog_state,
    check_document, document_id, period_tokens,
};
use mergus_contracts::generated::mergus_manifest_v1::{Table, TableLevel};
use serde_json::{Value, json};

const HASH: &str = "0f1e2d3c4b5a69788796a5b4c3d2e1f00f1e2d3c4b5a69788796a5b4c3d2e1f0";

/// One period of `sales` in one publication: its rows, and the data they hold.
struct Period {
    period: &'static str,
    rows: u64,
    data: &'static str,
}

/// One publication: the snapshot it commits, the periods of `sales` it wrote, whether it
/// wrote `orders`, and whether the uniqueness check of `orders` ran to completion.
struct Step {
    snapshot: &'static str,
    sales: &'static [Period],
    orders_written: bool,
    check_completed: bool,
}

const fn period(period: &'static str, rows: u64, data: &'static str) -> Period {
    Period { period, rows, data }
}

/// January and February are new; then February is corrected and March added while the check
/// times out; then January is emptied.
const STEPS: [Step; 3] = [
    Step {
        snapshot: "1",
        sales: &[period("2026-01", 4, "jan-a"), period("2026-02", 3, "feb-a")],
        orders_written: true,
        check_completed: true,
    },
    Step {
        snapshot: "2",
        sales: &[period("2026-02", 3, "feb-b"), period("2026-03", 2, "mar-a")],
        orders_written: false,
        check_completed: false,
    },
    Step {
        snapshot: "3",
        sales: &[period("2026-01", 0, "")],
        orders_written: false,
        check_completed: true,
    },
];

fn schema(id: &DocumentId) -> Value {
    let engine = EngineVersion {
        name: "duckdb".to_owned(),
        version: "1.4.2".to_owned(),
    };
    let relation = |source: &str, column: &str, storage_type: &str| SchemaRelation {
        source: source.to_owned(),
        columns: vec![SchemaColumn {
            name: column.to_owned(),
            storage_type: storage_type.to_owned(),
        }],
        not_null: Default::default(),
    };
    let relations = [
        relation("orders", "id", "BIGINT"),
        relation("sales", "sold_at", "DATE"),
    ];
    catalog_schema(id, &engine, &relations).document
}

fn table(name: &str, token: &str, rows: i64) -> Table {
    Table {
        name: name.to_owned(),
        physical: format!("gold.{name}"),
        level: TableLevel::A,
        data_token: Some(token.to_owned()),
        row_count: Some(rows),
        ..common::table()
    }
}

/// The state of each publication, the schema in use, the rows of each period with rows,
/// and the data behind each `(relation, period, token)` published so far.
#[derive(Default)]
struct History {
    versions: Vec<PeriodVersion>,
    sales_token: Option<String>,
    orders_token: String,
    rows: BTreeMap<&'static str, (u64, &'static str)>,
    data_of_token: BTreeMap<(String, String), &'static str>,
}

/// The period tokens of `sales` after `step`, and its data token, both checked
/// (MG-REQ-0213, MG-REQ-0218.2).
fn sales_tokens(history: &mut History, step: &Step) -> (Vec<PeriodVersion>, String) {
    for written in step.sales {
        history
            .rows
            .insert(written.period, (written.rows, written.data));
    }
    history.rows.retain(|_, (rows, _)| *rows > 0);
    let current: Vec<PeriodRows<'_>> = step
        .sales
        .iter()
        .map(|written| PeriodRows {
            period: written.period,
            rows: written.rows,
            changed: true,
        })
        .collect();
    let versions = period_tokens(&history.versions, &current, step.snapshot).unwrap();
    let sales_token = if versions == history.versions {
        history.sales_token.clone().unwrap()
    } else {
        step.snapshot.to_owned()
    };
    // The token of the table changes when that of a period does, and only then (MG-REQ-0218.2).
    if let Some(former) = &history.sales_token {
        assert_eq!(*former == sales_token, history.versions == versions);
    }
    (versions, sales_token)
}

fn publish(history: &mut History, step: &Step, schema_id: &DocumentId) -> Value {
    let id = document_id("ducklake", "prod", step.snapshot).unwrap();
    let (versions, sales_token) = sales_tokens(history, step);
    if step.orders_written {
        step.snapshot.clone_into(&mut history.orders_token);
    }
    let sales_rows: u64 = history.rows.values().map(|(rows, _)| rows).sum();
    let tables = [
        table("orders", &history.orders_token, 5),
        table("sales", &sales_token, i64::try_from(sales_rows).unwrap()),
    ];
    let partitioned = BTreeMap::from([(
        "sales".to_owned(),
        Partitioning {
            column: "sold_at".to_owned(),
            grain: Grain::Month,
            versions: versions.clone(),
        },
    )]);
    let mut state = catalog_state(&id, schema_id, &tables, &partitioned).unwrap();
    let sources = ["orders".to_owned()];
    let ran: Vec<CheckState<'_>> = step
        .check_completed
        .then_some(CheckState {
            target: "orders",
            check: "key_uniqueness",
            definition_hash: HASH,
            passed: true,
            sources: &sources,
        })
        .into_iter()
        .collect();
    add_checks(&mut state, &id, &tables, &ran).unwrap();
    history.versions = versions;
    history.sales_token = Some(sales_token);
    state
}

fn token(snapshot: &str) -> Value {
    json!({"origin": "ducklake:prod", "snapshot": snapshot})
}

/// The guarantees one published state keeps, given the history up to it.
fn assert_guarantees(state: &Value, schema: &Value, history: &mut History, step: &Step) {
    check_document(state).unwrap();
    // CAT-7.1.2: the state names exactly the schema it is consistent with.
    assert_eq!(state["schema_document_id"], schema["document_id"]);
    let sales = &state["relations"][1];
    // CAT-7.1.5: every period with rows is listed, and only those.
    let listed: Vec<&str> = sales["partitions"]["versions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|version| version["period"].as_str().unwrap())
        .collect();
    assert_eq!(listed, history.rows.keys().copied().collect::<Vec<_>>());
    // CAT-7.1.1: a token is never reused for different data.
    for version in sales["partitions"]["versions"].as_array().unwrap() {
        let period = version["period"].as_str().unwrap();
        let key = (period.to_owned(), version["version"].to_string());
        let data = history.rows[period].1;
        assert_eq!(*history.data_of_token.entry(key).or_insert(data), data);
    }
    // CAT-7.1.4, CAT-7.1.6: only a check that ran to completion is reported, over the versions
    // published.
    let checks = state["checks"].as_array().unwrap();
    if step.check_completed {
        assert_eq!(checks.len(), 1);
        assert_eq!(
            checks[0]["verified"],
            json!([{"source": "orders", "version": token(&history.orders_token)}])
        );
        assert_eq!(checks[0]["definition_hash"], HASH);
    } else {
        assert!(checks.is_empty());
    }
    // CAT-7.1.3, CAT-7.1.6 to CAT-7.1.9: these relations are no summaries, so none carries
    // an `aggregate_build`, and a summary's check is never listed in `checks`.
    for relation in state["relations"].as_array().unwrap() {
        assert!(relation.get("aggregate_build").is_none());
    }
    assert!(checks.iter().all(|check| check["check"] != "summary"));
}

#[test]
fn mg_req_0212_producer_guarantees_hold_across_publications() {
    let schema_id = document_id("ducklake", "prod", "1").unwrap();
    let schema = schema(&schema_id);
    check_document(&schema).unwrap();
    let mut history = History::default();
    let mut states = Vec::new();
    for step in &STEPS {
        let state = publish(&mut history, step, &schema_id);
        assert_guarantees(&state, &schema, &mut history, step);
        states.push(state);
    }
    // The corrected February got a new token; January kept its token until it was emptied.
    assert_eq!(
        states[1]["relations"][1]["partitions"]["versions"],
        json!([
            {"period": "2026-01", "version": token("1")},
            {"period": "2026-02", "version": token("2")},
            {"period": "2026-03", "version": token("2")},
        ])
    );
    assert_eq!(
        states[2]["relations"][1]["version"],
        Value::Null,
        "a partitioned relation carries partitions only"
    );
    // CAT-7.1.1: a changed period never takes the token it already has.
    let changed = [PeriodRows {
        period: "2026-02",
        rows: 1,
        changed: true,
    }];
    assert_eq!(
        period_tokens(&history.versions, &changed, "2"),
        Err(DocumentError::TokenReused {
            period: "2026-02".to_owned()
        })
    );
}
