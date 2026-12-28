//! The reads of an extraction through the `Database` port: the projection and the
//! incremental filter pushed down (MG-REQ-0404), full loads (MG-REQ-0411) and keyset chunks
//! (MG-REQ-0417), every value bound as a parameter (MG-REQ-0007).

use std::num::NonZeroU32;

use arrow::array::{Array, AsArray};
use arrow::compute::cast;
use arrow::datatypes::{
    DataType, Float32Type, Float64Type, Int8Type, Int16Type, Int32Type, Int64Type, UInt8Type,
    UInt16Type, UInt32Type, UInt64Type,
};
use arrow::record_batch::RecordBatch;
use mergus_ports::{PortError, SqlText, SqlValue, message, quote_identifier, quote_qualified, sql};
use mergus_project::Source;

use crate::copied::copied_tables;
use crate::engine::AttachedSource;
use crate::table::{DeclaredTable, RawTables};

/// The columns a read transfers (MG-REQ-0404).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Projection {
    /// Every column of the table.
    All,
    /// The columns the project uses, given by the caller. The table's key and incremental
    /// columns are added when missing, since chunks and marks are read from them.
    Columns(Vec<String>),
    /// The columns `columns`, in their order, each of `as_text` read cast to `VARCHAR`, as
    /// DuckDB writes it (MG-REQ-1033.2), each read by its exact quoted name under the raw name
    /// `raw_names` gives it, else its own (MG-REQ-0408). The table's key and incremental
    /// columns are added when missing.
    Text {
        /// The columns read.
        columns: Vec<String>,
        /// Those read as text.
        as_text: Vec<String>,
        /// The columns read under another name: the name in the source, then the raw name.
        raw_names: Vec<(String, String)>,
    },
}

/// How the caller wants a declared table read.
#[derive(Clone, Debug, PartialEq)]
pub struct ReadOptions {
    /// The columns to transfer.
    pub projection: Projection,
    /// The lowest value of the incremental column to read, overlap already applied; `None`
    /// for a first load. Ignored for a table without `incremental` (MG-REQ-0411).
    pub since: Option<SqlValue>,
    /// The rows of one keyset chunk (MG-REQ-0417); `None`, or a table without `key`, reads
    /// the table in one statement.
    pub chunk_rows: Option<NonZeroU32>,
}

/// The batches read from one declared table, and the raw tables they land in.
#[derive(Clone, Debug, PartialEq)]
pub struct TableExtraction {
    /// The declared table name.
    pub table: String,
    /// Where its rows land (MG-REQ-0403).
    pub raw: RawTables,
    /// Its rows, chunk after chunk.
    pub batches: Vec<RecordBatch>,
}

/// Reads every table `source` declares, and no other (MG-REQ-0402), from `attached`, in
/// the order of their names, each with the options `options` gives for it. A `connect` or
/// `live` source returns no table and reads nothing (MG-REQ-0405).
///
/// It checks no breaking change (MG-REQ-0407) and records no read time (MG-REQ-0419): a run
/// MUST extract with [`extract_source_timed`](crate::extract_source_timed), which does both.
///
/// # Errors
///
/// Fails with the first [`PortError`] of a read.
pub fn extract_source(
    attached: &mut AttachedSource,
    source: &Source,
    options: &dyn Fn(&DeclaredTable) -> ReadOptions,
) -> Result<Vec<TableExtraction>, PortError> {
    let mut extracted = Vec::new();
    for table in copied_tables(source) {
        let table_options = options(&table);
        let chunks = read_table(attached, &table, &table_options).collect::<Result<Vec<_>, _>>()?;
        extracted.push(TableExtraction {
            raw: table.raw(&source.name),
            table: table.name,
            batches: chunks.concat(),
        });
    }
    Ok(extracted)
}

/// Returns the chunks of `table` read from `attached`, each one statement of its own, so
/// that no transaction outlives a chunk (MG-REQ-0417).
pub fn read_table<'a>(
    attached: &'a mut AttachedSource,
    table: &'a DeclaredTable,
    options: &'a ReadOptions,
) -> TableReader<'a> {
    TableReader {
        attached,
        table,
        options,
        after: None,
        done: false,
    }
}

/// The chunks of one table, read on demand.
pub struct TableReader<'a> {
    attached: &'a mut AttachedSource,
    table: &'a DeclaredTable,
    options: &'a ReadOptions,
    /// The key of the last row read, once a chunk was read.
    after: Option<Vec<SqlValue>>,
    done: bool,
}

