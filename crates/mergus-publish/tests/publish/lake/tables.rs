//! What a publication writes, and what it keeps of the one before.

use mergus_catalog::DocumentKind;
use mergus_ports::{FileSystem, sql};
use serde_json::{Value, json};

use super::{Lake, PROD, orphans, published};
use crate::small_project::at;

/// `a` has periods and a column that is never null; `b` names rows of `a` and has none.
const FILES: [(&str, &str); 4] = [
    (
        "code/models/gold/sales/a.model.yaml",
        "pauta: 1\nname: gold.sales.a\ncode: {duckdb: a.sql}\n\
         columns: {id: {type: int32, required: true}, at: date}\n",
    ),
    (
        "code/models/gold/sales/a.sql",
        "SELECT unnest([1, 2]) AS id, unnest([DATE '2026-01-01', DATE '2026-01-02']) AS at",
    ),
    (
        "code/models/gold/sales/b.model.yaml",
        "pauta: 1\nname: gold.sales.b\ncode: {duckdb: b.sql}\ncolumns: {id: int32, a_id: int32}\n",
    ),
    ("code/models/gold/sales/b.sql", "SELECT 10 AS id, 1 AS a_id"),
];

/// The summary by day of `a`, which counts its rows, with its check.
fn summary() -> Value {
    let period = |position: u8, binding: &str| json!({"position": position, "logical_type": {"kind": "text"}, "binding": binding});
    let parameters = json!([period(1, "period_from"), period(2, "period_to")]);
    let rows = sql!(
        "SELECT \"at\", count(*) AS total FROM gold.sales.a \
         WHERE \"at\" BETWEEN $1::VARCHAR::DATE AND $2::VARCHAR::DATE GROUP BY 1"
    );
    let check = sql!(
        "({rows}) EXCEPT ALL SELECT \"at\", total FROM gold.sales.a_daily",
        rows
    );
    json!({
        "check_id": "summary:A_DAILY", "kind": "summary", "target": "A_DAILY",
        "definition_hash": "2".repeat(64), "parameters": parameters,
        "sources": ["gold.sales.a", "gold.sales.a_daily"],
        "coverage_grain": "day", "base": "gold.sales.a",
        "build": {"sql": rows.as_str(), "parameters": parameters, "columns": ["at", "total"]},
        "sql": check.as_str(),
    })
}

/// The `aggregate_build` of the summary of `a` in the current state.
fn build(lake: &Lake) -> Value {
    lake.relation(PROD, DocumentKind::State, "a_daily")["aggregate_build"].clone()
}

/// Gives the first period of `a` in the current state the token `0`, older than its table's.
fn age_first_period(lake: &Lake) {
    let id = lake.manifest(PROD).state_document_id;
    let bytes = lake.catalog(PROD).read_document(DocumentKind::State, &id);
    let mut state: Value = serde_json::from_slice(&bytes.unwrap()).unwrap();
    let mut relations = state["relations"].as_array_mut().unwrap().iter_mut();
    let table = relations.find(|it| it["source"] == "gold.sales.a").unwrap();
    table["partitions"]["versions"][0]["version"]["snapshot"] = "0".into();
    let path = at("mergus/published/catalog/ducklake%3Aprod/state");
    let path = path.join([id.snapshot.as_str(), ".json"].concat());
    assert!(lake.files.exists(&path).unwrap());
    lake.files
        .write(&path, state.to_string().as_bytes())
        .unwrap();
}

/// The first publication, then one with nothing changed, then one whose summary changed. Each
/// table keeps its nullability, its token and those of its periods (MG-REQ-0213), and a summary
/// is built when it or its base changes only (MG-REQ-0237.4).
#[test]
fn mg_req_0719_a_run_publishes_and_the_next_ones_keep_its_tables() {
    let Some(mut lake) = Lake::new("kept", &FILES) else {
        return;
    };
    lake.menura.0 = vec![orphans(), summary()];
    let recorded = lake.publish("run1", PROD, &[]);
    assert_eq!(
        recorded,
        ["gold.sales.a id: {required: true} 0", "orphans passed 0"]
    );
    let names = ["gold.sales.a", "a_daily", "gold.sales.b"];
    assert_eq!(lake.names(PROD), names.map(published));
    let first = names.map(|name| lake.entry(PROD, name));
    let slashes = |text: &str| text.replace('\\', "/");
    let file = lake.gold.join("catalog.sqlite").display().to_string();
    let location = ["ducklake:sqlite:", &slashes(&file)].concat();
    assert_eq!(slashes(&first[0].location), location);
    let built = build(&lake);
    assert_eq!(built["integrity_check"]["status"], "passed", "{built}");
    let days = json!({"from": "2026-01-01", "to": "2026-01-02"});
    assert_eq!((&built["coverage"], first[1].row_count), (&days, Some(2)));

    age_first_period(&lake);
    assert_eq!(lake.publish("run2", PROD, &[]), ["orphans passed 0"]);
    for (before, name) in first.iter().zip(names) {
        let now = lake.entry(PROD, name);
        assert_eq!(now.data_token, before.data_token, "{name}");
        assert_eq!(now.physical, before.physical, "{name}");
    }
    assert_eq!(build(&lake), built);
    let token = first[0].data_token.as_deref().unwrap();
    assert_ne!(token, "0");
    let expected = [("2026-01-01", "0"), ("2026-01-02", token)];
    let expected = expected.map(|(day, token)| (day.to_owned(), token.to_owned()));
    assert_eq!(lake.periods(PROD, "gold.sales.a"), expected);
    assert_eq!(lake.never_null(PROD, "gold.sales.a"), ["id"]);
    assert_eq!(lake.never_null(PROD, "gold.sales.b"), Vec::<String>::new());

    // The summary changed, its base did not, and its check finds a row.
    lake.menura.0[1]["definition_hash"] = "3".repeat(64).into();
    lake.menura.0[1]["sql"] = "SELECT $1::VARCHAR, $2::VARCHAR".into();
    lake.publish("run3", PROD, &[]);
    assert_ne!(lake.entry(PROD, "a_daily").data_token, first[1].data_token);
    let broken = build(&lake);
    assert_eq!(broken["integrity_check"]["status"], "failed", "{broken}");
    assert_eq!(broken["built_from"][0]["version"]["snapshot"], "0");
}

/// A check reads the rows published. A model that leaves the project then writes no table, so the
/// documents, which no longer list it, take a snapshot of their own (MG-REQ-0211.2).
#[test]
fn mg_req_0211_2_documents_without_a_table_take_their_own_snapshot() {
    let Some(mut lake) = Lake::new("left", &FILES) else {
        return;
    };
    lake.menura.0.push(orphans());
    lake.write("code/models/gold/sales/b.sql", "SELECT 10 AS id, 7 AS a_id");
    let recorded = lake.publish("run1", PROD, &[]);
    assert_eq!(
        recorded,
        ["gold.sales.a id: {required: true} 0", "orphans failed 1"]
    );
    let first = lake.manifest(PROD);
    lake.menura.0.clear();
    lake.remove("code/models/gold/sales/b.sql");
    lake.remove("code/models/gold/sales/b.model.yaml");
    lake.publish("run2", PROD, &[]);
    assert_eq!(lake.names(PROD), [published("gold.sales.a")]);
    let second = lake.manifest(PROD);
    let (before, now) = (first.schema_document_id, second.schema_document_id);
    assert_ne!(before.snapshot, now.snapshot);
    assert_eq!(now.snapshot, second.state_document_id.snapshot);
    assert_eq!(lake.never_null(PROD, "gold.sales.a"), ["id"]);
}
