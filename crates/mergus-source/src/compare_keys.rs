//! The tables a `compare` writes its keys to, and the statements on them (MG-REQ-0460.3).

use std::sync::Arc;

use arrow::array::{ArrayRef, AsArray, RecordBatch};
use arrow::compute::cast;
use arrow::datatypes::{DataType, Int64Type};
use arrow::error::ArrowError;
use mergus_ports::{
    DatabaseConnection, Message, PortError, SqlText, SqlValue, message, quote_identifier, sql,
};

/// The keys of the source, with its incremental column.
pub(crate) const SOURCE: &str = "mergus_compare_source";
/// The keys of raw: of the current table, and of the rows of the load.
pub(crate) const RAW: &str = "mergus_compare_raw";
/// The keys of raw the source no longer holds.
pub(crate) const DELETED: &str = "mergus_compare_deleted";
/// The keys of one batch, each with its row.
pub(crate) const BATCH: &str = "mergus_compare_batch";

/// The column of [`RAW`] and [`DELETED`] that tells a row of the load from a current one.
pub(crate) const LOADED: &str = "mergus_loaded";
/// The column of [`RAW`] that marks a row the load already holds as a delete.
pub(crate) const GONE: &str = "mergus_gone";
/// The column of [`BATCH`] of the row's position.
pub(crate) const POSITION: &str = "mergus_position";

/// The connection of a compare, and the columns that make a key.
pub(crate) struct Keys {
    pub(crate) connection: Box<dyn DatabaseConnection>,
    pub(crate) key: Vec<String>,
}

/// An Arrow failure on the keys of a compare.
pub(crate) fn failed(error: &ArrowError) -> PortError {
    PortError::Failed(Message::said(error))
}

/// `columns` quoted, each of the row `row`, such as `m.`, separated by commas.
pub(crate) fn list(row: &SqlText, columns: &[String]) -> SqlText {
    let quoted = columns
        .iter()
        .map(|column| sql!("{row}{column}", row, column = quote_identifier(column)));
    SqlText::join(quoted, &sql!(", "))
}

impl Keys {
    /// The condition that the rows `left` and `right` have the same key. No key column is
    /// ever NULL (MG-REQ-0417.1).
    pub(crate) fn same(&self, left: &SqlText, right: &SqlText) -> SqlText {
        let pairs = self.key.iter().map(|column| {
            let column = quote_identifier(column);
            sql!("{left}.{column} = {right}.{column}", left, right, column)
        });
        SqlText::join(pairs, &sql!(" AND "))
    }

    /// The query of the raw rows once the load is applied: the live rows of the load, less
    /// those it deleted since, and the current rows whose key it does not hold.
    pub(crate) fn merged(&self) -> SqlText {
        let current = sql!("r");
        sql!(
            "SELECT * FROM {raw} AS r WHERE r.{loaded} AND NOT r.{gone} \
             AND NOT EXISTS (SELECT 1 FROM {raw} AS g WHERE g.{gone} AND {deleted}) \
             UNION ALL SELECT * FROM {raw} AS r WHERE NOT r.{loaded} \
             AND NOT EXISTS (SELECT 1 FROM {raw} AS l WHERE l.{loaded} AND {touched})",
            raw = quote_identifier(RAW),
            loaded = quote_identifier(LOADED),
            gone = quote_identifier(GONE),
            deleted = self.same(&sql!("g"), &current),
            touched = self.same(&sql!("l"), &current)
        )
    }

    /// Drops the tables of a compare, of this one or of one that failed.
    pub(crate) fn drop_tables(&mut self) -> Result<(), PortError> {
        for table in [SOURCE, RAW, DELETED, BATCH] {
            let table = quote_identifier(table);
            let drop = sql!("DROP TABLE IF EXISTS {table}", table);
            self.connection.execute(&drop, &[])?;
        }
        Ok(())
    }

    /// Runs `sql`, which gives one row, and returns it.
    pub(crate) fn one_row(
        &mut self,
        sql: &SqlText,
        params: &[SqlValue],
    ) -> Result<RecordBatch, PortError> {
        let batches = self.connection.query_arrow(sql, params)?;
        batches
            .into_iter()
            .find(|batch| batch.num_rows() != 0)
            .ok_or_else(|| PortError::Failed(message!("source-no-compare-row")))
    }

    /// The columns `names` of `batch`, then `more`, as one batch.
    pub(crate) fn with(
        names: &[&String],
        batch: &RecordBatch,
        more: Vec<(&str, ArrayRef)>,
    ) -> Result<RecordBatch, PortError> {
        let mut columns: Vec<(&str, ArrayRef)> = Vec::new();
        for name in names {
            let column = batch
                .column_by_name(name)
                .ok_or_else(|| PortError::Failed(message!("source-raw-rows-lack", name)))?;
            columns.push((name.as_str(), Arc::clone(column)));
        }
        columns.extend(more);
        RecordBatch::try_from_iter(columns).map_err(|error| failed(&error))
    }
}

/// The count in the column `column` of `batch`, a row of counts.
pub(crate) fn counted(batch: &RecordBatch, column: usize) -> Result<i64, PortError> {
    let count = cast(batch.column(column), &DataType::Int64).map_err(|error| failed(&error))?;
    Ok(count.as_primitive::<Int64Type>().value(0))
}
