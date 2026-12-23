//! The pages of a kept result.

use std::sync::Arc;

use arrow::array::{
    Array, ArrayRef, BinaryViewArray, DurationSecondArray, FixedSizeListArray, Int32Array,
    Int64Array, LargeBinaryArray, LargeListArray, LargeStringArray, NullArray, RecordBatch,
    StringViewArray, StructArray, Time64NanosecondArray, TimestampNanosecondArray,
    TimestampSecondArray,
};
use arrow::datatypes::{DataType, Field, Int64Type};
use arrow::ipc::writer::FileWriter;
use mergus_ports::{FileSystem, ResultColumn};
use mergus_runtime::{Page, read_page};
use mergus_sim::SimFileSystem;

use crate::run_cycle::fixture::{at, database, project};

/// Writes `batches` to `result.arrow`, with `complete.json` beside it when `complete`.
#[cfg(test)]
fn result(files: &SimFileSystem, batches: &[RecordBatch], complete: bool) {
    let target = files.create(&at("result.arrow")).unwrap();
    let mut writer = FileWriter::try_new(target, &batches[0].schema()).unwrap();
    for batch in batches {
        writer.write(batch).unwrap();
    }
    writer.finish().unwrap();
    if complete {
        let rows: usize = batches.iter().map(RecordBatch::num_rows).sum();
        let document = format!("{{\"rows\": {rows}}}");
        files
            .write(&at("complete.json"), document.as_bytes())
            .unwrap();
    }
}

/// The rows from `offset`, at most `limit`, of the result in `files`.
#[cfg(test)]
fn page(files: &SimFileSystem, offset: u64, limit: u64) -> Page {
    read_page(&database(), files, &at("result.arrow"), (offset, limit)).unwrap()
}

#[test]
fn mg_req_0680_1_a_page_is_the_rows_asked_for() {
    // Batches of 3, 3 and 2 rows.
    let ids = |ids: &[i32]| {
        let column: ArrayRef = Arc::new(Int32Array::from(ids.to_vec()));
        RecordBatch::try_from_iter([("id", column)]).unwrap()
    };
    let batches = [ids(&[0, 1, 2]), ids(&[3, 4, 5]), ids(&[6, 7])];
    // The count of a result that records none is that of the rows read.
    for complete in [true, false] {
        let files = project(&[]);
        result(&files, &batches, complete);
        for (offset, limit) in [(0, 8), (0, 100), (0, 2), (2, 3), (3, 3), (4, 100), (7, 1)] {
            let found = page(&files, offset, limit);
            let expected: Vec<Vec<Option<String>>> = (offset..(offset + limit).min(8))
                .map(|id| vec![Some(id.to_string())])
                .collect();
            assert_eq!(found.rows, expected, "{offset} {limit}");
            assert_eq!(found.row_count, 8, "{offset} {limit}");
        }
        for (offset, limit) in [(0, 0), (8, 5), (100, 5)] {
            let found = page(&files, offset, limit);
            assert_eq!((found.rows.len(), found.row_count), (0, 8));
        }
    }
    // The recorded count is given without reading the rows after the page.
    let files = project(&[]);
    result(&files, &batches, false);
    let document = b"{\"rows\": 9}";
    files.write(&at("complete.json"), document).unwrap();
    assert_eq!(page(&files, 0, 1).row_count, 9);
}

/// A column of a value and a `NULL`, with the type and the text DuckDB gives them.
type Form = (ArrayRef, &'static str, &'static str);

