//! The schema gate of a project with metrics, and a project without any (MG-REQ-0751).

use mergus_ports::FileSystem;
use serde_json::json;

use super::{Lake, PROD};
use crate::small_project::at;

/// MG-REQ-0751.1, MG-REQ-0232: what Menura finds in the schema of a project with metrics blocks
/// its publication; without metrics nothing asks Menura, and no model is in the manifest.
#[test]
fn mg_req_0751_1_only_a_project_with_metrics_asks_menura() {
    let table = [
        (
            "code/models/gold/sales/a.model.yaml",
            "pauta: 1\nname: gold.sales.a\ncode: {duckdb: a.sql}\ncolumns: {id: int32, at: date}\n",
        ),
        (
            "code/models/gold/sales/a.sql",
            "SELECT 1 AS id, DATE '2026-01-01' AS at",
        ),
    ];
    let Some(mut lake) = Lake::new("metrics", &table) else {
        return;
    };
    let place = json!({"document": "catalog_schema", "pointer": "/relations/0"});
    let error = json!({"code": "E0B-01", "message": "no such column", "location": place});
    lake.menura.1.push(error);
    let (published, _) = lake.try_publish("1", PROD, &["gold.sales.a"]);
    let error = published.unwrap_err().to_string();
    assert!(error.contains("no such column"), "{error}");

    lake.files.remove_dir_all(&at("code/ossie")).unwrap();
    lake.publish("2", PROD, &["gold.sales.a"]);
    let manifest = lake.manifest(PROD);
    assert_eq!((manifest.contract_version, manifest.model_hash), (2, None));
}
