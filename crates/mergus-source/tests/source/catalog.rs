//! What a source says of its own tables: its row estimates and indexes (MG-REQ-0431,
//! MG-REQ-0432) and the rows a read holds through a key (MG-REQ-0514).

use std::sync::Arc;

use arrow::array::{ArrayRef, Int64Array, RecordBatch, StringArray};
use mergus_ports::SqlValue;
use mergus_sim::{DatabaseFaults, SimDatabase};
use mergus_source::{
    AttachedSource, DatabaseEngine, IncrementalReader, PG_ESTIMATES, PG_INDEXES, SCHEMA_ESTIMATES,
    SCHEMA_INDEXES, SourceCare, Start, Unindexed, check_indexes, source_impact,
};
use serde_json::json;

use crate::incremental::{attach, declared, describe, source};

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
}

/// A batch of one row of integers, `(column, value)`.
#[cfg(test)]
fn row(columns: &[(&str, i64)]) -> RecordBatch {
    let column = |value: i64| -> ArrayRef { Arc::new(Int64Array::from(vec![value])) };
    RecordBatch::try_from_iter(columns.iter().map(|(name, value)| (*name, column(*value)))).unwrap()
}

#[test]
fn mg_req_0514_the_rows_through_a_key_are_counted_by_the_source() {
    let database = describe(&[("sale_id", "BIGINT"), ("line", "BIGINT")]);
    let nulls =
        "SELECT count(*) FROM \"erp\".\"sales\" WHERE \"sale_id\" IS NULL OR \"line\" IS NULL";
    database.record_query(nulls, Vec::new(), vec![row(&[("n", 0)])]);
    let count = "SELECT count(*) FROM \"erp\".\"sales\"";
    let answer = |filter: &str, params: Vec<SqlValue>, rows: i64| {
        database.record_query(
            format!("{count}{filter}"),
            params,
            vec![row(&[("n", rows)])],
        );
    };
    answer("", Vec::new(), 9);
    let (seven, two) = (SqlValue::Integer(7), SqlValue::Integer(2));
    answer(" WHERE \"sale_id\" <= ?", vec![seven.clone()], 5);
    let both = " WHERE (\"sale_id\", \"line\") <= (?, ?)";
    answer(both, vec![seven, two], 4);
    let through = row(&[("sale_id", 7), ("line", 2)]);
    for (key, counted) in [(json!("sale_id"), 5), (json!(["sale_id", "line"]), 4)] {
        let source = source(json!({ "key": key }), None);
        let table = declared(&source);
        let mut attached = attach(&database);
        let start = Start::default();
        let mut reader = IncrementalReader::open(&mut attached, &source, &table, start).unwrap();
        assert_eq!(reader.rows_through(None).unwrap(), 9);
        assert_eq!(reader.rows_through(Some(&through)).unwrap(), counted);
    }
}
