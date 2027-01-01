//! The columns of types that Pauta has and Arrow writes in another way, on a real DuckLake catalog
//! (MG-REQ-0604.4).

use std::sync::Arc;

use arrow::array::{
    ArrayRef, Int64Array, ListArray, RecordBatch, RecordBatchIterator, StringArray, StructArray,
};
use arrow::datatypes::{DataType, Int64Type, Schema};
use mergus_adapter::{StorageAdapter, WriteMode};
use mergus_ports::DuckLakeCatalog;
use mergus_ports::types::field;

use crate::real::{open, scratch};

/// Two rows, the second one empty: a list, a struct, a JSON text and a UUID, alone and inside.
#[cfg(test)]
fn rows() -> RecordBatch {
    let types = [
        ("tags", "BIGINT[]"),
        ("place", "STRUCT(\"País\" VARCHAR, n BIGINT, \"ids\" UUID)"),
        ("raw", "JSON"),
        ("id", "UUID"),
    ];
    let fields = types.map(|(name, data_type)| field(name, data_type).unwrap());
    let DataType::Struct(inside) = fields[1].data_type().clone() else {
        panic!("{:?}", fields[1]);
    };
    let text = |text: &str| -> ArrayRef { Arc::new(StringArray::from(vec![Some(text), None])) };
    let numbers = || -> ArrayRef { Arc::new(Int64Array::from(vec![Some(7), None])) };
    let id = || text("00000000-0000-0000-0000-00000000000a");
    let tags = [Some(vec![Some(1), None]), None];
    let columns: Vec<ArrayRef> = vec![
        Arc::new(ListArray::from_iter_primitive::<Int64Type, _, _>(tags)),
        Arc::new(StructArray::new(
            inside,
            vec![text("Perú"), numbers(), id()],
            None,
        )),
        text("{\"a\": [1]}"),
        id(),
    ];
    let schema = Arc::new(Schema::new(fields.to_vec()));
    RecordBatch::try_new(schema, columns).unwrap()
}

/// A list, a struct, a JSON text and a UUID, on its own or inside another, are stored as DuckDB has
/// them, and come back the same.
#[test]
fn mg_req_0604_4_a_nested_column_is_stored_exactly() {
    let dir = scratch();
    let catalog = DuckLakeCatalog {
        alias: "lake".to_owned(),
        metadata: dir.join("metadata.ducklake").display().to_string(),
        data_path: dir.join("data").display().to_string(),
        encrypted: false,
        writer: None,
    };
    let Some(mut adapter) = open(&catalog) else {
        return;
    };
    let rows = rows();
    let schema = rows.schema();
    let stream = RecordBatchIterator::new([Ok(rows.clone())], Arc::clone(&schema));
    adapter
        .write("orders", WriteMode::Append, Box::new(stream))
        .unwrap();
    let version = adapter.commit().unwrap();
    // A table restored from its own rows keeps the types it had, which DuckDB says in each read.
    let read = adapter.read_at("orders", &version).unwrap();
    adapter.write("again", WriteMode::Append, read).unwrap();
    let version = adapter.commit().unwrap();
    for table in ["orders", "again"] {
        let read = adapter.read_at(table, &version).unwrap();
        let given = read.schema();
        assert_eq!(given.fields()[1..], schema.fields()[1..], "{table}");
        let DataType::List(element) = given.field(0).data_type() else {
            panic!("{given:?}");
        };
        assert_eq!(element.data_type(), &DataType::Int64);
        let read: Vec<RecordBatch> = read.map(Result::unwrap).collect();
        assert_eq!(read[0].schema(), given, "{table}");
        // DuckDB calls the element of a list in its own way, so what the columns say is compared.
        assert_eq!(
            format!("{:?}", read[0].columns()),
            format!("{:?}", rows.columns())
        );
    }
}
