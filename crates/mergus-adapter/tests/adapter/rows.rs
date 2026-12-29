//! MG-REQ-0285.2: the narrower forms of `read_at` and `write`, by their default bodies over
//! the six operations.

use std::sync::Arc;

use arrow::array::{ArrayRef, AsArray, Int64Array, RecordBatch, RecordBatchIterator, StringArray};
use arrow::datatypes::{Int64Type, Schema};
use mergus_adapter::{
    AdapterError, BatchStream, Capabilities, PinRecipe, Retention, RowFilter, StorageAdapter,
    VersionRef, WriteMode,
};

/// One table in memory, whose every commit replaces or extends its batches.
#[derive(Default)]
struct Table {
    versions: Vec<Vec<RecordBatch>>,
    staged: Option<(WriteMode, Vec<RecordBatch>)>,
}

#[cfg(test)]
impl StorageAdapter for Table {
    fn capabilities(&self) -> Capabilities {
        Capabilities::default()
    }

    fn write(&mut self, _: &str, mode: WriteMode, data: BatchStream) -> Result<(), AdapterError> {
        self.staged = Some((mode, data.collect::<Result<_, _>>()?));
        Ok(())
    }

    fn commit(&mut self) -> Result<VersionRef, AdapterError> {
        let mut rows = self.versions.last().cloned().unwrap_or_default();
        if let Some((mode, staged)) = self.staged.take() {
            if mode == WriteMode::Replace {
                rows.clear();
            }
            rows.extend(staged);
        }
        self.versions.push(rows);
        Ok(VersionRef::new(self.versions.len().to_string()))
    }

    fn pin_recipe(&self, _: &str, version: &VersionRef) -> Result<PinRecipe, AdapterError> {
        Ok(PinRecipe::new(version.as_str().to_owned()))
    }

    fn read_at(&self, table: &str, version: &VersionRef) -> Result<BatchStream, AdapterError> {
        let at: usize = version.as_str().parse().unwrap();
        let Some(rows) = self.versions.get(at.wrapping_sub(1)) else {
            return Err(AdapterError::VersionUnavailable {
                table: table.to_owned(),
                version: version.clone(),
            });
        };
        let schema = rows
            .first()
            .map_or_else(|| Arc::new(Schema::empty()), RecordBatch::schema);
        Ok(Box::new(RecordBatchIterator::new(
            rows.clone().into_iter().map(Ok),
            schema,
        )))
    }

    fn expire(&mut self, _: &Retention) -> Result<(), AdapterError> {
        Ok(())
    }
}

/// Rows `(id, load, amount)`.
#[cfg(test)]
fn rows(values: &[(Option<i64>, &str, i64)]) -> RecordBatch {
    let ids: ArrayRef = Arc::new(Int64Array::from_iter(values.iter().map(|row| row.0)));
    let loads: ArrayRef = Arc::new(StringArray::from_iter_values(
        values.iter().map(|row| row.1),
    ));
    let amounts: ArrayRef = Arc::new(Int64Array::from_iter_values(values.iter().map(|row| row.2)));
    RecordBatch::try_from_iter_with_nullable([
        ("id", ids, true),
        ("load", loads, true),
        ("amount", amounts, true),
    ])
    .unwrap()
}

/// A batch of keys `id`.
#[cfg(test)]
fn keys(ids: &[Option<i64>]) -> RecordBatch {
    let ids: ArrayRef = Arc::new(Int64Array::from(ids.to_vec()));
    RecordBatch::try_from_iter_with_nullable([("id", ids, true)]).unwrap()
}

fn stream(rows: RecordBatch) -> BatchStream {
    let schema = rows.schema();
    Box::new(RecordBatchIterator::new([Ok(rows)], schema))
}

/// The `amount` of every row of `rows`, sorted.
#[cfg(test)]
fn amounts(rows: BatchStream) -> Vec<i64> {
    let mut amounts: Vec<i64> = rows
        .flat_map(|batch| {
            let batch = batch.unwrap();
            let amounts = batch.column_by_name("amount").unwrap();
            amounts.as_primitive::<Int64Type>().values().to_vec()
        })
        .collect();
    amounts.sort_unstable();
    amounts
}

