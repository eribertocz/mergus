//! What a source says of its own tables: its row estimates and indexes (MG-REQ-0431,
//! MG-REQ-0432).

use std::sync::Arc;

use arrow::array::{ArrayRef, Int64Array, RecordBatch, StringArray};
use mergus_ports::SqlValue;
use mergus_sim::{DatabaseFaults, SimDatabase};
use mergus_source::{
    AttachedSource, DatabaseEngine, PG_ESTIMATES, PG_INDEXES, SCHEMA_ESTIMATES, SCHEMA_INDEXES,
    SourceCare, Unindexed, check_indexes, declared_tables, estimated_rows, source_impact,
};
use serde_json::json;

use crate::incremental::{attach, source};

#[cfg(test)]
fn text(value: &str) -> SqlValue {
    SqlValue::Text(value.to_owned())
}

/// The attached PostgreSQL source `erp` with `rows` in `sales`, whose one index is
/// `sales_pk` on `sale_id`.
#[cfg(test)]
fn postgres(rows: i64) -> AttachedSource {
    let database = SimDatabase::new(1, DatabaseFaults::default());
    let texts = |value: &str| -> ArrayRef { Arc::new(StringArray::from(vec![value])) };
    let estimate: ArrayRef = Arc::new(Int64Array::from(vec![rows]));
    for (query, inner, columns) in [
        (
            SCHEMA_ESTIMATES,
            PG_ESTIMATES,
            vec![("table_name", texts("sales")), ("estimate", estimate)],
        ),
        (
            SCHEMA_INDEXES,
            PG_INDEXES,
            vec![
                ("table_name", texts("sales")),
                ("index_name", texts("sales_pk")),
                ("column_name", texts("sale_id")),
            ],
        ),
    ] {
        let params = vec![text("erp"), text(inner.as_str()), text("public")];
        let batch = RecordBatch::try_from_iter(columns).unwrap();
        database.record_query(query.as_str(), params, vec![batch]);
    }
    let mut attached = attach(&database);
    attached.identity.engine = DatabaseEngine::PostgreSql;
    attached
}

#[test]
fn mg_req_0431_mg_req_0432_the_catalog_of_a_source_is_read() {
    let source = source(json!({ "key": "sale_id", "incremental": "a\"t" }), None);
    let mut attached = postgres(120);
    let warnings = check_indexes(&mut attached, &source).unwrap();
    // The key has an index: only the incremental column is told, quoted (MG-REQ-0431.2).
    assert_eq!(warnings.len(), 1);
    assert_eq!(warnings[0].unindexed, Unindexed::Incremental);
    let suggestion = "CREATE INDEX ON \"public\".\"sales\" (\"a\"\"t\");";
    assert_eq!(warnings[0].suggestion(), suggestion);
    assert!(warnings[0].to_string().ends_with(suggestion));

    let keyed = crate::incremental::source(json!({ "key": "sale_id" }), None);
    let care = SourceCare::of(&keyed, "prod");
    let impact = |rows| {
        let impacts = source_impact(Some(&mut postgres(rows)), &keyed, &care).unwrap();
        (impacts[0].estimated_rows, impacts[0].index.clone())
    };
    assert_eq!(impact(120), (Some(120), Some("sales_pk".to_owned())));
    // A table never analyzed has no estimate.
    assert_eq!(impact(-1).0, None);
    let table = &declared_tables(&keyed)[0];
    let alone = |rows| estimated_rows(&mut postgres(rows), table).unwrap();
    assert_eq!((alone(120), alone(-1)), (Some(120), None));
}
