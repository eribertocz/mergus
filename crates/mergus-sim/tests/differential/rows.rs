//! A result compared as the documented rules say: identical, or equal multisets of rows when
//! its query has no `ORDER BY`.

use std::sync::Arc;

use arrow::array::{ArrayRef, RecordBatch};
use arrow::compute::cast;
use arrow::datatypes::{DataType, SchemaRef};
use arrow::util::display::{ArrayFormatter, FormatOptions};

/// A result: its columns, by name and type, and its rows, each as text in column order.
#[derive(Debug, PartialEq, Eq)]
pub struct Rows {
    pub columns: Vec<(String, DataType)>,
    pub rows: Vec<String>,
}

impl Rows {
    /// The rows of `batches`, of `schema`, in their order. Each value is written exactly:
    /// a float is the shortest text that reads back as its bits, a timestamp its count of
    /// units since the epoch, `NULL` is `NULL`.
    pub fn of(schema: &SchemaRef, batches: &[RecordBatch]) -> Self {
        let columns = schema
            .fields()
            .iter()
            .map(|field| (field.name().clone(), field.data_type().clone()))
            .collect();
        let options = FormatOptions::new().with_null("NULL");
        let mut rows = Vec::new();
        for batch in batches {
            let exact: Vec<ArrayRef> = batch.columns().iter().map(exact).collect();
            let formatters: Vec<ArrayFormatter<'_>> = exact
                .iter()
                .map(|column| ArrayFormatter::try_new(column.as_ref(), &options).unwrap())
                .collect();
            for row in 0..batch.num_rows() {
                let values: Vec<String> = formatters
                    .iter()
                    .map(|formatter| formatter.value(row).to_string())
                    .collect();
                rows.push(values.join(" | "));
            }
        }
        Self { columns, rows }
    }

    /// The same result with its rows sorted: the multiset of its rows.
    pub fn unordered(mut self) -> Self {
        self.rows.sort();
        self
    }
}

/// `column`, its timestamps as their microseconds or other units since the epoch: the
/// instant exactly, whatever the time zone. The column's type keeps the zone.
fn exact(column: &ArrayRef) -> ArrayRef {
    match column.data_type() {
        DataType::Timestamp(..) => cast(column, &DataType::Int64).unwrap(),
        _ => Arc::clone(column),
    }
}

/// Fails unless `path` and `reference` are the same result: identical when `ordered`, the
/// query having an `ORDER BY`, else equal multisets of rows.
pub fn same_result(pair: &str, seed: u64, ordered: bool, path: Rows, reference: Rows) {
    let (path, reference) = if ordered {
        (path, reference)
    } else {
        (path.unordered(), reference.unordered())
    };
    assert_eq!(
        path, reference,
        "the pair `{pair}` disagrees on seed {seed} (ordered: {ordered})"
    );
}