/// Each form a result gives a column of one value; the last is of no DuckDB type, with the
/// text Arrow gives it.
#[cfg(test)]
fn scalars() -> Vec<Form> {
    let zoned = TimestampSecondArray::from(vec![Some(1), None]).with_timezone("UTC");
    vec![
        (
            Arc::new(Int32Array::from(vec![Some(7), None])),
            "INTEGER",
            "7",
        ),
        (
            Arc::new(LargeStringArray::from(vec![Some("a"), None])),
            "VARCHAR",
            "a",
        ),
        (
            Arc::new(StringViewArray::from(vec![Some("a longer text"), None])),
            "VARCHAR",
            "a longer text",
        ),
        (
            Arc::new(LargeBinaryArray::from(vec![Some(&b"\x01"[..]), None])),
            "BLOB",
            "\\x01",
        ),
        (
            Arc::new(BinaryViewArray::from(vec![Some(&b"\x02"[..]), None])),
            "BLOB",
            "\\x02",
        ),
        (
            Arc::new(TimestampNanosecondArray::from(vec![Some(1_000), None])),
            "TIMESTAMP_NS",
            "1970-01-01 00:00:00.000001",
        ),
        (
            Arc::new(zoned),
            "TIMESTAMP WITH TIME ZONE",
            "1970-01-01 00:00:01+00",
        ),
        (
            Arc::new(Time64NanosecondArray::from(vec![Some(1_000), None])),
            "TIME",
            "00:00:00.000001",
        ),
        (
            Arc::new(DurationSecondArray::from(vec![Some(1), None])),
            "VARCHAR",
            "PT1S",
        ),
    ]
}

/// Each form a result gives a column of several values.
#[cfg(test)]
fn nested() -> Vec<Form> {
    let list = [Some(vec![Some(1), None]), None];
    let fields = |name: &str, data_type| Arc::new(Field::new(name, data_type, true));
    let texts: ArrayRef = Arc::new(LargeStringArray::from(vec![Some("a"), None]));
    let times: ArrayRef = Arc::new(Time64NanosecondArray::from(vec![Some(1_000), None]));
    let record = StructArray::from(vec![
        (fields("a b", texts.data_type().clone()), Arc::clone(&texts)),
        (fields("at", times.data_type().clone()), Arc::clone(&times)),
    ]);
    vec![
        (
            Arc::new(LargeListArray::from_iter_primitive::<Int64Type, _, _>(
                list.clone(),
            )),
            "BIGINT[]",
            "[1, NULL]",
        ),
        (
            Arc::new(FixedSizeListArray::from_iter_primitive::<Int64Type, _, _>(
                list, 2,
            )),
            "BIGINT[]",
            "[1, NULL]",
        ),
        (
            Arc::new(record),
            "STRUCT(\"a b\" VARCHAR, \"at\" TIME)",
            "{'a b': a, 'at': '00:00:00.000001'}",
        ),
    ]
}

#[test]
fn mg_req_0680_1_a_value_is_shown_as_duckdb_writes_it() {
    for (column, data_type, text) in scalars().into_iter().chain(nested()) {
        let files = project(&[]);
        let batch = RecordBatch::try_from_iter([("The value", Arc::clone(&column))]).unwrap();
        result(&files, &[batch], true);
        let found = page(&files, 0, 10);
        let expected = ResultColumn {
            name: "The value".to_owned(),
            data_type: data_type.to_owned(),
        };
        assert_eq!(found.columns, [expected], "{}", column.data_type());
        assert_eq!(found.rows[0], [Some(text.to_owned())], "{data_type}");
        // A struct of no value is one whose fields have none.
        if !matches!(column.data_type(), DataType::Struct(_)) {
            assert_eq!(found.rows[1], [None], "{data_type}");
        }
    }
    let files = project(&[]);
    let columns: [(&str, ArrayRef); 2] = [
        ("none", Arc::new(NullArray::new(1))),
        ("id", Arc::new(Int64Array::from(vec![4]))),
    ];
    result(
        &files,
        &[RecordBatch::try_from_iter(columns).unwrap()],
        true,
    );
    let found = page(&files, 0, 1);
    assert_eq!(found.columns[0].data_type, "INTEGER");
    assert_eq!(found.rows, [[None, Some("4".to_owned())]]);
}