/// A table of three rows, one of a NULL key, in two loads.
#[cfg(test)]
fn table() -> (Table, VersionRef) {
    let mut table = Table::default();
    let held = [(Some(1), "a", 10), (Some(2), "b", 20), (None, "b", 30)];
    table
        .write("t", WriteMode::Append, stream(rows(&held)))
        .unwrap();
    let version = table.commit().unwrap();
    (table, version)
}

#[test]
fn mg_req_0285_2_reads_only_the_selected_rows() {
    let (table, version) = table();
    let read = |filter: RowFilter| amounts(table.read_rows_at("t", &version, &filter).unwrap());
    let load = |load_id: &str| RowFilter::Load {
        column: "load".to_owned(),
        load_id: load_id.to_owned(),
    };
    let after = |load_id: &str| RowFilter::LoadsAfter {
        column: "load".to_owned(),
        load_id: load_id.to_owned(),
    };
    assert_eq!(read(load("b")), [20, 30]);
    assert_eq!(read(load("c")), [0_i64; 0]);
    assert_eq!(read(after("a")), [20, 30]);
    assert_eq!(read(after("")), [10, 20, 30]);
    // NULL equals NULL; a key of no row selects none.
    assert_eq!(
        read(RowFilter::Keys(keys(&[Some(1), None, Some(9)]))),
        [10, 30]
    );
}

#[test]
fn mg_req_0285_2_replaces_only_the_rows_of_the_keys() {
    let (mut table, version) = table();
    let key = ["id".to_owned()];
    let replaced = keys(&[Some(2), None, Some(9)]);
    let data = rows(&[(Some(2), "c", 21), (Some(5), "c", 50)]);
    table
        .write_rows("t", Some(&version), &key, stream(replaced), stream(data))
        .unwrap();
    let version = table.commit().unwrap();
    assert_eq!(amounts(table.read_at("t", &version).unwrap()), [10, 21, 50]);
}

/// MG-REQ-1549: an adapter written before `discard` says that it forgets nothing.
#[test]
fn mg_req_1549_an_adapter_without_discard_says_so() {
    let mut table = Table::default();
    let data = rows(&[(Some(1), "a", 10)]);
    table.write("t", WriteMode::Append, stream(data)).unwrap();
    let error = table.discard().unwrap_err().to_string();
    assert!(error.contains("did not commit"), "{error}");
}

#[test]
fn mg_req_0285_2_the_first_rows_make_the_table() {
    let mut table = Table::default();
    let key = ["id".to_owned()];
    let data = rows(&[(Some(1), "a", 10)]);
    table
        .write_rows("t", None, &key, stream(keys(&[Some(1)])), stream(data))
        .unwrap();
    let version = table.commit().unwrap();
    assert_eq!(amounts(table.read_at("t", &version).unwrap()), [10]);
}

/// MG-REQ-0285.1: the table keeps the columns the new rows lack and gains those it lacks; a
/// column is nullable when either side has it so.
#[test]
fn mg_req_0285_2_the_replaced_table_has_the_columns_of_both() {
    let column = |value: i64| -> ArrayRef { Arc::new(Int64Array::from(vec![value])) };
    let batch = |columns: Vec<(&str, i64, bool)>| {
        let columns = columns.into_iter();
        let columns = columns.map(|(name, value, nullable)| (name, column(value), nullable));
        RecordBatch::try_from_iter_with_nullable(columns).unwrap()
    };
    let mut table = Table::default();
    let held = batch(vec![
        ("id", 1, false),
        ("held", 1, false),
        ("held_null", 1, true),
        ("data_null", 1, false),
    ]);
    table.write("t", WriteMode::Append, stream(held)).unwrap();
    let version = table.commit().unwrap();
    let data = batch(vec![
        ("id", 2, false),
        ("held_null", 2, false),
        ("data_null", 2, true),
        ("added", 2, false),
    ]);
    let key = ["id".to_owned()];
    let replaced = stream(keys(&[Some(2)]));
    table
        .write_rows("t", Some(&version), &key, replaced, stream(data))
        .unwrap();
    let version = table.commit().unwrap();
    let schema = table.read_at("t", &version).unwrap().schema();
    let found: Vec<(&str, bool)> = schema
        .fields()
        .iter()
        .map(|field| (field.name().as_str(), field.is_nullable()))
        .collect();
    let expected = [
        ("id", false),
        ("held", true),
        ("held_null", true),
        ("data_null", true),
        ("added", true),
    ];
    assert_eq!(found, expected);
}