impl std::fmt::Debug for TableReader<'_> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("TableReader")
            .field("table", &self.table)
            .field("after", &self.after)
            .finish_non_exhaustive()
    }
}

impl Iterator for TableReader<'_> {
    type Item = Result<Vec<RecordBatch>, PortError>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.done {
            return None;
        }
        let chunk = self.read_chunk();
        if chunk.is_err() {
            self.done = true;
        }
        Some(chunk)
    }
}

impl TableReader<'_> {
    /// Whether every chunk was read, or the last one failed.
    pub(crate) const fn is_done(&self) -> bool {
        self.done
    }

    /// Sends the chunk that failed again on the next call (MG-REQ-0428).
    pub(crate) fn retry(&mut self) {
        self.done = false;
    }

    /// Reads the next chunk and remembers where the following one starts.
    fn read_chunk(&mut self) -> Result<Vec<RecordBatch>, PortError> {
        let chunk_rows = self
            .options
            .chunk_rows
            .filter(|_| !self.table.key.is_empty());
        let (sql, params) = statement(
            self.table,
            self.options,
            &self.attached.alias,
            chunk_rows,
            self.after.as_deref(),
        );
        let batches = self.attached.connection.query_arrow(&sql, &params)?;
        let Some(limit) = chunk_rows else {
            self.done = true;
            return Ok(batches);
        };
        let read: usize = batches.iter().map(RecordBatch::num_rows).sum();
        if read < limit.get() as usize {
            self.done = true;
        } else {
            self.after = Some(last_key(&batches, &self.table.key)?);
        }
        Ok(batches)
    }
}

/// The statement of one read of `table` attached as `alias`, with its parameters.
pub(crate) fn statement(
    table: &DeclaredTable,
    options: &ReadOptions,
    alias: &str,
    chunk_rows: Option<NonZeroU32>,
    after: Option<&[SqlValue]>,
) -> (SqlText, Vec<SqlValue>) {
    let columns = select_list(table, &options.projection);
    let from = quote_qualified(&[alias, &table.name]);
    let mut sql = sql!("SELECT {columns} FROM {from}", columns, from);
    let mut params = Vec::new();
    let mut conditions = Vec::new();
    if let (Some(column), Some(since)) = (&table.incremental, &options.since) {
        conditions.push(sql!("{column} >= ?", column = quote_identifier(column)));
        params.push(since.clone());
    }
    let key = table
        .key
        .iter()
        .map(|column| quote_identifier(column))
        .collect::<Vec<_>>();
    if let (Some(_), Some(after)) = (chunk_rows, after) {
        conditions.push(keyset_condition(&key));
        params.extend_from_slice(after);
    }
    if !conditions.is_empty() {
        sql.push(&sql!(" WHERE "));
        sql.push(&SqlText::join(conditions, &sql!(" AND ")));
    }
    if let Some(limit) = chunk_rows {
        let key = SqlText::join(key, &sql!(", "));
        sql.push(&sql!(" ORDER BY {key} LIMIT ?", key));
        params.push(SqlValue::Integer(i64::from(limit.get())));
    }
    (sql, params)
}

/// `"key" > ?` for a key of one column, `("a", "b") > (?, ?)` for a composite key.
fn keyset_condition(key: &[SqlText]) -> SqlText {
    if let [column] = key {
        return sql!("{column} > ?", column);
    }
    let marks = SqlText::placeholders(key.len());
    let key = SqlText::join(key, &sql!(", "));
    sql!("({key}) > ({marks})", key, marks)
}

/// The quoted select list of `projection`, with the key and incremental columns added.
fn select_list(table: &DeclaredTable, projection: &Projection) -> SqlText {
    let (columns, as_text, raw_names) = match projection {
        Projection::All => return sql!("*"),
        Projection::Columns(columns) => (columns, &[][..], &[][..]),
        Projection::Text {
            columns,
            as_text,
            raw_names,
        } => (columns, as_text.as_slice(), raw_names.as_slice()),
    };
    let mut selected: Vec<&String> = Vec::new();
    let needed = columns.iter().chain(&table.key).chain(&table.incremental);
    for column in needed {
        if !selected.contains(&column) {
            selected.push(column);
        }
    }
    let selected = selected.iter().map(|column| {
        let quoted = quote_identifier(column);
        let raw = raw_names
            .iter()
            .find(|(name, _)| name == *column)
            .map(|(_, raw)| quote_identifier(raw));
        match (as_text.contains(column), raw) {
            (true, raw) => {
                let alias = raw.unwrap_or_else(|| quoted.clone());
                sql!("CAST({quoted} AS VARCHAR) AS {alias}", quoted, alias)
            }
            (false, Some(raw)) => sql!("{quoted} AS {raw}", quoted, raw),
            (false, None) => quoted,
        }
    });
    SqlText::join(selected, &sql!(", "))
}

