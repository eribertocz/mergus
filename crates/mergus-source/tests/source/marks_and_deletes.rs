//! What an incremental read makes of the delete column (MG-REQ-0415, MG-REQ-1205.4).

use mergus_source::{DeletePolicy, IncrementalReader, Start};
use serde_json::{Value, json};

use crate::incremental::{attach, declared, describe, source, source_flag};

/// MG-REQ-1205.4: a table read whole has no key to compare or to window, and keeps its
/// delete column, whose rows are left out.
#[test]
fn mg_req_1205_4_a_table_read_whole_compares_nothing() {
    let database = describe(&[("sale_id", "BIGINT"), ("mark", "DATE")]);
    let mut attached = attach(&database);
    let mut deletes = |deletes: &Value, window: Option<&str>| {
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
    assert_eq!(
        deletes(&json!("compare"), Some("7 days")),
        (DeletePolicy::None, None)
    );
    let column = DeletePolicy::Column("mark".to_owned());
    assert_eq!(deletes(&json!({ "column": "mark" }), None), (column, None));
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
