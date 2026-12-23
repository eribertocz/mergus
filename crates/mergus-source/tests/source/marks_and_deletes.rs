//! What an incremental read makes of the delete column (MG-REQ-0415, MG-REQ-1205.4) and of the
//! highest incremental value (MG-REQ-0412.1).

use std::sync::Arc;

use arrow::array::{ArrayRef, Int64Array, RecordBatch};
use mergus_source::{DeletePolicy, IncrementalReader, Start};
use serde_json::json;

use crate::incremental::{attach, declared, describe, source, source_default, source_flag};

/// MG-REQ-1205.4: a table read whole has no key to compare or to window, and keeps its
/// delete column, whose rows are left out.
#[test]
fn mg_req_1205_4_a_table_read_whole_compares_nothing() {
    let database = describe(&[("sale_id", "BIGINT"), ("mark", "DATE")]);
    let mut attached = attach(&database);
    let mut deletes = |deletes: &str, window: Option<&str>| {
        let mut table = json!({ "key": "sale_id", "incremental": "mark", "deletes": deletes });
        if let Some(window) = window {
            table["delete_window"] = json!(window);
        }
        let source = source(table, None);
        let start = Start {
            whole: true,
            ..Start::default()
        };
        let table = declared(&source);
        let reader = IncrementalReader::open(&mut attached, &source, &table, start).unwrap();
        (
            reader.options().deletes.clone(),
            reader.options().delete_window,
        )
    };
    assert_eq!(deletes("compare", Some("7d")), (DeletePolicy::None, None));
    let column = DeletePolicy::Column("mark".to_owned());
    assert_eq!(deletes("column:mark", None), (column, None));
}

#[test]
fn mg_req_0415_a_delete_column_must_exist() {
    let source = source_flag();
    let database = describe(&[("sale_id", "BIGINT")]);
    let mut attached = attach(&database);
    let table = declared(&source);
    let error =
        IncrementalReader::open(&mut attached, &source, &table, Start::default()).unwrap_err();
    assert!(
        matches!(&error, mergus_source::ExtractError::MissingDeleteColumn { column, .. }
            if column == "removed"),
        "{error}"
    );
}

/// MG-REQ-0460.1: one row for each batch is enough for the watermark of all of them.
#[test]
fn mg_req_0412_1_the_highest_row_of_each_batch_gives_the_watermark() {
    let marks = |values: Vec<Option<i64>>| {
        let column: ArrayRef = Arc::new(Int64Array::from(values));
        RecordBatch::try_from_iter([("mark", column)]).unwrap()
    };
    let database = describe(&[("sale_id", "BIGINT"), ("mark", "BIGINT")]);
    let mut attached = attach(&database);
    let with_mark = source(json!({ "key": "sale_id", "incremental": "mark" }), None);
    let table = declared(&with_mark);
    let reader =
        IncrementalReader::open(&mut attached, &with_mark, &table, Start::default()).unwrap();
    let mut highest = None;
    for (batch, found) in [
        (vec![None], None),
        (vec![Some(3), Some(7), None], Some(7)),
        (vec![Some(5)], Some(7)),
        (vec![None], Some(7)),
        (vec![Some(9), Some(1)], Some(9)),
    ] {
        highest = reader.highest(highest, &marks(batch)).unwrap();
        assert_eq!(highest, found.map(|mark| marks(vec![Some(mark)])));
    }
    let without = source_default();
    let database = describe(&[("id", "BIGINT")]);
    let nulls: ArrayRef = Arc::new(Int64Array::from(vec![0]));
    database.record_query(
        "SELECT count(*) FROM \"erp\".\"sales\" WHERE \"id\" IS NULL",
        Vec::new(),
        vec![RecordBatch::try_from_iter([("count_star()", nulls)]).unwrap()],
    );
    let mut attached = attach(&database);
    let table = declared(&without);
    let reader =
        IncrementalReader::open(&mut attached, &without, &table, Start::default()).unwrap();
    assert_eq!(reader.highest(None, &marks(vec![Some(1)])).unwrap(), None);
}