/// The key of the last row of `batches`, one bound value per key column.
pub(crate) fn last_key(
    batches: &[RecordBatch],
    key: &[String],
) -> Result<Vec<SqlValue>, PortError> {
    let Some(batch) = batches.iter().rev().find(|batch| batch.num_rows() > 0) else {
        return Err(PortError::Failed(message!("source-chunk-empty")));
    };
    let row = batch.num_rows() - 1;
    key.iter()
        .map(|name| {
            let column = batch
                .column_by_name(name)
                .ok_or_else(|| PortError::Failed(message!("source-chunk-no-key", name)))?;
            value_at(column.as_ref(), row)
        })
        .collect()
}

/// The value at `row` of `column`, bound with its own type when [`SqlValue`] has it, and
/// as its text otherwise, which DuckDB casts to the type of the key column.
pub(crate) fn value_at(column: &dyn Array, row: usize) -> Result<SqlValue, PortError> {
    if column.is_null(row) {
        return Ok(SqlValue::Null);
    }
    let value = match column.data_type() {
        DataType::Boolean => SqlValue::Boolean(column.as_boolean().value(row)),
        DataType::Int8 => SqlValue::Integer(column.as_primitive::<Int8Type>().value(row).into()),
        DataType::Int16 => SqlValue::Integer(column.as_primitive::<Int16Type>().value(row).into()),
        DataType::Int32 => SqlValue::Integer(column.as_primitive::<Int32Type>().value(row).into()),
        DataType::Int64 => SqlValue::Integer(column.as_primitive::<Int64Type>().value(row)),
        DataType::UInt8 => SqlValue::Integer(column.as_primitive::<UInt8Type>().value(row).into()),
        DataType::UInt16 => {
            SqlValue::Integer(column.as_primitive::<UInt16Type>().value(row).into())
        }
        DataType::UInt32 => {
            SqlValue::Integer(column.as_primitive::<UInt32Type>().value(row).into())
        }
        DataType::UInt64 => match i64::try_from(column.as_primitive::<UInt64Type>().value(row)) {
            Ok(value) => SqlValue::Integer(value),
            Err(_) => as_text(column, row)?,
        },
        DataType::Float32 => {
            SqlValue::Double(column.as_primitive::<Float32Type>().value(row).into())
        }
        DataType::Float64 => SqlValue::Double(column.as_primitive::<Float64Type>().value(row)),
        _ => as_text(column, row)?,
    };
    Ok(value)
}

/// The value at `row` of `column` cast to text. The time zone `UTC` of a `TIMESTAMPTZ`, as
/// DuckDB names it, is written as the offset it is: arrow reads no zone name.
fn as_text(column: &dyn Array, row: usize) -> Result<SqlValue, PortError> {
    let failed = |error| PortError::Failed(message!("source-key-not-bound", error));
    let value = column.slice(row, 1);
    let value = match column.data_type() {
        DataType::Timestamp(unit, Some(zone)) if zone.as_ref() == "UTC" => {
            cast(&value, &DataType::Timestamp(*unit, Some("+00:00".into()))).map_err(failed)?
        }
        _ => value,
    };
    let text = cast(&value, &DataType::Utf8).map_err(failed)?;
    Ok(SqlValue::Text(text.as_string::<i32>().value(0).to_owned()))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use arrow::array::{ArrayRef, Int64Array};
    use arrow::record_batch::RecordBatch;
    use mergus_ports::SqlValue;

    use super::last_key;

    #[test]
    fn mg_req_0417_the_last_key_is_that_of_the_last_row() {
        let batch = |ids: Vec<i64>| {
            let ids: ArrayRef = Arc::new(Int64Array::from(ids));
            RecordBatch::try_from_iter([("id", ids)]).unwrap()
        };
        let key = ["id".to_owned()];
        // A batch without rows may end what the database gives.
        let read = [batch(vec![1]), batch(vec![2, 3]), batch(Vec::new())];
        assert_eq!(last_key(&read, &key), Ok(vec![SqlValue::Integer(3)]));
        assert!(last_key(&[batch(Vec::new())], &key).is_err());
        assert!(last_key(&read, &["other".to_owned()]).is_err());
    }
}
